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
use crate::analytics::{AnalyticsEvent, Visits};
use crate::cache::{Clicks, LinkCache, RedirectTarget};
use crate::config::AnalyticsConfig;

/// Held per core, then handed over early.
const EVENT_BATCH: usize = 4096;
/// Answers to one read go out in pieces of about this size: a destination is up to 64 KiB, and requests are small.
const MAX_OUTPUT: usize = 64 << 10;

pub struct RedirectOptions {
    pub status: StatusCode,
    pub analytics: Option<(AnalyticsConfig, Arc<Visits>)>,
    pub flush_interval: Duration,
    pub cores: usize,
}

struct Shared {
    links: Arc<LinkCache>,
    redirect_line: &'static [u8],
    analytics: Option<(AnalyticsConfig, Arc<Visits>)>,
    /// Owns database pool: misses run there.
    lookups: tokio::runtime::Handle,
}

pub struct RedirectServer {
    accept: JoinHandle<()>,
    cores: Vec<std::thread::JoinHandle<()>>,
}

impl RedirectServer {
    /// Call from runtime that owns pool of `links`.
    pub fn start(
        listener: TcpListener,
        links: Arc<LinkCache>,
        options: RedirectOptions,
    ) -> std::io::Result<Self> {
        let shared = Arc::new(Shared {
            links,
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

/// Round-robin. Connection stays on its core.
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
            // Out of descriptors, mostly: let some close.
            Err(_) => tokio::time::sleep(Duration::from_secs(1)).await,
        }
    }
}

struct Core {
    shared: Arc<Shared>,
    hot: RefCell<HotLinks>,
    /// Of links that lost their slot.
    clicks: RefCell<Vec<Clicks>>,
    events: RefCell<Vec<AnalyticsEvent>>,
}

impl Core {
    fn flush(&self) {
        let mut clicks = self.clicks.take();
        self.hot
            .borrow_mut()
            .drain(|target, count| clicks.push((target.shared_code(), count as i64)));
        if !clicks.is_empty() {
            self.shared.links.add_clicks(clicks);
        }
        self.flush_events();
    }

    fn flush_events(&self) {
        let events = self.events.take();
        if let (Some((_, visits)), false) = (&self.shared.analytics, events.is_empty()) {
            visits.add(events);
        }
    }

    async fn fetch(&self, code: String) -> Option<Option<RedirectTarget>> {
        let links = Arc::clone(&self.shared.links);
        let lookup = self
            .shared
            .lookups
            .spawn(async move { links.redirect(&code).await });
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
        clicks: RefCell::default(),
        events: RefCell::default(),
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
            // IPv4 client of IPv6 socket shows as ::ffff:a.b.c.d.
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
        // All complete requests in buffer: one write.
        while consumed < input.len() && !close {
            let mut headers = [MaybeUninit::<httparse::Header<'_>>::uninit(); MAX_HEADERS];
            let mut request = httparse::Request::new(&mut []);
            match request.parse_with_uninit_headers(&input[consumed..], &mut headers) {
                Ok(httparse::Status::Complete(length)) => {
                    close = match respond(&core, &request, peer, &date, &mut output) {
                        Ok(close) => close,
                        Err(unknown) => {
                            look_up(&core, unknown, &request, peer, &date, &mut output).await
                        }
                    };
                    consumed += length;
                    if output.len() > MAX_OUTPUT {
                        if stream.write_all(&output).await.is_err() {
                            return;
                        }
                        output.clear();
                    }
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

/// This core has no copy of link, or a stale one.
struct Unknown {
    code: String,
    epoch: u64,
    framing: Framing,
}

/// Returns whether to close. Waits for nothing, as most requests need not.
fn respond(
    core: &Core,
    request: &httparse::Request<'_, '_>,
    peer: IpAddr,
    date: &Date,
    out: &mut Vec<u8>,
) -> Result<bool, Unknown> {
    let (code, framing) = match read_request(request) {
        Ask::Code(code, framing) => (code, framing),
        Ask::Health(framing) => {
            write_reply(out, date, Reply::HEALTH, framing);
            return Ok(framing.close);
        }
        Ask::Refuse(reply, framing) => {
            write_reply(out, date, reply, framing);
            return Ok(framing.close);
        }
    };
    // Before link: later change then makes copy stale.
    let epoch = core.shared.links.epoch();
    let mut hot = core.hot.borrow_mut();
    let Some((index, target)) = hot.get(&code, epoch) else {
        let code = code.into_owned();
        return Err(Unknown {
            code,
            epoch,
            framing,
        });
    };
    if redirect(core, target, request, peer, date, out, framing) {
        hot.click(index);
    }
    Ok(framing.close)
}

/// Returns whether to close.
async fn look_up(
    core: &Core,
    unknown: Unknown,
    request: &httparse::Request<'_, '_>,
    peer: IpAddr,
    date: &Date,
    out: &mut Vec<u8>,
) -> bool {
    let Unknown {
        code,
        epoch,
        framing,
    } = unknown;
    let found = match core.shared.links.cached(&code).await {
        Some(found) => Some(found),
        None => core.fetch(code).await,
    };
    match found {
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
                let clicks = (displaced.shared_code(), clicks as i64);
                core.clicks.borrow_mut().push(clicks);
            }
        }
    }
    framing.close
}

/// Returns whether it counts as click.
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
        let mut client_ip = extract_client_ip(request.headers, peer, config);
        if config.ip_anonymization {
            client_ip = anonymize_ip(client_ip);
        }
        let mut events = core.events.borrow_mut();
        events.push(AnalyticsEvent {
            short_code: target.shared_code(),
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
