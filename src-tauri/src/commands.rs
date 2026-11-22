// SPDX-License-Identifier: GPL-3.0-or-later
//! Tauri commands. Keep these thin: parse arguments, call the core, map errors to strings.

use opencrate_core::compute::{self, DeviceInfo};
use opencrate_core::key::{Key, KeyNotation};
use serde::Serialize;

#[derive(Serialize)]
pub struct AppInfo {
    version: &'static str,
    os: &'static str,
    arch: &'static str,
}

#[tauri::command]
pub fn app_info() -> AppInfo {
    AppInfo {
        version: opencrate_core::VERSION,
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
    }
}

/// Enumerating GPUs can take a moment, so it runs off the main thread.
#[tauri::command]
pub async fn compute_devices() -> Vec<DeviceInfo> {
    compute::available_devices()
}

#[tauri::command]
pub fn format_key(key: u8, notation: KeyNotation) -> Result<String, String> {
    Key::new(key)
        .map(|k| k.format(notation))
        .ok_or_else(|| format!("invalid key {key}"))
}
