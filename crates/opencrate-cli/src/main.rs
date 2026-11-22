// SPDX-License-Identifier: GPL-3.0-or-later
//! `opencrate` command line interface.

use std::path::PathBuf;

use anyhow::{Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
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
        /// Path to the source library (database, NML, XML or playlist file)
        path: PathBuf,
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
        Command::Import { .. } => bail!("import is not implemented yet (roadmap phase 3)"),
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
