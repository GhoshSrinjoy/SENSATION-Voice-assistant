# SENSATION

[![Android 8 or newer](https://img.shields.io/badge/Android-8%2B-3DDC84?logo=android&logoColor=white)](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/blob/main/docs/phone.md)
[![Python 3.10 or newer](https://img.shields.io/badge/Python-3.10%2B-3776AB?logo=python&logoColor=white)](#install-and-start)
[![Rust 1.94 or newer](https://img.shields.io/badge/Rust-1.94%2B-b7410e?logo=rust&logoColor=white)](https://rustup.rs)
[![Build and test](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/actions/workflows/package.yml/badge.svg?branch=main)](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/actions/workflows/package.yml)
[![Works offline](https://img.shields.io/badge/works-offline-15803d)](#how-it-works)
[![Understands English and German](https://img.shields.io/badge/understands-English_%7C_German-7c3aed)](#on-foot)
[![Early version, no safety device](https://img.shields.io/badge/status-early%2C_no_safety_device-b45309)](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/blob/main/docs/measurements.md)
[![Four trained models](https://img.shields.io/badge/models-4_on_Hugging_Face-d97706?logo=huggingface&logoColor=white)](#the-models)
[![MIT License](https://img.shields.io/badge/license-MIT-2563eb)](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/blob/main/LICENSE)
[![Last change](https://img.shields.io/github/last-commit/GhoshSrinjoy/SENSATION-Voice-assistant/main?label=last%20change)](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/commits/main)

SENSATION helps blind people to find their way on foot and to use a computer. It works offline. There is an app for Android phones and a program for Windows, Linux and macOS, and both have the same engine.

<p>
  <a href="https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/releases/latest/download/SENSATION.apk"><img src="https://raw.githubusercontent.com/GhoshSrinjoy/SENSATION-Voice-assistant/main/docs/images/download.png" width="340" alt="Download the app for Android 8 or newer"></a>
  <a href="https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant#on-a-computer"><img src="https://raw.githubusercontent.com/GhoshSrinjoy/SENSATION-Voice-assistant/main/docs/images/computer.png" width="340" alt="Set up a computer with Windows, Linux or macOS"></a>
</p>

<img src="https://raw.githubusercontent.com/GhoshSrinjoy/SENSATION-Voice-assistant/main/docs/images/walk.webp" width="854" alt="Six seconds of a recorded walk towards two benches in front of a house. Benches, flower pots and an air conditioner are marked with their distances. The program says: Bench slightly right, about 5 meters. Careful, bench slightly right! Careful, bench ahead!">

<sub>The boxes, distances and sentences are what the program measured and said at that moment. Video: [Walking in Bramwell, West Virginia](https://commons.wikimedia.org/wiki/File:Walking_in_Bramwell,_West_Virginia-CGdK9mVUfQw.webm) by James East, [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/), shortened and drawn on.</sub>

* **On foot** it knows from GPS and an offline map where you are, and it guides you to a place. With a camera it measures how far away things are and warns when something is in the way. Ask it in English or German.
* **At a computer** it listens and speaks, reads text aloud, describes pictures, sets alarms and controls the computer. This part understands English.

> **It cannot know whether a way is free or whether you can cross a street, and it never says so.** Speech recognition and the models can be wrong. The warnings of the camera were only checked with recorded walks and measured pictures, not yet on the street by somebody who depends on them. Keep using your cane, your dog and your ears.

## Install and start

### On a phone

**[Download the app](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/releases/latest/download/SENSATION.apk)** with your phone and open the file. It has 60 MB. The phone asks once whether your browser may install apps, because this one is in no store yet. [Here is every step](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/blob/main/docs/phone.md#get-the-app).

The app needs no computer, no commands and no look at the screen. Every page of the first start is spoken. You answer with the volume buttons, with your voice or with big buttons at the bottom of the screen, and TalkBack works as well.

<img src="https://raw.githubusercontent.com/GhoshSrinjoy/SENSATION-Voice-assistant/main/docs/images/app.png" width="854" alt="Three pages of the app. The first one says: Welcome to SENSATION. I can warn you about things in your way, tell you where you are, and lead you to a place. For that I use the camera, the position and the voice of this phone. What the camera sees never leaves this phone. I make mistakes. I cannot tell whether a street is free, and I do not replace your cane or your guide dog. You do not need the screen. Press the lower volume button for the next choice, and the upper one for the choice before. Hold one of them for a second to choose. Its button is Continue. The second one says: The map. You are in Berlin, Germany. I load a file with 100 megabytes and make a map of everything within 15 kilometers around you. After that the map needs no network. Its buttons are Load this map, and Without a map for now. The third one belongs to a walk and says: I am with you. Careful, person ahead! The camera can warn you now. I know your position. Its buttons are Ask me something, and Stop.">

1. It looks at the processor and the memory, recommends what fits this phone, and says how much it has to load: 42 MB for the camera.
2. It explains the microphone, the camera, the position and the notification before Android asks for them. You can go on without any of them.
3. It finds the map for the place where you are, loads everything, and measures how fast this phone really is. If warnings will come too late, it says so.
4. Hang the phone around your neck, start, and lock the screen. Ask it something at any time: hold a volume button, or press the button of your headphones.

It speaks with the voice of your phone and understands you with the speech recognition of your phone, whoever has made them. If that needs a network, it tells you before you allow the microphone.

The app is new, and most of it was only tried on virtual phones. [On your phone](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/blob/main/docs/phone.md) tells how to walk with it and what was tested.

### On a computer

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
| edge | for small computers that you carry: also warns about what is in the way, and names people, vehicles and common obstacles | 190 MB |
| standard | a better model that knows 365 kinds of things | 420 MB |
| full | the best model, reads text and answers questions about a picture | 1.1 GB |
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
Person slightly left, about 2 meters.
Now on Bahnhofsplatz.
4 traffic lights slightly right, about 4 meters.
> Wo bin ich?
Bahnhofsplatz, near number 15, in Bahnhofsvorstadt, Mitte, Bremen. The position can be wrong by 10 meters.
> Where is the nearest bus stop?
Bus stop Hauptbahnhof K, 65 meters to the southeast. Then bus stop Hauptbahnhof, 70 meters to the south. Then bus stop Hauptbahnhof J, 70 meters to the southeast. To go to the first one, say: take me there.
Careful, person ahead!
> Take me there
The way to bus stop Hauptbahnhof K: 85 meters, about 1 minute. First 40 meters along a path, then the way bends to the left.
Careful, person slightly left!
Careful, person ahead!
Careful, person ahead!
I have no position. The map is silent until I have one.
Careful, person ahead!
I have a position again.
Careful, person slightly left!
> What is in front of me?
Person on the left, about 1.5 meters. Cabinet on the right, about 2.5 meters. 3 people slightly left, about 2.5 meters. 3 people ahead, about 6 meters. Bus on the left, about 6 meters. Street light on the left, about 15 meters.
In 30 meters: on the right 27 steps up, with handrail.
```

</details>

Say where you want to go, and it plans the way on the map in your computer. It announces every turn, crossings, steps, stops and bollards:

<img src="https://raw.githubusercontent.com/GhoshSrinjoy/SENSATION-Voice-assistant/main/docs/images/way.png" width="854" alt="Map of the way from the market square in Bremen to the main station, with eight numbered places and what is said there. 1: Now turn right into Sögestraße. 2: In 20 meters: crossing with traffic light, with sound signal, tactile paving. 3: Now turn left into Herdentor. 4: In 15 meters: tram stop Herdentor on the left. 5: Now turn right into Herdentorsteinweg. 6: In 15 meters: bollard. 7: In 20 meters: steps, with handrail. 8: You are near station Bremen Hauptbahnhof. It should be about 5 meters to your right.">

<sub>The sentences come from a test with simulated positions along this way. Map data © [OpenStreetMap](https://www.openstreetmap.org/copyright) contributors.</sub>

[On foot](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/blob/main/docs/walking.md) tells how to carry the camera of a computer, what you can ask, and how to test it on your own streets.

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
* **Every computer is different.** The setup tries the graphics processor and the main processor, compares their results and keeps the fastest one that is right. If that one gets slow or fails on the way, the other one goes on. A device that is too slow for everything keeps the warnings and leaves out the names of things.

In flats that a laser scanner has measured as well, the distance to the nearest thing in the way was usually wrong by 14 centimeters. On recorded walks it announced 44 of 47 things in time that came closer than 2.5 meters in the way. At random moments it would be 30 of them, because it speaks often in busy streets. What is lower than about 25 centimeters, such as a kerb or a hole, gives no warning at all, and a fast car is announced less than a second before. [How well and how fast](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/blob/main/docs/measurements.md) has all numbers, how they were measured, and what does not work well.

## The models

Four models were trained for this project, and you can use them in your own programs too. The page of each one is its data sheet: how it was trained, with which data, how well it works, and what it cannot do.

| Model | What it does | Size | Where it runs |
|---|---|---|---|
| [SENSATION Distance](https://huggingface.co/Srinjoy99/sensation-distance) | says how far away everything in a picture is | 8.6 million parameters, 17 MB | in the app and on a computer |
| [SENSATION Commands](https://huggingface.co/Srinjoy99/sensation-commands) | understands 55 commands in English and German | two files with 1.6 MB and 0.46 MB | in the app and on a computer |
| [SENSATION Detector Small](https://huggingface.co/Srinjoy99/sensation-detector-small) | finds 376 kinds of things, among them doors, stairs, crosswalks, kerbs and poles | 10.7 million parameters | on a computer, if you choose it |
| [SENSATION Detector Nano](https://huggingface.co/Srinjoy99/sensation-detector-nano) | the same with a quarter of the work, for slower devices | 4 million parameters | on a computer, if you choose it |

The two detectors are new. They miss many stairs and all elevators, so the app and the setup still take the public ones. To try one on a computer, load it with the command `hf` of the package [huggingface_hub](https://pypi.org/project/huggingface-hub/):

```sh
hf download Srinjoy99/sensation-detector-small onnx/model.onnx --local-dir sensation-detector-small
sensation setup --model sensation-detector-small/onnx/model.onnx
```

`sensation setup --model none` goes back to the public ones.

## What is where

| Folder | What is in it |
|---|---|
| [python](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/tree/main/python/sensation) | the package and the command: checks the computer, sets it up, runs the models |
| [engine](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/tree/main/engine) | the shared engine in Rust: navigation, vision, language, and the navigator that decides what to say. It needs no Python and has a C interface |
| [platforms/android](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/tree/main/platforms/android) | the app for Android, in Kotlin around the same engine |
| [assistant](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/tree/main/assistant) | the voice assistant for the desktop, in Rust |
| [training](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/tree/main/training) | the sentences and the programs that train the language part and the model for distances |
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

The app needs Java 21 and the [command-line tools of Android](https://developer.android.com/studio#command-line-tools-only), with `ANDROID_HOME` set to their folder. The build itself loads what else is missing. The last line builds the app and puts it on the phone that is connected:

```sh
sdkmanager --licenses
sdkmanager "ndk;29.0.14206865"
rustup target add aarch64-linux-android x86_64-linux-android
cd platforms/android
./gradlew :app:installDebug
```

What was built somewhere else can be packed as well: set `SENSATION_LIBRARY` to the path of the engine, `SENSATION_DESKTOP` to the path of the voice assistant, and `SENSATION_PLATFORM` to the name of the system, for example `manylinux_2_28_aarch64`. `training/train.py` trains the two command models again. It needs NumPy and PyTorch and takes half a minute. `training/distance.py` trains the model for distances. That takes a fast graphics card, 204,000 photographs and a night. The sources of all sentences, of the test picture and of everything that the setup loads are in [NOTICE.md](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/blob/main/NOTICE.md).

## Next steps

1. Try the app on more real phones, and put it into a store, so that it installs and updates with one touch. Then the same for the iPhone. The engine is ready for its laser scanner: with real pictures of one, it is usually wrong by 1 centimeter.
2. Record walks with the consent of everybody involved, together with blind people and mobility trainers, and check which warnings come, how early they come and which are wrong.
3. Learn from such recordings what stays invisible today: kerbs, open doors, branches at head height and other things without a name in the public models.

## License

The code is under the [MIT License](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/blob/main/LICENSE), and the four trained models are under the Apache License 2.0. The sentences, pictures, maps and parts that others have made keep their own licenses. [NOTICE.md](https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant/blob/main/NOTICE.md) names all of them.
