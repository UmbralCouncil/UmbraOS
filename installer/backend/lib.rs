//! UmbraOS installer backend library: all privileged install logic.
//!
//! The binary in `main.rs` is a thin wrapper around `server::run`;
//! everything else lives in the domain modules below so it can be unit
//! tested without root, disks, or a live session.
pub mod config;
pub mod disks;
pub mod install;
pub mod net;
pub mod process;
pub mod server;
pub mod validate;
