// SPDX-License-Identifier: GPL-3.0-or-later
//! `LIESMICH.txt` (German) and `README.txt` (English) with import instructions, written next to
//! the export file.

use super::paths::{TargetOs, TargetPath};
use super::{ExportFormat, ExportPlan, m3u, mixxx, rekordbox, traktor};
use crate::import::util::civil_from_days;

pub(crate) const NAMES: [&str; 2] = ["LIESMICH.txt", "README.txt"];

#[derive(Clone, Copy, PartialEq)]
enum Lang {
    De,
    En,
}

pub(crate) fn texts(plan: &ExportPlan, now: i64) -> Vec<(&'static str, String)> {
    let nl = if plan.options.target_os == TargetOs::Windows {
        "\r\n"
    } else {
        "\n"
    };
    [(NAMES[0], Lang::De), (NAMES[1], Lang::En)]
        .into_iter()
        .map(|(name, lang)| (name, render(plan, now, lang).replace('\n', nl)))
        .collect()
}

/// Location of `file` inside the export folder, as seen on the target computer.
fn target_location(plan: &ExportPlan, file: &str) -> String {
    let o = &plan.options;
    match &o.volume {
        Some(v) => TargetPath::new(
            o.target_os,
            v.clone(),
            vec![o.export_dir.clone()],
            file.into(),
        )
        .native(),
        None => o
            .out_dir
            .join(&o.export_dir)
            .join(file)
            .display()
            .to_string(),
    }
}

fn render(plan: &ExportPlan, now: i64, lang: Lang) -> String {
    let o = &plan.options;
    let s = &plan.summary;
    let de = lang == Lang::De;
    let (y, m, d) = civil_from_days(now.div_euclid(86_400));
    let program = o.format.program();

    let mut t = String::new();
    let title = if de {
        format!("OpenCrate-Export für {program}")
    } else {
        format!("OpenCrate export for {program}")
    };
    t += &format!("{title}\n{}\n\n", "=".repeat(title.chars().count()));
    t += &if de {
        format!(
            "Erstellt am {d:02}.{m:02}.{y} mit OpenCrate {}.\n\
             Inhalt: {} Tracks, {} Playlists, {} Cues ({} auf Hot-Cue-Pads), {} Beatgrids.\n",
            crate::VERSION,
            s.tracks,
            s.playlists,
            s.cues,
            s.hot_cues,
            s.beatgrids
        )
    } else {
        format!(
            "Created on {y}-{m:02}-{d:02} with OpenCrate {}.\n\
             Contents: {} tracks, {} playlists, {} cues ({} on hot cue pads), {} beatgrids.\n",
            crate::VERSION,
            s.tracks,
            s.playlists,
            s.cues,
            s.hot_cues,
            s.beatgrids
        )
    };
    let volume_line = match (o.target_os, &o.volume) {
        (TargetOs::Windows, Some(v)) if de => format!(
            "Ziel: Windows. Der USB-Stick muss den Laufwerksbuchstaben {v} haben\n\
             (falls nicht: in der Datenträgerverwaltung ändern).\n"
        ),
        (TargetOs::Windows, Some(v)) => format!(
            "Target: Windows. The USB stick must use drive letter {v}\n\
             (if not, change it in Disk Management).\n"
        ),
        (TargetOs::MacOs, Some(v)) if de => {
            format!("Ziel: macOS. Der USB-Stick muss den Namen „{v}“ tragen.\n")
        }
        (TargetOs::MacOs, Some(v)) => {
            format!("Target: macOS. The USB stick must be named \"{v}\".\n")
        }
        (TargetOs::Linux, Some(v)) if de => {
            format!("Ziel: Linux. Der USB-Stick muss unter {v} eingehängt sein.\n")
        }
        (TargetOs::Linux, Some(v)) => {
            format!("Target: Linux. The USB stick must be mounted at {v}.\n")
        }
        (_, None) if de => "Die Pfade verweisen auf die Originaldateien.\n".into(),
        (_, None) => "The paths point to the original files.\n".into(),
    };
    t += &volume_line;
    if let (Some(_), Some(v)) = (o.copy_files, &o.volume) {
        let music = TargetPath::new(o.target_os, v.clone(), vec![], o.music_dir.clone()).native();
        t += &if de {
            format!("Die Audiodateien liegen im Ordner {music}.\n")
        } else {
            format!("The audio files are in the folder {music}.\n")
        };
    }
    t += "\n";

    match o.format {
        ExportFormat::Traktor => {
            let file = target_location(plan, traktor::FILE_NAME);
            t += &if de {
                format!(
                    "So importierst du die Sammlung in Traktor Pro 4:\n\
                     1. USB-Stick anschließen und Traktor starten.\n\
                     2. Im Browser links mit der rechten Maustaste auf „Track Collection“ klicken\n   \
                        und „Import Another Collection“ wählen.\n\
                     3. Die Datei {file} auswählen.\n\
                     4. Die Playlists erscheinen unter „Playlists“, mit Hot-Cues, Loops, Beatgrid und Tonart.\n"
                )
            } else {
                format!(
                    "How to import the collection into Traktor Pro 4:\n\
                     1. Plug in the USB stick and start Traktor.\n\
                     2. In the browser tree, right-click \"Track Collection\" and choose\n   \
                        \"Import Another Collection\".\n\
                     3. Select the file {file}.\n\
                     4. The playlists appear under \"Playlists\", with hot cues, loops, beatgrid and key.\n"
                )
            };
            if o.analysis_lock {
                t += &if de {
                    "\nDie analysierten Tracks sind mit „Analysis Lock“ gesperrt, damit Traktor BPM und\n\
                     Beatgrid nicht neu berechnet. Bitte nicht mit aktivierter BPM-Option neu analysieren.\n"
                        .to_string()
                } else {
                    "\nAnalysed tracks carry the \"Analysis Lock\" so Traktor keeps BPM and beatgrid.\n\
                     Please do not re-analyse them with the BPM option enabled.\n"
                        .to_string()
                };
            }
        }
        ExportFormat::Rekordbox => {
            let file = target_location(plan, rekordbox::FILE_NAME);
            t += &if de {
                format!(
                    "So importierst du die Playlists in rekordbox:\n\
                     1. Preferences → Advanced → Database → „rekordbox xml“: unter „Imported Library“\n   \
                        die Datei {file} auswählen.\n\
                     2. Preferences → View → Layout: „rekordbox xml“ in der Baumansicht einschalten.\n\
                     3. Im Baum unter „rekordbox xml“ → „Playlists“ eine Playlist mit der rechten\n   \
                        Maustaste anklicken und „Import Playlist“ wählen.\n"
                )
            } else {
                format!(
                    "How to import the playlists into rekordbox:\n\
                     1. Preferences → Advanced → Database → \"rekordbox xml\": choose the file\n   \
                        {file} as \"Imported Library\".\n\
                     2. Preferences → View → Layout: enable \"rekordbox xml\" in the tree view.\n\
                     3. In the tree under \"rekordbox xml\" → \"Playlists\", right-click a playlist\n   \
                        and choose \"Import Playlist\".\n"
                )
            };
        }
        ExportFormat::RekordboxUsb => {
            t += &if de {
                "So nutzt du den Stick an Pioneer/AlphaTheta-Playern (CDJ/XDJ):\n\
                 1. Stick in den Player stecken und als Quelle USB wählen.\n\
                 2. Unter „Playlist“ erscheinen die Playlists, unter „Track“ alle Titel – mit\n   \
                    Hot-Cues, Memory-Cues, Loops, Beatgrid und Wellenform.\n\n\
                 Der Stick muss FAT32 (alle Player) oder exFAT (CDJ-3000 und neuer) formatiert sein.\n\
                 Die Audiodateien liegen in /Contents, die Analysedaten in /PIONEER.\n\
                 Hinweis: Die Datei wurde von OpenCrate geschrieben, nicht von rekordbox. Bitte vor\n\
                 einem Auftritt einmal am Player testen.\n"
                    .to_string()
            } else {
                "How to use the stick on Pioneer/AlphaTheta players (CDJ/XDJ):\n\
                 1. Plug the stick into the player and select USB as source.\n\
                 2. Playlists are under \"Playlist\", all tracks under \"Track\" – with hot cues,\n   \
                    memory cues, loops, beatgrid and waveform.\n\n\
                 The stick must be FAT32 (all players) or exFAT (CDJ-3000 and newer).\n\
                 Audio files are in /Contents, the analysis data in /PIONEER.\n\
                 Note: this export was written by OpenCrate, not by rekordbox. Please test it on a\n\
                 player once before a gig.\n"
                    .to_string()
            };
        }
        ExportFormat::EngineDj => {
            let (version, engine) = super::engine::schema(o.engine_schema.as_deref())
                .map_or(("?", "?"), |s| (s.version, s.engine));
            t += &if de {
                format!(
                    "So nutzt du das Laufwerk mit Engine DJ:\n\
                     1. Laufwerk an den Player (Denon DJ, Numark, Rane …) anschließen oder in Engine DJ\n   \
                        Desktop unter „Bibliotheken“ öffnen.\n\
                     2. Die Playlists erscheinen mit Hot-Cues, Loops, Beatgrid und Wellenform.\n\n\
                     Die Datenbank liegt in „Engine Library/Database2/m.db“ (Schema {version} für\n\
                     {engine}). Ältere Firmware kann sie nicht lesen; neuere aktualisiert sie in der\n\
                     Regel selbst. Engine hat 8 Cue-Pads und 8 gespeicherte Loops; was nicht passt,\n\
                     steht in den Warnungen. Hinweis: Die Datenbank wurde von OpenCrate geschrieben,\n\
                     nicht von Engine DJ. Bitte vor einem Auftritt einmal am Player prüfen.\n"
                )
            } else {
                format!(
                    "How to use the drive with Engine DJ:\n\
                     1. Connect the drive to the player (Denon DJ, Numark, Rane …) or open it in Engine DJ\n   \
                        Desktop under \"Libraries\".\n\
                     2. The playlists appear with hot cues, loops, beatgrid and waveform.\n\n\
                     The database is \"Engine Library/Database2/m.db\" (schema {version} for {engine}).\n\
                     Older firmware cannot read it; newer versions usually update it themselves. Engine\n\
                     has 8 cue pads and 8 saved loops; whatever does not fit is listed in the warnings.\n\
                     Note: this database was written by OpenCrate, not by Engine DJ. Please check it on\n\
                     a player once before a gig.\n"
                )
            };
        }
        ExportFormat::Serato => {
            let tags = o.copy_files.is_some() || o.serato_tag_originals;
            t += if de {
                "So nutzt du das Laufwerk in Serato DJ:\n\
                 1. Laufwerk anschließen und Serato DJ starten.\n\
                 2. Links in der Crate-Liste erscheint das Laufwerk mit den exportierten Crates\n   \
                    (Ordner werden zu Crates mit Unter-Crates).\n\
                 3. Cues, Loops, Trackfarbe und Beatgrid stehen in den Audiodateien selbst.\n\n\
                 Serato hat 8 Cue-Pads und 8 gespeicherte Loops; was nicht passt, steht in den\n\
                 Warnungen des Exports. Hinweis: Diese Daten wurden von OpenCrate geschrieben,\n\
                 nicht von Serato. Bitte vor einem Auftritt einmal in Serato prüfen.\n"
            } else {
                "How to use the drive in Serato DJ:\n\
                 1. Connect the drive and start Serato DJ.\n\
                 2. The drive appears in the crate list on the left with the exported crates\n   \
                    (folders become crates with sub-crates).\n\
                 3. Cues, loops, track colour and beatgrid are stored in the audio files themselves.\n\n\
                 Serato has 8 cue pads and 8 saved loops; whatever does not fit is listed in the\n\
                 export warnings. Note: this data was written by OpenCrate, not by Serato. Please\n\
                 check it in Serato once before a gig.\n"
            };
            if !tags {
                t += if de {
                    "\nDie Dateien wurden nicht kopiert, daher enthält der Export nur die Crates –\n\
                     Cues und Beatgrids sind nicht in die Dateien geschrieben worden.\n"
                } else {
                    "\nThe files were not copied, so this export only contains the crates – no cues\n\
                     or beatgrids were written into the files.\n"
                };
            }
        }
        ExportFormat::Mixxx => {
            let dir = target_location(plan, mixxx::DIR_NAME);
            let cmd = match o.target_os {
                TargetOs::Windows => {
                    format!("\"C:\\Program Files\\Mixxx\\mixxx.exe\" --settingsPath \"{dir}\"")
                }
                TargetOs::MacOs => format!("open -a Mixxx --args --settingsPath \"{dir}\""),
                TargetOs::Linux => format!("mixxx --settingsPath \"{dir}\""),
            };
            t += &if de {
                format!(
                    "So öffnest du die Bibliothek in Mixxx, ohne deine eigene zu verändern:\n\
                     1. Mixxx beenden.\n\
                     2. Mixxx mit diesem Ordner als eigenem Profil starten:\n   {cmd}\n\
                     3. Playlists und Crates erscheinen in der Bibliothek, mit Hot-Cues, Loops und Beatgrid.\n\n\
                     Als Hauptbibliothek verwenden: Mixxx beenden, die eigene mixxxdb.sqlite sichern und\n\
                     durch {dir}{sep}{file} ersetzen.\n\n\
                     Mixxx kennt keine Ordner: verschachtelte Playlists heißen „Ordner / Playlist“.\n\
                     Memory-Cues und Loops ohne Pad liegen auf den Hot-Cue-Pads ab 9.\n",
                    sep = if o.target_os == TargetOs::Windows {
                        '\\'
                    } else {
                        '/'
                    },
                    file = mixxx::FILE_NAME
                )
            } else {
                format!(
                    "How to open the library in Mixxx without touching your own:\n\
                     1. Quit Mixxx.\n\
                     2. Start Mixxx with this folder as a separate profile:\n   {cmd}\n\
                     3. Playlists and crates appear in the library, with hot cues, loops and beatgrid.\n\n\
                     To make it your main library: quit Mixxx, back up your own mixxxdb.sqlite and\n\
                     replace it with {dir}{sep}{file}.\n\n\
                     Mixxx has no folders: nested playlists are named \"Folder / Playlist\".\n\
                     Memory cues and loops without a pad are on hot cue pads 9 and up.\n",
                    sep = if o.target_os == TargetOs::Windows {
                        '\\'
                    } else {
                        '/'
                    },
                    file = mixxx::FILE_NAME
                )
            };
        }
        ExportFormat::M3u => {
            let dir = target_location(plan, m3u::DIR_NAME);
            t += &if de {
                format!(
                    "Die Playlists liegen als .m3u8-Dateien im Ordner {dir}.\n\
                     In den meisten DJ-Programmen lassen sie sich per Drag & Drop in die Playlist-Ansicht\n\
                     ziehen oder über „Playlist importieren“ öffnen. M3U enthält keine Cues und kein Beatgrid.\n"
                )
            } else {
                format!(
                    "The playlists are .m3u8 files in the folder {dir}.\n\
                     Most DJ programs accept them via drag & drop into the playlist view or an\n\
                     \"Import playlist\" command. M3U carries no cues and no beatgrid.\n"
                )
            };
        }
    }
    t
}
