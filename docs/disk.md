# Disk log

Budget: 12 GB of new disk use across toolchains, dependencies, build caches, and models. Measured with `du -sk` (and `df` for the volume) at each milestone by `scripts/disk-report.sh`.

Baseline (2026-12-02 15:20 UTC, before any install): 306 GiB free on the data volume (`321476296` KB available). Pre-existing: Node 26 at ~/.local/node (393 MB, not counted), npm cache ~/.npm (276 MB, not counted).

| When | ~/.rustup | ~/.cargo | pip cmake | pnpm store | repo (node_modules, target) | models | Total new |
|---|---|---|---|---|---|---|---|
| M0 start (toolchains installed) | 470 MB | 10 MB | 142 MB | 92 MB | 96 MB | 0 MB | see script |
| D74 open speech default (2026-12-02 21:05) | 941 MB | 1,322 MB | 142 MB | 112 MB | 12,211 MB (node_modules 124, target 11,296, Swift build 760, rest 31) | 454 MB (Sounder (Parakeet TDT 0.6B v2) and the Silero gate) | 15,472 MB, over the 12,288 MB budget (plus 287 MB npm cache growth) |
| Cleanup after D74 (2026-12-02, evening) | 941 MB | 1,322 MB | 142 MB | 112 MB | target 3.5 GB (incremental caches and 110 stale build-script outputs removed) | 454 MB | 7,764 MB, under the 12,288 MB budget |

Over budget at the D74 measurement because of `target/` (11.3 GB): 4.5 GB of it is old test builds under `target/debug/build/flowship/*/out` and 3.0 GB incremental caches, all rebuildable. `cargo clean` (or deleting those two) brings the total back under 12 GB; it was not run then because other builds were using `target/`. The speech models stay small: one Parakeet model (475 MB) plus the gate (1.2 MB); the Sounder Europe and Sounder World (Whisper large-v3-turbo) files used for the benchmark were deleted.

Back under budget after the cleanup: `target/debug/incremental` (3.9 GB) and 110 stale output folders under `target/debug/build/flowship/` (about 4.4 GB, one per past build-script configuration, each with a copy of the Swift helper build) were deleted; the three newest were kept. Both rebuild on demand.

Models after D80 (2026-12-03): The open language model Flow uses, Helm (Qwen3 4B Instruct 2507, Q4_K_M), adds 2,497 MB to `~/Library/Application Support/FlowShip/models`, which now holds 2.9 GB with Sounder (475 MB), the Silero gate (1.2 MB), and Hailer (the Phonon voices). Building `flowship-llm` compiles llama.cpp once into `target/` (a few hundred MB more). Rerun `scripts/disk-report.sh` before the next measurement; clean `target/debug/incremental` again if the total passes 12 GB.
