# In your own program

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
* `Scene` turns these tracks into sentences with direction and distance. Give it a picture of distances in meters as well, and it finds the ground in it, measures what is in the way and warns. `scene.ahead` is the most urgent thing in numbers, and `None` means that nobody knows, not that the way is free.
* The distances can come from a model or from a sensor such as a depth camera or a laser scanner. `off` says how far all distances of a picture are usually wrong together: `Distances.OFF` for the model of this package, and 0.02 for a sensor that measures with light. If the device feels which way is up, pass that with `scene.up`. Then the ground is known too while something hides it.
* `Guide` knows the map: what comes next, where a place is and how to get there. `Receiver` reads GPS receivers and `import_map` turns a file of OpenStreetMap into a map.
* `sensation.vision.Detector` and `Distances` run the two models with ONNX Runtime, on the processor or on graphics from NVIDIA, AMD, Intel and Apple. The one for distances is part of the package: `Distances()(picture, view_degrees=65)` returns meters for every second point of what it sees. It has to know how many degrees the camera sees along the longer side.
* `Look` puts the last three together for one picture after the other. Without a detector it still warns, and without distances it only names things:

```python
from sensation import Look, install
from sensation.camera import now_ms

config = install.Config.load()  # what the setup has found out
with Look(install.open_detector(config), install.open_distances(config)) as look:
    for picture in my_camera():
        look(now_ms(), picture)
        if say := look.say(now_ms()):
            print(say.level, say.text, look.ahead)
```

For phones and devices without Python, `cargo build --release --lib --manifest-path engine/Cargo.toml` makes a native library with the interface in [sensation.h](../engine/include/sensation.h). Rust programs can use the crate directly. [The app for Android](../platforms/android) shows how: a small bridge in `native` connects the crate with Kotlin, and the app only passes on what the camera, the satellites, the compass and the microphone give.

The whole navigator is in this library. It has no clock, threads or devices of its own: your program passes the time, distances and boxes of the pictures, positions and questions, and gets back what to say and show. `sensation_ways` decides when it is time to run a model in another way, because the graphics processor has become slow or has failed.

If you ask a model of your own about a picture, ask `sensation_cannot` first. It knows the questions that no camera may answer, such as whether the light is green, and what to say instead.

## Connect it to another program

With `--json` every event is one JSON object in one line, and positions, directions and questions can come in the same way. So a phone, a vibrating belt or another program can use it without knowing Python.

```sh
sensation walk --json --camera none --gps none --map bremen
{"fix": [53.0759, 8.8072, 5.0, 0]}
{"facing": 90}
{"ask": "What is around me?"}
```

An event has a `kind` (camera, map, answer, status or problem), a `level` from 0 to 3, a `text`, the direction in `degrees` and a `pattern` for vibration in milliseconds.
