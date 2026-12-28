# SENSATION

[![Python 3.10 or newer](https://img.shields.io/badge/Python-3.10%2B-3776AB?logo=python&logoColor=white)](edge/README.md#install-and-start)
[![Rust 1.94 or newer](https://img.shields.io/badge/Rust-1.94%2B-b7410e?logo=rust&logoColor=white)](https://rustup.rs)
[![Runs on Windows and Linux](https://img.shields.io/badge/runs_on-Windows_%7C_Linux-475569)](edge/README.md#how-well-and-how-fast)
[![Works offline](https://img.shields.io/badge/works-offline-15803d)](#how-it-works)
[![Understands English and German](https://img.shields.io/badge/understands-English_%7C_German-7c3aed)](#the-navigator)
[![Early version, no safety device](https://img.shields.io/badge/status-early%2C_no_safety_device-b45309)](edge/README.md#how-well-and-how-fast)
[![Last change](https://img.shields.io/github/last-commit/GhoshSrinjoy/SENSATION-Voice-assistant/master?label=last%20change)](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/commits/master)

SENSATION helps blind people to find their way on foot and to use a computer. It works offline.

<img src="docs/images/walk.webp" width="854" alt="Six seconds of a recorded walk towards two benches in front of a house. Benches, flower pots and an air conditioner are marked with their distances. The program says: Bench slightly right, about 5 meters. Bench ahead, about 5 meters. Careful, bench slightly right! Careful, something ahead! The last one is the wall of the house.">

<sub>The boxes, distances and sentences are what the program measured and said at that moment. Video: [Walking in Bramwell, West Virginia](https://commons.wikimedia.org/wiki/File:Walking_in_Bramwell,_West_Virginia-CGdK9mVUfQw.webm) by James East, [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/), shortened and drawn on.</sub>

It has two parts:

* **[The navigator](edge/README.md)** is a program without any window, and a Python package for your own programs. It knows from GPS and an offline map where you are, guides you on foot, measures with a camera how far away things are and warns when something is in the way. You can ask it in English or German.
* **The desktop assistant** listens and speaks, reads text aloud, describes pictures, sets alarms and controls a computer. It understands English.

> **Nothing in here can know whether a way is free or whether you can cross a street, and it never says so.** Speech recognition and the models can be wrong. The warnings of the camera were only checked with recorded walks, not yet by somebody who depends on them. Keep using your cane, your dog and your ears.

## The navigator

You need Python 3.10 or newer and, as long as there are no ready packages, [Rust](https://rustup.rs) 1.94 or newer.

```sh
pip install "sensation-edge @ git+https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant#subdirectory=edge"
sensation-edge map bremen
sensation-edge
```

The second line loads a map. Write the name of your own region there. The first start checks the computer, recommends one of four levels, installs it and measures that it really works. After that it needs no connection.

<img src="docs/images/check.png" width="854" alt="Output of sensation-edge check. It names the processor, the graphics and the system, recommends the level full for this computer and says why. Then it explains the levels core, light, standard and full and how much each one loads.">

It speaks and writes one plain sentence after the other, and the most urgent one comes first. You can ask at any time. This session played a recorded video and a recorded GPS track:

<img src="docs/images/talk.png" width="854" alt="A session in a terminal with questions, answers and warnings. The same session follows as text.">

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

<img src="docs/images/way.png" width="854" alt="Map of the way from the market square in Bremen to the main station, with eight numbered places and what is said there. 1: Now turn right into Sögestraße. 2: In 20 meters: crossing with traffic light, with sound signal, tactile paving. 3: Now turn left into Herdentor. 4: In 15 meters: tram stop Herdentor on the left. 5: Now turn right into Herdentorsteinweg. 6: In 15 meters: bollard. 7: In 20 meters: steps, with handrail. 8: You are near station Bremen Hauptbahnhof. It should be about 5 meters to your right.">

<sub>The sentences come from a test with simulated positions along this way. Map data © [OpenStreetMap](https://www.openstreetmap.org/copyright) contributors.</sub>

On recorded walks that it had never seen, it announced 14 of 18 things in time that came closer than 2.5 meters in the way. What is lower than about 25 centimeters, such as a kerb or a hole, gives no warning at all, and a fast car is announced less than a second before. The [package instructions](edge/README.md) show every command, how to use it from Python, Rust, C or any other program, how all of this was measured, and what does not work well.

## How it works

```mermaid
flowchart LR
    accTitle: How the navigator works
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
* **The map** is a file on your computer. Positions, pictures and questions are never sent anywhere.
* **Every computer is different.** The setup tries the graphics processor and the main processor, compares their results and keeps the fastest one that is right.

## The desktop assistant

Build it on Windows with the MSVC toolchain of Rust and the C++ build tools, or on Linux with the ALSA headers and pkg-config. The setup needs a connection, curl and tar to load the models for speech and pictures, and it checks every file. After that everything runs on your computer. The internet is switched off unless you turn it on in the settings, and only the question "Where am I?" uses it.

```sh
cargo run --release --locked -- text       # type instead of speaking
cargo run --release --locked -- setup      # load the models for speech and pictures
cargo run --release --locked -- practice   # speak with it
```

This is what `text` looks like:

```
Practice mode: nothing is really carried out. Type what you would say.
> what time is it
9:39 AM
> set a timer for ten minutes
Timer for 10 minutes is running.
> shut down the computer
Shut down the computer? If yes, say: confirm shut down.
> yes
Not done.
```

`text` and `practice` only say what they would do. Once you know the commands, `sensation` without anything behind it carries them out, and `sensation text real` does the same for typed sentences. Before it shuts the computer down or ends a program by force, you have to say a whole sentence such as "confirm shut down".

* `sensation look photo.jpg` describes a picture. With `read` behind it, it reads the text in the picture.
* `sensation understand` shows how it understands typed sentences.
* `sensation walk bremen.map walk.gpx` shows what the map would have said on a recorded walk.

Models, maps and settings are in one folder of your user account. Set `SENSATION_HOME` to choose another one, or put a folder `sensation-data` next to the program, for example on a USB stick.

## Only the language part

This turns sentences into proposals for a program. It needs no microphone, no camera and no download, and it never carries anything out.

```sh
cargo run --release --manifest-path edge/Cargo.toml -- route
```

| You type | Tool | Status |
|---|---|---|
| What time is it? | time | propose |
| Turn off the computer | shutdown | confirm |
| Turn off the light | none | abstain |
| Fahr den PC nicht runter | none | abstain |
| Was ist vor mir? | look | propose |
| Open | none | clarify |

`clarify` means that something is missing or that it is not sure enough. A program that uses this should ask before everything that is marked with `confirm`, and it should always be possible to cancel. The desktop assistant has its own parser and its own checks.

## Next steps

1. Test it on phones and small computers, with heat and battery use over hours, and build an app with speech, vibration and screen reader support around the native library.
2. Record walks with the consent of everybody involved, together with blind people and mobility trainers, and check which warnings come, how early they come and which are wrong.
3. Learn from such recordings what stays invisible today: kerbs, open doors, branches at head height and other things without a name in the public models.

## Checks

```sh
cargo test --locked
cargo test --locked --manifest-path edge/Cargo.toml --features import,location
cargo run --release --manifest-path edge/Cargo.toml -- bench
pip install ./edge
python edge/tests/test_package.py
```

The package was tried on Windows 11 and Ubuntu 24.04 with x86 processors, and in an emulator for 64-bit ARM. The workflow in [edge.yml](.github/workflows/edge.yml) can build and try it on Linux, macOS and Windows as soon as Actions is switched on for this repository.
