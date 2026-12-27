"""Positions, offline maps and the walking guide."""

import ctypes as c
import time as clock
from dataclasses import dataclass
from pathlib import Path

from . import _native as n
from .core import Handle


@dataclass(frozen=True)
class Fix:
    """A position. accuracy is in metres, time in seconds from any moment."""

    lat: float
    lon: float
    accuracy: float = 10.0
    time: float = 0.0


@dataclass(frozen=True)
class News:
    """Something that the map expects ahead. A map can be out of date, and a position is off by some metres.

    kind is crossing, steps, rails, stop, bollard, gate, barrier, lift, junction, works, street or position.
    look says what a camera could confirm: crossing, steps or nothing. places are the points on the map."""

    kind: str
    text: str
    metres: float | None = None
    look: str = ""
    places: tuple[tuple[float, float], ...] = ()


class Guide(Handle):
    """Announces crossings, traffic lights, steps, rails, bollards, stops and junctions while somebody walks.

    Feed it with about one position per second. It never says that a way is free or that somebody can cross."""

    def __init__(self, map):
        path = str(Path(map)).encode()
        error = c.create_string_buffer(600)
        handle = n.guide_open(path, len(path), error, len(error))
        if not handle:
            raise OSError(error.value.decode() or "The map cannot be read.")
        self._own(handle, n.guide_close)

    def _ask(self, question):
        with self._lock:
            n.guide_ask(self._active(), question)
            return n.text(n.guide_text, self._handle)

    def update(self, fix: Fix) -> list[News]:
        """Takes a new position and returns what is worth saying now."""
        raw = n.Fix(fix.lat, fix.lon, fix.accuracy, fix.time)
        with self._lock:
            count = n.guide_update(self._active(), c.byref(raw))
            if count < 0:
                raise ValueError(f"Not a position: {fix}")
            lines = n.text(n.guide_text, self._handle).splitlines() if count else []
        out = []
        for line in lines:
            kind, metres, look, places, text = line.split("\t")
            points = tuple(tuple(map(float, p.split(","))) for p in places.split())
            out.append(News(kind, text, float(metres) if metres else None, look, points))
        return out

    def facing(self, degrees: float):
        """The direction of a compass, in degrees from north. It counts while somebody stands."""
        with self._lock:
            n.guide_facing(self._active(), degrees)

    def here(self) -> str:
        """Where am I?"""
        return self._ask(1)

    def next(self) -> str:
        """What comes next?"""
        return self._ask(2)

    def around(self) -> str:
        """What is around me?"""
        return self._ask(3)

    @property
    def region(self) -> str:
        return self._ask(4).split("\t")[0]

    @property
    def date(self) -> str:
        """The day of the map data, for example 2026-12-26."""
        return self._ask(4).split("\t")[1]

    def expects(self) -> tuple[bool, bool]:
        """Is there a crossing, are there steps close ahead? For a camera that can confirm it."""
        crossing, steps = self._ask(5).split("\t")
        return crossing == "1", steps == "1"


class Receiver(Handle):
    """Positions from a receiver: com3, /dev/ttyACM0, gpsd, gpsd:host, tcp:host:port, udp:port, windows or auto."""

    def __init__(self, source="auto"):
        data = source.encode()
        handle = n.place_open(data, len(data))
        if not handle:
            raise OSError(f"I cannot read positions from {source!r}")
        self._own(handle, n.place_close)
        self.problem = None

    def next(self, wait=1.0) -> Fix | None:
        """The newest position, or None. problem then has a reason if there is a new one. It tries again by itself."""
        out = n.Fix()
        self.problem = None
        end = clock.monotonic() + wait
        while True:
            # Short steps, so that closing from another thread does not wait long.
            part = max(0.0, min(0.25, end - clock.monotonic()))
            with self._lock:
                code = n.place_next(self._active(), int(part * 1000), c.byref(out))
                if code == -7:
                    self.problem = n.text(n.place_text, self._handle)
            if code > 0:
                return Fix(out.lat, out.lon, out.accuracy, out.time)
            if code < 0 or clock.monotonic() >= end:
                return None


class Recording:
    """Plays a recorded walk (GPX) with its own timing, or faster. Has the same methods as Receiver."""

    def __init__(self, path, speed=1.0):
        self._track = read_gpx(path)
        if not self._track:
            raise OSError(f"{path} has no positions with a time")
        self._speed, self._at, self._start = max(float(speed), 0.01), 0, None
        self.problem = None

    def next(self, wait=1.0) -> Fix | None:
        if self._at >= len(self._track):
            clock.sleep(min(wait, 0.25))
            return None
        fix, now = self._track[self._at], clock.monotonic()
        if self._start is None:
            self._start = now - fix.time / self._speed
        left = self._start + fix.time / self._speed - now
        if left > wait:
            clock.sleep(wait)
            return None
        if left > 0:
            clock.sleep(left)
        self._at += 1
        return fix

    @property
    def finished(self) -> bool:
        return self._at >= len(self._track)

    def close(self):
        self._at = len(self._track)


def positions(source="auto"):
    """Opens a receiver, or a recorded walk as walk.gpx or walk.gpx@10 for ten times its speed."""
    name, _, speed = source.rpartition("@") if source.lower().rpartition("@")[0].endswith(".gpx") else (source, "", "1")
    if name.lower().endswith(".gpx"):
        return Recording(name, float(speed))
    return Receiver(source)


def read_gpx(path) -> list[Fix]:
    """The positions of a recorded walk. Points without a time are left out."""
    data = Path(path).read_bytes()
    room = data.count(b"<trkpt")
    out = (n.Fix * room)()
    count = n.gpx(data, len(data), out, room)
    return [Fix(f.lat, f.lon, f.accuracy, f.time) for f in out[: max(count, 0)]]


def import_map(source, target, region, progress=None) -> str:
    """Turns a file of OpenStreetMap (.osm.pbf) into a map for Guide. Returns what is in it."""
    texts = [str(Path(source)).encode(), str(Path(target)).encode(), region.encode()]
    result = c.create_string_buffer(1000)
    say = n.Progress(lambda text, size, _: progress(text[:size].decode()) if progress else None)
    code = n.map_import(*(x for t in texts for x in (t, len(t))), say, None, result, len(result))
    if code != 0:
        raise OSError(result.value.decode() or "The map cannot be made.")
    return result.value.decode()
