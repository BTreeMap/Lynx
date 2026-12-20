//! What one cached redirect costs in user space, step by step and whole.
//! Kernel time (read, write, wake-up) is outside these numbers; measure it
//! with a load generator as `docs/REDIRECT_HOT_PATH.md` describes.

use std::mem::MaybeUninit;
use std::sync::Arc;

use divan::{black_box, Bencher};
use lynx::redirect::hot::HotLinks;
use lynx::redirect::http::{read_request, redirect_line, write_redirect, Ask, Date, MAX_HEADERS};
use lynx::storage::{CachedStorage, RedirectTarget, SqliteStorage, Storage};

const CODE: &str = "abc12345";
const LEAN: &[u8] = b"GET /abc12345 HTTP/1.1\r\nhost: s.example.com\r\n\r\n";
/// The headers a browser request carries after passing through Cloudflare.
const PROXIED: &[u8] = b"GET /abc12345 HTTP/1.1\r\n\
host: s.example.com\r\n\
user-agent: Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0\r\n\
accept: text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8\r\n\
accept-language: en-CA,en;q=0.5\r\n\
accept-encoding: gzip, br\r\n\
cf-connecting-ip: 203.0.113.7\r\n\
cf-ipcountry: CA\r\n\
cf-ray: 8f1c2d3e4f5a6b7c-YYZ\r\n\
cf-visitor: {\"scheme\":\"https\"}\r\n\
cdn-loop: cloudflare; loops=1\r\n\
x-forwarded-for: 203.0.113.7\r\n\
x-forwarded-proto: https\r\n\
connection: keep-alive\r\n\r\n";

fn main() {
    divan::main();
}

fn target() -> RedirectTarget {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let inner = Arc::new(SqliteStorage::new("sqlite::memory:", 1).await.unwrap());
        inner.init().await.unwrap();
        let storage = CachedStorage::new(inner, 16, 5, 16, 10);
        storage
            .create_with_code(CODE, "https://example.com/some/long/path/1?x=1", None)
            .await
            .unwrap();
        storage.get_redirect(CODE).await.unwrap().unwrap()
    })
}

fn date() -> Date {
    let mut date = Date::default();
    date.refresh();
    date
}

fn parse(bytes: &[u8]) -> usize {
    let mut headers = [MaybeUninit::<httparse::Header<'_>>::uninit(); MAX_HEADERS];
    let mut request = httparse::Request::new(&mut []);
    let length = request
        .parse_with_uninit_headers(bytes, &mut headers)
        .unwrap()
        .unwrap();
    match read_request(&request) {
        Ask::Code(code, _) => black_box(code.len()) + length,
        _ => unreachable!(),
    }
}

#[divan::bench]
fn parse_lean_request() -> usize {
    parse(black_box(LEAN))
}

#[divan::bench]
fn parse_proxied_request() -> usize {
    parse(black_box(PROXIED))
}

#[divan::bench]
fn find_hot_link(bencher: Bencher) {
    let mut hot = HotLinks::default();
    hot.put(target(), 0);
    bencher.bench_local(|| hot.get(black_box(CODE), 0).is_some());
}

#[divan::bench]
fn count_click(bencher: Bencher) {
    let mut hot = HotLinks::default();
    let (index, _) = hot.put(target(), 0);
    bencher.bench_local(|| hot.click(black_box(index)));
}

#[divan::bench]
fn write_response(bencher: Bencher) {
    let target = target();
    let date = date();
    let line = redirect_line(axum::http::StatusCode::PERMANENT_REDIRECT);
    let mut out = Vec::with_capacity(1024);
    bencher.bench_local(|| {
        out.clear();
        write_redirect(&mut out, &date, line, target.location().unwrap(), false);
        out.len()
    });
}

fn whole(bencher: Bencher, bytes: &'static [u8]) {
    let mut hot = HotLinks::default();
    hot.put(target(), 0);
    let date = date();
    let line = redirect_line(axum::http::StatusCode::PERMANENT_REDIRECT);
    let mut out = Vec::with_capacity(1024);
    bencher.bench_local(|| {
        out.clear();
        let mut headers = [MaybeUninit::<httparse::Header<'_>>::uninit(); MAX_HEADERS];
        let mut request = httparse::Request::new(&mut []);
        request
            .parse_with_uninit_headers(black_box(bytes), &mut headers)
            .unwrap();
        let Ask::Code(code, framing) = read_request(&request) else {
            unreachable!()
        };
        let (index, target) = hot.get(&code, 0).unwrap();
        write_redirect(
            &mut out,
            &date,
            line,
            target.location().unwrap(),
            framing.close,
        );
        hot.click(index);
        out.len()
    });
}

#[divan::bench]
fn whole_redirect_lean(bencher: Bencher) {
    whole(bencher, LEAN);
}

#[divan::bench]
fn whole_redirect_proxied(bencher: Bencher) {
    whole(bencher, PROXIED);
}
