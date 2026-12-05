// SPDX-License-Identifier: GPL-3.0-or-later
//! OpenCrate core library.
//!
//! Contains everything that does not depend on the GUI: the data model, the library database,
//! importers/exporters for other DJ applications and the audio analysis. The Tauri app and the
//! CLI are thin layers on top of this crate.

pub mod analysis;
pub mod autocue;
pub mod backup;
pub mod beatgrid;
pub mod compute;
pub mod cover;
pub mod db;
pub mod duplicates;
pub mod energy;
pub mod error;
pub mod export;
pub mod gigcues;
pub mod import;
pub mod key;
pub mod model;
pub mod planner;
pub mod quality;
pub mod relocate;
pub mod smart;
pub mod tagging;
pub mod tagwrite;
pub mod watch;

pub use db::Library;
pub use error::{Error, Result};

/// Crate version, shown in the UI and written into exported files.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
