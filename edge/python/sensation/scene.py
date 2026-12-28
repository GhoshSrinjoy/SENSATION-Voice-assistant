"""What the camera sees, in short sentences: directions, distances and the time until contact."""

import ctypes as c
import math
from dataclasses import dataclass
from functools import cache
from pathlib import Path

from . import _native as n
from .core import Handle, Track

GROUPS = ("quiet", "obstacle", "person", "vehicle", "landmark", "worn")

# What a thing means for somebody who walks: spoken name, group, usual width and height in metres, other names.
# 0 means that the size differs too much to say anything about the distance. What is lower than 25 cm lies on the ground
# and is never the name of something in the way. Everything else is quiet:
# it is named when somebody asks, and it warns if it comes close. Worn things are only said when somebody looks for them.
# A door is no landmark, because a street has one every few metres: it is said when it is in the way or looked for.
_THINGS = """
person               | person 0.5 1.7
dog                  | person 0.3 0.55
horse                | person 0.6 1.8
cow                  | person 0.7 1.5
sheep                | person 0.4 0.8
wheelchair           | person 0.65 1.2
stroller             | person 0.55 1.0
bicycle              | vehicle 0.6 1.1    | tricycle
motorcycle           | vehicle 0.8 1.2    | motorbike
scooter              | vehicle 0.6 1.1
car                  | vehicle 1.8 1.5    | suv, sports car
van                  | vehicle 1.9 2.1
ambulance            | vehicle 2.0 2.6
rickshaw             | vehicle 1.2 1.7
truck                | vehicle 2.5 3.2    | heavy truck, pickup truck, fire truck
construction vehicle | vehicle 2.5 3.0    | machinery vehicle
bus                  | vehicle 2.5 3.0
train                | vehicle 3.0 3.8
bench                | obstacle 1.5 0.85
chair                | obstacle 0.5 0.9
stool                | obstacle 0.4 0.55
couch                | obstacle 1.9 0.85  | sofa
bed                  | obstacle 1.6 0.7
table                | obstacle 1.2 0.75  | diningtable, dinning table, dining table, desk
low table            | obstacle 1.0 0.45  | coffee table, side table
trash can            | obstacle 0.5 1.0   | trash bin can, waste container
fire hydrant         | obstacle 0.3 0.8
parking meter        | obstacle 0.3 1.4
traffic cone         | obstacle 0.35 0.7
street light         | obstacle 0 0       | street lights
pole                 | obstacle 0 0
bollard              | obstacle 0.15 0.95
tree                 | obstacle 0 0       | tree trunk
barrier              | obstacle 0 0       | hurdle, construction barrier
ladder               | obstacle 0 0
cart                 | obstacle 0.6 1.0   | trolley
suitcase             | obstacle 0.45 0.65 | luggage
box                  | obstacle 0 0       | storage box
barrel               | obstacle 0 0       | barrel/bucket
potted plant         | obstacle 0 0       | pottedplant, houseplant, flowerpot
door                 | obstacle 0.9 2.0
door handle          | landmark 0 0
stairs               | landmark 0 0
escalator            | landmark 0 0
elevator             | landmark 1.1 2.1
crosswalk            | landmark 0 0.01
bus stop             | landmark 0 0
traffic light        | landmark 0 0
stop sign            | landmark 0.75 0.75
crosswalk sign       | landmark 0.6 0.6
toilet               | landmark 0.4 0.75
sink                 | landmark 0 0
curb                 | quiet 0 0.12       | kerb
handrail             | quiet 0 0          | railing, banister
airplane             | quiet 0 0          | aeroplane
screen               | quiet 0 0          | tvmonitor, monitor/tv, tv
phone                | quiet 0 0          | cell phone, telephone
shoes                | worn 0 0           | sneakers, other shoes, leather shoes, boots, sandals, high heels, slippers, skating and skiing shoes
hat                  | worn 0 0           | helmet
glasses              | worn 0 0
gloves               | worn 0 0
belt                 | worn 0 0
tie                  | worn 0 0           | bow tie
jewelry              | worn 0 0           | bracelet, necklace, ring
watch                | worn 0 0
bag                  | worn 0 0           | handbag/satchel, handbag
backpack             | worn 0 0
mask                 | worn 0 0
headphones           | worn 0 0           | head phone, earphone
"""
# What else can stand in the way and keeps its name in a warning.
_LARGE = """air conditioner, awning, basket, bathtub, billiards, blackboard/whiteboard, boat, cabinet/shelf, carriage, cat, crane,
deer, dishwasher, donkey, duck, fan, fire extinguisher, flag, gas stove, goose, lamp, lantern, mirror, nightstand, oven, piano,
pig, printer, radiator, refrigerator, slide, speaker, speed limit sign, swan, swing, tent, traffic sign, tripod, umbrella,
washing machine/drying machine"""


@dataclass(frozen=True)
class Thing:
    name: str
    group: str = "quiet"
    width: float = 0.0
    height: float = 0.0


def _table():
    out = {}
    for line in _THINGS.strip().splitlines():
        name, what, others = (line + " | |").split("|")[:3]
        group, width, height = what.split()
        thing = Thing(name.strip(), group, float(width), float(height))
        out.update({n.strip(): thing for n in [name, *others.split(",")] if n.strip()})
    return out


THINGS = _table()


def _plain(label: str) -> str:
    return " ".join(label.lower().replace("_", " ").split())


@cache
def _never() -> set[str]:
    """The other 250 names that the public models know, from apple to zebra. Nobody walks into one of these. If one seems
    to be in the way, it is something else that looks like it, and then "something" confuses less than "donut"."""
    files = Path(__file__).with_name("labels").glob("*.txt")
    return {_plain(name) for f in files for name in f.read_text("utf8").splitlines()} - set(THINGS) - set(_plain(_LARGE).split(", "))


def thing(label: str) -> Thing:
    """What the label of a detector means. Unknown labels are quiet and keep their name."""
    key = _plain(label)
    return THINGS.get(key) or Thing(key.split("/")[0], height=0.1 if key in _never() else 0.0)


FRESH = 700  # milliseconds. Older distances say nothing about now, so they give no warnings


@dataclass(frozen=True)
class Seen:
    """One thing in the newest picture.

    level: 0 nothing special, 1 worth knowing, 2 comes closer, 3 contact is near.
    degrees: 0 is straight ahead, negative is left. metres is measured if there are distances, else estimated from the
    usual size. seconds is the time until contact. Both are None if they are unknown."""

    id: int
    name: str
    level: int
    degrees: float
    metres: float | None
    seconds: float | None


@dataclass(frozen=True)
class Ahead:
    """The most urgent thing in the way, measured with distances.

    metres is None if nothing is within twelve metres, seconds is None unless it comes closer. id is the track that it
    belongs to, or 0 if nobody has a name for it. x and y tell where it is in the picture, from 0 to 1."""

    id: int
    level: int
    degrees: float
    metres: float | None
    seconds: float | None
    x: float
    y: float


@dataclass(frozen=True)
class View:
    """Average brightness of a picture from 0 to 1, and its differences."""

    light: float
    contrast: float

    @property
    def blind(self) -> bool:
        """The lens is dark or covered. That must not be taken for an empty street."""
        return self.light < 0.03 or self.contrast < 0.012


def view(picture) -> View:
    """Does this picture show anything? About 0.1 ms."""
    address, size, width, height, stride, channels, hold = n.pixels(picture)
    out = n.View()
    code = n.view(address, size, width, height, stride, channels, out)
    del hold
    if code != 0:
        raise ValueError("The picture is too small or has a wrong form")
    return View(out.light, out.contrast)


@dataclass(frozen=True)
class Say:
    """A sentence. A higher level may interrupt a lower one.

    name, degrees and metres belong to the thing that it is about. name is empty if nobody has a name for it, and the
    numbers are None if they are unknown."""

    level: int
    text: str
    name: str = ""
    degrees: float | None = None
    metres: float | None = None


def _known(value):
    return None if math.isnan(value) else value


class Scene(Handle):
    """Turns tracks into sentences. It never says that a way is free, because no camera and no model can know that.

    labels are the names of the detector in the order of its class numbers. view_degrees is what the camera sees from
    left to right: about 65 for most phones and laptops. aspect is the height of a picture divided by its width.
    camera_metres is how high the camera is above the street. street is what your distances usually say about a level street
    one picture height below the horizon, see vision.Distances.STREET. It keeps a wall from being taken for the street."""

    def __init__(self, labels=(), *, view_degrees=65.0, aspect=0.75, camera_metres=1.4, street=None):
        handle = n.scene_open(view_degrees, aspect, camera_metres, street or 0.0)
        if not handle:
            raise ValueError("view_degrees must be from 10 to 150, aspect from 0.2 to 4 and camera_metres from 0.3 to 3")
        self._own(handle, n.scene_close)
        self.things = [t if isinstance(t, Thing) else thing(t) for t in labels]
        for i, t in enumerate(self.things):
            name = t.name.encode()
            if n.scene_class(handle, i, name, len(name), GROUPS.index(t.group), t.width, t.height) != 0:
                raise ValueError(f"Not a usable thing: {t}")

    def _name(self, class_id, nobody_knows="something"):
        return self.things[class_id].name if class_id < len(self.things) else nobody_knows

    def reset(self):
        """After a change of the camera or the clock."""
        with self._lock:
            n.scene_reset(self._active())

    def depth(self, captured_ms: int, distances):
        """Takes a picture of distances: numbers in the form (height, width), about in metres, from a model or a sensor.

        The street in it gives the exact scale, so all of them may be up to three times too near or ten times too far. But
        divide the millimetres of a depth camera by 1000. 0 or nan means not measured, and if that is a third of the view
        ahead, nobody knows what is there. inf means that it is farther away than the sensor can see.
        Belongs before update() for the same picture. Only distances give warnings. Without them, say() names things and never gets beyond level 1. See vision.Distances for a model."""
        import numpy

        a = numpy.ascontiguousarray(distances, numpy.float32)
        if a.ndim != 2:
            raise ValueError("Distances have the form (height, width)")
        with self._lock:
            code = n.scene_depth(self._active(), captured_ms, a.ctypes.data, a.size, a.shape[1], a.shape[0])
        if code != 0:
            raise ValueError("The distances are too few, or not newer than the last ones")

    @property
    def ahead(self) -> Ahead | None:
        """The most urgent thing in the way after the last update(). None if there are no distances or if no street is
        visible: then nobody knows what is ahead, and that does not mean that nothing is there."""
        out = n.Ahead()
        with self._lock:
            n.scene_ahead(self._active(), out)
        return Ahead(out.id, out.level, out.degrees, _known(out.metres), _known(out.seconds), out.x, out.y) if out.known else None

    def update(self, now_ms: int, tracks: list[Track]) -> list[Seen]:
        """Takes the tracks of the newest picture."""
        raw = (n.Track * len(tracks))()
        for r, t in zip(raw, tracks):
            r.id, r.observations = t.id, t.observations
            r.observation = n.Box(t.class_id, t.confidence, t.xyxy)
            r.velocity = t.velocity
        out = (n.Seen * len(tracks))()
        with self._lock:
            count = n.scene_update(self._active(), now_ms, raw, len(tracks), out)
        if count < 0:
            raise ValueError("At most 64 tracks per picture")
        return [Seen(s.id, self._name(s.class_id), s.level, s.degrees, _known(s.metres), _known(s.seconds)) for s in out[:count]]

    def look_for(self, name: str | None) -> bool:
        """Leads to a thing: its direction is said whenever it changes. None ends it. False if nobody knows the name."""
        want = None if name is None else thing(name).name
        ids = [i for i, t in enumerate(self.things) if t.name == want]
        with self._lock:
            n.scene_look_for(self._active(), ids[0] if ids else -1)
        return name is None or bool(ids)

    def say(self, now_ms: int, *, speaking=0) -> Say | None:
        """The one sentence that is worth saying now. speaking is the level of the sentence that is being spoken, 0 for
        silence. It holds back everything that is not more important."""
        about = n.Seen()
        with self._lock:
            level = n.scene_say(self._active(), now_ms, int(speaking), about)
            text = n.text(n.scene_text, self._handle) if level > 0 else ""
        if not text:
            return None
        return Say(level, text, self._name(about.class_id, ""), _known(about.degrees), _known(about.metres))

    def describe(self) -> str:
        """What is in front of me? Everything in the newest picture, the nearest first."""
        with self._lock:
            n.scene_describe(self._active())
            return n.text(n.scene_text, self._handle)
