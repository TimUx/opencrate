// SPDX-License-Identifier: GPL-3.0-or-later
//! OpenCrate desktop app: a thin Tauri command layer over `opencrate-core`.

mod commands;

pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "warn,wgpu_hal=error,wgpu_core=error,opencrate=info".into()),
        )
        .init();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::compute_devices,
            commands::format_key,
        ])
        .run(tauri::generate_context!())
        .expect("error while running OpenCrate");
}
