//! Offline download queue, batch actions, and worker orchestration.

mod batch;
mod queue;
mod worker;

pub use batch::*;
pub use queue::*;
pub(super) use worker::kick_download_worker;
pub use worker::on_app_lifecycle_change;
