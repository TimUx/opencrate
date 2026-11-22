// SPDX-License-Identifier: GPL-3.0-or-later
//! `opencrate` command line interface.

use std::path::PathBuf;

use anyhow::{Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use opencrate_core::import::{self, ImportOptions, ImportedLibrary};
use opencrate_core::key::{Key, KeyNotation};
use opencrate_core::{Library, compute};

#[derive(Parser)]
#[command(
    name = "opencrate",
    version,
    about = "Free DJ library manager – import, export, analyse"
)]
struct Cli {
    /// Library database (default: `<data dir>/OpenCrate/library.sqlite`)
    #[arg(long, global = true, env = "OPENCRATE_LIBRARY")]
    library: Option<PathBuf>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Show library location and statistics
    Info {
        #[arg(long)]
        json: bool,
    },
    /// Import a library from another DJ application
    Import {
        format: ImportFormat,
        /// Source file: mixxxdb.sqlite, .nml, rekordbox .xml or .m3u/.m3u8
        /// (Mixxx: defaults to the standard location)
        path: Option<PathBuf>,
        /// Put imported playlists/crates into this top-level folder
        #[arg(long)]
        into_folder: Option<String>,
        /// Keep cues/beatgrids of tracks that already exist in the library
        #[arg(long)]
        keep_existing_cues: bool,
        /// Only show what would be imported
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        json: bool,
    },
    /// Export the library for another DJ application
    Export {
        format: ExportFormat,
        #[arg(long)]
        target_os: Option<TargetOs>,
        /// Drive letter (Windows, e.g. `E:`) or volume name (macOS) of the USB stick
        #[arg(long)]
        volume: Option<String>,
        /// Copy the audio files to the target
        #[arg(long)]
        copy_files: bool,
    },
    /// Analyse audio files (BPM, beatgrid, key, waveform)
    Analyze { files: Vec<PathBuf> },
    /// Convert a key between notations, e.g. `opencrate key 8A --to classic`
    Key {
        key: String,
        #[arg(long, value_enum, default_value = "camelot")]
        to: Notation,
    },
    /// List compute devices and run a GPU self test
    GpuInfo {
        #[arg(long)]
        json: bool,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum ImportFormat {
    Mixxx,
    Traktor,
    Rekordbox,
    M3u,
}

#[derive(Clone, Copy, ValueEnum)]
enum ExportFormat {
    Traktor,
    Rekordbox,
    M3u,
}

#[derive(Clone, Copy, ValueEnum)]
enum TargetOs {
    Windows,
    Macos,
    Linux,
}

#[derive(Clone, Copy, ValueEnum)]
enum Notation {
    Classic,
    Camelot,
    OpenKey,
}

impl From<Notation> for KeyNotation {
    fn from(n: Notation) -> Self {
        match n {
            Notation::Classic => KeyNotation::Classic,
            Notation::Camelot => KeyNotation::Camelot,
            Notation::OpenKey => KeyNotation::OpenKey,
        }
    }
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "warn,wgpu_hal=error,wgpu_core=error,opencrate=info".into()),
        )
        .with_writer(std::io::stderr)
        .init();

    let cli = Cli::parse();
    match cli.command {
        Command::Info { json } => info(cli.library, json)?,
        Command::Key { key, to } => {
            let key: Key = key.parse()?;
            println!("{}", key.format(to.into()));
        }
        Command::GpuInfo { json } => gpu_info(json)?,
        Command::Import {
            format,
            path,
            into_folder,
            keep_existing_cues,
            dry_run,
            json,
        } => import(
            cli.library,
            format,
            path,
            ImportOptions {
                into_folder,
                replace_cues: !keep_existing_cues,
            },
            dry_run,
            json,
        )?,
        Command::Export { .. } => bail!("export is not implemented yet (roadmap phase 4)"),
        Command::Analyze { .. } => bail!("analysis is not implemented yet (roadmap phase 5)"),
    }
    Ok(())
}

fn library_path(explicit: Option<PathBuf>) -> Result<PathBuf> {
    match explicit.or_else(Library::default_path) {
        Some(p) => Ok(p),
        None => bail!("no data directory found – pass --library <file>"),
    }
}

fn info(library: Option<PathBuf>, json: bool) -> Result<()> {
    let path = library_path(library)?;
    let lib = Library::open(&path)?;
    let stats = lib.stats()?;
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "library": path,
                "schema_version": lib.schema_version()?,
                "stats": stats,
            }))?
        );
        return Ok(());
    }
    println!("Library:   {}", path.display());
    println!("Schema:    v{}", lib.schema_version()?);
    println!(
        "Tracks:    {} ({} analysed, {} missing)",
        stats.tracks, stats.analyzed, stats.missing
    );
    println!("Cues:      {} ({} on pads)", stats.cues, stats.hot_cues);
    println!(
        "Nodes:     {} playlists, {} crates, {} folders",
        stats.playlists, stats.crates, stats.folders
    );
    Ok(())
}

fn import(
    library: Option<PathBuf>,
    format: ImportFormat,
    path: Option<PathBuf>,
    opts: ImportOptions,
    dry_run: bool,
    json: bool,
) -> Result<()> {
    let path = match (path, format) {
        (Some(p), _) => p,
        (None, ImportFormat::Mixxx) => match import::mixxx::default_paths()
            .into_iter()
            .find(|p| p.is_file())
        {
            Some(p) => p,
            None => bail!("no Mixxx database found in the default locations – pass its path"),
        },
        (None, _) => bail!("pass the file to import"),
    };
    let imported: ImportedLibrary = match format {
        ImportFormat::Mixxx => import::mixxx::read(&path)?,
        ImportFormat::Traktor => import::traktor::read(&path)?,
        ImportFormat::Rekordbox => import::rekordbox::read(&path)?,
        ImportFormat::M3u => import::m3u::read(&path)?,
    };
    let summary = imported.summary();
    let report = if dry_run {
        None
    } else {
        let lib = Library::open(library_path(library)?)?;
        Some(import::apply(&lib, &imported, &opts)?)
    };
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "source": path,
                "summary": summary,
                "warnings": imported.warnings,
                "report": report,
            }))?
        );
        return Ok(());
    }
    println!("Source:    {}", path.display());
    println!(
        "Found:     {} tracks ({} missing files), {} playlists, {} crates, {} folders",
        summary.tracks, summary.missing_files, summary.playlists, summary.crates, summary.folders
    );
    println!(
        "           {} cues ({} on pads), {} beatgrids",
        summary.cues, summary.hot_cues, summary.beatgrids
    );
    if !imported.warnings.is_empty() {
        println!("Warnings:  {}", imported.warnings.len());
        for w in imported.warnings.iter().take(20) {
            println!("  - {:?}: {}", w.kind, w.detail);
        }
        if imported.warnings.len() > 20 {
            println!(
                "  … {} more (use --json for all)",
                imported.warnings.len() - 20
            );
        }
    }
    match report {
        Some(r) => println!(
            "Imported:  {} tracks added, {} updated; {} lists created, {} updated",
            r.tracks_added, r.tracks_updated, r.nodes_created, r.nodes_updated
        ),
        None => println!("Dry run – nothing was changed."),
    }
    Ok(())
}

fn gpu_info(json: bool) -> Result<()> {
    let devices = compute::available_devices();
    #[cfg(feature = "gpu")]
    let self_test = compute::gpu::self_test();
    #[cfg(not(feature = "gpu"))]
    let self_test: Result<String, String> = Err("built without the `gpu` feature".into());

    if json {
        let test = match &self_test {
            Ok(name) => serde_json::json!({ "ok": true, "device": name }),
            Err(e) => serde_json::json!({ "ok": false, "error": e }),
        };
        println!(
            "{}",
            serde_json::to_string_pretty(
                &serde_json::json!({ "devices": devices, "self_test": test })
            )?
        );
        return Ok(());
    }
    println!("Compute devices (best first):");
    for d in &devices {
        println!(
            "  [{:<6}] {:<15} {}  {}",
            d.backend, d.kind, d.name, d.driver
        );
    }
    match self_test {
        Ok(name) => println!("GPU self test: OK on {name}"),
        Err(e) => println!("GPU self test: unavailable ({e}) – analysis will use the CPU"),
    }
    Ok(())
}
