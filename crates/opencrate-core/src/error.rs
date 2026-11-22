// SPDX-License-Identifier: GPL-3.0-or-later
//! Common error type of the core crate.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("invalid musical key: {0}")]
    InvalidKey(String),

    #[error("not implemented yet: {0}")]
    NotImplemented(&'static str),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
