"""What the camera sees, in short sentences: directions, distances and the time until contact."""

import ctypes as c
import math
from dataclasses import dataclass

from . import _native as n
from .core import Handle, Track

GROUPS = ("quiet", "obstacle", "person", "vehicle", "landmark", "worn")

# What a thing means for somebody who walks: spoken name, group, usual width and height in metres, other names.
# 0 means that the size differs too much to say anything about the distance. Everything else is quiet:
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
crosswalk            | landmark 0 0
bus stop             | landmark 0 0
traffic light        | landmark 0 0
stop sign            | landmark 0.75 0.75
crosswalk sign       | landmark 0.6 0.6
toilet               | landmark 0.4 0.75
sink                 | landmark 0 0
curb                 | quiet 0 0          | kerb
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


def thing(label: str) -> Thing:
    """What the label of a detector means. Unknown labels are quiet and keep their name."""
    key = " ".join(label.lower().replace("_", " ").split())
    return THINGS.get(key) or Thing(key.split("/")[0])


@dataclass(frozen=True)
class Seen:
    """One thing in the newest picture.

    level: 0 nothing special, 1 worth knowing, 2 comes closer, 3 contact is near.
    degrees: 0 is straight ahead, negative is left. metres is estimated from the usual size.
    seconds is the time until contact if everything goes on like this, aside how far to the right it passes then.
    The last three are None if they are unknown."""

    id: int
    name: str
    level: int
    degrees: float
    metres: float | None
    seconds: float | None
    aside: float | None


@dataclass(frozen=True)
class View:
    """shift is how fast the picture moves right and down because the camera turns, in picture sizes per second."""

    shift: tuple[float, float] | None
    light: float
    contrast: float

    @property
    def blind(self) -> bool:
        """The lens is dark or covered. That must not be taken for an empty street."""
        return self.light < 0.03 or self.contrast < 0.012


@dataclass(frozen=True)
class Say:
    """A sentence. A higher level may interrupt a lower one."""

    level: int
    text: str


class Scene(Handle):
    """Turns tracks into sentences. It never says that a way is free, because no camera and no model can know that.

    labels are the names of the detector in the order of its class numbers. view_degrees is what the camera sees from
    left to right: about 65 for most phones and laptops. aspect is the height of a picture divided by its width."""

    def __init__(self, labels=(), *, view_degrees=65.0, aspect=0.75):
        handle = n.scene_open(view_degrees, aspect)
        if not handle:
            raise ValueError("view_degrees must be from 20 to 150 and aspect from 0.2 to 4")
        self._own(handle, n.scene_close)
        self.focal = 0.5 / math.tan(math.radians(view_degrees) / 2)
        self.things = [t if isinstance(t, Thing) else thing(t) for t in labels]
        for i, t in enumerate(self.things):
            name = t.name.encode()
            if n.scene_class(handle, i, name, len(name), GROUPS.index(t.group), t.width, t.height) != 0:
                raise ValueError(f"Not a usable thing: {t}")

    def _name(self, class_id):
        return self.things[class_id].name if class_id < len(self.things) else "something"

    def reset(self):
        """After a change of the camera or the clock."""
        with self._lock:
            n.scene_reset(self._active())

    def picture(self, captured_ms: int, picture) -> View:
        """Compares a picture with the one before: did the camera turn, does it see anything? About 0.1 ms."""
        address, size, width, height, stride, channels, hold = n.pixels(picture)
        out = n.View()
        with self._lock:
            code = n.scene_picture(self._active(), captured_ms, address, size, width, height, stride, channels, out)
        del hold
        if code != 0:
            raise ValueError("The picture is too small or has a wrong form")
        return View(tuple(out.shift) if out.known else None, out.light, out.contrast)

    def update(self, now_ms: int, captured_ms: int, tracks: list[Track], *, shift=0.0, yaw_rate=None) -> list[Seen]:
        """Takes the tracks of the newest picture. Give shift from View, or yaw_rate in radians per second
        to the right from a gyroscope, so that a turning head does not look like a moving world."""
        if yaw_rate is not None:
            shift = -self.focal * yaw_rate
        raw = (n.Track * len(tracks))()
        for r, t in zip(raw, tracks):
            r.id, r.observations = t.id, t.observations
            r.observation = n.Box(t.class_id, t.confidence, t.xyxy)
            r.velocity = t.velocity
        out = (n.Seen * len(tracks))()
        with self._lock:
            count = n.scene_update(self._active(), now_ms, captured_ms, raw, len(tracks), shift, out)
        if count < 0:
            raise ValueError("At most 64 tracks per picture")
        known = lambda v: None if math.isnan(v) else v
        return [
            Seen(s.id, self._name(s.class_id), s.level, s.degrees, known(s.metres), known(s.seconds), known(s.aside))
            for s in out[:count]
        ]

    def look_for(self, name: str | None) -> bool:
        """Leads to a thing: its direction is said whenever it changes. None ends it. False if nobody knows the name."""
        want = None if name is None else thing(name).name
        ids = [i for i, t in enumerate(self.things) if t.name == want]
        with self._lock:
            n.scene_look_for(self._active(), ids[0] if ids else -1)
        return name is None or bool(ids)

    def say(self, now_ms: int, *, speaking=False) -> Say | None:
        """The one sentence that is worth saying now. speaking holds back everything that can wait."""
        with self._lock:
            level = n.scene_say(self._active(), now_ms, bool(speaking))
            return Say(level, n.text(n.scene_text, self._handle)) if level > 0 else None

    def describe(self) -> str:
        """What is in front of me? Everything in the newest picture, the nearest first."""
        with self._lock:
            n.scene_describe(self._active())
            return n.text(n.scene_text, self._handle)
