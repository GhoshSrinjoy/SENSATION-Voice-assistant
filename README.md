# SENSATION

SENSATION is an offline voice assistant for blind people. The desktop application can listen, speak, read text, describe pictures, set alarms and control a computer. The [SENSATION Edge package](edge/README.md) is the part for walking, without any window: an offline map with GPS that also leads to a place, a camera that measures how far away things are and warns when something is in the way, and questions in English and German. It installs with pip and also works inside other programs.

Start in practice mode. Speech recognition and model predictions can be wrong. Nothing in here can know whether a way is free or whether you can cross a street, and the warnings of the camera were only checked with recorded walks, not yet by somebody who depends on them.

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

## Walk with it, without a window

```sh
pip install ./edge
sensation-edge
```

The first start checks the computer, recommends a level that suits it, installs it and measures that it really works. Then load a map with `sensation-edge map bremen`, or the name of your region. The [package instructions](edge/README.md) show every command, how to use it from Python, Rust, C or any other program, and how well and how fast it is.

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

## Next steps

1. Test it on phones and small computers, with heat and battery use over hours, and build an app with speech, vibration and screen reader support around the native library.
2. Record walks with the consent of everybody involved, together with blind people and mobility trainers, and check which warnings come, how early they come and which are wrong.
3. Learn from such recordings what stays invisible today: curbs, open doors, branches at head height and other things without a name in the public models.

## Checks

```sh
cargo test --locked
cargo test --locked --manifest-path edge/Cargo.toml --features import,location
cargo run --release --manifest-path edge/Cargo.toml -- bench
python edge/tests/test_package.py
```

The Python tests need the installed package. So far it was tried on Windows 11 and on Ubuntu 24.04, both with x86 processors. The workflow in `.github/workflows/edge.yml` can build and try it on Linux, macOS and Windows, on x86 and ARM, as soon as Actions is switched on for this repository.
