//! UmbraOS updater backend library: checkout transactions, update
//! fetching/installation, and the privileged socket server.
//!
//! The binary in `main.rs` is a thin wrapper around `server::run`.
pub mod checkout;
pub mod config;
pub mod process;
pub mod server;
pub mod status;
pub mod update;

#[cfg(test)]
mod tests;
