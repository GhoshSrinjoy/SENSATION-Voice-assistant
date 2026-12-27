# SENSATION Edge

Offline navigation for blind people. It is a program without any window, and a Python package for your own programs.

* **Position and map:** a GPS receiver and an offline map announce crossings, traffic lights, steps, rails, bollards, stops and streets before you reach them.
* **Camera:** it names people, vehicles and obstacles with their direction and distance, and warns when something comes closer.
* **Language:** ask in English or German, for example "Where am I?", "What comes next?", "What is in front of me?" or "Find a chair".

Everything runs on your computer. After the setup it needs no connection, and it never sends pictures, positions or questions anywhere.

> **It cannot know whether a way is free or whether you can cross a street, and it never says so.** Maps are out of date, cameras miss things, and positions are wrong by several meters. It has not been tested with blind people yet. Keep using your cane, your dog and your ears.

## Install and start

You need Python 3.10 or newer and, as long as there are no ready packages on PyPI, [Rust](https://rustup.rs) 1.94 or newer.

```sh
pip install "sensation-edge @ git+https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant@rebuild#subdirectory=edge"
sensation-edge
```

`pip` cannot look at a computer while it installs something. So the first start of `sensation-edge` does that:

1. It checks the processor, the memory, the graphics processor and the Python version.
2. It recommends one of four levels and says why.
3. It installs what this level needs. Every file has a fixed version and is compared with its checksum.
4. It tries the possible ways to run the model, compares their results with those of the main processor and keeps the best one that is fast enough. A way that is fast but finds nothing is not used.

| Level | What it can do | Loads about |
|---|---|---:|
| core | walking guide with offline maps, commands in English and German, tracks for a detector of your own | nothing |
| light | also names people, vehicles and common obstacles | 190 MB |
| standard | a better model that knows 365 kinds of things | 420 MB |
| full | the best model, reads text and answers questions about a picture | 1.1 GB |

`sensation-edge check` only shows the recommendation. `sensation-edge setup --level light` installs another level.

## Use it

Load a map of your region first. Any region of [Geofabrik](https://download.geofabrik.de) works.

```sh
sensation-edge map bremen
sensation-edge
```

Then type a question and press Enter. An empty line asks what is in front of you. Every line of output is one plain sentence, so a screen reader or a braille display can follow it. The voice of your system speaks as well, and a warning interrupts everything else.

| Command | Meaning |
|---|---|
| `sensation-edge --camera 1 --gps com3` | another camera, and a GPS receiver at a serial port |
| `sensation-edge --gps tcp:192.168.1.5:11123` | positions from a phone that shares its GPS |
| `sensation-edge --quiet` | writes the sentences without speaking |
| `sensation-edge --camera walk.mp4 --gps walk.gpx` | a recorded walk instead of a camera and a receiver |
| `sensation-edge look photo.jpg` | what is in this picture? |
| `sensation-edge look photo.jpg "What color is the door?"` | a question about it, with the level full |
| `sensation-edge walk bremen walk.gpx` | what would the map have said on this walk? |
| `sensation-edge bench` | how fast is this setup? |

It also says when it cannot help: no position, a dark or covered lens, a camera that gives no pictures, or a computer that has become too slow.

### Connect it to another program

With `--json` every event is one JSON object in one line, and positions, directions and questions can come in the same way. So a phone, a vibrating belt or another program can use it without knowing Python.

```sh
sensation-edge run --json --camera none --gps none --map bremen
{"fix": [53.0759, 8.8072, 5.0, 0]}
{"facing": 90}
{"ask": "What is around me?"}
```

An event has a `kind` (camera, map, answer, status or problem), a `level` from 0 to 3, a `text`, the direction in `degrees` and a `pattern` for vibration in milliseconds.

## Use it in your own program

```python
from sensation import Navigator

with Navigator(camera=0, gps="auto", map="bremen.map", on_event=print) as nav:
    nav.ask("What is in front of me?")
    input()
```

Every part also works alone, and `import sensation` needs no other package:

```python
from sensation import Fix, Guide, Scene, Sensation

with Sensation() as s:
    s.route("Wo bin ich?")            # tool='where', status='propose'
    s.route("Turn off the computer")  # tool='shutdown', status='confirm'

with Guide("bremen.map") as guide:
    for news in guide.update(Fix(53.0759, 8.8072, accuracy=5.0, time=0.0)):
        print(news.kind, news.metres, news.text)
```

* `Sensation.route` turns a sentence into a proposal. It never carries anything out. `confirm` means that the program must ask first.
* `Sensation.track` connects the boxes of one picture with those of the next. Any detector will do.
* `Scene` turns these tracks into sentences: direction, distance, time until contact.
* `Guide` knows the map, `Receiver` reads GPS receivers and `import_map` turns a file of OpenStreetMap into a map.
* `sensation.vision.Detector` runs a model with ONNX Runtime, on the processor or on graphics from NVIDIA, AMD, Intel and Apple.

For phones and devices without Python, `cargo build --release --lib` makes a native library with the interface in [sensation.h](include/sensation.h). Rust programs can use the crate directly.

## How well and how fast

**Finding things.** 1,704 street pictures of [Open Images](https://storage.googleapis.com/openimages/web/index.html) with boxes drawn by people. The number is the mean average precision for people, bicycles, motorcycles, cars, buses, trucks, traffic lights, stop signs and hydrants, at an overlap of 0.5.

| Model | Level | Input | Precision |
|---|---|---:|---:|
| medium | full | 640 | 87.8 |
| small | standard | 512 | 85.8 |
| nano | light | 512 | 77.8 |

**Understanding commands.** Sentences that were not used for training. "Other" counts sentences that got a wrong tool. The rest was answered with a question or left out.

| Test | Sentences | Right | Other |
|---|---:|---:|---:|
| Requests from [CLINC150](https://github.com/clinc/oos-eval), English | 284 | 79.6% | 1.1% |
| Questions of blind people about their pictures, [VizWiz](https://vizwiz.org), English | 2,116 | 71.5% | 2.9% |
| Time, alarms and volume from [MASSIVE](https://github.com/alexa/massive), German | 215 | 55.3% | 6.0% |
| Sentences about something else, English | 5,299 | 88.3% | 11.7% |

On top of that, 249 everyday sentences such as "Where am I?" always work, because they are in a fixed list. One sentence takes about 10 microseconds.

**Speed**, measured on a PC with a Core i7-13700K and a GeForce RTX 3090. The time counts from the picture of the camera to the decision what to say.

| Way | Model and input | Median | 95% of the pictures |
|---|---|---:|---:|
| NVIDIA graphics | medium, 640 | 25 ms | 45 ms |
| any graphics processor (WebGPU) | small, 512 | 35 ms | 53 ms |
| processor, 4 threads (OpenVINO) | small, 512 | 78 ms | 93 ms |
| processor, 2 threads | nano, 416 | 65 ms | 93 ms |

The setup measures your own computer. The package was tried on Windows 11 and on Ubuntu 24.04, both with x86 processors, and not yet on ARM or macOS. Nothing was measured on a phone, and nobody has checked yet how early the warnings come on a real street.

## Build and test

```sh
cargo test --features import,location
pip install ./edge
python edge/tests/test_package.py
```

A library that was built for another system can be packed as well: set `SENSATION_LIBRARY` to its path and `SENSATION_PLATFORM` to the name of the system, for example `manylinux_2_28_aarch64`.

`tools/train.py` trains the two command models again. It needs NumPy and PyTorch and takes half a minute. The sources of all sentences, of the test picture and of everything that the setup loads are in [NOTICE.md](NOTICE.md).
