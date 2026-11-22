# SPDX-License-Identifier: GPL-3.0-or-later
# OpenCrate development container: Rust + Node + Tauri 2 system libraries + Vulkan (GPU analysis).
FROM rust:1-bookworm

ARG NODE_MAJOR=22
ARG USER_UID=1000
ARG USER_GID=1000

ENV DEBIAN_FRONTEND=noninteractive

# Tauri 2 Linux build dependencies, Vulkan loader/tools for wgpu, audio + misc tooling.
RUN apt-get update && apt-get install -y --no-install-recommends \
        build-essential pkg-config curl wget file git ca-certificates xz-utils \
        libwebkit2gtk-4.1-dev libsoup-3.0-dev libjavascriptcoregtk-4.1-dev \
        libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev libssl-dev libxdo-dev \
        libvulkan1 libvulkan-dev vulkan-tools mesa-vulkan-drivers \
        libasound2-dev libgl1 libegl1 \
        sqlite3 sox \
        dbus-x11 fonts-noto-core \
    && curl -fsSL https://deb.nodesource.com/setup_${NODE_MAJOR}.x | bash - \
    && apt-get install -y --no-install-recommends nodejs \
    && rm -rf /var/lib/apt/lists/*

# The NVIDIA container runtime (NVIDIA_DRIVER_CAPABILITIES=graphics) mounts the driver's Vulkan
# ICD manifest itself; Mesa provides llvmpipe as software fallback.

RUN rustup toolchain install stable --profile minimal -c rustfmt,clippy \
    && rustup default stable \
    && cargo install --locked cargo-deny \
    && cargo install --locked tauri-cli --version "^2" \
    && rm -rf /usr/local/cargo/registry

# Non-root user matching the host UID/GID so files in the bind mount stay owned by the host user.
RUN (getent group ${USER_GID} || groupadd -g ${USER_GID} dev) \
    && useradd -m -u ${USER_UID} -g ${USER_GID} -s /bin/bash dev \
    && mkdir -p /home/dev/target /usr/local/cargo/registry /workspace/ui/node_modules \
    && mkdir -p /tmp/runtime-dev && chmod 700 /tmp/runtime-dev \
    && chown -R ${USER_UID}:${USER_GID} /usr/local/cargo /usr/local/rustup /home/dev /workspace /tmp/runtime-dev

USER dev
ENV CARGO_TARGET_DIR=/home/dev/target \
    XDG_RUNTIME_DIR=/tmp/runtime-dev \
    NVIDIA_DRIVER_CAPABILITIES=all
WORKDIR /workspace
