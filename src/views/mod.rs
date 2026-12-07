//! Top-level screen views for Matcha.

pub mod bookshelf;
pub mod category;
pub mod detail;
pub mod discover;
pub mod downloads;
pub mod history;
pub mod manga_reader;
pub mod novel_reader;
pub mod rank;
pub mod search;
pub mod settings;

pub use bookshelf::bookshelf_screen;
pub use category::category_screen;
pub use detail::detail_screen;
pub use discover::discover_screen;
pub use downloads::downloads_screen;
pub use history::history_screen;
pub use manga_reader::manga_reader_screen;
pub use novel_reader::novel_reader_screen;
pub use rank::rank_screen;
pub use search::search_screen;
pub use settings::settings_screen;
