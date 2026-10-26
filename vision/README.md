# vision

Trained detectors for attack-video frames: buildings in scouting frames, units
appearing on the battlefield, hero card states. Plan and gates:
[docs/VISION_PLAN.md](../docs/VISION_PLAN.md).

This is a separate Cargo workspace with external dependencies (Burn 0.22.1,
CUDA backend), so the simulator workspace keeps zero dependencies and its
offline gate. Outputs are plain JSON consumed by `clash video` and
`clash dataimport`; weights and datasets live in ignored `local/vision/`.

Build and run in WSL (the RTX 4090 is visible there through CUDA; the CUDA
12.6 toolkit is installed at /usr/local/cuda):

```sh
. ~/.cargo/env
export PATH=/usr/local/cuda/bin:$PATH
export LD_LIBRARY_PATH=/usr/lib/wsl/lib:/usr/local/cuda/lib64:$LD_LIBRARY_PATH
export CARGO_TARGET_DIR=/tmp/clash-target-vision
cargo build --release
"$CARGO_TARGET_DIR/release/clash-vision" smoke gpu   # ~7 s, IoU 1.0
"$CARGO_TARGET_DIR/release/clash-vision" smoke cpu   # pure-Rust CPU backend, ~80 s
```

Known noise: Burn 0.22.1's CUDA worker threads print `CUDA_ERROR_DEINITIALIZED`
panics during process shutdown after the work has finished; the exit status
and results are unaffected.
