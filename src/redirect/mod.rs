//! The public redirect server.
//!
//! Shared-nothing: each core thread owns its connections, a table of hot links
//! and the click counts made on it. A cached redirect reads one shared word
//! (the cache epoch) and writes no shared memory.

pub mod hot;
pub mod http;
mod server;

pub use server::{RedirectOptions, RedirectServer};
