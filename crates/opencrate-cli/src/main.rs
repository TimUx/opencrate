// SPDX-License-Identifier: GPL-3.0-or-later
//! `opencrate` command line interface.

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use opencrate_core::analysis::{
    self, AnalysisOptions, BackendChoice, KeyProfile, SpectrumBackend, StoreOptions,
};
use opencrate_core::export::{self, CopyLayout, ExportOptions, PathMap};
use opencrate_core::import::{self, ImportOptions, ImportedLibrary, Warning};
use opencrate_core::key::{Key, KeyNotation};
use opencrate_core::model::NodeId;
use opencrate_core::{Library, compute, relocate, tagging};

#[derive(Clone, Copy, clap::ValueEnum)]
enum EnergyDirection {
    Up,
    Hold,
    Down,
}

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
    /// Import a library from another DJ application, or audio files from a folder
    Import {
        format: ImportFormat,
        /// Source: mixxxdb.sqlite, .nml, rekordbox .xml, .m3u/.m3u8, or a music folder
        /// (Mixxx: defaults to the standard location)
        path: Option<PathBuf>,
        /// Folder import: one crate per folder (tree), one crate for everything (single), or
        /// tracks only (none)
        #[arg(long, value_enum, default_value = "tree")]
        lists: Lists,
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
    /// Export the library (or some playlists) for another DJ application, e.g. to a USB stick
    Export {
        format: ExportFormat,
        /// Output folder on this computer, usually the USB stick (default: current folder)
        #[arg(long, default_value = ".")]
        out: PathBuf,
        /// Operating system of the computer the export is for (default: this one)
        #[arg(long)]
        target_os: Option<TargetOs>,
        /// Drive letter (Windows, e.g. `E:`), volume name (macOS) or mount point (Linux) of the
        /// output folder on the target computer
        #[arg(long)]
        volume: Option<String>,
        /// Copy the audio files to `<out>/Music/`
        #[arg(long)]
        copy_files: bool,
        /// Folder structure for copied files
        #[arg(long, value_enum, default_value = "artist")]
        layout: Layout,
        /// Export only this playlist/crate/folder (name or path like `Gigs/Friday`); repeatable
        #[arg(long = "playlist", value_name = "NAME")]
        playlists: Vec<String>,
        /// Rewrite paths of files that are not copied: `--map /media/me/STICK=E:/`; repeatable
        #[arg(long = "map", value_name = "FROM=TO")]
        maps: Vec<String>,
        /// Put the exported playlists into this folder
        #[arg(long)]
        root_folder: Option<String>,
        /// Traktor: volume serial of the target drive (`LOCATION VOLUMEID`), if known
        #[arg(long)]
        volume_id: Option<String>,
        /// Traktor: do not set the analysis lock
        #[arg(long)]
        no_analysis_lock: bool,
        /// Shift cues and beatgrid of MP3 files by this many milliseconds (positive = later),
        /// to compensate decoder differences between DJ programs
        #[arg(long, default_value_t = 0.0, allow_negative_numbers = true)]
        mp3_offset_ms: f64,
        /// Serato without --copy-files: also write cues/beatgrid into the original files on
        /// the drive (by default only copies are changed)
        #[arg(long)]
        serato_tag_originals: bool,
        /// Engine DJ: database schema for the players' firmware, e.g. `2.21.0` for Engine 3.1–3.4
        /// (default: 3.0.2 for Engine 4.5/5.x; `--engine-schema list` shows all)
        #[arg(long)]
        engine_schema: Option<String>,
        /// M3U: write absolute paths even when files are copied
        #[arg(long)]
        absolute_paths: bool,
        /// Only show what would be exported
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        json: bool,
    },
    /// Analyse audio files or library tracks (BPM, beatgrid, key, waveform)
    Analyze {
        /// Audio files to analyse (results are printed, the library is not changed)
        files: Vec<PathBuf>,
        /// Analyse the library's tracks instead (default: those never analysed)
        #[arg(long, conflicts_with = "files")]
        library_tracks: bool,
        /// With --library-tracks: analyse all tracks, not only new ones
        #[arg(long)]
        all: bool,
        /// Replace existing BPM/beatgrid and key (locked BPMs are never changed)
        #[arg(long)]
        overwrite: bool,
        /// Tempo range, e.g. `85-175` (results are halved/doubled into it)
        #[arg(long, default_value = "85-175")]
        bpm_range: String,
        /// Compute backend for the spectra
        #[arg(long, value_enum, default_value = "auto")]
        backend: Backend,
        /// Key profile
        #[arg(long, value_enum, default_value = "temperley")]
        key_profile: Profile,
        /// Time each stage on CPU and GPU (files only)
        #[arg(long)]
        bench: bool,
        #[arg(long)]
        json: bool,
    },
    /// Complete missing tags from MusicBrainz; AcoustID recognises files without usable tags
    Tags {
        /// Track ids (default: tracks without artist, album, genre or year)
        ids: Vec<i64>,
        /// Look up audio files instead (results are printed, the library is not changed)
        #[arg(long, conflicts_with_all = ["ids", "all", "apply"])]
        file: Vec<PathBuf>,
        /// Look up every track of the library
        #[arg(long, conflicts_with = "ids")]
        all: bool,
        /// Store the suggested values: empty fields, and titles that were only guessed from the
        /// file name. Without it the suggestions are only printed.
        #[arg(long)]
        apply: bool,
        /// Minimum score (0–1) of a match for --apply
        #[arg(long, default_value = "0.9")]
        min_score: f64,
        /// Recognise every track by its sound, not only those without artist/title
        #[arg(long)]
        fingerprint: bool,
        /// Your AcoustID application key (default: the OPENCRATE_ACOUSTID_KEY environment variable);
        /// register one for free at https://acoustid.org/new-application
        #[arg(long)]
        acoustid_key: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Set hot cues at intro, drops, breakdowns and outro (analysed tracks; free pads only)
    AutoCues {
        /// Track ids (default: all analysed tracks)
        ids: Vec<i64>,
        /// Replace existing hot cues instead of using free pads only
        #[arg(long)]
        replace: bool,
        #[arg(long)]
        json: bool,
    },
    /// Write the library's metadata into the audio files (changes your original files!)
    WriteTags {
        /// Track ids
        #[arg(required = true)]
        ids: Vec<i64>,
        /// Really write; without it the changes are only listed
        #[arg(long)]
        apply: bool,
        #[arg(long)]
        json: bool,
    },
    /// Import the audio files below these folders that are not in the library yet (run it from
    /// cron or a scheduled task to watch the folders)
    Watch {
        #[arg(required = true)]
        folders: Vec<PathBuf>,
        /// Lists for the new files: tree = crate per folder (added to existing ones)
        #[arg(long, value_enum, default_value = "tree")]
        lists: Lists,
        #[arg(long)]
        json: bool,
    },
    /// Download covers from the Cover Art Archive for tracks without one
    Covers {
        /// Track ids (default: all)
        ids: Vec<i64>,
        /// Your AcoustID key, for tracks without artist/title (default: OPENCRATE_ACOUSTID_KEY)
        #[arg(long)]
        acoustid_key: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Check audio files for fake quality (transcodes), clipping, truncation and decode errors
    Quality {
        /// Track ids (default: all); or check single files with --file
        ids: Vec<i64>,
        /// Check these files without a library
        #[arg(long)]
        file: Vec<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Back up the library (backups folder next to it); `--restore` replaces it with a backup
    Backup {
        /// Backup file to restore (the current state is backed up first)
        #[arg(long)]
        restore: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Find tracks that are in the library twice (same song or same file) and merge them
    Duplicates {
        /// Merge every group into its proposed track (the first one listed)
        #[arg(long)]
        merge: bool,
        #[arg(long)]
        json: bool,
    },
    /// Set planner: tracks that fit after the given one (key, tempo, energy direction)
    Next {
        /// Library track id of the current track
        id: i64,
        /// Wanted energy direction
        #[arg(long, value_enum, default_value = "hold")]
        energy: EnergyDirection,
        /// Number of suggestions
        #[arg(long, default_value_t = 10)]
        limit: usize,
        #[arg(long)]
        json: bool,
    },
    /// Estimate the energy level (1–10) of analysed tracks from their stored analysis
    Energy {
        /// Track ids (default: all tracks)
        ids: Vec<i64>,
        /// Also replace energy values that are set (by an earlier estimate or by hand)
        #[arg(long)]
        overwrite: bool,
        #[arg(long)]
        json: bool,
    },
    /// Take back the cues set on the players from a played stick (rekordbox or Engine DJ export)
    GigCues {
        /// Root folder of the stick (mount point)
        stick: PathBuf,
        /// Store the cues; without it they are only listed
        #[arg(long)]
        apply: bool,
        #[arg(long)]
        json: bool,
    },
    /// Find moved or renamed audio files of missing tracks below a folder
    Relocate {
        /// Folder to search (sub-folders included)
        folder: PathBuf,
        /// Store the new paths; without it they are only printed
        #[arg(long)]
        apply: bool,
        #[arg(long)]
        json: bool,
    },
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
    /// Audio files in a folder and its sub-folders
    Folder,
}

#[derive(Clone, Copy, ValueEnum)]
enum Lists {
    Tree,
    Single,
    None,
}

impl From<Lists> for import::folder::FolderLists {
    fn from(l: Lists) -> Self {
        match l {
            Lists::Tree => Self::Tree,
            Lists::Single => Self::Single,
            Lists::None => Self::None,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum ExportFormat {
    Traktor,
    Rekordbox,
    M3u,
    /// New Mixxx library (mixxxdb.sqlite) for a separate Mixxx profile
    Mixxx,
    /// Rekordbox USB export for CDJ/XDJ players (--out = stick root)
    RekordboxUsb,
    /// Serato DJ: cues/beatgrid in the copied files, crates in `_Serato_` (--out = drive root)
    Serato,
    /// Engine DJ (Denon DJ, Numark, Rane): `Engine Library/` on the drive (--out = drive root)
    EngineDj,
}

#[derive(Clone, Copy, ValueEnum)]
enum TargetOs {
    Windows,
    Macos,
    Linux,
}

impl From<TargetOs> for export::TargetOs {
    fn from(t: TargetOs) -> Self {
        match t {
            TargetOs::Windows => export::TargetOs::Windows,
            TargetOs::Macos => export::TargetOs::MacOs,
            TargetOs::Linux => export::TargetOs::Linux,
        }
    }
}

impl From<ExportFormat> for export::ExportFormat {
    fn from(f: ExportFormat) -> Self {
        match f {
            ExportFormat::Traktor => export::ExportFormat::Traktor,
            ExportFormat::Rekordbox => export::ExportFormat::Rekordbox,
            ExportFormat::M3u => export::ExportFormat::M3u,
            ExportFormat::Mixxx => export::ExportFormat::Mixxx,
            ExportFormat::RekordboxUsb => export::ExportFormat::RekordboxUsb,
            ExportFormat::Serato => export::ExportFormat::Serato,
            ExportFormat::EngineDj => export::ExportFormat::EngineDj,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum Layout {
    /// Music/<Artist>/<file>
    Artist,
    /// Music/<Playlist>/<file>
    Playlist,
    /// Music/<file>
    Flat,
}

impl From<Layout> for CopyLayout {
    fn from(l: Layout) -> Self {
        match l {
            Layout::Artist => CopyLayout::Artist,
            Layout::Playlist => CopyLayout::Playlist,
            Layout::Flat => CopyLayout::Flat,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum Backend {
    Auto,
    Cpu,
    Gpu,
}

impl From<Backend> for BackendChoice {
    fn from(b: Backend) -> Self {
        match b {
            Backend::Auto => BackendChoice::Auto,
            Backend::Cpu => BackendChoice::Cpu,
            Backend::Gpu => BackendChoice::Gpu,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum Profile {
    Temperley,
    KrumhanslKessler,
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
                .unwrap_or_else(|_| "warn,wgpu_hal=error,wgpu_core=error,symphonia_core=error,symphonia=error,lofty=error,opencrate=info".into()),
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
            lists,
            into_folder,
            keep_existing_cues,
            dry_run,
            json,
        } => import(
            cli.library,
            format,
            path,
            lists.into(),
            ImportOptions {
                into_folder,
                replace_cues: !keep_existing_cues,
                ..Default::default()
            },
            dry_run,
            json,
        )?,
        Command::Export {
            format,
            out,
            target_os,
            volume,
            copy_files,
            layout,
            playlists,
            maps,
            root_folder,
            volume_id,
            no_analysis_lock,
            absolute_paths,
            mp3_offset_ms,
            serato_tag_originals,
            engine_schema,
            dry_run,
            json,
        } => {
            let lib = Library::open(library_path(cli.library)?)?;
            // Rules such as "added in the last 30 days" change with time.
            opencrate_core::smart::refresh_all(&lib)?;
            let mut opts = ExportOptions::new(format.into(), out);
            if let Some(os) = target_os {
                opts.target_os = os.into();
            }
            opts.volume = volume;
            opts.copy_files = copy_files.then(|| layout.into());
            opts.selection = resolve_nodes(&lib, &playlists)?;
            opts.path_maps = maps
                .iter()
                .map(|m| match m.split_once('=') {
                    Some((from, to)) => Ok(PathMap {
                        from: from.into(),
                        to: to.into(),
                    }),
                    None => bail!("--map expects FROM=TO, got '{m}'"),
                })
                .collect::<Result<_>>()?;
            opts.root_folder = root_folder;
            opts.volume_id = volume_id;
            opts.analysis_lock = !no_analysis_lock;
            opts.mp3_offset_ms = mp3_offset_ms;
            opts.serato_tag_originals = serato_tag_originals;
            if engine_schema.as_deref() == Some("list") {
                for s in export::engine::SCHEMAS {
                    println!("{:7} {}", s.version, s.engine);
                }
                return Ok(());
            }
            opts.engine_schema = engine_schema;
            if absolute_paths {
                opts.m3u_relative = Some(false);
            }
            export_cmd(&lib, &opts, dry_run, json)?
        }
        Command::AutoCues { ids, replace, json } => {
            let lib = Library::open(library_path(cli.library)?)?;
            let ids = if ids.is_empty() {
                lib.tracks()?
                    .into_iter()
                    .filter(|t| t.analyzed_at.is_some())
                    .map(|t| t.id)
                    .collect()
            } else {
                ids
            };
            let report = opencrate_core::autocue::apply(&lib, &ids, replace)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                println!(
                    "Auto cues: {} cues on {} tracks ({} not analysed yet)",
                    report.cues_set, report.tracks, report.not_analyzed
                );
            }
        }
        Command::Duplicates { merge, json } => {
            let path = library_path(cli.library)?;
            let lib = Library::open(&path)?;
            if merge {
                opencrate_core::backup::automatic(
                    &lib,
                    &opencrate_core::backup::dir_for(&path),
                    "merge_duplicates",
                )?;
            }
            duplicates_cmd(&lib, merge, json)?;
        }
        Command::Next {
            id,
            energy,
            limit,
            json,
        } => {
            use opencrate_core::planner::{self, Direction, PlanOptions};
            let lib = Library::open(library_path(cli.library)?)?;
            let opts = PlanOptions {
                direction: match energy {
                    EnergyDirection::Up => Direction::Up,
                    EnergyDirection::Hold => Direction::Hold,
                    EnergyDirection::Down => Direction::Down,
                },
                limit,
                ..Default::default()
            };
            let list = planner::suggest(&lib, id, &opts)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&list)?);
            } else {
                for s in &list {
                    let t = lib.track(s.track_id)?.unwrap_or_default();
                    let bpm = s.bpm_diff.map_or("    ?".into(), |d| format!("{d:+5.1}%"));
                    let e = s.energy_diff.map_or(" ?".into(), |d| format!("{d:+}"));
                    println!(
                        "{:>3.0}  #{:<6} {:<9} BPM {bpm}  energy {e:>3}  {} – {}",
                        s.score * 100.0,
                        s.track_id,
                        format!("{:?}", s.key_match),
                        t.artist,
                        t.title
                    );
                }
            }
        }
        Command::Energy {
            ids,
            overwrite,
            json,
        } => {
            let lib = Library::open(library_path(cli.library)?)?;
            let report = opencrate_core::energy::fill(&lib, &ids, overwrite)?;
            opencrate_core::smart::refresh_all(&lib)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                println!(
                    "Energy:    {} tracks set, {} kept, {} not analysed yet",
                    report.set, report.kept, report.not_analyzed
                );
            }
        }
        Command::GigCues { stick, apply, json } => {
            let path = library_path(cli.library)?;
            let lib = Library::open(&path)?;
            gig_cues_cmd(&lib, &path, &stick, apply, json)?;
        }
        Command::WriteTags { ids, apply, json } => {
            let path = library_path(cli.library)?;
            let lib = Library::open(&path)?;
            let plan = opencrate_core::tagwrite::plan(&lib, &ids)?;
            let report = if apply {
                opencrate_core::backup::automatic(
                    &lib,
                    &opencrate_core::backup::dir_for(&path),
                    "write_tags",
                )?;
                Some(opencrate_core::tagwrite::write(&lib, &ids)?)
            } else {
                None
            };
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(
                        &serde_json::json!({ "plan": plan, "report": report })
                    )?
                );
            } else {
                for f in &plan {
                    println!("{}", f.path);
                    for c in &f.changes {
                        println!("    {:<8} {:?} → {:?}", c.field, c.old, c.new);
                    }
                }
                match report {
                    Some(r) => {
                        for (id, e) in &r.failed {
                            eprintln!("#{id}: {e}");
                        }
                        println!(
                            "Written:   {} files ({} unchanged)",
                            r.files_written, r.unchanged
                        );
                    }
                    None => println!(
                        "{} files would change – run again with --apply to write them",
                        plan.len()
                    ),
                }
            }
        }
        Command::Watch {
            folders,
            lists,
            json,
        } => {
            let path = library_path(cli.library)?;
            let lib = Library::open(&path)?;
            let found = opencrate_core::watch::find_new(&lib, &folders, lists.into())?;
            if found.tracks() > 0 {
                opencrate_core::backup::automatic(
                    &lib,
                    &opencrate_core::backup::dir_for(&path),
                    "import",
                )?;
            }
            let report = opencrate_core::watch::import(&lib, &found, folders.len())?;
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                for d in &report.unavailable {
                    eprintln!("not available: {}", d.display());
                }
                println!("Watch: {} new tracks", report.tracks_added);
            }
        }
        Command::Covers {
            ids,
            acoustid_key,
            json,
        } => {
            let path = library_path(cli.library)?;
            let lib = Library::open(&path)?;
            let ids = if ids.is_empty() {
                lib.tracks()?.into_iter().map(|t| t.id).collect()
            } else {
                ids
            };
            let cancel = std::sync::atomic::AtomicBool::new(false);
            let report = tagging::covers::fetch(
                &lib,
                &ids,
                &opencrate_core::cover::cache_dir_for(&path),
                acoustid_key.or_else(tagging::acoustid_key_from_env),
                &cancel,
                &mut |p| {
                    if !json {
                        eprint!("\r{} / {} – {} covers", p.done, p.total, p.found);
                    }
                },
            )?;
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                eprintln!();
                println!(
                    "Covers: {} found, {} already had one, {} not found, {} failed",
                    report.found,
                    report.had_cover,
                    report.not_found,
                    report.failed.len()
                );
            }
        }
        Command::Quality { ids, file, json } => quality_cmd(cli.library, ids, file, json)?,
        Command::Backup { restore, json } => {
            backup_cmd(&library_path(cli.library)?, restore, json)?;
        }
        Command::Relocate {
            folder,
            apply,
            json,
        } => {
            let lib = Library::open(library_path(cli.library)?)?;
            relocate_cmd(&lib, &folder, apply, json)?;
        }
        Command::Tags {
            ids,
            file,
            all,
            apply,
            min_score,
            fingerprint,
            acoustid_key,
            json,
        } => {
            let opts = tagging::LookupOptions {
                acoustid_key: acoustid_key.or_else(tagging::acoustid_key_from_env),
                always_fingerprint: fingerprint,
                max_candidates: 3,
            };
            if file.is_empty() {
                let lib = Library::open(library_path(cli.library)?)?;
                tags(&lib, ids, all, apply, min_score, &opts, json)?;
            } else {
                // Look the files up through a throw-away library.
                let lib = Library::open_in_memory()?;
                let mut ids = Vec::new();
                for f in &file {
                    let imported = import::folder::read(f, import::folder::FolderLists::None)?;
                    for t in &imported.tracks {
                        ids.push(lib.insert_track(&t.track)?);
                    }
                }
                tags(&lib, ids, false, false, min_score, &opts, json)?;
            }
        }
        Command::Analyze {
            files,
            library_tracks,
            all,
            overwrite,
            bpm_range,
            backend,
            key_profile,
            bench,
            json,
        } => {
            let (bpm_min, bpm_max) = parse_range(&bpm_range)?;
            let opts = AnalysisOptions {
                bpm_min,
                bpm_max,
                key_profile: match key_profile {
                    Profile::Temperley => KeyProfile::Temperley,
                    Profile::KrumhanslKessler => KeyProfile::KrumhanslKessler,
                },
                ..Default::default()
            };
            if library_tracks {
                let lib = Library::open(library_path(cli.library)?)?;
                analyze_library(&lib, &opts, backend.into(), all, overwrite, json)?;
            } else if files.is_empty() {
                bail!("pass audio files, or --library-tracks");
            } else if bench {
                bench_files(&files, &opts)?;
            } else {
                analyze_files(&files, &opts, backend.into(), json)?;
            }
        }
    }
    Ok(())
}

fn library_path(explicit: Option<PathBuf>) -> Result<PathBuf> {
    match explicit.or_else(Library::default_path) {
        Some(p) => {
            opencrate_core::cover::set_cache_dir(opencrate_core::cover::cache_dir_for(&p));
            Ok(p)
        }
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
    lists: import::folder::FolderLists,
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
        (None, ImportFormat::Folder) => bail!("pass the folder to import"),
        (None, _) => bail!("pass the file to import"),
    };
    let imported: ImportedLibrary = match format {
        ImportFormat::Mixxx => import::mixxx::read(&path)?,
        ImportFormat::Traktor => import::traktor::read(&path)?,
        ImportFormat::Rekordbox => import::rekordbox::read(&path)?,
        ImportFormat::M3u => import::m3u::read(&path)?,
        ImportFormat::Folder => import::folder::read(&path, lists)?,
    };
    let summary = imported.summary();
    let report = if dry_run {
        None
    } else {
        let path = library_path(library)?;
        let lib = Library::open(&path)?;
        opencrate_core::backup::automatic(&lib, &opencrate_core::backup::dir_for(&path), "import")?;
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
    print_warnings(&imported.warnings);
    match report {
        Some(r) => println!(
            "Imported:  {} tracks added, {} updated; {} lists created, {} updated",
            r.tracks_added, r.tracks_updated, r.nodes_created, r.nodes_updated
        ),
        None => println!("Dry run – nothing was changed."),
    }
    Ok(())
}

fn parse_range(s: &str) -> Result<(f64, f64)> {
    let Some((a, b)) = s.split_once('-') else {
        bail!("--bpm-range expects MIN-MAX, e.g. 85-175");
    };
    let (a, b): (f64, f64) = (a.trim().parse()?, b.trim().parse()?);
    if !(30.0..=300.0).contains(&a) || b < a * 1.9 || b > 300.0 {
        bail!("--bpm-range must span about an octave within 30-300 BPM (e.g. 85-175)");
    }
    Ok((a, b))
}

fn analyze_files(
    files: &[PathBuf],
    opts: &AnalysisOptions,
    choice: BackendChoice,
    json: bool,
) -> Result<()> {
    let backend = analysis::backend(choice)?;
    let mut results = Vec::new();
    for f in files {
        let r = analysis::analyze_file(f, opts, backend.as_ref());
        if json {
            results.push(match r {
                Ok(a) => serde_json::json!({ "file": f, "analysis": a }),
                Err(e) => serde_json::json!({ "file": f, "error": e.to_string() }),
            });
            continue;
        }
        println!("{}", f.display());
        match r {
            Ok(a) => {
                println!(
                    "  Length:  {:.2} s ({} Hz, {} ch)",
                    a.duration_sec, a.source_rate, a.channels
                );
                match a.rhythm {
                    Some(r) => println!(
                        "  BPM:     {:.2}  first beat {:.3} s (beat {} of the bar), confidence {:.1}",
                        r.bpm, r.first_beat_sec, r.beat_in_bar, r.confidence
                    ),
                    None => println!("  BPM:     no steady beat found"),
                }
                match a.key {
                    Some(k) => println!(
                        "  Key:     {} / {} / {}  (margin {:.3}, tuning {:+.0} cents)",
                        k.key.format(KeyNotation::Classic),
                        k.key.format(KeyNotation::Camelot),
                        k.key.format(KeyNotation::OpenKey),
                        k.margin,
                        k.tuning_cents
                    ),
                    None => println!("  Key:     –"),
                }
                let t = a.timings;
                println!(
                    "  Time:    decode {:.0} ms, spectra {:.0} ms, tempo {:.0} ms, key {:.0} ms, waveform {:.0} ms",
                    t.decode_ms, t.spectrum_ms, t.rhythm_ms, t.key_ms, t.waveform_ms
                );
            }
            Err(e) => println!("  Error:   {e}"),
        }
    }
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "backend": backend.name(),
                "results": results,
            }))?
        );
    } else {
        eprintln!("(spectra computed on {})", backend.name());
    }
    Ok(())
}

fn bench_files(files: &[PathBuf], opts: &AnalysisOptions) -> Result<()> {
    let mut backends: Vec<Box<dyn SpectrumBackend>> = vec![analysis::backend(BackendChoice::Cpu)?];
    match analysis::backend(BackendChoice::Gpu) {
        Ok(b) => backends.push(b),
        Err(e) => println!("GPU backend unavailable: {e}"),
    }
    for f in files {
        let decoded = analysis::decode::decode_mono(f, analysis::ANALYSIS_RATE)?;
        println!("{} ({:.1} s)", f.display(), decoded.duration_sec());
        for b in &backends {
            // Warm-up run (pipeline/plan creation), then the best of three.
            analysis::analyze_samples(&decoded.samples, opts, b.as_ref())?;
            let mut best = f64::MAX;
            let mut last = None;
            for _ in 0..3 {
                let a = analysis::analyze_samples(&decoded.samples, opts, b.as_ref())?;
                best = best.min(a.timings.spectrum_ms);
                last = Some(a);
            }
            let a = last.expect("ran");
            println!(
                "  {:<40} spectra {:>7.1} ms   BPM {:?}  key {:?}",
                b.name(),
                best,
                a.rhythm.map(|r| r.bpm),
                a.key.map(|k| k.key.format(KeyNotation::Classic))
            );
        }
    }
    Ok(())
}

fn analyze_library(
    lib: &Library,
    opts: &AnalysisOptions,
    choice: BackendChoice,
    all: bool,
    overwrite: bool,
    json: bool,
) -> Result<()> {
    let ids: Vec<_> = lib
        .tracks()?
        .into_iter()
        .filter(|t| all || t.analyzed_at.is_none())
        .map(|t| t.id)
        .collect();
    let backend = analysis::backend(choice)?;
    if !json {
        eprintln!("Analysing {} tracks on {} …", ids.len(), backend.name());
    }
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let report = analysis::analyze_tracks(
        lib,
        &ids,
        opts,
        &StoreOptions { overwrite },
        backend.as_ref(),
        &cancel,
        &mut |p| {
            if !json {
                match &p.error {
                    None => eprintln!("[{}/{}] {}", p.done, p.total, p.path.display()),
                    Some(e) => eprintln!("[{}/{}] {} – {e}", p.done, p.total, p.path.display()),
                }
            }
        },
    )?;
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!(
            "Analysed:  {} tracks ({} BPM/grids set, {} keys set, {} locked BPMs kept, {} failed)",
            report.analyzed,
            report.bpm_set,
            report.key_set,
            report.skipped_locked,
            report.failed.len()
        );
    }
    Ok(())
}

fn quality_cmd(
    library: Option<PathBuf>,
    ids: Vec<i64>,
    files: Vec<PathBuf>,
    json: bool,
) -> Result<()> {
    use opencrate_core::quality;
    let results: Vec<(String, quality::TrackQuality)> = if files.is_empty() {
        let lib = Library::open(library_path(library)?)?;
        let ids = if ids.is_empty() {
            lib.tracks()?.into_iter().map(|t| t.id).collect()
        } else {
            ids
        };
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let report = quality::check(&lib, &ids, &cancel, &mut |p| {
            if !json {
                eprint!("\r{} / {}", p.done, p.total);
            }
        })?;
        if !json {
            eprintln!();
        }
        let mut out = Vec::new();
        for q in report.tracks {
            let path = lib.track(q.track_id)?.map(|t| t.path).unwrap_or_default();
            out.push((path, q));
        }
        out
    } else {
        files
            .iter()
            .map(|f| {
                let t = opencrate_core::import::folder::track_from_file(f);
                (t.path.clone(), quality::check_track(&t))
            })
            .collect()
    };
    if json {
        let list: Vec<_> = results
            .iter()
            .map(|(p, q)| serde_json::json!({ "path": p, "result": q }))
            .collect();
        println!("{}", serde_json::to_string_pretty(&list)?);
        return Ok(());
    }
    for (path, q) in &results {
        let cut = q.cutoff_hz.map_or("full band".to_string(), |c| {
            format!("edge {:.1} kHz", f64::from(c) / 1000.0)
        });
        println!(
            "{path}\n    {cut}, peak {:.1} dBFS",
            q.peak_db.unwrap_or(f32::NEG_INFINITY)
        );
        for i in &q.issues {
            println!("    ! {i:?}");
        }
    }
    let flagged = results.iter().filter(|(_, q)| !q.issues.is_empty()).count();
    println!("{flagged} files with issues");
    Ok(())
}

fn backup_cmd(path: &std::path::Path, restore: Option<PathBuf>, json: bool) -> Result<()> {
    use opencrate_core::backup;
    let dir = backup::dir_for(path);
    if let Some(file) = restore {
        {
            let lib = Library::open(path)?;
            backup::automatic(&lib, &dir, "before_restore")?;
        }
        backup::restore(&file, path)?;
        println!("Restored {} → {}", file.display(), path.display());
        return Ok(());
    }
    let made = backup::create(&Library::open(path)?, &dir, backup::MANUAL)?;
    let all = backup::list(&dir)?;
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({ "created": made, "backups": all }))?
        );
        return Ok(());
    }
    for b in &all {
        println!(
            "{:>10} KB  {:<18} {}",
            b.size / 1024,
            b.reason,
            b.path.display()
        );
    }
    println!("Backup written: {}", made.path.display());
    Ok(())
}

fn gig_cues_cmd(lib: &Library, path: &Path, stick: &Path, apply: bool, json: bool) -> Result<()> {
    use opencrate_core::gigcues;
    let report = gigcues::scan(lib, stick)?;
    if apply && !report.tracks.is_empty() {
        opencrate_core::backup::automatic(lib, &opencrate_core::backup::dir_for(path), "gig_cues")?;
        let tracks: Vec<_> = report
            .tracks
            .iter()
            .map(|t| (t.track_id, t.cues.clone()))
            .collect();
        gigcues::apply(lib, &tracks)?;
    }
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    let fmt = |c: &opencrate_core::model::Cue| {
        let pad = c
            .slot
            .map(|s| format!(" pad {}", s + 1))
            .unwrap_or_default();
        let name = if c.label.is_empty() {
            String::new()
        } else {
            format!(" \"{}\"", c.label)
        };
        format!("{:?}{pad} at {:.3} s{name}", c.kind, c.start_sec)
    };
    for t in &report.tracks {
        let title = lib.track(t.track_id)?.map(|x| x.path).unwrap_or_default();
        println!("#{} {title}", t.track_id);
        for c in &t.added {
            println!("  + {}", fmt(c));
        }
        for c in &t.replaced {
            println!("  - {}", fmt(c));
        }
    }
    let cues: usize = report.tracks.iter().map(|t| t.added.len()).sum();
    println!(
        "Stick ({}): {} tracks, {} found in the library",
        report.sources.join(" + "),
        report.stick_tracks,
        report.matched
    );
    println!(
        "{} new cues on {} tracks{}",
        cues,
        report.tracks.len(),
        if apply {
            " – stored"
        } else {
            "; run with --apply to store them"
        }
    );
    for p in &report.unmatched {
        println!("  not in the library: {p}");
    }
    Ok(())
}

fn duplicates_cmd(lib: &Library, merge: bool, json: bool) -> Result<()> {
    use opencrate_core::duplicates;
    let groups = duplicates::find(lib)?;
    let removed = if merge {
        let merges: Vec<duplicates::Merge> = groups
            .iter()
            .map(|g| duplicates::Merge {
                keep: g.tracks[0],
                remove: g.tracks[1..].to_vec(),
            })
            .collect();
        duplicates::merge(lib, &merges)?
    } else {
        0
    };
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "groups": groups,
                "removed": merge.then_some(removed),
            }))?
        );
        return Ok(());
    }
    for g in &groups {
        println!("[{:?}]", g.reason);
        for (i, id) in g.tracks.iter().enumerate() {
            let path = lib.track(*id)?.map(|t| t.path).unwrap_or_default();
            println!("  {} #{id} {path}", if i == 0 { "keep" } else { "    " });
        }
    }
    if merge {
        println!(
            "Merged:    {} groups, {removed} tracks removed from the library",
            groups.len()
        );
    } else {
        println!(
            "{} groups found; run with --merge to keep the first track of each",
            groups.len()
        );
    }
    Ok(())
}

fn relocate_cmd(lib: &Library, folder: &std::path::Path, apply: bool, json: bool) -> Result<()> {
    let missing = relocate::refresh_missing(lib)?;
    if !json {
        eprintln!(
            "{missing} tracks are missing; searching {} …",
            folder.display()
        );
    }
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let found = relocate::search(lib, &[], folder, &cancel, &mut |_| {})?;
    let moved = if apply {
        let moves: Vec<relocate::Move> = found
            .iter()
            .map(|r| relocate::Move {
                track_id: r.track_id,
                path: r.new_path.clone(),
            })
            .collect();
        relocate::apply(lib, &moves)?
    } else {
        0
    };
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "missing": missing,
                "found": found,
                "moved": apply.then_some(moved),
            }))?
        );
        return Ok(());
    }
    for r in &found {
        println!(
            "#{} [{:?}] {}\n    → {}",
            r.track_id, r.reason, r.old_path, r.new_path
        );
        for a in &r.alternatives {
            println!("      also: {a}");
        }
    }
    if apply {
        println!("Moved:     {moved} of {missing} missing tracks");
    } else {
        println!(
            "Found:     {} of {missing} missing tracks – run again with --apply to store the paths",
            found.len()
        );
    }
    Ok(())
}

fn tags(
    lib: &Library,
    ids: Vec<i64>,
    all: bool,
    apply: bool,
    min_score: f64,
    opts: &tagging::LookupOptions,
    json: bool,
) -> Result<()> {
    let ids: Vec<i64> = if ids.is_empty() {
        lib.tracks()?
            .into_iter()
            .filter(|t| {
                all || t.artist.is_empty()
                    || t.album.is_empty()
                    || t.genre.is_empty()
                    || t.year.is_none()
            })
            .map(|t| t.id)
            .collect()
    } else {
        ids
    };
    if !json {
        eprintln!(
            "Looking up {} tracks on MusicBrainz{} (about one per second) …",
            ids.len(),
            if opts.acoustid_key.is_some() {
                " and AcoustID"
            } else {
                ""
            }
        );
    }
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let matches = tagging::lookup(lib, &ids, opts, &cancel, &mut |p| {
        if !json && !p.path.is_empty() {
            eprintln!("[{}/{}] {}", p.done + 1, p.total, p.path);
        }
    })?;

    let mut updates = Vec::new();
    for m in &matches {
        if let Some(best) = m.candidates.first()
            && best.score >= min_score
            && !best.fill.is_empty()
        {
            updates.push(tagging::TagUpdate::from_candidate(
                m.track_id, best, &best.fill,
            ));
        }
    }
    let changed = if apply {
        tagging::apply(lib, &updates)?
    } else {
        0
    };

    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "matches": matches,
                "applied": apply.then_some(changed),
            }))?
        );
        return Ok(());
    }
    for m in &matches {
        let Some(t) = lib.track(m.track_id)? else {
            continue;
        };
        println!("#{} {}", t.id, t.path);
        if let Some(e) = &m.error {
            println!("    error: {e}");
        } else if m.candidates.is_empty() {
            println!("    no match");
        }
        for c in &m.candidates {
            println!(
                "    {:>3.0}% {:<11} {} – {} | {} | {} | #{} | {}   (fills: {})",
                c.score * 100.0,
                format!("{:?}", c.via).to_lowercase(),
                c.artist,
                c.title,
                c.album,
                c.year.map(|y| y.to_string()).unwrap_or_default(),
                c.track_no.map(|n| n.to_string()).unwrap_or_default(),
                c.genre,
                c.fill
                    .iter()
                    .map(|f| format!("{f:?}").to_lowercase())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
    }
    if apply {
        println!(
            "Updated:   {changed} tracks (matches of at least {:.0}%)",
            min_score * 100.0
        );
    } else {
        println!(
            "{} tracks would be updated – run again with --apply to store the suggestions",
            updates.len()
        );
    }
    Ok(())
}

/// Resolves `--playlist` arguments: full path (`Gigs/Friday`) or a unique name.
fn resolve_nodes(lib: &Library, wanted: &[String]) -> Result<Vec<NodeId>> {
    if wanted.is_empty() {
        return Ok(Vec::new());
    }
    let nodes = lib.all_nodes()?;
    let mut paths: std::collections::HashMap<NodeId, String> = std::collections::HashMap::new();
    for n in &nodes {
        // all_nodes is depth-first, so parents come first.
        let p = match n.parent_id.and_then(|p| paths.get(&p)) {
            Some(parent) => format!("{parent}/{}", n.name),
            None => n.name.clone(),
        };
        paths.insert(n.id, p);
    }
    let mut out = Vec::new();
    for w in wanted {
        let w = w.trim_matches('/');
        let by_path: Vec<_> = nodes.iter().filter(|n| paths[&n.id] == w).collect();
        let hits = if by_path.is_empty() {
            nodes.iter().filter(|n| n.name == w).collect()
        } else {
            by_path
        };
        match hits.as_slice() {
            [n] => out.push(n.id),
            [] => bail!("no playlist, crate or folder named '{w}'"),
            many => bail!(
                "'{w}' is ambiguous: {} – use the full path",
                many.iter()
                    .map(|n| paths[&n.id].as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }
    Ok(out)
}

fn print_warnings(warnings: &[Warning]) {
    if warnings.is_empty() {
        return;
    }
    println!("Warnings:  {}", warnings.len());
    for w in warnings.iter().take(20) {
        println!("  - {:?}: {}", w.kind, w.detail);
    }
    if warnings.len() > 20 {
        println!("  … {} more (use --json for all)", warnings.len() - 20);
    }
}

fn export_cmd(lib: &Library, opts: &ExportOptions, dry_run: bool, json: bool) -> Result<()> {
    let plan = export::plan(lib, opts)?;
    let report = if dry_run {
        None
    } else {
        let quiet = json;
        Some(export::execute_with_library(&plan, Some(lib), &mut |p| {
            if !quiet {
                eprintln!(
                    "[{}/{}] {}",
                    p.file_index + 1,
                    p.file_count,
                    p.current.display()
                );
            }
            true
        })?)
    };
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "options": plan.options,
                "summary": plan.summary,
                "warnings": plan.warnings,
                "outputs": plan.outputs,
                "report": report,
            }))?
        );
        return Ok(());
    }
    let s = &plan.summary;
    println!(
        "Export:    {} tracks, {} playlists, {} folders, {} cues ({} on pads), {} beatgrids",
        s.tracks, s.playlists, s.folders, s.cues, s.hot_cues, s.beatgrids
    );
    if plan.options.copy_files.is_some() {
        println!(
            "Copy:      {} files ({:.1} MB), {} already up to date",
            s.files_to_copy,
            s.bytes_to_copy as f64 / 1e6,
            s.files_up_to_date
        );
    }
    print_warnings(&plan.warnings);
    match report {
        Some(r) => {
            if plan.options.copy_files.is_some() {
                println!(
                    "Copied:    {} files ({:.1} MB)",
                    r.files_copied,
                    r.bytes_copied as f64 / 1e6
                );
            }
            print_warnings(&r.warnings);
            for f in &r.files_written {
                println!("Written:   {}", f.display());
            }
        }
        None => {
            for f in &plan.outputs {
                println!("Would write: {}", f.display());
            }
            println!("Dry run – nothing was written.");
        }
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
