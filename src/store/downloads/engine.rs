//! Deterministic, unit-testable download scheduler state machine.
//!
//! Replaces the old scattered atomics (`ACTIVE_DOWNLOAD_WORKERS`, `DOWNLOAD_AUTO_PAUSED_BY_BG`,
//! `DOWNLOAD_BG_RESUME_*`, etc.) with a single mutex-guarded authority so it is impossible to
//! deadlock queued tasks or falsely emit batch-completion notifications.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use crate::SyncMutex as Mutex;

use super::super::state::{DownloadTaskControl, STOP_CANCEL, STOP_DELETE, STOP_PAUSE};

pub(super) const MAX_AUTO_RETRIES: u8 = 4;
pub(super) const AUTO_RETRY_BACKOFF_MS: [u64; 4] = [2_000, 5_000, 12_000, 30_000];
pub(super) const BG_RESUME_SETTLE_MS: u64 = 600;
pub(super) const BG_RESUME_GRACE_MS: u64 = 15_000;
pub(super) const STARTUP_RESUME_DELAY_MS: u64 = 1_200;

/// UI-observable scheduler state for the Downloads header and status badges.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DownloadEngineMode {
    #[default]
    Idle,
    Running,
    PausedByUser,
    PausedByBackground,
    RetryingBackoff,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum DispatchDecision {
    UserPaused,
    BackgroundPaused,
    Full,
    WaitBackoff {
        wake_in_ms: u64,
    },
    Dispatch {
        task_ids: Vec<String>,
    },
    /// Guaranteed: zero running tasks AND zero queued tasks.
    Idle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum RequeueReason {
    Pause,
    BackgroundTransient,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum TaskFinishOutcome {
    Completed,
    RequeueImmediate {
        reason: RequeueReason,
    },
    RequeueWithBackoff {
        error: String,
        delay_ms: u64,
        attempt: u8,
    },
    Cancelled,
    Failed {
        error: String,
    },
    Deleted,
}

#[derive(Default)]
pub(super) struct DownloadEngine {
    user_paused: bool,
    in_background: bool,
    /// Set ONLY when an actual transient network/socket failure occurs while backgrounded
    /// on mobile. Always cleared unconditionally when returning to foreground or resuming.
    bg_socket_paused: bool,
    bg_grace_until_ms: u64,
    lifecycle_seq: u64,
    backoff_wake_target_ms: Option<u64>,
    running_tasks: HashSet<String>,
    controls: HashMap<String, DownloadTaskControl>,
    retry_attempts: HashMap<String, u8>,
    retry_not_before_ms: HashMap<String, u64>,
    session_completed: usize,
    session_failed: usize,
}

impl DownloadEngine {
    pub(super) fn reset_for_new_session(&mut self) {
        self.user_paused = false;
        self.in_background = false;
        self.bg_socket_paused = false;
        self.bg_grace_until_ms = 0;
        self.lifecycle_seq = self.lifecycle_seq.wrapping_add(1);
        self.backoff_wake_target_ms = None;
        self.running_tasks.clear();
        self.controls.clear();
        self.retry_attempts.clear();
        self.retry_not_before_ms.clear();
        self.session_completed = 0;
        self.session_failed = 0;
    }

    pub(super) fn is_user_paused(&self) -> bool {
        self.user_paused
    }

    pub(super) fn is_in_background(&self) -> bool {
        self.in_background
    }

    #[cfg(test)]
    pub(super) fn is_bg_socket_paused(&self) -> bool {
        self.bg_socket_paused
    }

    pub(super) fn lifecycle_seq(&self) -> u64 {
        self.lifecycle_seq
    }

    pub(super) fn active_worker_count(&self) -> usize {
        self.running_tasks.len()
    }

    pub(super) fn in_bg_resume_grace(&self, now_ms: u64) -> bool {
        self.in_background || now_ms < self.bg_grace_until_ms
    }

    pub(super) fn on_lifecycle_background(&mut self) -> u64 {
        self.in_background = true;
        self.lifecycle_seq = self.lifecycle_seq.wrapping_add(1);
        self.lifecycle_seq
    }

    /// Returns `(was_background, was_bg_socket_paused, new_seq)`.
    /// Always clears `bg_socket_paused` and retry cooldowns so returning to the
    /// foreground unconditionally unblocks every queued task.
    pub(super) fn on_lifecycle_foreground(&mut self, now_ms: u64) -> (bool, bool, u64) {
        let was_bg = self.in_background;
        let was_bg_paused = self.bg_socket_paused;
        self.in_background = false;
        self.bg_socket_paused = false;
        if was_bg {
            self.bg_grace_until_ms = now_ms.saturating_add(BG_RESUME_GRACE_MS);
            self.retry_not_before_ms.clear();
            self.backoff_wake_target_ms = None;
        }
        self.lifecycle_seq = self.lifecycle_seq.wrapping_add(1);
        (was_bg, was_bg_paused, self.lifecycle_seq)
    }

    pub(super) fn set_user_paused(&mut self, paused: bool) {
        self.user_paused = paused;
        if !paused {
            self.bg_socket_paused = false;
            self.retry_not_before_ms.clear();
            self.backoff_wake_target_ms = None;
        }
    }

    pub(super) fn clear_retry_state(&mut self, task_id: &str) {
        self.retry_attempts.remove(task_id);
        self.retry_not_before_ms.remove(task_id);
    }

    pub(super) fn control_for(&self, task_id: &str) -> Option<DownloadTaskControl> {
        self.controls.get(task_id).cloned()
    }

    pub(super) fn all_controls(&self) -> Vec<DownloadTaskControl> {
        self.controls.values().cloned().collect()
    }

    pub(super) fn is_task_deleted(&self, task_id: &str) -> bool {
        self.controls
            .get(task_id)
            .is_some_and(DownloadTaskControl::is_deleted)
    }

    pub(super) fn record_task_started(&mut self, task_id: String, ctrl: DownloadTaskControl) {
        self.retry_not_before_ms.remove(&task_id);
        self.running_tasks.insert(task_id.clone());
        self.controls.insert(task_id, ctrl);
    }

    pub(super) fn clear_backoff_wake(&mut self) {
        self.backoff_wake_target_ms = None;
    }

    /// Deduplicates backoff wake timers so at most one timer is pending for the earliest wake.
    pub(super) fn claim_backoff_wake(&mut self, wake_at_ms: u64) -> bool {
        match self.backoff_wake_target_ms {
            Some(existing) if existing <= wake_at_ms => false,
            _ => {
                self.backoff_wake_target_ms = Some(wake_at_ms);
                true
            }
        }
    }

    pub(super) fn mode_for(&self, queued_count: usize, now_ms: u64) -> DownloadEngineMode {
        if self.running_tasks.is_empty() && queued_count == 0 {
            return DownloadEngineMode::Idle;
        }
        if self.user_paused {
            return DownloadEngineMode::PausedByUser;
        }
        if self.bg_socket_paused && self.in_background {
            return DownloadEngineMode::PausedByBackground;
        }
        if !self.running_tasks.is_empty() {
            return DownloadEngineMode::Running;
        }
        let any_waiting_backoff = self
            .retry_not_before_ms
            .values()
            .any(|&until| until > now_ms);
        if any_waiting_backoff {
            DownloadEngineMode::RetryingBackoff
        } else {
            DownloadEngineMode::Running
        }
    }

    pub(super) fn plan_dispatch(
        &self,
        queued_ids: &[String],
        max_workers: usize,
        now_ms: u64,
    ) -> DispatchDecision {
        if self.running_tasks.is_empty() && queued_ids.is_empty() {
            return DispatchDecision::Idle;
        }
        if self.user_paused {
            return DispatchDecision::UserPaused;
        }
        if self.bg_socket_paused && self.in_background {
            return DispatchDecision::BackgroundPaused;
        }
        let running = self.running_tasks.len();
        let cap = max_workers.clamp(1, 6);
        if running >= cap {
            return DispatchDecision::Full;
        }
        let mut available_slots = cap - running;
        let mut ready = Vec::with_capacity(available_slots);
        let mut earliest_wait_ms: Option<u64> = None;

        for id in queued_ids {
            if self.running_tasks.contains(id) {
                continue;
            }
            if let Some(&not_before) = self.retry_not_before_ms.get(id)
                && not_before > now_ms
            {
                let wait = not_before - now_ms;
                earliest_wait_ms = Some(earliest_wait_ms.map_or(wait, |cur| cur.min(wait)));
                continue;
            }
            ready.push(id.clone());
            available_slots -= 1;
            if available_slots == 0 {
                break;
            }
        }

        if !ready.is_empty() {
            DispatchDecision::Dispatch { task_ids: ready }
        } else if let Some(wait_ms) = earliest_wait_ms {
            DispatchDecision::WaitBackoff {
                wake_in_ms: wait_ms,
            }
        } else {
            DispatchDecision::Full
        }
    }

    pub(super) fn finish_task(
        &mut self,
        task_id: &str,
        result: Result<(), String>,
        stop_reason: u8,
        cancelled_flag: bool,
        is_mobile: bool,
        is_transient_err: bool,
        now_ms: u64,
    ) -> TaskFinishOutcome {
        self.running_tasks.remove(task_id);
        self.controls.remove(task_id);

        if stop_reason == STOP_DELETE {
            self.clear_retry_state(task_id);
            return TaskFinishOutcome::Deleted;
        }

        match result {
            Ok(()) if stop_reason == STOP_PAUSE => TaskFinishOutcome::RequeueImmediate {
                reason: RequeueReason::Pause,
            },
            Ok(()) if stop_reason == STOP_CANCEL || cancelled_flag => TaskFinishOutcome::Cancelled,
            Ok(()) => {
                self.clear_retry_state(task_id);
                self.session_completed += 1;
                TaskFinishOutcome::Completed
            }
            Err(ref e) if cancelled_flag || e == "Cancelled" => {
                if stop_reason == STOP_PAUSE {
                    TaskFinishOutcome::RequeueImmediate {
                        reason: RequeueReason::Pause,
                    }
                } else {
                    self.clear_retry_state(task_id);
                    TaskFinishOutcome::Cancelled
                }
            }
            Err(_e) if is_mobile && self.in_bg_resume_grace(now_ms) && is_transient_err => {
                // Socket dropped during mobile background / wake grace window:
                // re-queue seamlessly without burning retry budget.
                if self.in_background {
                    self.bg_socket_paused = true;
                }
                self.retry_not_before_ms.remove(task_id);
                TaskFinishOutcome::RequeueImmediate {
                    reason: RequeueReason::BackgroundTransient,
                }
            }
            Err(e) if is_transient_err => {
                let attempts = self.retry_attempts.get(task_id).copied().unwrap_or(0);
                if attempts < MAX_AUTO_RETRIES {
                    let delay_ms = AUTO_RETRY_BACKOFF_MS[attempts as usize];
                    self.retry_attempts.insert(task_id.to_owned(), attempts + 1);
                    self.retry_not_before_ms
                        .insert(task_id.to_owned(), now_ms.saturating_add(delay_ms));
                    TaskFinishOutcome::RequeueWithBackoff {
                        error: e,
                        delay_ms,
                        attempt: attempts + 1,
                    }
                } else {
                    self.clear_retry_state(task_id);
                    self.session_failed += 1;
                    TaskFinishOutcome::Failed { error: e }
                }
            }
            Err(e) => {
                self.clear_retry_state(task_id);
                self.session_failed += 1;
                TaskFinishOutcome::Failed { error: e }
            }
        }
    }

    pub(super) fn take_session_summary(&mut self) -> (usize, usize) {
        let completed = self.session_completed;
        let failed = self.session_failed;
        self.session_completed = 0;
        self.session_failed = 0;
        (completed, failed)
    }
}

pub(super) static DOWNLOAD_ENGINE: LazyLock<Mutex<DownloadEngine>> =
    LazyLock::new(|| Mutex::new(DownloadEngine::default()));

pub(super) fn unix_now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::state::STOP_NONE;

    fn queued(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn foreground_resume_always_unblocks_even_when_bg_tasks_finished_cleanly() {
        let mut engine = DownloadEngine::default();
        let ctrl1 = DownloadTaskControl::new();
        engine.record_task_started("ch-1".to_owned(), ctrl1);

        // App goes to background; active task finishes cleanly while 2 chapters remain queued.
        engine.on_lifecycle_background();
        let outcome = engine.finish_task("ch-1", Ok(()), STOP_NONE, false, true, false, 1_000);
        assert_eq!(outcome, TaskFinishOutcome::Completed);

        // While still in background without a socket error, engine does NOT emit Idle!
        assert_ne!(
            engine.plan_dispatch(&queued(&["ch-2", "ch-3"]), 2, 1_100),
            DispatchDecision::Idle
        );

        // Returning to foreground always dispatches the queued chapters.
        let (was_bg, _, _) = engine.on_lifecycle_foreground(2_000);
        assert!(was_bg);
        assert_eq!(
            engine.plan_dispatch(&queued(&["ch-2", "ch-3"]), 2, 2_000),
            DispatchDecision::Dispatch {
                task_ids: queued(&["ch-2", "ch-3"])
            }
        );
    }

    #[test]
    fn bg_transient_error_requeues_without_burning_budget_and_pauses_until_foreground() {
        let mut engine = DownloadEngine::default();
        engine.record_task_started("ch-1".to_owned(), DownloadTaskControl::new());
        engine.on_lifecycle_background();

        let outcome = engine.finish_task(
            "ch-1",
            Err("connection reset".to_owned()),
            STOP_NONE,
            false,
            true,
            true,
            1_000,
        );
        assert_eq!(
            outcome,
            TaskFinishOutcome::RequeueImmediate {
                reason: RequeueReason::BackgroundTransient
            }
        );
        assert!(engine.is_bg_socket_paused());
        assert_eq!(
            engine.plan_dispatch(&queued(&["ch-1", "ch-2"]), 2, 1_100),
            DispatchDecision::BackgroundPaused
        );
        assert_eq!(
            engine.mode_for(2, 1_100),
            DownloadEngineMode::PausedByBackground
        );
        assert_eq!(engine.retry_attempts.get("ch-1"), None);

        // Returning to foreground clears bg_socket_paused unconditionally.
        let (was_bg, was_bg_paused, _) = engine.on_lifecycle_foreground(5_000);
        assert!(was_bg);
        assert!(was_bg_paused);
        assert_eq!(
            engine.plan_dispatch(&queued(&["ch-1", "ch-2"]), 2, 5_000),
            DispatchDecision::Dispatch {
                task_ids: queued(&["ch-1", "ch-2"])
            }
        );
    }

    #[test]
    fn foreground_transient_errors_use_exponential_backoff_then_fail() {
        let mut engine = DownloadEngine::default();
        let mut now = 10_000u64;

        for expected_attempt in 1..=MAX_AUTO_RETRIES {
            engine.record_task_started("ch-1".to_owned(), DownloadTaskControl::new());
            let expected_delay = AUTO_RETRY_BACKOFF_MS[(expected_attempt - 1) as usize];
            let outcome = engine.finish_task(
                "ch-1",
                Err("timeout".to_owned()),
                STOP_NONE,
                false,
                true,
                true,
                now,
            );
            assert_eq!(
                outcome,
                TaskFinishOutcome::RequeueWithBackoff {
                    error: "timeout".to_owned(),
                    delay_ms: expected_delay,
                    attempt: expected_attempt,
                }
            );
            assert_eq!(
                engine.plan_dispatch(&queued(&["ch-1"]), 2, now + 100),
                DispatchDecision::WaitBackoff {
                    wake_in_ms: expected_delay - 100
                }
            );
            assert_eq!(
                engine.mode_for(1, now + 100),
                DownloadEngineMode::RetryingBackoff
            );
            now += expected_delay;
            assert_eq!(
                engine.plan_dispatch(&queued(&["ch-1"]), 2, now),
                DispatchDecision::Dispatch {
                    task_ids: queued(&["ch-1"])
                }
            );
        }

        // Next transient failure exhausts budget and marks Failed.
        engine.record_task_started("ch-1".to_owned(), DownloadTaskControl::new());
        let outcome = engine.finish_task(
            "ch-1",
            Err("timeout".to_owned()),
            STOP_NONE,
            false,
            true,
            true,
            now,
        );
        assert_eq!(
            outcome,
            TaskFinishOutcome::Failed {
                error: "timeout".to_owned()
            }
        );
        assert_eq!(engine.take_session_summary(), (0, 1));
    }

    #[test]
    fn manual_resume_clears_backoff_and_bg_pause() {
        let mut engine = DownloadEngine::default();
        engine.record_task_started("ch-1".to_owned(), DownloadTaskControl::new());
        let _ = engine.finish_task(
            "ch-1",
            Err("timeout".to_owned()),
            STOP_NONE,
            false,
            false,
            true,
            1_000,
        );
        assert!(matches!(
            engine.plan_dispatch(&queued(&["ch-1"]), 2, 1_100),
            DispatchDecision::WaitBackoff { .. }
        ));
        engine.set_user_paused(true);
        assert_eq!(
            engine.plan_dispatch(&queued(&["ch-1"]), 2, 1_100),
            DispatchDecision::UserPaused
        );
        engine.set_user_paused(false);
        assert_eq!(
            engine.plan_dispatch(&queued(&["ch-1"]), 2, 1_100),
            DispatchDecision::Dispatch {
                task_ids: queued(&["ch-1"])
            }
        );
    }

    #[test]
    fn idle_only_fires_when_zero_running_and_zero_queued() {
        let mut engine = DownloadEngine::default();
        assert_eq!(engine.plan_dispatch(&[], 2, 0), DispatchDecision::Idle);

        engine.record_task_started("ch-1".to_owned(), DownloadTaskControl::new());
        assert_eq!(engine.plan_dispatch(&[], 2, 0), DispatchDecision::Full);

        engine.finish_task("ch-1", Ok(()), STOP_NONE, false, true, false, 100);
        assert_eq!(
            engine.plan_dispatch(&queued(&["ch-2"]), 2, 100),
            DispatchDecision::Dispatch {
                task_ids: queued(&["ch-2"])
            }
        );
        assert_eq!(engine.plan_dispatch(&[], 2, 100), DispatchDecision::Idle);
        assert_eq!(engine.take_session_summary(), (1, 0));
    }
}
