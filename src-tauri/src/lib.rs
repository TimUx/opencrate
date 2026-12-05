// SPDX-License-Identifier: GPL-3.0-or-later
//! OpenCrate desktop app: a thin Tauri command layer over `opencrate-core`.

mod commands;

use tauri::{Builder, Manager, Runtime};

pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| {
                "warn,wgpu_hal=error,wgpu_core=error,symphonia=error,symphonia_core=error,lofty=error,opencrate=info"
                    .into()
            }),
        )
        .init();

    with_commands(tauri::Builder::default())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            // `OPENCRATE_LIBRARY` overrides the location, like in the CLI.
            let path = std::env::var_os("OPENCRATE_LIBRARY")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| commands::library_path(app.handle()));
            let state = commands::AppState::open(path)?;
            tracing::info!(library = %state.path.display(), "library opened");
            state.daily_backup();
            app.manage(state);
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running OpenCrate");
}

/// Registers all commands (shared by the app and the IPC tests).
pub fn with_commands<R: Runtime>(builder: Builder<R>) -> Builder<R> {
    builder.invoke_handler(tauri::generate_handler![
        commands::app_info,
        commands::compute_devices,
        commands::format_key,
        commands::parse_key,
        commands::cancel_job,
        commands::library_stats,
        commands::list_tracks,
        commands::list_nodes,
        commands::node_tracks,
        commands::create_node,
        commands::rename_node,
        commands::move_node,
        commands::delete_node,
        commands::add_tracks_to_node,
        commands::remove_tracks_from_node,
        commands::set_node_tracks,
        commands::track_detail,
        commands::track_waveform,
        commands::update_track,
        commands::update_tracks,
        commands::set_cues,
        commands::set_beat_markers,
        commands::delete_tracks,
        commands::track_cover,
        commands::history_info,
        commands::undo,
        commands::redo,
        commands::default_mixxx_path,
        commands::import_preview,
        commands::import_apply,
        commands::export_preview,
        commands::export_run,
        commands::analyze_tracks,
        commands::tags_lookup,
        commands::auto_cues,
        commands::tags_write_plan,
        commands::tags_write,
        commands::watch_scan,
        commands::covers_fetch,
        commands::quality_check,
        commands::backup_list,
        commands::backup_create,
        commands::backup_restore,
        commands::backup_delete,
        commands::duplicates_find,
        commands::duplicates_merge,
        commands::gig_cues_scan,
        commands::energy_estimate,
        commands::plan_next,
        commands::smart_rules,
        commands::smart_preview,
        commands::smart_create,
        commands::smart_update,
        commands::smart_detach,
        commands::gig_cues_apply,
        commands::missing_refresh,
        commands::relocate_search,
        commands::relocate_apply,
        commands::tags_apply,
    ])
}

#[cfg(test)]
mod ipc_tests;
