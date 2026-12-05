#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Sets the version of the whole project (Cargo workspace, Cargo.lock, ui/package.json).
# The Tauri app takes its version from Cargo.toml. Usage: scripts/set-version.sh 0.2.0
set -euo pipefail
cd "$(dirname "$0")/.."

version="${1:-}"
if [[ ! "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]]; then
  echo "usage: $0 X.Y.Z[-suffix]" >&2
  exit 1
fi

# [workspace.package] version = "…"
sed -i.bak "/^\[workspace.package\]/,/^\[/ s/^version *= *\".*\"/version = \"$version\"/" Cargo.toml
rm -f Cargo.toml.bak
grep -q "^version = \"$version\"" Cargo.toml || { echo "failed to update Cargo.toml" >&2; exit 1; }

# package.json and package-lock.json (no git tag, no install)
(cd ui && npm version "$version" --no-git-tag-version --allow-same-version >/dev/null)

# Refresh the workspace entries in Cargo.lock without touching dependencies.
cargo update --workspace --offline >/dev/null 2>&1 || cargo update --workspace >/dev/null

echo "Version set to $version. Next:"
echo "  git commit -am \"Release v$version\" && git tag -a v$version -m \"OpenCrate $version\" && git push --follow-tags"
