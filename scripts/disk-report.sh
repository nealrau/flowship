#!/bin/sh
# Measures FlowShip's new disk use against the 12 GB budget (docs/disk.md).
# Counts only directories this project created or grew. Pre-existing Node and npm cache are
# reported separately (npm cache growth over its 276 MB baseline is counted).
set -u
kb() { [ -e "$1" ] && du -sk "$1" 2>/dev/null | awk '{print $1}' || echo 0; }
REPO="$(cd "$(dirname "$0")/.." && pwd)"
MODELS="$HOME/Library/Application Support/FlowShip/models"
NPM_BASE_KB=282328
total=0
row() { printf "%-46s %8s MB\n" "$1" "$(( $2 / 1024 ))"; total=$(( total + $2 )); }
row "Rust toolchain (~/.rustup)" "$(kb "$HOME/.rustup")"
row "Cargo home (~/.cargo)" "$(kb "$HOME/.cargo")"
row "cmake via pip (~/Library/Python/3.9)" "$(kb "$HOME/Library/Python/3.9")"
row "pnpm store (~/Library/pnpm)" "$(kb "$HOME/Library/pnpm")"
row "SwiftPM cache (~/Library/Caches/org.swift.swiftpm)" "$(kb "$HOME/Library/Caches/org.swift.swiftpm")"
row "Repo: node_modules (all)" "$(find "$REPO" -name node_modules -type d -prune -exec du -sk {} + 2>/dev/null | awk '{s+=$1} END {print s+0}')"
row "Repo: Cargo target" "$(kb "$REPO/target")"
row "Repo: Swift engine build" "$(kb "$REPO/apps/desktop/engine/.build")"
row "Repo: everything else" "$(( $(kb "$REPO") - $(kb "$REPO/target") - $(kb "$REPO/apps/desktop/engine/.build") - $(find "$REPO" -name node_modules -type d -prune -exec du -sk {} + 2>/dev/null | awk '{s+=$1} END {print s+0}') ))"
row "Models (~/Library/Application Support/FlowShip/models)" "$(kb "$MODELS")"
npm_now=$(kb "$HOME/.npm"); npm_growth=$(( npm_now > NPM_BASE_KB ? npm_now - NPM_BASE_KB : 0 ))
row "npm cache growth over baseline" "$npm_growth"
printf -- "----------------------------------------------------------------\n"
printf "%-46s %8s MB  (budget 12288 MB)\n" "Total new disk use" "$(( total / 1024 ))"
