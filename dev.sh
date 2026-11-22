#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Run a command inside the OpenCrate dev container (builds/starts it on first use).
#   ./dev.sh                   -> interactive shell
#   ./dev.sh cargo test        -> run a command
#   ./dev.sh --rebuild         -> rebuild the image
#   ./dev.sh --cpu ...         -> start the container without GPU (machines without NVIDIA)
set -euo pipefail
cd "$(dirname "$0")"
export HOST_UID="$(id -u)" HOST_GID="$(id -g)"
COMPOSE=(docker compose -f .devcontainer/compose.yaml)
if [[ "${1:-}" == "--cpu" ]]; then
  COMPOSE+=(-f .devcontainer/compose.cpu.yaml)
  shift
fi
if [[ "${1:-}" == "--rebuild" ]]; then
  "${COMPOSE[@]}" build --pull
  "${COMPOSE[@]}" up -d --force-recreate
  exit 0
fi
if [[ -z "$("${COMPOSE[@]}" ps -q --status running dev 2>/dev/null)" ]]; then
  mkdir -p ui/node_modules
  "${COMPOSE[@]}" up -d --build >&2
  # Fresh named volumes are root-owned; hand them to the container user.
  "${COMPOSE[@]}" exec -T -u root dev \
    chown "$HOST_UID:$HOST_GID" /workspace/ui/node_modules /home/dev/target /usr/local/cargo/registry
fi
TTY=(-T); [[ -t 0 && -t 1 ]] && TTY=()
if [[ $# -eq 0 ]]; then set -- bash; fi
exec "${COMPOSE[@]}" exec "${TTY[@]}" dev "$@"
