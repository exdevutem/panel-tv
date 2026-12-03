#!/usr/bin/env bash
# Recompila el panel e instala/actualiza el servicio systemd en un solo paso.
# Uso: ./scripts/deploy.sh [opciones de install-service, p. ej. --env-file /ruta/.env]
set -euo pipefail

cd "$(dirname "$0")/.."

command -v cargo >/dev/null || { echo "error: cargo no está instalado (https://rustup.rs)" >&2; exit 1; }

echo "▶ Compilando (release)…"
cargo build --release

echo "▶ Instalando servicio…"
if [ "$(id -u)" -eq 0 ]; then
  ./target/release/panel-tv install-service "$@"
else
  sudo ./target/release/panel-tv install-service "$@"
fi
