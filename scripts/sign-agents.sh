#!/usr/bin/env bash
# Signe les deux agents Linux et écrit agent.json, que les serveurs lisent pour se mettre à jour.
#
#   scripts/sign-agents.sh <dossier de sortie>
#
# Demande TAURI_SIGNING_PRIVATE_KEY, MERJA_UPDATE_PUBKEY et MERJA_DOWNLOAD_URL.
set -euo pipefail
cd "$(dirname "$0")/.."
out="$1"
version="$(scripts/version.sh)"
mkdir -p "$out"
for arch in x86_64 aarch64; do
  # Le nom du fichier est signé avec lui : l'agent refuse un binaire d'une autre architecture.
  cp "${MERJA_AGENTS:-dist/agent}/$arch" "$out/merja-agent-$arch"
  apps/desktop/node_modules/.bin/tauri signer sign --app-version "$version" "$out/merja-agent-$arch" >/dev/null
done
node scripts/agent-manifest.mjs --folder "$out" --version "$version" --url "$MERJA_DOWNLOAD_URL"
