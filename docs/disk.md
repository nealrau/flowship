# Disk log

Budget: 12 GB of new disk use across toolchains, dependencies, build caches, and models. Measured with `du -sk` (and `df` for the volume) at each milestone by `scripts/disk-report.sh`.

Baseline (2026-12-02 15:20 UTC, before any install): 306 GiB free on the data volume (`321476296` KB available). Pre-existing: Node 26 at ~/.local/node (393 MB, not counted), npm cache ~/.npm (276 MB, not counted).

| When | ~/.rustup | ~/.cargo | pip cmake | pnpm store | repo (node_modules, target) | models | Total new |
|---|---|---|---|---|---|---|---|
| M0 start (toolchains installed) | 470 MB | 10 MB | 142 MB | 92 MB | 96 MB | 0 MB | see script |
