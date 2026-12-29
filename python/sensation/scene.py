"""What the camera sees, in short sentences: directions, distances and the time until contact."""

import ctypes as c
import math
from dataclasses import dataclass
from functools import cache

from . import _native as n
from .core import Handle, Track

GROUPS = ("quiet", "obstacle", "person", "vehicle", "landmark", "worn")


@dataclass(frozen=True)
class Thing:
    name: str
    group: str = "quiet"
    width: float = 0.0
    height: float = 0.0


@cache
def thing(label: str) -> Thing:
    """What the label of a detector means: how it is called, what it is and how big it usually is. Unknown labels are quiet
    and keep their name."""
    data, out = label.encode(), n.Thing()
    name = c.create_string_buffer(4 * len(data) + 64)
    if n.thing(data, len(data), out, name, len(name)) < 0:
        raise ValueError(f"Not a usable label: {label!r}")
    return Thing(name.value.decode(), GROUPS[out.group], round(out.width, 3), round(out.height, 3))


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


def _numbers(distances):
    """Distances as the engine wants them: metres in the form (height, width)."""
    import numpy

    a = numpy.ascontiguousarray(distances, numpy.float32)
    if a.ndim != 2:
        raise ValueError("Distances have the form (height, width)")
    return a


class Sight(Handle):
    """What Scene and Look have in common. The names of the functions in the engine begin with _part."""

    _part, _names = "", ()

    def _call(self, what, *args):
        return getattr(n, f"{self._part}_{what}")(self._active(), *args)

    def _text(self):
        return n.text(getattr(n, self._part + "_text"), self._handle)

    def _name(self, class_id, nobody_knows="something"):
        return self._names[class_id] if class_id < len(self._names) else nobody_knows

    def _all(self, raw) -> list[Seen]:
        return [Seen(s.id, self._name(s.class_id), s.level, s.degrees, _known(s.metres), _known(s.seconds)) for s in raw]

    @property
    def ahead(self) -> Ahead | None:
        """The most urgent thing in the way after the newest picture. None if there are no distances or if nobody knows where
        the ground is: then nobody knows what is ahead, and that does not mean that nothing is there."""
        out = n.Ahead()
        with self._lock:
            self._call("ahead", out)
        return Ahead(out.id, out.level, out.degrees, _known(out.metres), _known(out.seconds), out.x, out.y) if out.known else None

    def say(self, now_ms: int, *, speaking=0) -> Say | None:
        """The one sentence that is worth saying now. speaking is the level of the sentence that is being spoken, 0 for
        silence. It holds back everything that is not more important."""
        about = n.Seen()
        with self._lock:
            level = self._call("say", int(now_ms), int(speaking), about)
            text = self._text() if level > 0 else ""
        if not text:
            return None
        return Say(level, text, self._name(about.class_id, ""), _known(about.degrees), _known(about.metres))

    def describe(self) -> str:
        """What is in front of me? Everything in the newest picture, the nearest first."""
        with self._lock:
            self._call("describe")
            return self._text()


class Scene(Sight):
    """Turns tracks into sentences. It never says that a way is free, because no camera and no model can know that.

    labels are the names of the detector in the order of its class numbers. view_degrees is what the camera sees from
    left to right: about 65 for most phones and laptops. aspect is the height of a picture divided by its width.
    camera_metres is about how high the camera is above the ground, and the distances correct it. off is how far all
    distances of a picture are usually wrong together, as a part of them: vision.Distances.OFF for the model of this
    package, 0.02 for a sensor that measures with light, and None if nobody knows their unit. Then only a visible ground
    gives it."""

    _part = "scene"

    def __init__(self, labels=(), *, view_degrees=65.0, aspect=0.75, camera_metres=1.3, off=None):
        handle = n.scene_open(view_degrees, aspect, camera_metres, off or math.inf)
        if not handle:
            raise ValueError("view_degrees must be from 10 to 150, aspect from 0.2 to 4 and camera_metres from 0.3 to 3")
        self._own(handle, n.scene_close)
        self.things = [t if isinstance(t, Thing) else thing(t) for t in labels]
        self._names = [t.name for t in self.things]
        for i, t in enumerate(self.things):
            name = t.name.encode()
            if n.scene_class(handle, i, name, len(name), GROUPS.index(t.group), t.width, t.height) != 0:
                raise ValueError(f"Not a usable thing: {t}")

    def reset(self):
        """After a change of the camera or the clock."""
        with self._lock:
            n.scene_reset(self._active())

    def up(self, captured_ms: int, x: float, y: float, z: float):
        """Which way was up when the picture was made, as the device feels it: x to the right in the picture, y down and z
        ahead. So the ground is known too while something hides it. Belongs before depth()."""
        with self._lock:
            n.scene_up(self._active(), captured_ms, x, y, z)

    def depth(self, captured_ms: int, distances):
        """Takes a picture of distances: metres in the form (height, width), from a model or a sensor.

        The ground in it makes them better. If off is None, all of them may be up to three times too near or ten times too
        far. 0 or nan means not measured, and if that is a third of the view ahead, nobody knows what is there. inf means
        that it is farther away than the sensor can see.
        Belongs before update() for the same picture. Only distances give warnings. Without them, say() names things and
        never gets beyond level 1. See vision.Distances for a model."""
        a = _numbers(distances)
        with self._lock:
            code = n.scene_depth(self._active(), captured_ms, a.ctypes.data, a.size, a.shape[1], a.shape[0])
        if code != 0:
            raise ValueError("The distances are too few, or not newer than the last ones")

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
        return self._all(out[:count])

    def look_for(self, name: str | None) -> bool:
        """Leads to a thing: its direction is said whenever it changes. None ends it. False if nobody knows the name."""
        want = None if name is None else thing(name).name
        ids = [i for i, known in enumerate(self._names) if known == want]
        with self._lock:
            n.scene_look_for(self._active(), ids[0] if ids else -1)
        return name is None or bool(ids)
