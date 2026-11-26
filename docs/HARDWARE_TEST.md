# Hardwaretest – Anleitung

Prüft die Exporte in den echten Programmen und auf echten Playern. Alle Befehle laufen **direkt
auf dem Rechner** (nicht im Dev-Container), damit OpenCrate die Musik, die Mixxx-Bibliothek und
den USB-Stick sieht.

Getestet werden die Playlist **„Party“** (3 Tracks) und das Crate **„Rock“** (2 Tracks) aus der
Mixxx-Bibliothek.

## 0. Vorbereitung

1. **Hot-Cues setzen.** Die 5 Tracks haben noch keine Hot-Cues – ohne sie lässt sich der
   wichtigste Punkt nicht prüfen. In Mixxx auf jedem Track 2–3 Hot-Cues setzen, gern an
   deutlichen Stellen (Kick am Taktanfang, Drop), und auf einem Track zusätzlich einen
   gespeicherten Loop. Hot-Cue-Nummern und ungefähre Stelle notieren.
2. **Mixxx beenden** (damit alle Änderungen in `~/.mixxx/mixxxdb.sqlite` stehen).
3. **Programm bauen** (nur nötig, wenn sich der Code geändert hat):

   ```bash
   cd ~/git/OpenCrate
   ./dev.sh bash -c 'cargo build --release -p opencrate-cli && mkdir -p local/bin && cp /home/dev/target/release/opencrate local/bin/'
   ```

4. **Eigene Test-Bibliothek verwenden**, damit nichts anderes angefasst wird:

   ```bash
   cd ~/git/OpenCrate
   export OPENCRATE_LIBRARY=~/opencrate-test/library.sqlite
   mkdir -p ~/opencrate-test
   B=local/bin/opencrate
   ```

5. **USB-Stick**: leer, **FAT32** (alle CDJs) oder exFAT (CDJ-3000 und neuer). Er erscheint z. B.
   unter `/media/$USER/STICK` – unten `STICK` durch den echten Namen ersetzen.

## 1. Import

```bash
$B import mixxx          # liest nur eine Kopie der Mixxx-Datenbank
$B info                  # erwartet: 1 playlists, 1 crates
```

Nach neuen Hot-Cues in Mixxx: Mixxx beenden und `$B import mixxx` erneut ausführen.

## 2. Exporte auf einen Stick

Alle Formate passen gleichzeitig auf einen Stick. **Reihenfolge einhalten – Serato zuletzt:**
Serato schreibt seine Daten in die kopierten Dateien unter `Music/`; ein späterer Traktor- oder
Engine-Export würde diese Dateien erneut kopieren und damit die Serato-Daten entfernen.

```bash
STICK=/media/$USER/STICK
P="--playlist Party --playlist Rock"
$B export traktor       --out $STICK --target-os windows --volume E: --copy-files $P
$B export rekordbox-usb --out $STICK --copy-files $P
$B export engine-dj     --out $STICK --copy-files $P   # ältere Firmware: --engine-schema list
$B export serato        --out $STICK --copy-files $P
```

`--volume E:` muss der Laufwerksbuchstabe sein, den der Stick **am Windows-Rechner mit Traktor**
bekommt. Ist es ein anderer, den Traktor-Export mit dem richtigen Buchstaben wiederholen.

Danach auf dem Stick:

| Ordner | Für |
|---|---|
| `OpenCrate/traktor.nml` | Traktor |
| `Music/` | Audiodateien für Traktor, Engine DJ, Serato |
| `PIONEER/`, `Contents/` | CDJ/XDJ (Datenbank, Analysedaten, Audiodateien) |
| `Engine Library/` | Engine DJ |
| `_Serato_/` | Serato |

`OpenCrate/LIESMICH.txt` beschreibt nur den zuletzt ausgeführten Export (Serato).

Stick vor dem Abziehen sauber auswerfen.

## 3. Mixxx (lokal)

```bash
mkdir -p ~/opencrate-test/mixxx-export
$B export mixxx --out ~/opencrate-test/mixxx-export $P
mixxx --settingsPath ~/opencrate-test/mixxx-export/OpenCrate/Mixxx
```

Startet Mixxx mit einem eigenen Profil; die normale Bibliothek bleibt unberührt.

## 4. Was prüfen

Für jedes Programm:

- [ ] Playlist „Party“ (3 Tracks) und „Rock“ (2 Tracks) sind da, Reihenfolge stimmt.
- [ ] Alle Tracks laden und spielen.
- [ ] Titel, Interpret, BPM und Tonart werden angezeigt.
- [ ] **Hot-Cues** liegen auf den Pads mit derselben Nummer, an derselben Stelle wie in Mixxx.
      Prüfen: Cue anspringen und hören, ob er genau auf dem Transienten (Kick) sitzt; wo
      möglich die angezeigte Position mit Mixxx vergleichen. Abweichung schätzen
      (hörbar versetzt ≈ > 20 ms, sichtbar im gezoomten Waveform ≈ > 5 ms).
- [ ] Gespeicherter Loop ist da und hat die richtige Länge.
- [ ] Beatgrid sitzt auf den Kicks, erster Schlag im Takt (Downbeat) stimmt.
- [ ] Farben der Hot-Cues (wenn in Mixxx gesetzt).

Je Programm zusätzlich:

| Programm | So öffnen | Besonders prüfen |
|---|---|---|
| **Traktor Pro 4** (Windows, Abnahmetest) | Datei → „Import Another Collection“ → `E:\OpenCrate\traktor.nml` | Dateien werden gefunden (kein „Missing“), Hot-Cues ± wenige ms |
| **CDJ/XDJ** | Stick einstecken, Quelle USB | Wellenform (Übersicht + Detail), Memory-Cues, Hot-Cues A–H, BPM, Tonart; Player-Modell und Firmware notieren |
| **Engine DJ** (Player oder Engine DJ Desktop; bei Firmware unter 4.5 `--engine-schema` passend wählen) | Stick einstecken bzw. in Desktop unter „Bibliotheken“ öffnen | Datenbank wird ohne Fehlermeldung geöffnet, Übersichts-Wellenform, Main-Cue |
| **Serato DJ** | Stick anschließen, Serato starten | Stick erscheint links mit den Crates „Party“ und „Rock“, Cues und Loops, Trackfarbe |
| **Mixxx** (Abschnitt 3) | Profil starten | Cues identisch mit dem Original |

**MP3-Versatz:** Weichen die Cues bei MP3s überall um denselben Betrag ab, den Wert notieren –
er lässt sich mit `--mp3-offset-ms` ausgleichen und später als Standard eintragen.

## 5. Rückmeldung

Am einfachsten diese Tabelle ausfüllen (✔ / ✘ / –) und Auffälligkeiten dazuschreiben, gern mit
Foto vom Player-Display:

| | Traktor | CDJ | Engine | Serato | Mixxx |
|---|---|---|---|---|---|
| Playlists da | | | | | |
| Tracks spielen | | | | | |
| BPM / Tonart | | | | | |
| Hot-Cues: Position | | | | | |
| Hot-Cues: Farbe/Name | | | | | |
| Loop | | | | | |
| Beatgrid / Downbeat | | | | | |
| Wellenform | – | | | | |
| Version / Modell | | | | | |

Bei Fehlern hilft die Ausgabe des Exports (Warnungen) und, für CDJ/Engine/Serato, der Inhalt des
Sticks (`PIONEER/`, `Engine Library/`, `_Serato_/`) – den Stick dann nicht neu exportieren,
sondern so mitbringen.
