# Disk log

Budget: 12 GB of new disk use across toolchains, dependencies, build caches, and models. Measured with `du -sk` (and `df` for the volume) at each milestone by `scripts/disk-report.sh`.

Baseline (2026-12-02 15:20 UTC, before any install): 306 GiB free on the data volume (`321476296` KB available). Pre-existing: Node 26 at ~/.local/node (393 MB, not counted), npm cache ~/.npm (276 MB, not counted).

| When | ~/.rustup | ~/.cargo | pip cmake | pnpm store | repo (node_modules, target) | models | Total new |
|---|---|---|---|---|---|---|---|
| M0 start (toolchains installed) | 470 MB | 10 MB | 142 MB | 92 MB | 96 MB | 0 MB | see script |
| D74 open speech default (2026-12-02 21:05) | 941 MB | 1,322 MB | 142 MB | 112 MB | 12,211 MB (node_modules 124, target 11,296, Swift build 760, rest 31) | 454 MB (Parakeet v2 and the Silero gate) | 15,472 MB, over the 12,288 MB budget (plus 287 MB npm cache growth) |

Over budget at the D74 measurement because of `target/` (11.3 GB): 4.5 GB of it is old test builds under `target/debug/build/flowship/*/out` and 3.0 GB incremental caches, all rebuildable. `cargo clean` (or deleting those two) brings the total back under 12 GB; it was not run then because other builds were using `target/`. The speech models stay small: one Parakeet model (475 MB) plus the gate (1.2 MB); the v3 and Whisper files used for the benchmark were deleted.
