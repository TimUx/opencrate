# AGENTS.md

OpenCrate is a DJ library manager: import, edit, analyse and export libraries between DJ programs.

## Layout

- `crates/opencrate-core` – data model, SQLite library, importers/exporters, analysis (no GUI code)
- `crates/opencrate-cli` – `opencrate` command line
- `src-tauri` – Tauri 2 desktop app, a thin command layer over the core
- `ui` – Svelte 5 + TypeScript + Vite frontend
- `tests/fixtures` – sample files for the supported formats

## Build and test

These are the checks of `.github/workflows/ci.yml`. `./dev.sh <command>` runs a command in the
Docker dev container, which has the Tauri and Vulkan system libraries.

```bash
mkdir -p ui/dist                  # the Tauri crate needs the directory to compile
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check licenses
cargo run -p opencrate-cli -- gpu-info   # needs a Vulkan driver (CI: Mesa lavapipe)
```

A plain `cargo test` skips the desktop app (`default-members`); use `--workspace`.

```bash
cd ui
npm ci
npm run lint
npm run check
npm run build
```

Releases: see `docs/RELEASING.md`. Pushing a `v*` tag publishes a release.

## Review guidelines

- Data loss comes first. Libraries of other programs are only read. Audio files change only when the
  user explicitly asks for it. Exports never overwrite folders that OpenCrate did not create.
- Released files in `crates/opencrate-core/src/db/migrations/` are never edited; schema changes are
  new migrations.
- Importers, tag readers and players' sticks deliver untrusted input: malformed files must give an
  error, not a panic, an endless loop or a path outside the destination folder.
- Cue, loop and beat grid positions must survive import and export; changes to conversions need a
  test. Format details are in `docs/FORMATS.md`.
- `unsafe` code is denied. New dependencies need a GPL-3.0-compatible licence (`deny.toml`).
- UI texts exist in both `ui/src/i18n/en.json` and `ui/src/i18n/de.json`; user-visible changes update
  `docs/USER_GUIDE.md` and `docs/HANDBUCH.md`.
