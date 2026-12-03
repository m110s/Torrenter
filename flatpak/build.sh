#!/bin/bash
# Flatpak (GNOME 51): build + bundle torrenter.flatpak; with --install also installs it for the user.
# Usage: ./flatpak/build.sh --install
set -euo pipefail
cd "$(dirname "$0")"

# Rust dependencies for the offline build — only when Cargo.lock changes.
if [[ ! -f cargo-sources.json || ../Cargo.lock -nt cargo-sources.json ]]; then
    python3 flatpak-cargo-generator.py ../Cargo.lock -o cargo-sources.json
fi

flatpak-builder --force-clean --repo=repo builddir io.github.m110s.Torrenter.json
# --runtime-repo: on install, flatpak offers the GNOME runtime from Flathub.
flatpak build-bundle --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo repo torrenter.flatpak io.github.m110s.Torrenter

if [[ "${1:-}" == "--install" ]]; then
    flatpak install -y --user --reinstall torrenter.flatpak
fi
echo "Done: flatpak/torrenter.flatpak"
