# SENSATION Edge

[![Python 3.10 or newer](https://img.shields.io/badge/Python-3.10%2B-3776AB?logo=python&logoColor=white)](#install-and-start)
[![Rust 1.94 or newer](https://img.shields.io/badge/Rust-1.94%2B-b7410e?logo=rust&logoColor=white)](https://rustup.rs)
[![Runs on Windows and Linux](https://img.shields.io/badge/runs_on-Windows_%7C_Linux-475569)](#how-well-and-how-fast)
[![Works offline](https://img.shields.io/badge/works-offline-15803d)](#use-it)
[![Understands English and German](https://img.shields.io/badge/understands-English_%7C_German-7c3aed)](#go-to-a-place)
[![Early version, no safety device](https://img.shields.io/badge/status-early%2C_no_safety_device-b45309)](#how-well-and-how-fast)

Offline navigation for blind people. It is a program without any window, and a Python package for your own programs.

<img src="https://raw.githubusercontent.com/GhoshSrinjoy/SENSATION-Voice-assistant/master/docs/images/walk.webp" width="854" alt="Six seconds of a recorded walk towards two benches in front of a house. Benches, flower pots and an air conditioner are marked with their distances. The program says: Bench slightly right, about 5 meters. Bench ahead, about 5 meters. Careful, bench slightly right! Careful, something ahead! The last one is the wall of the house.">

<sub>The boxes, distances and sentences are what the program measured and said at that moment. Video: [Walking in Bramwell, West Virginia](https://commons.wikimedia.org/wiki/File:Walking_in_Bramwell,_West_Virginia-CGdK9mVUfQw.webm) by James East, [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/), shortened and drawn on.</sub>

* **Position and map:** a GPS receiver and an offline map announce crossings, traffic lights, steps, rails, bollards, stops and streets before you reach them.
* **Destinations:** say "Take me to the nearest pharmacy" or "Take me to Main Street 7". It plans the way on foot and announces every turn.
* **Camera:** it measures how far away everything is and warns when something is in the way, whether or not it has a name for it. It names people, vehicles and common obstacles with their direction and distance.
* **Language:** ask in English or German, for example "Where am I?", "What comes next?", "What is in front of me?" or "Find a chair".

Everything runs on your computer. After the setup it needs no connection, and it never sends pictures, positions or questions anywhere.

> **It cannot know whether a way is free or whether you can cross a street, and it never says so.** Maps are out of date, cameras miss things, and positions are wrong by several meters. It has not been tested with blind people yet. Keep using your cane, your dog and your ears.

## Install and start

You need Python 3.10 or newer and, as long as there are no ready packages on PyPI, [Rust](https://rustup.rs) 1.94 or newer.

```sh
pip install "sensation-edge @ git+https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant#subdirectory=edge"
sensation-edge
```

If your `pip` belongs to another Python, write `python -m pip` instead. `pip` cannot look at a computer while it installs something. So the first start of `sensation-edge` does that:

1. It checks the processor, the memory, the graphics processor and the Python version.
2. It recommends one of four levels and says why.
3. It installs what this level needs. Every file has a fixed version and is compared with its checksum.
4. It tries the possible ways to run the models, compares their results with those of the main processor and keeps the best one that is fast enough. A way that is fast but wrong is not used. If the computer is too slow for warnings, it says so.

| Level | What it can do | Loads about |
|---|---|---:|
| core | walking guide with offline maps, commands in English and German, tracks for a detector of your own | nothing |
| light | also warns about what is in the way, and names people, vehicles and common obstacles | 290 MB |
| standard | a better model that knows 365 kinds of things | 510 MB |
| full | the best model, reads text and answers questions about a picture | 1.2 GB |

`sensation-edge check` only shows the recommendation. `sensation-edge setup --level light` installs another level.

Models and maps are kept in `%LOCALAPPDATA%\Sensation` on Windows and in `~/.local/share/sensation` on Linux. To keep them somewhere else, for example on a bigger drive, set the environment variable `SENSATION_HOME` to that folder.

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
| `sensation-edge validate walk.mp4 marks.csv` | how many dangers in a recorded walk were announced in time? |
| `sensation-edge bench` | how fast is this setup? |

### Carry the camera

The camera belongs on the chest and looks straight ahead. It has to see the ground a few meters in front of you, because the ground tells it how far away everything else is. If something close hides the ground, such as a wall, that is a warning of its own. After some seconds without the ground it says that it cannot warn you.

* `--height 1.2` is how many meters the camera is above the ground. Without it, 1.4 is assumed.
* `--view 78` is how many degrees the camera sees along the longer side of its picture, so the number stays the same if you hold a phone upright. Without it, 65 is assumed, which fits most laptops and phones. If distances are always too long or too short, one of these two is wrong.

An urgent warning is short: "Careful, person ahead!" or, without a name, "Careful, something ahead!". It means that you would meet within about two seconds. What is still farther away is said more calmly: "Bench slightly right, about 4 meters."

### Go to a place

Ask in English or German. Everything happens on the map in your computer, so nobody learns where you want to go.

| You say | What happens |
|---|---|
| "Where is the nearest bus stop?" | up to three places with their distance and direction |
| "Take me there", "Take me to Main Street 7", "Bring mich zum Bahnhof" | it plans the way and announces every turn twice, some meters before and at the corner |
| "Take me to the station without steps" | another way, if there is one. `--no-steps` does that always |
| "How far is it?" | the rest of the way and the next turn |
| "Stop the route" | it only announces what comes, as before |
| "Remember this place as home", "Take me home", "Take me back" | your own places are in one file on your computer. "Back" is where you started |

An answer sounds like this:

> The way to station Bremen Hauptbahnhof: 1100 meters, about 18 minutes. First 90 meters along Am Markt, then turn right into Sögestraße.

<img src="https://raw.githubusercontent.com/GhoshSrinjoy/SENSATION-Voice-assistant/master/docs/images/way.png" width="854" alt="Map of the way from the market square in Bremen to the main station, with eight numbered places and what is said there. 1: Now turn right into Sögestraße. 2: In 20 meters: crossing with traffic light, with sound signal, tactile paving. 3: Now turn left into Herdentor. 4: In 15 meters: tram stop Herdentor on the left. 5: Now turn right into Herdentorsteinweg. 6: In 15 meters: bollard. 7: In 20 meters: steps, with handrail. 8: You are near station Bremen Hauptbahnhof. It should be about 5 meters to your right.">

<sub>The sentences come from a test with simulated positions along this way. Map data © [OpenStreetMap](https://www.openstreetmap.org/copyright) contributors.</sub>

It prefers paths, pavements and crossings with a traffic light to short cuts over busy roads, and it says how many flights of steps and how many busy roads without a known traffic light are on the way. If you leave the way, it notices that after about 30 meters and plans a new one. `sensation-edge way --from 53.0759,8.8072 Hauptbahnhof` shows a way before you walk it.

This is what the map suggests. It does not know building sites, parked cars or locked gates, and at the end you are near the place and not at its door.

### When something is missing

It says when it cannot help: no position, a dark or covered lens, a camera that gives no pictures or does not see the ground, or a computer that has become too slow. While that lasts, it says it again after half a minute and then less and less often. A part that has crashed is started again. If the program cannot start at all, it says why. And if its packages are gone, for example after an update of Python, it installs them again.

### Connect it to another program

With `--json` every event is one JSON object in one line, and positions, directions and questions can come in the same way. So a phone, a vibrating belt or another program can use it without knowing Python.

```sh
sensation-edge run --json --camera none --gps none --map bremen
{"fix": [53.0759, 8.8072, 5.0, 0]}
{"facing": 90}
{"ask": "What is around me?"}
```

An event has a `kind` (camera, map, answer, status or problem), a `level` from 0 to 3, a `text`, the direction in `degrees` and a `pattern` for vibration in milliseconds.

### Test it on your own streets

Record a walk with somebody who can see, and write down the moments when the walker would have touched something, one in each line:

```
# seconds or minutes:seconds, and what it was
12.4, pole
1:07.5, bicycle
```

`sensation-edge validate walk.mp4 marks.csv` plays the video as if it was live and says how many of them were announced, how many seconds before, and how many warnings came without a reason. `--latency 300` shows the same for a slower device that needs 300 milliseconds for a picture.

### Use a detector of your own

`sensation-edge setup --model walk.onnx` tries your model before the public ones, with the same checks. The newest one comes first. `--model none` goes back. The model takes pictures as `pixel_values` with numbers from 0 to 1 and returns `logits` and `pred_boxes`, like the detectors DETR, RT-DETR and D-FINE. The file needs a note (`metadata_props`) called `labels` with the names of its classes as a list in JSON. A second note `quality`, such as `{"640": 86, "512": 85.8}`, says which input size is the best. A third note `limits`, such as `{"Pole": 0.65}`, says how sure the model has to be before it names this class. Without it, that is 0.5.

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
    place = guide.find("pharmacy")[0]  # its name, position, distance and direction
    print(guide.go(place))             # from now on, update also returns the turns
```

* `Sensation.route` turns a sentence into a proposal. It never carries anything out. `confirm` means that the program must ask first.
* `Sensation.track` connects the boxes of one picture with those of the next. Any detector will do.
* `Scene` turns these tracks into sentences with direction and distance. Give it a picture of distances in meters as well, from a model or a depth camera, and it finds the ground in it, measures what is in the way and warns. `scene.ahead` is the most urgent thing in numbers, and `None` means that nobody knows, not that the way is free.
* `Guide` knows the map: what comes next, where a place is and how to get there. `Receiver` reads GPS receivers and `import_map` turns a file of OpenStreetMap into a map.
* `sensation.vision.Detector` and `Distances` run the two models with ONNX Runtime, on the processor or on graphics from NVIDIA, AMD, Intel and Apple.
* `Look` puts the last three together for one picture after the other:

```python
from sensation import Look, install
from sensation.camera import now_ms

config = install.Config.load()  # what the setup has found out
with Look(install.open_detector(config), install.open_distances(config)) as look:
    for picture in my_camera():
        look(now_ms(), picture)
        if say := look.say(now_ms()):
            print(say.level, say.text, look.scene.ahead)
```

For phones and devices without Python, `cargo build --release --lib` makes a native library with the interface in [sensation.h](include/sensation.h). Rust programs can use the crate directly.

## How well and how fast

**Warning of what is in the way.** This was checked with the level standard and recorded walks from eight towns, because nobody should try it with their own head first. 23 minutes of them were left untouched until the rules were fixed.

| Something came closer than 2.5 meters in the way | 18 times | At random moments it would be |
|---|---:|---:|
| said in time, usually 2.3 seconds before | 14 (78%) | 9 |
| with an urgent warning | 11 (61%) | 6 |

In time means from 4 seconds before that moment until half a second after it. Only moments with a view of the ground were counted. Without it nobody knows the distances, and that was so in 7% of the time, on single walks in a third of it.

There were 5 urgent warnings in a minute in these busy streets. About 84% of them were about something that really was in the way, and 9% about nothing. The rest was unclear, mostly people who walk ahead at the same speed. All of this was judged with a second, finer measurement of distances and by looking at the pictures, not by somebody who walked there. So this is a first check and no proof of safety.

Some rules are better since then. An urgent sentence interrupts a less urgent one, "something" is not said again where a person was just named, what hides the ground is a warning, whoever comes fast is announced from farther away, and walls are hardly ever called a bus or a train any more. With them it is 15 of 18 on the same recordings, with 5.4 urgent warnings in a minute. But those recordings are not untouched any more. In 56 minutes of all recordings, 55 of 62 names in the warnings were right, apart from people and cars. With the level light it was about three of four.

**Whoever comes fast** was only tried in simulated streets. A runner or a cyclist who comes closer with 5 meters a second is announced 1.8 seconds before, with only three pictures a second 0.8 seconds before. The detector has to recognize a person or a vehicle for that. A car with 10 meters a second, which is 36 km/h, is announced only 0.8 seconds before, and what comes from the side not before it is in front of you. So none of this helps you to cross a street. What the detector does not know at all and what is faster than 4.5 meters a second is announced half a second before or later, because it looks like a wall that slides by while the camera turns.

A slow computer misses more. These are all 47 encounters in 56 minutes:

| Time for a picture | 60 ms | 200 ms | 330 ms | 500 ms |
|---|---:|---:|---:|---:|
| Said in time | 91% | 91% | 79% | 70% |

It does not work well indoors, where it warned 25 times in a minute, nor at night with a shaking camera. What is lower than about 25 centimeters, such as a kerb, a hole or a step, gives no warning at all: that remains the work of the cane.

**Finding things.** 1,704 street pictures of [Open Images](https://storage.googleapis.com/openimages/web/index.html) with boxes drawn by people. The number is the mean average precision for people, bicycles, motorcycles, cars, buses, trucks, traffic lights, stop signs and hydrants, at an overlap of 0.5.

| Model | Level | Input | Precision |
|---|---|---:|---:|
| medium | full | 640 | 87.8 |
| small | standard | 512 | 85.8 |
| nano | light | 512 | 77.8 |

**Finding the way.** 450 random pairs of addresses in Bremen, Hamburg and Liechtenstein: it found a way for each one, in 3 milliseconds usually and in 27 at most. For 50 of them in Bremen, an [independent route service](https://routing.openstreetmap.de) for people on foot planned ways of the same length (median 0.99, nine of ten between 0.88 and 1.08). On 99 pieces of recorded walks, each about 600 meters long, it guided to the end 97 times, and twice the map had no way there. The turns were tried with simulated positions that are wrong by 4 meters: "now" came 9 meters before the corner (median, nine of ten between 2 and 16).

**Understanding commands.** Sentences that were not used for training. "Other" counts sentences that got a wrong tool. The rest was answered with a question or left out.

| Test | Sentences | Right | Other |
|---|---:|---:|---:|
| Requests from [CLINC150](https://github.com/clinc/oos-eval), English | 284 | 79.6% | 1.4% |
| Questions of blind people about their pictures, [VizWiz](https://vizwiz.org), English | 2,116 | 71.1% | 3.6% |
| Time, alarms and volume from [MASSIVE](https://github.com/alexa/massive), German | 215 | 55.3% | 7.0% |
| Sentences about something else, English | 5,299 | 86.5% | 13.5% |

On top of that, 249 everyday sentences such as "Where am I?" always work, because they are in a fixed list. So do requests for places: the program knows about 340 ways to begin them and words for 150 kinds of places. One sentence takes about 10 microseconds.

**Speed**, measured on a PC with a Core i7-13700K and a GeForce RTX 3090, while other programs used about a quarter of the processor. The time counts from the picture of the camera to the decision what to say, with distances and names.

| Way | Model and input | Median | 95% of the pictures |
|---|---|---:|---:|
| NVIDIA graphics | medium, 640 | 30 ms | 52 ms |
| any graphics processor (WebGPU) | small, 512 | 47 ms | 66 ms |
| processor, 4 threads (OpenVINO) | small, 512 | 151 ms | 203 ms |
| processor, 4 threads (OpenVINO) | nano, 416 | 135 ms | 153 ms |
| processor, 4 threads | nano, 416 | 175 ms | 230 ms |
| processor, 2 threads | nano, 416 | 281 ms | 324 ms |

The setup measures your own computer. The package was tried on Windows 11 and on Ubuntu 24.04, both with x86 processors. For 64-bit ARM, its tests and both models gave the same results in an emulator, but nobody has tried it on a real device yet. Nobody has tried it on macOS either. Nothing was measured on a phone. `--calm` leaves out everything from the camera that is not a warning.

## Build and test

```sh
cargo test --features import,location
pip install ./edge
python edge/tests/test_package.py
```

A library that was built for another system can be packed as well: set `SENSATION_LIBRARY` to its path and `SENSATION_PLATFORM` to the name of the system, for example `manylinux_2_28_aarch64`.

`tools/train.py` trains the two command models again. It needs NumPy and PyTorch and takes half a minute. The sources of all sentences, of the test picture and of everything that the setup loads are in [NOTICE.md](NOTICE.md).
