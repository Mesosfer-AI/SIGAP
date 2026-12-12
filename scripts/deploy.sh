#!/usr/bin/env bash
# BuildKit memakai cache untuk layer yang tidak berubah, termasuk saat deploy diulang.
set -euo pipefail
cd "$(dirname "$0")/.."

git pull --ff-only

if ! docker compose config --quiet; then
  echo 'Periksa konfigurasi Compose dan file backend/.env.' >&2
  exit 1
fi

docker compose up -d --build --wait
echo "OK: SIGAP $(git rev-parse --short HEAD) jalan & sehat"
