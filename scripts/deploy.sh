#!/usr/bin/env bash
# Deploy SIGAP di host: pull, rebuild service yang berubah, tunggu semua sehat.
# WAJIB dipakai setelah `git pull` yang menyentuh backend/ (Dockerfile, src, bundled-graphs)
# — `git pull` saja tidak meng-update image, dan backend lama balas 503 "road graph unavailable".
set -euo pipefail
cd "$(dirname "$0")/.."

before=$(git rev-parse HEAD)
git pull --ff-only

for svc in backend frontend; do
  git diff --quiet "$before" HEAD -- "$svc" || docker compose build "$svc"
done

docker compose up -d --wait
echo "OK: SIGAP $(git rev-parse --short HEAD) jalan & sehat"