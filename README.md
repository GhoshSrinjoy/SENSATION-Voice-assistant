# SENSATION

[![Python 3.10 or newer](https://img.shields.io/badge/Python-3.10%2B-3776AB?logo=python&logoColor=white)](#install-and-start)
[![Rust 1.94 or newer](https://img.shields.io/badge/Rust-1.94%2B-b7410e?logo=rust&logoColor=white)](https://rustup.rs)
[![Build and test](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/actions/workflows/package.yml/badge.svg?branch=main)](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/actions/workflows/package.yml)
[![Works offline](https://img.shields.io/badge/works-offline-15803d)](#how-it-works)
[![Understands English and German](https://img.shields.io/badge/understands-English_%7C_German-7c3aed)](#on-foot)
[![Early version, no safety device](https://img.shields.io/badge/status-early%2C_no_safety_device-b45309)](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/blob/main/docs/measurements.md)
[![Last change](https://img.shields.io/github/last-commit/GhoshSrinjoy/SENSATION-Voice-assistant/main?label=last%20change)](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/commits/main)

SENSATION helps blind people to find their way on foot and to use a computer. It works offline.

<img src="https://raw.githubusercontent.com/GhoshSrinjoy/SENSATION-Voice-assistant/main/docs/images/walk.webp" width="854" alt="Six seconds of a recorded walk towards two benches in front of a house. Benches, flower pots and an air conditioner are marked with their distances. The program says: Bench slightly right, about 5 meters. Bench ahead, about 5 meters. Careful, bench slightly right! Careful, something ahead! The last one is the wall of the house.">

<sub>The boxes, distances and sentences are what the program measured and said at that moment. Video: [Walking in Bramwell, West Virginia](https://commons.wikimedia.org/wiki/File:Walking_in_Bramwell,_West_Virginia-CGdK9mVUfQw.webm) by James East, [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/), shortened and drawn on.</sub>

* **On foot** it knows from GPS and an offline map where you are, and it guides you to a place. With a camera it measures how far away things are and warns when something is in the way. Ask it in English or German.
* **At a computer** it listens and speaks, reads text aloud, describes pictures, sets alarms and controls the computer. This part understands English.

> **It cannot know whether a way is free or whether you can cross a street, and it never says so.** Speech recognition and the models can be wrong. The warnings of the camera were only checked with recorded walks, not yet by somebody who depends on them. Keep using your cane, your dog and your ears.

## Install and start

You need Python 3.10 or newer and, as long as there are no ready packages, [Rust](https://rustup.rs) 1.94 or newer.

```sh
pip install "git+https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant"
sensation
```

There is one package and one command. The first start does the rest:

1. It checks the processor, the memory, the graphics processor and the system.
2. It shows the options and recommends the best one for this computer. Enter takes it. It also speaks, unless a screen reader reads everything already, and says how much it has to load. Without a keyboard nothing is lost: after a minute it takes the recommended one.
3. It installs what this option needs. Every file has a fixed version and is compared with its checksum.
4. It measures how fast this computer really is, also when it has worked for some seconds and gets warm. It tries every way to run the models, compares the results with those of the main processor, and keeps the best one that is fast enough. A way that is fast but wrong is not used.
5. It starts. From then on it needs no connection, and it never sends pictures, positions or questions anywhere.

| Option | What it can do | Loads about |
|---|---|---:|
| core | walking guide with offline maps, commands in English and German, no camera | nothing |
| edge | for small computers that you carry: also warns about what is in the way, and names people, vehicles and common obstacles | 290 MB |
| standard | a better model that knows 365 kinds of things | 510 MB |
| full | the best model, reads text and answers questions about a picture | 1.2 GB |
| desktop | an extra for each of them: the voice assistant that controls a computer | 810 MB |

<img src="https://raw.githubusercontent.com/GhoshSrinjoy/SENSATION-Voice-assistant/main/docs/images/check.png" width="854" alt="Output of sensation check. It names the processor, the graphics and the system. Then it explains the options core, edge, standard and full and the extra desktop, and how much each one loads. At the end it recommends the option full for this computer and says why.">

`sensation check` shows this and changes nothing. `sensation setup` asks you again, and `sensation setup edge` takes the option that you name. If your `pip` belongs to another Python, write `python -m pip`.

Models and maps are kept in `%LOCALAPPDATA%\Sensation` on Windows and in `~/.local/share/sensation` on Linux. To keep them somewhere else, for example on a bigger drive, set the environment variable `SENSATION_HOME` to that folder.

## Use it

| Command | What it does |
|---|---|
| `sensation` | sets up what is missing and starts to guide you |
| `sensation map bremen` | loads an offline map. Write the name of your own region |
| `sensation walk --camera 1 --gps com3` | guides you with another camera and a GPS receiver at a serial port |
| `sensation way --from 53.0759,8.8072 Hauptbahnhof` | shows the way to a place before you walk it |
| `sensation look photo.jpg` | says what is in a picture |
| `sensation desktop` | the voice assistant that controls a computer |
| `sensation doctor` | finds out what does not work and says what to do |
| `sensation bench` | measures how fast it is |

### On foot

It speaks and writes one plain sentence after the other, and the most urgent one comes first. A screen reader or a braille display can follow it. You can ask at any time. This session played a recorded video and a recorded GPS track:

<img src="https://raw.githubusercontent.com/GhoshSrinjoy/SENSATION-Voice-assistant/main/docs/images/talk.png" width="854" alt="A session in a terminal with questions, answers and warnings. The same session follows as text.">

<details>
<summary>The session as text</summary>

```
Ready. Type a question, or help. Type quit to end.
Traffic light ahead, about 15 meters.
Now on Bahnhofsplatz.
2 traffic lights slightly right, about 15 meters.
> Wo bin ich?
Bahnhofsplatz, near number 15. The position can be wrong by 10 meters.
> Where is the nearest bus stop?
Bus stop Hauptbahnhof K, 65 meters to the southeast. Then bus stop Hauptbahnhof, 70 meters to the south. Then bus stop Hauptbahnhof J, 70 meters to the southeast. To go to the first one, say: take me there.
Careful, bicycle ahead!
Person ahead, about 4 meters.
Careful, person ahead!
> Take me there
The way to bus stop Hauptbahnhof K: 85 meters, about 1 minute. First 40 meters along a path, then the way bends to the left.
Careful, something ahead!
Careful, person ahead!
Careful, person ahead!
> What is in front of me?
2 people slightly left, about 3 meters. Person on the left, about 3 meters. Lamp on the right, about 6 meters. 4 people ahead, about 7 meters. Bus slightly left, about 10 meters.
Careful, person ahead!
In 30 meters: on the right 27 steps up, with handrail.
```

</details>

Say where you want to go, and it plans the way on the map in your computer. It announces every turn, crossings, steps, stops and bollards:

<img src="https://raw.githubusercontent.com/GhoshSrinjoy/SENSATION-Voice-assistant/main/docs/images/way.png" width="854" alt="Map of the way from the market square in Bremen to the main station, with eight numbered places and what is said there. 1: Now turn right into Sögestraße. 2: In 20 meters: crossing with traffic light, with sound signal, tactile paving. 3: Now turn left into Herdentor. 4: In 15 meters: tram stop Herdentor on the left. 5: Now turn right into Herdentorsteinweg. 6: In 15 meters: bollard. 7: In 20 meters: steps, with handrail. 8: You are near station Bremen Hauptbahnhof. It should be about 5 meters to your right.">

<sub>The sentences come from a test with simulated positions along this way. Map data © [OpenStreetMap](https://www.openstreetmap.org/copyright) contributors.</sub>

[On foot](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/blob/main/docs/walking.md) tells how to carry the camera, what you can ask, and how to test it on your own streets.

### At a computer

`sensation setup desktop` adds the voice assistant, and `sensation desktop practice` lets you try it: it listens and speaks, but only says what it would do. [At a computer](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/blob/main/docs/desktop.md) tells the rest.

### In your own program

```python
from sensation import Navigator

with Navigator(camera=0, gps="auto", map="bremen.map", on_event=print) as nav:
    nav.ask("What is in front of me?")
    input()
```

Every part also works alone, and `sensation walk --json` serves programs in any other language. The engine itself has a C interface and runs without Python. See [In your own program](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/blob/main/docs/programs.md).

## How it works

```mermaid
flowchart LR
    accTitle: How SENSATION guides somebody on foot
    accDescr: The picture of the camera goes to a model that names things and to one that measures distances. Both find the ground and what is in the way. GPS and the offline map go to the walking guide. A question goes to the language part. All of them lead to one sentence at a time, which is spoken and written.
    camera([Camera]) --> names[Names things]
    camera --> metres[Measures distances]
    names --> scene[Finds the ground and<br>what is in the way]
    metres --> scene
    gps([GPS]) --> guide[Walking guide:<br>turns, crossings, steps]
    map[(Offline map)] --> guide
    question([Question in English<br>or German]) --> words[Language part]
    words --> scene
    words --> guide
    scene --> say[One sentence at a time,<br>the most urgent first]
    guide --> say
    say --> out([Voice, screen reader,<br>braille, other programs])
```

* **What is in the way** is decided by measured distances. So a wall or a post counts even if no model has a name for it, and then it is called "something".
* **The map** is a file on your computer. Positions, pictures and questions stay there.
* **Every computer is different.** The setup tries the graphics processor and the main processor, compares their results and keeps the fastest one that is right. If that one gets slow or fails on the way, the other one goes on.

On recorded walks that it had never seen, it announced 14 of 18 things in time that came closer than 2.5 meters in the way. What is lower than about 25 centimeters, such as a kerb or a hole, gives no warning at all, and a fast car is announced less than a second before. [How well and how fast](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/blob/main/docs/measurements.md) has all numbers, how they were measured, and what does not work well.

## What is where

| Folder | What is in it |
|---|---|
| [python](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/tree/main/python/sensation) | the package and the command: checks the computer, sets it up, runs the models |
| [engine](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/tree/main/engine) | the shared engine in Rust: navigation, vision, language, and the navigator that decides what to say. It needs no Python and has a C interface |
| [assistant](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/tree/main/assistant) | the voice assistant for the desktop, in Rust |
| [training](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/tree/main/training) | the sentences and the program that trains the language part |
| [tests](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/tree/main/tests) | the tests of the whole package |
| [docs](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/tree/main/docs) | everything that is too long for this page |

## Build and test

```sh
cargo test --manifest-path engine/Cargo.toml --features import,location
cargo test --manifest-path assistant/Cargo.toml
pip install .
python tests/test_package.py
```

`pip install .` builds only the engine, which takes less than a minute on a PC. The voice assistant for the desktop takes some minutes and about 4 GB of disk space, so only `sensation setup desktop` builds it.

What was built somewhere else can be packed as well: set `SENSATION_LIBRARY` to the path of the engine, `SENSATION_DESKTOP` to the path of the voice assistant, and `SENSATION_PLATFORM` to the name of the system, for example `manylinux_2_28_aarch64`. `training/train.py` trains the two command models again. It needs NumPy and PyTorch and takes half a minute. The sources of all sentences, of the test picture and of everything that the setup loads are in [NOTICE.md](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/blob/main/NOTICE.md).

## Next steps

1. An app that anybody can install without Python or a terminal, for Android first and then for the iPhone. It uses the same engine.
2. Record walks with the consent of everybody involved, together with blind people and mobility trainers, and check which warnings come, how early they come and which are wrong.
3. Learn from such recordings what stays invisible today: kerbs, open doors, branches at head height and other things without a name in the public models.
