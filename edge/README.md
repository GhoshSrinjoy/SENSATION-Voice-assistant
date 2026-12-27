# SENSATION Edge

Run the offline router with `cargo run --release -- route` from this folder. Enter one complete German or English transcript per line. Each output contains a tool, argument and status, separated by tabs. The package never executes actions. Only final transcripts should reach it.

## Python

Build with Rust 1.94 or newer and Python 3.10 or newer using `python -m pip install .`. The resulting wheel contains the native code and both starter models. It needs no GPU, network connection or Python ML library at runtime.

```python
from sensation import Sensation

with Sensation(fps=30) as session:
    print(session.profile, session.width)
    print(session.route("Turn off the light"))
    tracks = session.track(1010, 1000, [(1, 0.95, 0.1, 0.1, 0.3, 0.7)])
    print(tracks)
```

Pass `models=path` to use your own compatible SENR01 files named compact.bin and standard.bin. Pass `ram_mib` to tell the library how much memory your app can use. The default 0 detects available RAM when possible. The session serializes Python calls. Use separate sessions for concurrent workers.

## Rust and native mobile hosts

Use `sensation-edge = { path = "edge" }` from a Rust project alongside this folder. The Rust API exposes `Router`, `Session`, `LatestFrame<T>` and the map and camera types in `fusion`. See [the example](examples/session.rs). The crate has no external Rust dependencies.

`cargo build --release --lib` also builds a native shared library and static library. [The C header](include/sensation.h) defines the handles, buffers and return codes for mobile and embedded hosts. Use one session per camera. Reset it on camera switches or a new time base. Close it once. Client code must supply camera permissions, sensor timestamps, a detector, the UI and speech output. An Android or iOS build needs the platform toolchain and a host application.

## Streaming contract

The track command reads one line per frame with `now_ms captured_ms` followed by zero to 64 groups of `class_id confidence left top right bottom`. Use a single monotonic clock and normalized coordinates. For example, enter these lines in `sensation-edge track`.

```
1010 1000 1 0.95 0.10 0.10 0.30 0.70
1043 1033 1 0.94 0.11 0.10 0.31 0.70
```

Output gives the capture time, count, then one group per observation with the ID, class and two image-plane velocity components per second. The last field recommends a detector width. A new track starts with zero velocity. Never interpret image motion as distance or physical speed.

* A host should submit frames to a one-slot LatestFrame buffer, release its lock, and run detection on the newest frame. Use the original capture timestamp when processing the result.
* The tracker rejects inputs older than 150 ms, future or out-of-order results, invalid coordinates and oversized batches. It filters confidence below 0.5. Empty accepted results and errors are different outcomes. Neither establishes that a path is clear.
* Association uses predicted position and box overlap with one-to-one same-class matching. Unseen tracks remain eligible for at most 250 ms and are omitted from current results. Occlusion, turns and camera motion can still swap IDs.
* The session starts at 320 or 512 pixels. Every 20 samples it compares p95 capture-to-result age against the requested frame interval. It steps down after an overrun and steps up only after three comfortable windows, capped by the memory budget. Width choices are 320, 512 and 640. Apply the recommendation at the next supported detector size. No frame rate is guaranteed.
* Router selection uses available memory and 64 startup samples. Below 64 MiB free or above a 250 microsecond p95 target the compact model is preferred. Override with SENSATION_RAM_MIB or SENSATION_BUDGET_US. The memory limits are heuristics.

## Models and evaluation

The repository includes 2,278 newly written English and German examples in tools/starter.tsv, including template variations. The columns are language, tool, argument and sentence. Both starter models use weighted cross-entropy, a higher cost for false high-impact proposals and signed 8-bit feature weights. Rebuild them with `python tools/train.py --dest new-models` using NumPy and PyTorch. The grouped development split is small. Related wording can span partitions. The shipped compact and standard classifiers reached 68.5% and 70.4% raw tool accuracy on 267 held-out starter examples. These are development models. Tool accuracy excludes slot extraction. Scores do not measure reliability in the field.

Run `sensation-edge bench` on each device. The benchmark excludes model load, speech recognition, camera acquisition, detection and spoken feedback. It times a small fixed transcript set and 16 synthetic boxes after warmup. Real applications should measure capture-to-feedback latency, stale drops, ID changes, power use and thermal slowdown on representative recordings.

The map interface keeps map expectations and camera observations separate and expires results using host-supplied limits. This package cannot decide whether to cross a road or warn reliably of collisions.


## Optional video replay

The Python example in tools/replay.py accepts a local DETR-ResNet-50 Transformers checkpoint directory and a prerecorded clip. Install the wheel and provide PyTorch, matching torchvision, Transformers, timm and PyAV. The example uses CUDA Graphs and FP16 on CUDA, with a CPU path selectable via --cpu. Run `python tools/replay.py /path/to/checkpoint /path/to/clip.mp4 --frames 90`. Model files stay on the device. The script processes one decoded frame at a time and applies changes to the recommended width. It reports box observations, stale frames and warm processing time, excluding decoding and initialization of each shape. This example does not run a live camera.

For retraining use the tools directory in the source checkout. The native crate and Python wheel bundle the two starter models and omit the training corpus and video checkpoints.
