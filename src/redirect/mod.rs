//! Shared-nothing: core thread owns its connections, hot links, click counts.
//! Cached redirect reads one shared word (epoch), writes none.

pub mod hot;
pub mod http;
mod server;

pub use server::{RedirectOptions, RedirectServer};
