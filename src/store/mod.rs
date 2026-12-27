//! Centralized reactive store for Matcha (all `Signal`s strictly private).
//!
//! Organized by business domain:
//! - [`state`]: Private state definitions, enums, atomics, and redb bootstrap
//! - [`navigation`]: Routes (Bookshelf-first), real back-stack, scroll memory & mobile action sheet
//! - [`images`]: Per-URL fine-grained reactive image cache (zero full-grid rebuilds)
//! - [`explore`]: Discover, Category, Rank & Search
//! - [`bookshelf`]: Local bookshelf & update checker
//! - [`downloads`]: Offline download queue & worker engine
//! - [`history`]: Reading history
//! - [`detail`]: Work detail & chapter list with race-guard sequence numbers
//! - [`reader`]: Manga & light-novel reader session & prefetcher
//! - [`settings`]: Preferences, accent theme, cache management & node speed tester

mod bookshelf;
mod detail;
mod downloads;
mod explore;
mod history;
mod images;
mod keymap;
mod navigation;
mod reader;
mod settings;
mod state;

pub use bookshelf::*;
pub use detail::*;
pub use downloads::*;
pub use explore::*;
pub use history::*;
pub use images::*;
pub use keymap::*;
pub use navigation::*;
pub use reader::*;
pub use settings::*;
pub use state::{
    ConfirmDialogPayload, DetailTransitionFallback, DetailTransitionKind,
    DetailTransitionTelemetry, DiscoverSlot, DiscoverSlotKind, DiscoverSlots, DownloadFilter,
    MobileActionSheetPayload, Route, SettingsSection, ShelfFilter, init_with_db_path, load,
    notices,
};
