//! Miscellaneous curation utilities (Rust implementation).
//!
//! The Python package of the same name is a thin shell over this crate
//! (via the PyO3 bindings in the `python/` workspace member); the
//! network-facing modules (`google`, `social`, `scraping`,
//! `archive_utility`) remain Python for now — see the repo README.

pub mod creds;
pub mod dir_helper;
pub mod file_helper;
pub mod list_helper;
pub mod multi_file_reader;
pub mod transliteration;

use file_helper::FileHelperError;

/// Crate-wide error type.
pub type Result<T> = std::result::Result<T, FileHelperError>;
