// SPDX-License-Identifier: GPL-3.0-or-later
//! Common error type of the core crate.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("library schema version {found} is newer than this OpenCrate supports ({supported})")]
    SchemaTooNew { found: i64, supported: i64 },

    #[error("{0} {1} not found")]
    NotFound(&'static str, i64),

    #[error("invalid data: {0}")]
    Invalid(String),

    #[error("invalid musical key: {0}")]
    InvalidKey(String),

    #[error("not implemented yet: {0}")]
    NotImplemented(&'static str),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
