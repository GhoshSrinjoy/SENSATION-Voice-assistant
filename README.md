# SENSATION

SENSATION is an offline voice assistant for blind people. The desktop application can listen, speak, read text, describe pictures, set alarms and control a computer. The portable [SENSATION Edge package](edge/README.md) proposes tools for English and German transcripts and tracks objects across successive sets of detections.

Start in practice mode. Speech recognition and model predictions can be wrong. The experimental walking and tracking tools have no collision-warning or safe-to-cross function.

## Try it without a microphone

Install Rust 1.94 or newer. From the repository root, run the following command. This standalone package includes its starter models and needs no model download.

```sh
cargo run --release --manifest-path edge/Cargo.toml -- route
```

Type a complete request and press Enter. Each line of output has a tool, an optional argument and a status. No action runs in this mode.

* “What time is it?” proposes the time tool.
* “Turn off the light” returns none.
* “Turn off the computer” marks a shutdown proposal for confirmation.
* “Fahr den PC nicht runter” returns none.
* “Was ist vor mir?” proposes a camera query.

The statuses are propose, confirm, clarify and abstain. A host should read back ambiguous requests, ask for a separate confirmation before consequential actions and always allow cancellation. The desktop assistant retains its existing dialogue and action checks. The experimental router is available separately through the route command.

## Use it as a package

To install the Python binding from the checkout, use Python 3.10 or newer and the Rust toolchain.

```sh
python -m pip install ./edge
```

```python
from sensation import Sensation

with Sensation(fps=30) as session:
    print(session.profile)
    print(session.route("Wie spät ist es?"))
    print(session.width)
```

To use Rust, add the local edge crate as a dependency. A C-compatible interface for mobile and embedded hosts is in [sensation.h](edge/include/sensation.h). See [package instructions](edge/README.md) for tracking input, alternate models, native builds and video replay. The native library needs an application to supply camera detections, audio, permissions and an accessible interface. There is no standalone phone app in this branch.

## Run the desktop assistant

The desktop build uses native audio and platform libraries. Build it on Windows with the MSVC Rust toolchain and C++ build tools, or use a Linux development environment with ALSA headers and pkg-config. The first setup needs a connection, curl and tar to download and verify local speech and picture models. Subsequent use runs locally. The internet setting defaults to off.

```sh
cargo build --release --locked
cargo run --release --locked -- text
cargo run --release --locked -- setup
cargo run --release --locked -- practice
```

The text command is keyboard practice. The practice command accepts speech and describes what it would do. Once you are familiar with the commands, running `sensation` without arguments enables live desktop actions. Running `sensation text real` enables actions from typed input. The desktop speech setup currently uses English models. Bilingual text routing does not install a German speech recognizer.

* `sensation look photo.jpg` describes a saved picture. Add `read` to request printed text.
* `sensation understand` prints the desktop parser's interpretation of typed input.
* `sensation route` prints offline model proposals. Supply a model directory as an optional final argument.
* `sensation track` reads timestamped detection boxes. It never opens a camera.
* `sensation bench` measures warm routing and track association locally.
* `sensation walk <map-directory> <recording.gpx>` replays a recorded walk against a prepared map. A mapped feature is only an expectation.

Set `SENSATION_HOME` to choose a data directory. A portable installation can use a sensation-data directory beside the executable. Otherwise the application uses the user's local application data directory. Keep model assets and personal recordings outside the repository.

## Performance and limits

The edge library chooses a compact or standard router from available memory and measured startup latency. A tracker processes up to 64 normalized boxes per frame. When processing slows, it recommends a smaller detector width. The host can replace queued frames with the newest one to prevent a growing backlog.

Local development measurements on Windows used an optimized build. The standard starter router took 3.6 microseconds at the 95th percentile on five repeated example transcripts. Associating 16 synthetic boxes took 1.4 microseconds at the same percentile. These timings exclude the detector and speech processing. Run the benchmark on your target device.

| Recorded indoor video with DETR-ResNet-50 | Median | 95th percentile | Frames discarded as stale |
| --- | ---: | ---: | ---: |
| RTX 3090, 90 frames | 7.7 ms | 14.2 ms | 0 |
| CPU, 40 frames | 99.2 ms | 166.3 ms | 8 |

The replay includes preprocessing, detection and native tracking of decoded frames. It excludes video decoding, model and shape initialization, audio and speech. The CPU path exceeded a 30 fps budget even as the input width dropped. These results do not measure pedestrian safety or end-to-end response time. The bundled starter classifiers achieved 68.5% and 70.4% raw tool accuracy on their development holdout. They are intended for supervised evaluation.

## Development priorities

1. Test a smaller quantized detector on actual Android and ARM hardware. Measure sustained capture-to-feedback delay, dropped frames, heat and battery use.
2. Connect a native camera and accessible audio controls. Prioritize interruption and urgent feedback over lengthy picture descriptions.
3. Evaluate the router on unseen speakers, accented speech, background noise and negations. Measure argument correctness and false actions separately.
4. Collect consented, synchronized outdoor recordings with motion and distance references. Validate tracking and warning behavior with independent ground truth and supervised accessibility testing before considering mobility use.

## Checks

```sh
cargo test --locked
cargo test --locked --manifest-path edge/Cargo.toml
cargo run --release --manifest-path edge/Cargo.toml -- bench
python edge/tests/test_package.py
```

The Python checks require an installed wheel or source installation. The Android ARM64 and Linux ARM64 and x86-64 static libraries have been cross-compiled. Device testing is still pending.
