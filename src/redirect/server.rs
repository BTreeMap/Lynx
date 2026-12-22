use std::cell::RefCell;
use std::mem::MaybeUninit;
use std::net::{IpAddr, Ipv4Addr};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use axum::http::StatusCode;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use super::hot::HotLinks;
use super::http::{
    read_request, redirect_line, write_redirect, write_reply, Ask, Date, Framing, Reply, MAX_HEAD,
    MAX_HEADERS,
};
use crate::analytics::ip_extractor::{anonymize_ip, extract_client_ip};
use crate::analytics::{AnalyticsAggregator, AnalyticsEvent};
use crate::config::AnalyticsConfig;
use crate::storage::{CachedStorage, RedirectTarget};

/// Analytics events a core holds before handing them over early.
const EVENT_BATCH: usize = 4096;

pub struct RedirectOptions {
    pub status: StatusCode,
    pub analytics: Option<(AnalyticsConfig, Arc<AnalyticsAggregator>)>,
    /// How long a core keeps click counts and analytics events to itself.
    pub flush_interval: Duration,
    pub cores: usize,
}

struct Shared {
    storage: Arc<CachedStorage>,
    redirect_line: &'static [u8],
    analytics: Option<(AnalyticsConfig, Arc<AnalyticsAggregator>)>,
    /// Runtime that owns the database pool; lookups that miss run there.
    lookups: tokio::runtime::Handle,
}

pub struct RedirectServer {
    accept: JoinHandle<()>,
    cores: Vec<std::thread::JoinHandle<()>>,
}

impl RedirectServer {
    /// Starts serving. Call from the runtime that owns `storage`'s database pool.
    pub fn start(
        listener: TcpListener,
        storage: Arc<CachedStorage>,
        options: RedirectOptions,
    ) -> std::io::Result<Self> {
        let shared = Arc::new(Shared {
            storage,
            redirect_line: redirect_line(options.status),
            analytics: options.analytics,
            lookups: tokio::runtime::Handle::current(),
        });
        let mut senders = Vec::new();
        let mut cores = Vec::new();
        for index in 0..options.cores.max(1) {
            let (sender, receiver) = mpsc::unbounded_channel();
            let shared = Arc::clone(&shared);
            let flush_interval = options.flush_interval;
            let thread = std::thread::Builder::new()
                .name(format!("redirect-{index}"))
                .spawn(move || run_core(receiver, shared, flush_interval))?;
            senders.push(sender);
            cores.push(thread);
        }
        let accept = tokio::spawn(accept(listener, senders));
        Ok(Self { accept, cores })
    }

    /// Stops accepting, lets every core hand over its counts, and waits for them.
    pub async fn shutdown(self) {
        self.accept.abort();
        let _ = self.accept.await;
        let cores = self.cores;
        let joined = tokio::task::spawn_blocking(move || {
            for core in cores {
                if core.join().is_err() {
                    tracing::error!("redirect core panicked");
                }
            }
        });
        let _ = joined.await;
    }
}

/// Connections are dealt round-robin; each then lives on one core.
async fn accept(listener: TcpListener, cores: Vec<mpsc::UnboundedSender<std::net::TcpStream>>) {
    let mut next = 0;
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                let _ = stream.set_nodelay(true);
                if let Ok(stream) = stream.into_std() {
                    let _ = cores[next].send(stream);
                    next = (next + 1) % cores.len();
                }
            }
            // Out of descriptors or similar: wait for some to free up.
            Err(_) => tokio::time::sleep(Duration::from_secs(1)).await,
        }
    }
}

struct Core {
    shared: Arc<Shared>,
    hot: RefCell<HotLinks>,
    events: RefCell<Vec<AnalyticsEvent>>,
}

impl Core {
    fn flush(&self) {
        self.hot
            .borrow_mut()
            .drain(|target, clicks| self.hand_over(target, clicks));
        self.flush_events();
    }

    fn flush_events(&self) {
        if let Some((_, aggregator)) = &self.shared.analytics {
            for event in self.events.borrow_mut().drain(..) {
                aggregator.record_event(event);
            }
        }
    }

    fn hand_over(&self, target: &RedirectTarget, clicks: u64) {
        let code = target.short_code().to_owned();
        if let Err(error) = self.shared.storage.buffer_click_owned(code, clicks) {
            tracing::warn!(short_code = %error.short_code(), %error, "failed to buffer clicks");
        }
    }

    async fn fetch(&self, code: String) -> Option<Option<RedirectTarget>> {
        let storage = Arc::clone(&self.shared.storage);
        let lookup = self
            .shared
            .lookups
            .spawn(async move { storage.get_redirect(&code).await });
        match lookup.await {
            Ok(Ok(target)) => Some(target),
            Ok(Err(error)) => {
                tracing::error!(%error, "redirect lookup failed");
                None
            }
            Err(error) => {
                tracing::error!(%error, "redirect lookup task failed");
                None
            }
        }
    }
}

fn run_core(
    mut connections: mpsc::UnboundedReceiver<std::net::TcpStream>,
    shared: Arc<Shared>,
    flush_interval: Duration,
) {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            tracing::error!(%error, "redirect core could not start");
            return;
        }
    };
    let core = Rc::new(Core {
        shared,
        hot: RefCell::new(HotLinks::default()),
        events: RefCell::new(Vec::new()),
    });
    tokio::task::LocalSet::new().block_on(&runtime, async {
        let mut tick = tokio::time::interval(flush_interval);
        loop {
            tokio::select! {
                connection = connections.recv() => match connection {
                    Some(stream) => {
                        if let Ok(stream) = TcpStream::from_std(stream) {
                            tokio::task::spawn_local(serve_connection(stream, Rc::clone(&core)));
                        }
                    }
                    None => break,
                },
                _ = tick.tick() => core.flush(),
            }
        }
        core.flush();
    });
}

async fn serve_connection(mut stream: TcpStream, core: Rc<Core>) {
    let peer = stream
        .peer_addr()
        .map_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED), |address| {
            // An IPv4 client of an IPv6 socket shows as ::ffff:a.b.c.d.
            address.ip().to_canonical()
        });
    let mut input: Vec<u8> = Vec::with_capacity(1024);
    let mut output: Vec<u8> = Vec::with_capacity(1024);
    let mut date = Date::default();
    let refuse = Framing {
        head_only: false,
        close: true,
    };
    loop {
        match stream.read_buf(&mut input).await {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        date.refresh();
        let mut consumed = 0;
        let mut close = false;
        // Every complete request in the buffer is answered with one write.
        while consumed < input.len() && !close {
            let mut headers = [MaybeUninit::<httparse::Header<'_>>::uninit(); MAX_HEADERS];
            let mut request = httparse::Request::new(&mut []);
            match request.parse_with_uninit_headers(&input[consumed..], &mut headers) {
                Ok(httparse::Status::Complete(length)) => {
                    close = respond(&core, &request, peer, &date, &mut output).await;
                    consumed += length;
                }
                Ok(httparse::Status::Partial) => {
                    if input.len() - consumed > MAX_HEAD {
                        write_reply(&mut output, &date, Reply::TOO_LARGE, refuse);
                        close = true;
                    }
                    break;
                }
                Err(httparse::Error::TooManyHeaders) => {
                    write_reply(&mut output, &date, Reply::TOO_LARGE, refuse);
                    close = true;
                }
                Err(_) => {
                    write_reply(&mut output, &date, Reply::BAD_REQUEST, refuse);
                    close = true;
                }
            }
        }
        if !output.is_empty() {
            if stream.write_all(&output).await.is_err() {
                return;
            }
            output.clear();
        }
        if close {
            let _ = stream.shutdown().await;
            return;
        }
        input.drain(..consumed);
    }
}

/// Writes one response; returns whether the connection closes after it.
async fn respond(
    core: &Core,
    request: &httparse::Request<'_, '_>,
    peer: IpAddr,
    date: &Date,
    out: &mut Vec<u8>,
) -> bool {
    let (code, framing) = match read_request(request) {
        Ask::Code(code, framing) => (code, framing),
        Ask::Health(framing) => {
            write_reply(out, date, Reply::HEALTH, framing);
            return framing.close;
        }
        Ask::Refuse(reply, framing) => {
            write_reply(out, date, reply, framing);
            return framing.close;
        }
    };
    // Read before the link: a change after this point makes the copy stale.
    let epoch = core.shared.storage.cache_epoch();
    {
        let mut hot = core.hot.borrow_mut();
        if let Some((index, target)) = hot.get(&code, epoch) {
            if redirect(core, target, request, peer, date, out, framing) {
                hot.click(index);
            }
            return framing.close;
        }
    }
    match core.fetch(code.into_owned()).await {
        None => write_reply(out, date, Reply::INTERNAL, framing),
        Some(None) => write_reply(out, date, Reply::NOT_FOUND, framing),
        Some(Some(target)) => {
            let counted = redirect(core, &target, request, peer, date, out, framing);
            let mut hot = core.hot.borrow_mut();
            let (index, displaced) = hot.put(target, epoch);
            if counted {
                hot.click(index);
            }
            drop(hot);
            if let Some((displaced, clicks)) = displaced {
                core.hand_over(&displaced, clicks);
            }
        }
    }
    framing.close
}

/// Answers for a known link; returns whether it counts as a click.
fn redirect(
    core: &Core,
    target: &RedirectTarget,
    request: &httparse::Request<'_, '_>,
    peer: IpAddr,
    date: &Date,
    out: &mut Vec<u8>,
    framing: Framing,
) -> bool {
    if !target.is_active() {
        write_reply(out, date, Reply::GONE, framing);
        return false;
    }
    let Some(location) = target.location() else {
        write_reply(out, date, Reply::INTERNAL, framing);
        return false;
    };
    write_redirect(
        out,
        date,
        core.shared.redirect_line,
        location,
        framing.close,
    );
    if let Some((config, _)) = &core.shared.analytics {
        let header = |name: &str| {
            request
                .headers
                .iter()
                .find(|header| header.name.eq_ignore_ascii_case(name))
                .and_then(|header| std::str::from_utf8(header.value).ok())
        };
        let mut client_ip = extract_client_ip(&header, peer, config);
        if config.ip_anonymization {
            client_ip = anonymize_ip(client_ip);
        }
        let mut events = core.events.borrow_mut();
        events.push(AnalyticsEvent {
            short_code: target.analytics_code(),
            timestamp: date.second as i64,
            client_ip,
        });
        let full = events.len() >= EVENT_BATCH;
        drop(events);
        if full {
            core.flush_events();
        }
    }
    true
}
