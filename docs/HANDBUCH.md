# OpenCrate – Benutzerhandbuch

OpenCrate verwaltet deine DJ-Bibliothek. Du holst Tracks, Playlists, Crates, Hot-Cues, Loops und
Beatgrids aus einem DJ-Programm, bearbeitest sie und gibst sie an ein anderes weiter. Typischer Fall:
Sets in **Mixxx** vorbereiten, auf einen USB-Stick schreiben und auf dem Rechner eines Freundes in
**Traktor Pro 4** importieren. Dieselbe Bibliothek lässt sich auch auf einen Stick für
CDJ/XDJ-Player, Engine-DJ-Player oder Serato schreiben.

> Die Screenshots stammen aus dem Demo-Modus der App, mit einer erfundenen Bibliothek.
> Neu aufnehmen: [`scripts/screenshots.mjs`](../scripts/screenshots.mjs).

**Inhalt**

1. [Grundsätze: Was OpenCrate mit deinen Dateien macht](#1-grundsätze)
2. [Installation und Start](#2-installation-und-start)
3. [Die Oberfläche](#3-die-oberfläche)
4. [Bibliothek importieren, auch aus einem Musikordner](#4-bibliothek-importieren)
5. [Tracks finden: Suche, Filter, Spalten](#5-tracks-finden)
6. [Playlists, Crates und Ordner](#6-playlists-crates-und-ordner)
7. [Track-Panel: Abspielen, Cues, Loops, Beatgrid](#7-track-panel)
8. [Metadaten, Cover und Tags online ergänzen](#8-metadaten-und-cover)
9. [Analyse: BPM, Beatgrid, Tonart, Wellenform](#9-analyse)
10. [Werkzeuge: fehlende Dateien, Duplikate, Auto-Cues, Qualität, Backups](#10-werkzeuge)
11. [Rückgängig und Wiederholen](#11-rückgängig-und-wiederholen)
12. [Export für andere DJ-Programme und Player](#12-export)
13. [Einstellungen und Tastenkürzel](#13-einstellungen-und-tastenkürzel)
14. [Kommandozeile](#14-kommandozeile)
15. [Probleme und Lösungen](#15-probleme-und-lösungen)

---

## 1. Grundsätze

- **Fremde Bibliotheken bleiben unberührt.** Beim Import liest OpenCrate nur:
  - Die Mixxx-Datenbank liest es aus einer temporären Kopie.
  - Traktor-NML und Rekordbox-XML liest es direkt, schreibt aber nie hinein.
- **Audiodateien bleiben unverändert.** Zwei Ausnahmen, beide nur auf ausdrücklichen Wunsch:
  - Der Serato-Export schreibt Cues standardmäßig nur in die Kopien auf dem Stick, in deine
    Originale nur, wenn du das einschaltest.
  - **Tags in die Dateien schreiben** (Rechtsklick auf Tracks) überträgt Titel, Artist, Album,
    Genre, Kommentar, Jahr, Track-Nr., BPM und Tonart in die markierten Dateien – erst nach einer
    Rückfrage, die zeigt, was sich ändert.
- **Exporte überschreiben nur eigene Exporte.**
  - Einen rekordbox-, Engine- oder Serato-Ordner, den OpenCrate nicht selbst angelegt hat, rührt
    es nicht an.
  - Ein früherer OpenCrate-Export wird ersetzt. Beim Kopieren der Audiodateien werden nur neue und
    geänderte Dateien kopiert.
- **Eigene Bibliothek:** Alles, was du in OpenCrate machst, steht in einer eigenen Datenbank:

  | System | Pfad |
  |---|---|
  | Linux | `~/.local/share/OpenCrate/library.sqlite` |
  | macOS | `~/Library/Application Support/OpenCrate/library.sqlite` |
  | Windows | `%APPDATA%\OpenCrate\library.sqlite` |

  OpenCrate sichert sie selbst (siehe [Backups](#backups)); von Hand kopierst du sie, während
  OpenCrate geschlossen ist. Eine andere Bibliothek
  wählst du mit der Umgebungsvariable `OPENCRATE_LIBRARY`, z. B. für eine Test-Bibliothek.

## 2. Installation und Start

- **Fertige Pakete:** Für jede Version gibt es auf der
  [Release-Seite](https://github.com/TimUx/opencrate/releases) Installer:

  | System | Paket |
  |---|---|
  | Windows | `.exe` oder `.msi` |
  | macOS | `.dmg`, läuft auf Intel und Apple Silicon |
  | Linux | AppImage oder `.deb` |

  Dazu kommt jeweils das Kommandozeilen-Programm `opencrate`.
- **Erster Start:** Die Pakete sind noch nicht signiert. Den ersten Start musst du deshalb einmal
  bestätigen:
  - Windows: „Weitere Informationen → Trotzdem ausführen“.
  - macOS: Rechtsklick auf die App → „Öffnen“.
- **Aus dem Quellcode** (Entwickler):
  - `./dev.sh cargo tauri dev` startet die App im Docker-Entwicklungscontainer.
  - `./dev.sh bash -c "cd ui && npm run dev"` startet nur die Oberfläche mit Demodaten unter
    http://localhost:1420.

## 3. Die Oberfläche

![Hauptfenster mit geladenem Track](images/01-uebersicht.png)

| Bereich | Inhalt |
|---|---|
| **Links: Seitenleiste** | Die ganze **Sammlung**, darunter der Baum aus Ordnern, Playlists und Crates. Unten die Ansichten Import, Export, Analyse, Einstellungen und die Sprache (DE/EN). |
| **Mitte: Track-Tabelle** | Die Tracks der gewählten Liste, mit Suche und Filtern darüber. |
| **Unten: Track-Panel** | Der angeklickte Track: Wellenform, Wiedergabe, 8 Hot-Cue-Pads, Cue-Liste, Beatgrid-Werkzeuge. |
| **Rechts: Metadaten** | Öffnet sich mit **Strg + I** oder „Metadaten“ rechts unten. |
| **Statusleiste** | Anzahl Tracks, analysierte Tracks, Hot-Cues und Listen; fehlende Dateien; die Pfeile **↶ ↷** für Rückgängig/Wiederholen; die Hardware für die Analyse. |

## 4. Bibliothek importieren

![Import aus Mixxx mit Vorschau](images/07-import.png)

1. In der Seitenleiste **Import** wählen.
2. Die Quelle wählen:

   | Quelle | Datei |
   |---|---|
   | **Musikordner** | Ein Ordner mit Audio-Dateien, auch ohne DJ-Programm (siehe unten). |
   | **Mixxx** | `mixxxdb.sqlite`. Den Standardpfad trägt OpenCrate selbst ein. Mixxx vorher beenden, damit alle Änderungen gespeichert sind. |
   | **Traktor** | `collection.nml` aus dem Traktor-Ordner, oder eine exportierte Playlist-NML. |
   | **Rekordbox XML** | In rekordbox: Datei → „Bibliothek exportieren“ → „Im xml-Format exportieren“. |
   | **M3U / M3U8** | Eine Playlist-Datei. |

3. **Datei lesen** zeigt eine Vorschau, ohne etwas zu ändern:
   - wie viele Tracks, Listen und Hot-Cues gefunden wurden;
   - wie viele Dateien fehlen;
   - Warnungen, z. B. zu unbekannten Werten.
4. Optionen:
   - **Listen in Ordner ablegen:** Die importierten Playlists landen in einem eigenen Ordner, z. B.
     „Mixxx“.
   - **Cues und Grids ersetzen:** Bei Tracks, die schon in der Sammlung sind, werden Cues und
     Beatgrid durch die importierten ersetzt. Sonst bleiben die vorhandenen Werte.
5. **Importieren** übernimmt alles in einem Schritt.

**Erneut importieren** ist unproblematisch:
- Tracks werden über ihre Herkunft und ihren Dateipfad wiedererkannt und aktualisiert, nicht doppelt
  angelegt.
- Listen mit demselben Namen werden aktualisiert.
- Tracks mit **BPM-Sperre** behalten ihr Beatgrid.

### Musikordner importieren

Ohne DJ-Programm geht es direkt von den Audio-Dateien aus:

![Import eines Musikordners mit Vorschau](images/07-musikordner.png)

1. Unter **Import** die Karte **Musikordner** wählen und mit **Durchsuchen …** den Ordner
   auswählen. Unterordner werden mitgelesen; versteckte Ordner (`.name`) nicht.
2. Gelesen werden MP3, FLAC, WAV, AIFF, M4A/AAC/ALAC und OGG. Titel, Interpret, Album, Genre,
   Kommentar, Jahr, Tracknummer, BPM und Tonart kommen aus den Tags. Fehlt der Titel, nimmt
   OpenCrate den Dateinamen; „Interpret - Titel.mp3“ wird dabei aufgeteilt.
3. **Listen** legt fest, was aus den Ordnern wird:

   | Option | Ergebnis |
   |---|---|
   | **Crate pro Ordner** | Die Ordnerstruktur wird übernommen: Jeder Ordner mit Musik wird zu einer Crate, Ordner mit Unterordnern zu Ordnern. |
   | **Eine Crate** | Eine Crate mit dem Namen des Ordners und allen Tracks. |
   | **Nur Tracks** | Die Tracks landen nur in der Sammlung. |

4. **Ordner lesen** zeigt die Vorschau, **Importieren** übernimmt alles.
5. Danach führt **Neue Tracks analysieren** direkt zur [Analyse](#9-analyse): BPM, Beatgrid, Tonart
   und Wellenform. Anschließend Cues im [Track-Panel](#7-track-panel) setzen, Playlists anlegen und
   [exportieren](#12-export).

Die Audio-Dateien selbst ändert OpenCrate dabei nicht. Wer neue Musik in den Ordner legt, importiert
ihn einfach noch einmal: Vorhandene Tracks werden erkannt, nur neue kommen hinzu, und die Crates
werden an den Ordnerinhalt angepasst.

## 5. Tracks finden

Über der Tabelle:

| Werkzeug | Funktion |
|---|---|
| **Suche** (Strg + F) | Durchsucht Titel, Artist, Album, Genre, Kommentar und Dateipfad. Mehrere Wörter müssen alle vorkommen. |
| **BPM min / max** | Tempobereich. |
| **Tonart** | Nur Tracks in dieser Tonart. Mit **Harmonisch** auch die passenden Nachbartonarten (± 1 im Quintenzirkel, Dur/Moll-Parallele). |
| **Passend** | Setzt die Filter auf den geladenen Track: harmonisch passende Tonarten, BPM ± 6 %. |
| **Filter zurücksetzen** | Erscheint, sobald ein Filter aktiv ist. |

**Sortieren:**
- Klick auf eine Spaltenüberschrift sortiert, ein zweiter Klick dreht die Reihenfolge um, ein
  dritter Klick hebt die Sortierung auf.
- In einer Playlist zeigt **#** die Position in der Playlist.

**Auswählen:**

| Eingabe | Wirkung |
|---|---|
| Klick | Wählt einen Track und lädt ihn ins Panel |
| Umschalt-Klick | Wählt einen Bereich |
| Strg-Klick | Wählt einzelne Tracks dazu |
| Strg + A | Wählt alle |
| ↑ / ↓ | Wechselt den Track |
| Enter oder Doppelklick | Spielt den Track ab |

Ein **Rechtsklick** auf Tracks öffnet ein Menü mit diesen Punkten:
- Abspielen, Metadaten bearbeiten;
- Analysieren, neu analysieren;
- zu einer Liste hinzufügen, aus dieser Liste entfernen;
- aus der Sammlung entfernen. Die Audiodatei bleibt dabei erhalten.

### Spalten

![Spaltenmenü der Tabelle](images/04-spalten.png)

- **Ein- und ausblenden:** Rechtsklick auf die Überschriften. Zur Auswahl stehen #, Cover, Farbe,
  Titel, Artist, Album, Genre, BPM, Tonart, Länge, Bewertung, Jahr, Hinzugefügt und Status.
- **Breite ändern:** Den rechten Rand einer Überschrift ziehen. Ein Doppelklick auf den Rand setzt
  diese Spalte zurück; „Spaltenbreiten zurücksetzen“ im Rechtsklick-Menü setzt alle zurück.
- **Breite Tabelle:** Ist sie breiter als das Fenster, lässt sie sich seitlich scrollen.
- **Speichern:** Spaltenauswahl und Breiten bleiben gespeichert.
- **Bewertung:** Klick auf einen Stern setzt sie, ein zweiter Klick auf denselben Stern löscht sie.
- **Status:**

  | Zeichen | Bedeutung |
  |---|---|
  | ● | Analysiert |
  | ○ | Noch nicht analysiert |
  | ⚠ | Datei nicht gefunden |

## 6. Playlists, Crates und Ordner

![Playlist mit Kontextmenü im Baum](images/05-playlists.png)

**Die drei Arten:**

| Art | Eigenschaften |
|---|---|
| **Playlist** (≡) | Feste Reihenfolge, ein Track darf mehrfach vorkommen. Für Sets. |
| **Crate** (▣) | Jeder Track nur einmal, ohne Reihenfolge. Zum Sortieren nach Stil, Stimmung usw. |
| **Ordner** (▸) | Enthält Playlists, Crates und weitere Ordner. Ein Klick zeigt alle Tracks der Listen darin. |

**Bedienung:**

| Aktion | So geht's |
|---|---|
| Anlegen | **＋** neben „Playlists & Crates“, oder Rechtsklick → Neue Playlist / Crate / Ordner. Im Kontextmenü eines Ordners entsteht die neue Liste darin. |
| Umbenennen | Doppelklick, **F2** oder Rechtsklick → Umbenennen |
| Verschieben | Listen und Ordner im Baum ziehen und ablegen |
| Tracks hinzufügen | Tracks aus der Tabelle auf eine Liste im Baum ziehen, oder Rechtsklick → „Hinzufügen zu …“ |
| Reihenfolge ändern | In einer Playlist die Zeilen ziehen; das geht nur, solange die Tabelle nicht sortiert ist |
| Tracks entfernen | Auswählen und **Entf**. Die Tracks bleiben in der Sammlung. |
| Löschen | Rechtsklick → Löschen. Löscht die Liste mit allem darin, die Tracks bleiben in der Sammlung. Lässt sich rückgängig machen. |
| Exportieren | Rechtsklick → Exportieren … öffnet den Export mit dieser Liste |

### Smart-Playlists

![Regeln einer Smart-Playlist](images/15-smart-playlist.png)

Eine Smart-Playlist (✦) füllt sich selbst nach Regeln, z. B. „Genre enthält House, BPM 120–126,
mindestens drei Sterne“. Rechtsklick im Baum → **Neue Smart-Playlist …**

- **Regeln:** Text (Genre, Artist, Titel, Album, Kommentar, Dateipfad: enthält / enthält nicht /
  ist / ist nicht), BPM, Tonart (eine oder mehrere), Bewertung, Jahr, Länge, in den letzten N Tagen
  hinzugefügt, Farbe, in einer anderen Liste (oder nicht), analysiert ja/nein.
- **Alle Regeln** oder **mindestens eine Regel** müssen passen. Ohne Regel passen alle Tracks.
- **Sortieren** nach Artist, Titel, BPM, Tonart (Camelot-Reihenfolge), Bewertung, Jahr,
  Hinzugefügt oder Länge; **höchstens** begrenzt die Anzahl.
- Unten im Dialog steht laufend, wie viele Tracks passen.

Die Liste aktualisiert sich nach jeder Änderung in der Bibliothek, nach Importen und Analysen und
beim Start. Tracks lassen sich nicht von Hand hinzufügen oder entfernen. Beim Export wird sie zu
einer normalen Playlist mit den Tracks von diesem Moment. **In normale Playlist umwandeln** behält
die aktuellen Tracks und macht sie wieder von Hand bearbeitbar.

### Energie und Set-Planer

![Set-Planer: passende nächste Tracks mit Energie-Spalte](images/16-set-planer.png)

**Energie** (Spalte „Energie“) ist eine Zahl von 1 (ruhig) bis 10 (Peak-Time).
- Die Analyse schätzt sie aus der Wellenform und dem Tempo: Lautheit der Hauptteile, wie viel des
  Tracks vollen Bass hat, Helligkeit und BPM. Das ist eine Faustregel, kein Urteil – passe die Zahl
  im Metadaten-Editor an, wenn sie nicht stimmt.
- Eigene Werte bleiben bei einer normalen Analyse erhalten. Rechtsklick → **Energie schätzen**
  schätzt neu und überschreibt.
- Energie gibt es auch als Regel und Sortierung in Smart-Playlists.

Der **Set-Planer** schlägt vor, was nach dem geladenen Track passt:
1. Track laden und in der Werkzeugleiste **Nächster Track** klicken.
2. Die Tabelle zeigt die besten 50 Vorschläge, der beste zuerst. Bewertet werden Tonart
   (gleich, ±1 auf dem Camelot-Rad oder parallel passen am besten), Tempo (höchstens 8 % Abstand,
   halbes und doppeltes Tempo zählen) und die gewünschte Energie: **↗** steigern, **↔** halten,
   **↘** senken.
3. Lädst du einen Vorschlag, plant der Planer gleich den nächsten Schritt. Der vorige Track gilt
   dann als gespielt und kommt nicht wieder.
4. Ist beim Start eine Playlist offen, gelten ihre Tracks als gespielt. So füllst du ein Set:
   Vorschlag auf die Playlist ziehen, laden, weiter.

**Planer schließen** zeigt wieder die Liste.

## 7. Track-Panel

![Track-Panel](images/02-track-panel.png)

**Kopfzeile:**
- Wiedergabe-Knopf (Leertaste) und Cover.
- Titel und Artist.
- Position und Länge, BPM und Tonart.
- Zeigt das Panel **„kein Ton“**, lässt sich die Datei hier nicht abspielen, z. B. weil sie fehlt.
  Cues und Grid lassen sich trotzdem bearbeiten.

**Wellenform:**
- Oben die Detailansicht mit Beatgrid. Lange Linien sind die Taktanfänge (Downbeats), farbige Linien
  die Cues.
  - Ziehen spult vor und zurück.
  - Das Mausrad zoomt.
- Darunter die Übersicht über den ganzen Track; ein Klick springt an die Stelle.
- Die Farben zeigen Bässe, Mitten und Höhen.

**Hot-Cues (Pads A–H):**
- Klick auf ein **leeres Pad** (oder Taste **1–8**) setzt einen Hot-Cue an der Abspielposition.
- Klick auf ein **belegtes Pad** springt dorthin und spielt ab.
- **Rechtsklick** auf ein Pad: umbenennen, an die aktuelle Position verschieben, Farbe wählen,
  löschen.
- **Umschalt + 1–8** löscht einen Hot-Cue.

**Weitere Cues** (Zeile unter den Pads):

| Knopf | Wirkung |
|---|---|
| **Lade-Cue** | Hier startet der Track beim Laden. |
| **+ Memory** (Taste **M**) | Ein Merkpunkt ohne Pad. |
| **Länge + Loop** | Ein gespeicherter Loop über 1–32 Beats ab der Abspielposition. |
| **Auf Beat einrasten** | Neue Cues landen auf dem nächsten Beat des Grids. |

Rechts stehen alle Cues als Liste:
- Klick auf die Zeit springt hin.
- Doppelklick auf den Namen benennt den Cue um.
- **×** löscht ihn.

**Beatgrid** (unterste Zeile):

| Knopf | Wirkung |
|---|---|
| 🔓 / 🔒 | **BPM-Sperre**. Gesperrte Tracks ändert weder die Analyse noch ein Import; die Grid-Knöpfe sind dann aus. |
| BPM-Feld, **½**, **×2** | Tempo setzen, halbieren, verdoppeln |
| **« ‹ › »** | Grid um −10 / −1 / +1 / +10 ms verschieben |
| **1 hier** | Legt den ersten Schlag eines Takts auf die Abspielposition (Downbeat korrigieren) |
| **TAP** | Im Takt mitklicken. Ab vier Klicks erscheint das getippte Tempo und „Übernehmen“. |

Mehrere Grid-Klicks kurz hintereinander zählen beim Rückgängigmachen als ein Schritt.

## 8. Metadaten und Cover

![Metadaten-Editor mit Cover](images/03-metadaten.png)

**Öffnen:** Strg + I, „Metadaten“ in der Statusleiste oder Rechtsklick → „Metadaten bearbeiten“.

**Bearbeiten:**
- Felder: Titel, Artist, Album, Genre, Jahr, Track-Nummer, BPM, Tonart, BPM-Sperre, Bewertung,
  Farbe und Kommentar.
- Speichern: Jede Änderung wird gespeichert, sobald du das Feld verlässt.
- Was davon nicht berührt wird:
  - Die Audiodatei bleibt unverändert.
  - Die Werte gehen erst beim Export in die anderen Programme.

Unten stehen Dateipfad, Länge, Format und das Datum der Analyse.

**Mehrere Tracks auf einmal:** Markierst du mehrere Tracks (Strg- oder Umschalt-Klick), zeigt der
Editor Artist, Album, Genre, Jahr, Bewertung, Farbe und Kommentar. Felder, in denen die Tracks
verschiedene Werte haben, stehen auf „(verschiedene)“. Eine Änderung gilt für alle markierten Tracks
und lässt sich in einem Schritt rückgängig machen. Beim Genre schlägt das Feld die Genres aus der
Bibliothek vor.

**Cover:**
- **Woher:** OpenCrate zeigt das im Track eingebettete Cover. Fehlt es, nimmt es ein Bild im selben
  Ordner (`cover.jpg`, `folder.jpg`, `front.jpg`, `album.jpg`, auch `.png`).
- **Wo angezeigt:** im Track-Panel, im Metadaten-Editor und in der Tabellenspalte „Cover“.
- **Beim Export:** Der CDJ-Stick bekommt die Cover automatisch mit.
- **Speicherung:** Cover werden nur gelesen, nicht in der Bibliothek gespeichert.
- **Fehlende Cover laden:** Unter **Tags ergänzen → Fehlende Cover** holt OpenCrate für Tracks ohne
  Cover das Albumcover aus dem [Cover Art Archive](https://coverartarchive.org). Der Track wird wie
  bei den Tags über MusicBrainz gesucht; ein Cover gibt es nur bei einem sicheren Treffer (ab 90 %).
  Die Bilder liegen im Ordner `covers` neben der Bibliothek, Audiodateien und Musikordner bleiben
  unverändert. Eingebettete Cover und Bilder im Ordner haben immer Vorrang.

### Tags online ergänzen

![Vorschläge aus MusicBrainz mit Auswahl pro Feld](images/11-tags.png)

Fehlende Angaben holt OpenCrate aus [MusicBrainz](https://musicbrainz.org), der freien
Musik-Datenbank. Tracks ohne brauchbare Tags (z. B. „track01.mp3“) erkennt
[AcoustID](https://acoustid.org) an ihrem Klang.

1. In der Seitenleiste **Tags ergänzen** wählen, oder im Kontextmenü der Tabelle
   **Tags online ergänzen**.
2. Die Tracks wählen: **Unvollständig** (ohne Interpret, Album, Genre oder Jahr), **Alle**, die
   aktuelle Liste oder die Auswahl.
3. **Nachschlagen** fragt die Dienste ab. MusicBrainz erlaubt eine Anfrage pro Sekunde; 100 Tracks
   dauern daher einige Minuten. **Abbrechen** ist jederzeit möglich.
4. Zu jedem gefundenen Track zeigt OpenCrate die Änderungen Feld für Feld: alter Wert → neuer Wert.
   - Vorausgewählt sind nur **leere Felder** – und Titel/Interpret, wenn sie bloß aus dem Dateinamen
     stammen und der Track am Klang erkannt wurde.
   - Bei mehreren Treffern lässt sich der passende im Auswahlfeld wählen. Originale
     Veröffentlichungen stehen vor Compilations und DJ-Mixen.
   - Bei **unsicheren Treffern** (unter 80 %) ist nichts vorausgewählt.
5. **Änderungen übernehmen** speichert die Häkchen in einem Schritt; **Strg+Z** nimmt alles zurück.

Gut zu wissen:
- Die Werte landen **nur in der OpenCrate-Bibliothek**, nicht in den Audio-Dateien. Beim Export
  gehen sie mit in die Zielprogramme.
- Für die Suche werden Interpret und Titel bzw. ein akustischer Fingerabdruck an MusicBrainz und
  AcoustID geschickt, sonst nichts.
- BPM und Tonart kommen weiterhin aus der eigenen [Analyse](#9-analyse).
- Promos, White Labels und Edits fehlen oft in MusicBrainz und werden dann nicht gefunden.
- **AcoustID-Schlüssel:** Das Erkennen am Klang braucht einen eigenen, kostenlosen Schlüssel. Dazu
  einmal unter [acoustid.org/new-application](https://acoustid.org/new-application) anmelden, eine
  Anwendung (z. B. „OpenCrate“) anlegen und den angezeigten Schlüssel unter **Einstellungen →
  AcoustID-Schlüssel** eintragen. Ohne Schlüssel findet OpenCrate nur Tracks, deren Interpret und
  Titel bekannt sind. Auf der Kommandozeile: `--acoustid-key` oder die Umgebungsvariable
  `OPENCRATE_ACOUSTID_KEY`.

## 9. Analyse

![Analyse-Ansicht](images/09-analyse.png)

**Was die Analyse bestimmt:**
- Tempo (BPM) und Beatgrid mit erstem Schlag.
- Tonart.
- Drei-Band-Wellenform.

**Auswahl:**
- **Noch nicht analysiert.**
- **Alle** Tracks.
- Die **gewählte Liste**.
- Über das Rechtsklick-Menü der Tabelle auch genau die markierten Tracks.

**Schon vorhandene Werte:**
- Ohne **„Vorhandene BPM, Grids und Tonarten überschreiben“** bleiben BPM, Grid und Tonart, die schon gesetzt sind
  (z. B. aus Mixxx).
- Gesperrte Tracks werden nie verändert.

**Einstellungen dazu:**
- Den Tempobereich (Standard 85–175 BPM) legst du in den Einstellungen fest. Für Drum & Bass passt
  z. B. 120–180.
- Die Analyse läuft auf allen Prozessorkernen und lässt sich abbrechen.
- Nach einer Analyse lassen sich frühere Bearbeitungen nicht mehr rückgängig machen.

## 10. Werkzeuge

Unter **Werkzeuge** in der Seitenleiste liegen Aufräum-Funktionen für die Bibliothek. Alle
Änderungen daraus lassen sich mit **Strg+Z** rückgängig machen.

### Fehlende Dateien wiederfinden

Steht in der Statusleiste **„… Dateien fehlen“**, öffnet ein Klick darauf diesen Reiter.

1. **Alle Dateien prüfen** schaut nach, welche Dateien noch an ihrem Platz liegen.
2. Wähle den Ordner, in dem die Musik jetzt liegt, und klicke **Fehlende Dateien suchen**.
3. OpenCrate schlägt für jeden gefundenen Track einen neuen Pfad vor. Gesucht wird nach gleichem
   Namen und gleicher Größe, nach gleichem Namen, nach gleicher Größe oder nach Interpret und Titel
   im Dateinamen bei gleicher Länge. Die beiden letzten sind grau markiert: kurz prüfen.
4. Passt der Vorschlag nicht, wähle eine der Alternativen aus der Liste oder nimm den Haken weg.
5. **… Pfade übernehmen** ändert nur die Pfade. Cues, Beatgrids und Listen bleiben am Track.

### Duplikate zusammenführen

![Gefundene Duplikate mit Auswahl des Tracks, der bleibt](images/12-duplikate.png)

**Duplikate suchen** findet Songs, die zweimal in der Bibliothek sind:
- gleicher Interpret, Titel und Länge (höchstens zwei Sekunden Unterschied). Groß- und
  Kleinschreibung und Satzzeichen zählen nicht. Verschiedene Mixe eines Songs sind verschieden lang
  und bleiben getrennt.
- dieselbe Datei in zwei Ordnern (gleicher Name, gleiche Größe).

Pro Gruppe ist der Track vorgewählt, in dem am meisten Arbeit steckt: Datei vorhanden, die meisten
Cues, analysiert, beste Wertung, höchste Bitrate. Mit dem Kreis davor wählst du einen anderen.

**Zusammenführen** behält diesen Track und entfernt die anderen aus der Bibliothek:
- Playlists und Crates zeigen danach auf den behaltenen Track.
- Leere Felder (Album, Genre, Jahr, Tonart, Farbe …) werden aus den Kopien gefüllt, die beste
  Wertung gewinnt.
- Hat der behaltene Track keine Cues, übernimmt er die der Kopie mit den meisten Cues. Beatgrid und
  Wellenform kommen von einer analysierten Kopie gleicher Länge.
- Die Herkunft aus anderen Programmen geht mit, damit ein neuer Import die Kopie nicht wieder anlegt.
- Die Audiodateien selbst bleiben auf der Festplatte.

### Gig-Cues zurückholen

![Neue Cues von einem gespielten Stick](images/14-gig-cues.png)

Beim Auflegen setzt oder verschiebt man Cues oft direkt am Player. Diese Cues stehen dann nur auf
dem Stick. **Gig-Cues** holt sie zurück in die Bibliothek.

1. Steck den gespielten Stick ein und klicke **Stick wählen …**. Wähle das oberste Verzeichnis des
   Sticks. OpenCrate liest rekordbox-Exporte für CDJ/XDJ (`PIONEER/`) und Engine-DJ-Laufwerke
   (`Engine Library/`), egal mit welchem Programm sie geschrieben wurden.
2. OpenCrate sucht zu jedem Track des Sticks den Track in der Bibliothek: zuerst über den
   Dateinamen, sonst über Interpret und Titel. Die Länge muss auf drei Sekunden passen. Treffer
   über den Titel sind markiert, kurz prüfen.
3. Die Liste zeigt pro Track die neuen Cues (**+**) und die Cues, die ersetzt werden (**−**,
   durchgestrichen).
4. **… Cues übernehmen** speichert sie für die angehakten Tracks.

Was dabei passiert:
- Cues, die schon an derselben Stelle in der Bibliothek liegen, bleiben unverändert.
- Liegt auf einem Pad am Stick ein anderer Cue als in der Bibliothek, gewinnt der vom Stick. Hat der
  Player ihm keinen Namen oder keine Farbe gegeben, bleiben Name und Farbe des alten Cues.
- Cues, die auf dem Stick fehlen, bleiben in der Bibliothek. Gelöscht wird nichts.
- Der Stick wird nur gelesen, nie verändert. Vorher legt OpenCrate ein Backup der Bibliothek an.

### Auto-Cues

Rechtsklick auf Tracks → **Auto-Cues setzen** legt Hot-Cues an die Stellen, an denen sich ein Track
ändert:

| Cue | Farbe | Stelle |
| --- | --- | --- |
| Intro | grün | erster Taktanfang |
| Drop, Drop 2 … | rot | der Bass setzt ein |
| Breakdown | blau | der Bass setzt für mindestens acht Takte aus |
| Outro | gelb | der Bass hört endgültig auf; sonst 16 Takte vor Schluss |

- Grundlage sind Beatgrid und Wellenform aus der Analyse. Nicht analysierte Tracks werden
  übersprungen.
- Belegt werden nur freie Pads. Liegt schon ein eigener Hot-Cue innerhalb einer halben Sekunde,
  entfällt der automatische.
- **Auto-Cues setzen, eigene Hot-Cues ersetzen** löscht vorher die eigenen Hot-Cues des Tracks.
- In der Analyse-Ansicht setzt **„Danach Auto-Cues setzen“** sie gleich nach der Analyse.

### Qualität prüfen

![Ergebnis der Qualitätsprüfung](images/13-qualitaet.png)

**Alle Tracks prüfen** (oder **Markierte prüfen**) dekodiert jede Datei vollständig und meldet:

| Meldung | Bedeutung |
| --- | --- |
| vermutlich hochkonvertiert | Die Datei ist FLAC/WAV oder hat 256 kbit/s und mehr, aber über einer Frequenzkante fehlt alles – typisch für eine MP3 mit 128 kbit/s (Kante um 16 kHz), die neu gespeichert wurde |
| übersteuert | mindestens 30 Stellen pro Minute, an denen das Signal am Anschlag hängt |
| abgeschnitten | die Datei ist mehr als drei Sekunden kürzer als ihr Kopf angibt |
| defekte Blöcke / Lesen bricht ab | Teile der Datei lassen sich nicht dekodieren |
| nicht lesbar | die Datei lässt sich gar nicht öffnen |

Die Prüfung dauert etwa so lange wie eine Analyse und verändert nichts. **Als Crate anlegen** legt
die auffälligen Tracks in eine neue Crate, damit du sie in Ruhe durchgehen kannst. Alte Aufnahmen
ohne Höhen sehen aus wie hochkonvertierte Dateien; im Zweifel mit einem Spektrogramm gegenprüfen.

### Tags in die Dateien schreiben

Was du in OpenCrate an Metadaten pflegst, steht zunächst nur in der Bibliothek. Sollen andere
Programme (Player, Musikverwaltung, ein DJ-Programm ohne Import) die Werte sehen, markierst du die
Tracks und wählst im Rechtsklick-Menü **Tags in die Dateien schreiben**.

- Die Rückfrage zeigt, wie viele Dateien sich ändern und welche Felder.
- Geschrieben werden nur Felder, die in der Bibliothek gefüllt sind und von der Datei abweichen.
  Ein leeres Feld lässt die Datei unverändert.
- Alles andere im Tag bleibt erhalten, z. B. Cover und Cue-Daten anderer Programme. Ein
  ID3v2.3-Tag bleibt ID3v2.3. Die Tonart wird klassisch geschrieben (`Am`, `F#`).
- Unterstützt: MP3, AIFF, WAV, FLAC, M4A/AAC/ALAC.
- Die Bibliothek wird vorher gesichert, **die Audiodateien nicht**. Das lässt sich nicht mit
  Strg+Z rückgängig machen.

### Backups

OpenCrate sichert die Bibliothek selbst:
- einmal am Tag beim Start,
- bevor eine neue OpenCrate-Version die Bibliothek umstellt (die alte Version kann dieses Backup
  weiter öffnen),
- vor jedem Import,
- vor dem Zusammenführen von Duplikaten,
- vor einer Analyse mit **„Vorhandene BPM, Grids und Tonarten überschreiben“**.

Die zehn neuesten automatischen Backups bleiben, ältere werden gelöscht. Mit **Jetzt sichern**
legst du ein eigenes Backup an; das bleibt, bis du es löschst.

**Wiederherstellen** setzt die ganze Bibliothek auf den Stand des Backups zurück. Der jetzige Stand
wird vorher gesichert, du kannst also zurück. Die Backups liegen im Ordner `backups` neben der
Bibliothek. Deine Audiodateien sind darin nicht enthalten, nur die Bibliothek.

## 11. Rückgängig und Wiederholen

![Statusleiste mit Rückgängig-Meldung](images/06-rueckgaengig.png)

**Was sich zurücknehmen lässt:**
- Metadaten und Bewertung.
- Cues und Loops, Beatgrid und BPM.
- Anlegen, Umbenennen, Verschieben und Löschen von Listen und Ordnern.
- Hinzufügen und Entfernen von Tracks.
- Das Entfernen von Tracks aus der Sammlung, samt ihrer Cues, Grids und Listeneinträge.

**So geht's:**

| Aktion | Eingabe |
|---|---|
| Rückgängig | **Strg + Z** oder **↶** in der Statusleiste |
| Wiederholen | **Strg + Umschalt + Z**, **Strg + Y** oder **↷** |

Fährst du mit der Maus über die Pfeile, steht dort, was zurückgenommen würde. Eine Meldung
bestätigt jeden Schritt.

**Gut zu wissen:**
- Die letzten 100 Schritte werden gemerkt, bis zum Schließen der App.
- In Textfeldern wirkt Strg + Z wie gewohnt auf den Text.
- **Import und Analyse sind nicht umkehrbar.** Danach beginnt der Verlauf neu.

## 12. Export

![Export für Traktor auf einen USB-Stick](images/08-export.png)

**Profile:** Einen Export, den du öfter brauchst, speicherst du oben unter einem Namen (z. B. „Stick
für Traktor bei Max“) mit **Als Profil speichern**. Gespeichert werden Format, Zielordner, System,
Laufwerk, Listen und alle anderen Einstellungen. Ein Klick auf den Namen lädt sie, **▶** lädt und
exportiert sofort, **✕** löscht das Profil.

1. **Format wählen:**

   | Format | Für | Was geschrieben wird |
   |---|---|---|
   | **Traktor** | Traktor Pro 4 | `OpenCrate/traktor.nml` |
   | **Rekordbox XML** | rekordbox 6/7 | `OpenCrate/rekordbox.xml` |
   | **M3U8** | fast jedes Programm | eine Playlist-Datei pro Liste |
   | **Mixxx** | Mixxx | eigenes Mixxx-Profil mit neuer Datenbank |
   | **Rekordbox USB (CDJ)** | Pioneer/AlphaTheta CDJ/XDJ | `PIONEER/` und `Contents/`; der Stick wird direkt am Player gelesen |
   | **Serato DJ** | Serato DJ | `_Serato_/` mit Crates; Cues und Grid in den Audiodateien |
   | **Engine DJ** | Denon/Numark-Player, Engine DJ Desktop | `Engine Library/Database2/m.db` |

2. **Was:** die ganze Sammlung oder ausgewählte Listen und Ordner.
   - Optional kommt alles in einen gemeinsamen Ordner im Zielprogramm.
3. **Wohin:** Zielordner auf diesem Rechner, z. B. der eingehängte USB-Stick.
   - Für Traktor, Rekordbox XML und M3U8 zusätzlich das System des **Zielrechners**: unter Windows
     dessen Laufwerksbuchstaben (z. B. `E:`), unter macOS den Namen des Sticks. Damit stehen in der
     Datei die Pfade, unter denen das Zielprogramm die Musik findet.
   - Für CDJ, Serato und Engine die **Wurzel des Sticks**. Bei Engine dazu die Engine-Version der
     Player, denn ältere Firmware liest keine neueren Datenbanken.
4. Optionen:

   | Option | Wirkung |
   |---|---|
   | **Audiodateien kopieren** | Legt die Musik unter `Music/` auf den Stick: nach Artist, nach Playlist oder flach. Beim nächsten Export werden nur neue und geänderte Dateien kopiert. |
   | **Analysis Lock** (Traktor) / **Beatgrid sperren** (Serato, Engine) | Das Zielprogramm behält Beatgrid und BPM, statt neu zu analysieren. |
   | **MP3-Cue-Versatz** | Nur nötig, wenn das Zielprogramm alle MP3-Cues um denselben Betrag verschoben zeigt. |
   | **In die Originale schreiben** (nur Serato, ohne Kopieren) | Schreibt Cues in deine Original-Dateien. Mit Vorsicht verwenden. |

5. **Prüfen:** Die Vorschau zeigt Tracks, Listen, Hot-Cues, zu kopierende Dateien und Warnungen,
   z. B. fehlende Dateien oder Pfade, die sich nicht umrechnen lassen.
6. **Exportieren.**

Danach steht auf dem Ziel `OpenCrate/LIESMICH.txt` mit der Import-Anleitung für das Zielprogramm.

**Traktor auf einem anderen Rechner:**
1. Stick einstecken.
2. In Traktor: Datei → „Import Another Collection“ → `E:\OpenCrate\traktor.nml`.

Mehrere Formate passen auf denselben Stick. Serato dann zuletzt exportieren: Ein späterer Export mit
Kopieren ersetzt die kopierten Dateien und damit die Serato-Daten darin. Die Prüfliste für echte
Player steht in [HARDWARE_TEST.md](HARDWARE_TEST.md), Details zu jedem Format in
[FORMATS.md](FORMATS.md).

## 13. Einstellungen und Tastenkürzel

![Einstellungen](images/10-einstellungen.png)

| Einstellung | Auswahl |
|---|---|
| **Sprache** | Deutsch oder Englisch |
| **Tonart-Schreibweise** | Camelot (8A), Open Key (1m) oder klassisch (Am) |
| **Tempobereich** für die Analyse | Standard 85–175 BPM |
| **Rechen-Backend** | Automatisch, CPU oder GPU. Beide liefern dieselben Ergebnisse; Automatisch wählt das schnellere. |
| **AcoustID-Schlüssel** | Dein eigener Schlüssel für das Erkennen am Klang (siehe [Tags online ergänzen](#tags-online-ergänzen)) |
| **Überwachte Ordner** | Musikordner, deren neue Dateien OpenCrate beim Start und alle 15 Minuten importiert, solange es läuft. Wie beim Musikordner-Import wählst du „Crate pro Ordner“, „Eine Crate“ oder „Nur Tracks“; bestehende Crates wachsen mit dem Ordner mit. Ein nicht angeschlossenes Laufwerk wird übersprungen. **Jetzt prüfen** sucht sofort. |

| Taste | Funktion |
|---|---|
| Leertaste | Abspielen / Pause |
| 1 – 8 | Hot-Cue A–H setzen oder anspringen |
| Umschalt + 1 – 8 | Hot-Cue löschen |
| M | Memory-Cue setzen |
| ← / → | 4 Beats springen (mit Umschalt: 16) |
| ↑ / ↓ | Vorheriger / nächster Track |
| Enter | Ausgewählten Track abspielen |
| Strg + F | Suchen |
| Strg + I | Metadaten-Editor |
| Strg + Z | Rückgängig |
| Strg + Umschalt + Z, Strg + Y | Wiederholen |
| Entf | Aus der Liste entfernen |
| F2 | Liste umbenennen |

Auf dem Mac gilt ⌘ statt Strg.

## 14. Kommandozeile

Das Programm `opencrate` kann dasselbe ohne Oberfläche, z. B. für Skripte. Es nutzt dieselbe
Bibliothek wie die App.

```bash
opencrate info                                   # Überblick über die Bibliothek
opencrate import mixxx --dry-run                 # Vorschau des Mixxx-Imports
opencrate import mixxx
opencrate import folder ~/Musik/Neu              # Musikordner, eine Crate pro Ordner
opencrate import folder ~/Musik/Neu --lists single   # … oder eine Crate (none: nur Tracks)
opencrate analyze --library-tracks               # neue Tracks analysieren
opencrate tags                                   # Vorschläge für unvollständige Tracks
opencrate tags --apply                           # … sichere Treffer (≥ 90 %) übernehmen
opencrate relocate ~/Musik --apply               # fehlende Dateien wiederfinden
opencrate duplicates                             # Duplikate anzeigen; --merge führt zusammen
opencrate gig-cues /media/STICK                  # Cues vom gespielten Stick zeigen; --apply übernimmt
opencrate energy                                 # Energie (1–10) analysierter Tracks schätzen
opencrate next 42 --energy up                    # was passt nach Track 42, mit mehr Energie
opencrate auto-cues                              # Auto-Cues für alle analysierten Tracks
opencrate backup                                 # Backup anlegen; --restore <datei> stellt her
opencrate quality                                # Qualität aller Tracks prüfen; --file <datei>
opencrate covers                                 # fehlende Cover aus dem Cover Art Archive laden
opencrate write-tags 12 13                       # zeigt, was sich in den Dateien ändert; --apply schreibt
opencrate watch ~/Musik/Neu                      # neue Dateien importieren (z. B. per cron)
opencrate export traktor --out /media/ich/STICK --target-os windows --volume E: \
    --copy-files --playlist "Friday Set"
opencrate export rekordbox-usb --out /media/ich/STICK --copy-files --playlist "Friday Set"
opencrate export engine-dj --engine-schema list  # wählbare Engine-Versionen
```

`opencrate <befehl> --help` zeigt alle Optionen.

## 15. Probleme und Lösungen

| Problem | Lösung |
|---|---|
| Mixxx-Import zeigt alte Daten | Mixxx beenden und erneut importieren. Mixxx schreibt manche Änderungen erst beim Beenden. |
| Tracks mit ⚠ / „Dateien fehlen“ | Die Datei liegt nicht mehr am gespeicherten Ort. Erneut aus dem Programm importieren, das den neuen Ort kennt. Beim Export werden fehlende Dateien gemeldet und übersprungen. |
| Traktor meldet Dateien als „Missing“ | Der Laufwerksbuchstabe im Export stimmt nicht mit dem des Sticks am Traktor-Rechner überein. Mit dem richtigen Buchstaben neu exportieren; kopierte Dateien werden nicht noch einmal kopiert. |
| Cues sitzen bei MP3s überall gleich versetzt | Den Versatz in ms schätzen und als **MP3-Cue-Versatz** beim Export eintragen. |
| Analyse ändert einen Track nicht | Der Track hat eine BPM-Sperre (🔒), oder es gibt schon Werte und „überschreiben“ ist aus. |
| Export verweigert den Zielordner | Dort liegt ein rekordbox-, Serato- oder Engine-Ordner, den nicht OpenCrate angelegt hat. Einen anderen oder leeren Stick verwenden. |
| „kein Ton“ im Track-Panel | Die Datei fehlt, oder das System kann das Format nicht abspielen (unter Linux fehlen dann GStreamer-Plugins). Bearbeiten geht trotzdem. |
