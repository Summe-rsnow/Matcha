//! Offline download queue, deterministic scheduler engine, batch actions, and worker execution.

mod batch;
mod engine;
mod queue;
mod worker;

pub use batch::*;
pub use engine::DownloadEngineMode;
pub use queue::*;
pub use worker::{ensure_download_scheduler_running, on_app_lifecycle_change};
pub(super) use worker::{
    kick_download_worker, reset_engine_for_new_session, schedule_startup_resume,
};
