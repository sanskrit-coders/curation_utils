//! Miscellaneous curation utilities (Rust implementation).
//!
//! All core, Google API, social OAuth/MTProto, scraping, and Internet Archive
//! logic lives in this crate; the Python package (`python/src/`) is a thin PyO3
//! shell over `curation_utils._core`.

pub mod archive_utility;
pub mod creds;
pub mod dir_helper;
pub mod file_helper;
pub mod github_helper;
pub mod google;
pub mod list_helper;
pub mod multi_file_reader;
pub mod scraping;
pub mod social;
pub mod transliteration;

use file_helper::FileHelperError;

/// Crate-wide error type.
pub type Result<T> = std::result::Result<T, FileHelperError>;
