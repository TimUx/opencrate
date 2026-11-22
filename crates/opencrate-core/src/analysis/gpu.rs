// SPDX-License-Identifier: GPL-3.0-or-later
//! GPU spectrum backend (wgpu compute) – placeholder until the shader lands.

use super::spectrum::{Spectrogram, SpectrumBackend};
use crate::{Error, Result};

pub struct GpuBackend;

impl GpuBackend {
    pub fn new() -> Result<Self> {
        Err(Error::NotImplemented("GPU spectrum backend"))
    }
}

impl SpectrumBackend for GpuBackend {
    fn name(&self) -> String {
        "GPU".into()
    }
    fn magnitudes(&self, _: &[f32], _: usize, _: usize) -> Result<Spectrogram> {
        Err(Error::NotImplemented("GPU spectrum backend"))
    }
}
