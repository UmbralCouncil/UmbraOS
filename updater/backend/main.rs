//! umbra-update-backend entry point. Logic lives in the
//! `umbra_updater_backend` library (see lib.rs).
fn main() {
    umbra_updater_backend::server::run();
}
