//! Shared primitives for UmbraOS's privileged backends (installer and
//! updater). Both daemons run as root, talk to an unprivileged GUI over a
//! Unix socket, and shell out to system tools — this crate holds the
//! parts that were previously copy-pasted between them:
//!
//! - [`proxy`]: the process-local HTTP proxy configuration both backends
//!   apply to subprocesses (and roll back when connectivity checks fail).
//! - [`process`]: running a command to completion with proxy env applied.
//! - [`log`]: appending one line to a backend log file.
//!
//! Error-type-specific logic (the installer's client/internal error
//! classification, the updater's transaction journaling) deliberately
//! stays in each backend; this crate only provides the mechanics.
pub mod log;
pub mod process;
pub mod proxy;

pub use process::run_output;
pub use proxy::{proxy_state, ProxyState};
