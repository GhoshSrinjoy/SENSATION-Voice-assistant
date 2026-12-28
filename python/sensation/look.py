"""What happens with one picture: distances, names, tracks, and the one sentence that is worth saying."""

import ctypes as c
import math

from . import _native as n
from .camera import now_ms
from .scene import Seen, Sight, _numbers, thing


class Look(Sight):
    """Takes one picture after the other. The live camera and the test with recorded walks both use it.

    detector takes a picture and returns (class_id, confidence, x1, y1, x2, y2), with .names. distances takes a picture
    and returns its distances in metres, see Scene.depth. If it has a number OFF, that says how far they are usually wrong
    together, see Scene. One of the two can be None: only distances give warnings, and only a detector says what something
    is. view_degrees is what the camera sees along the longer side of its pictures, so it stays the same if somebody turns
    the camera upright. up, if there is one, takes the time of a picture and says which way was up, see Scene.up."""

    _part = "look"

    def __init__(self, detector, distances=None, *, view_degrees=65.0, camera_metres=1.3, up=None, _navigator=None):
        if detector is None and distances is None:
            raise ValueError("A camera without a detector and without distances finds nothing.")
        self.detector, self.distances, self.up, self.seen = detector, distances, up, []
        self._more = dict(view_degrees=view_degrees) if getattr(distances, "OWN", False) else {}
        labels = [] if detector is None else list(detector.names)
        self._names = [thing(name).name for name in labels]
        names = "\n".join(labels).encode()
        form = (names, len(names), distances is not None, view_degrees, camera_metres, getattr(distances, "OFF", None) or math.inf)
        handle = _navigator._camera(*form) if _navigator else n.look_open(*form)
        if not handle:
            raise ValueError("view_degrees must be from 10 to 150 and camera_metres from 0.3 to 3")
        self._borrow(handle, _navigator) if _navigator else self._own(handle, n.look_close)

    def __call__(self, captured, picture, clock=now_ms) -> list[Seen]:
        """Takes the next picture. captured is its time in milliseconds on the same clock as clock, now_ms() if you give none.

        A picture that is older than the last one is left out. After a much older one everything begins again, because
        then it is another clock."""
        t, (height, width) = c.c_uint64(int(captured)), picture.shape[:2]
        with self._lock:
            todo = n.look_begin(self._active(), t, width, height)
        if todo < 0:
            raise ValueError(f"I cannot use a picture with {width} times {height} points.")
        if todo == 0:
            return self.seen
        if self.distances is not None:
            a, up = _numbers(self.distances(picture, **self._more)), self.up and self.up(captured)
            with self._lock:
                if up is not None:
                    n.look_up(self._active(), t.value, *up)
                code = n.look_distances(self._active(), t.value, a.ctypes.data, a.size, a.shape[1], a.shape[0])
            if code != 0:
                raise ValueError("The distances are too few, or not newer than the last ones")
        if todo == 2 and self.detector is not None:  # not every picture gets names, because distances matter more
            begin = clock()
            found = self.detector(picture)
            boxes = (n.Box * len(found))(*(n.Box(int(kind), sure, tuple(corners)) for kind, sure, *corners in found))
            with self._lock:
                n.look_names(self._active(), t.value, begin, clock(), boxes, len(found))
        out = (n.Seen * 64)()
        with self._lock:
            self.seen = self._all(out[: n.look_update(self._active(), int(clock()), out)])
        return self.seen

    @property
    def dropped(self) -> int:
        """How many pictures got their names too late to say anything about now."""
        with self._lock:
            return n.look_dropped(self._active())

    @property
    def knows_the_way(self) -> bool:
        """Is there an answer to what is ahead? Not without distances, not if they are too old, and not if no ground is visible."""
        return self.ahead is not None

    def look_for(self, name: str | None) -> bool:
        """Leads to a thing: its direction is said whenever it changes. None ends it. False if nobody knows the name."""
        data = (name or "").encode()
        with self._lock:
            return n.look_for(self._active(), data, len(data)) == 1
