# Releasing

Releases are built by [`.github/workflows/release.yml`](../.github/workflows/release.yml) with
[tauri-action](https://github.com/tauri-apps/tauri-action) (v1.0.0, pinned by commit).

| Platform | Runner | Files |
|---|---|---|
| Linux | `ubuntu-22.04` (oldest glibc → widest AppImage compatibility) | `.AppImage` (bundles GStreamer for playback), `.deb` |
| Windows | `windows-latest` | NSIS `-setup.exe`, WiX `.msi` |
| macOS | `macos-latest`, `--target universal-apple-darwin` | universal `.dmg` (Apple Silicon + Intel) |
| CLI | same three | `opencrate-cli-<os>-<arch>` archives (macOS: universal via `lipo`), smoke-tested on the runner |

## Steps

1. Update `docs/ROADMAP.md`.
2. Set the version everywhere (Cargo workspace, `Cargo.lock`, `ui/package.json`; the Tauri app
   reads it from Cargo):
   ```bash
   ./dev.sh scripts/set-version.sh 0.2.0
   ```
3. Commit, tag and push:
   ```bash
   git commit -am "Release v0.2.0" && git tag -a v0.2.0 -m "OpenCrate 0.2.0" && git push --follow-tags
   ```
4. The workflow creates a draft release, builds everything, uploads the files and then publishes
   the release. Versions `0.x` and versions with a suffix (`1.0.0-beta.1`) are marked as pre-release.
   The job fails early if the tag does not match the version in `Cargo.toml` or `ui/package.json`.

Test builds without a release: *Actions → Release → Run workflow*. The bundles are then available
as workflow artifacts.

## Not done yet

- **Code signing.** macOS (Developer ID + notarisation) and Windows (Authenticode) need
  certificates as repository secrets. tauri-action picks up `APPLE_CERTIFICATE`,
  `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_ID`, `APPLE_PASSWORD` and
  `APPLE_TEAM_ID` from the environment once they exist. Until then, users have to confirm the
  first start (see `.github/release-notes.md`).
- **Auto-update** (`tauri-plugin-updater` + `uploadUpdaterJson`) needs a signing key pair.
