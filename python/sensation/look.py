"""What happens with one picture: distances, names, tracks, and the one sentence that is worth saying."""

import math
import statistics
from collections import deque

from .camera import now_ms
from .core import Sensation
from .scene import Say, Scene


class Look:
    """Takes one picture after the other. The live camera and the test with recorded walks both use it.

    detector takes a picture and returns (class_id, confidence, x1, y1, x2, y2), with .names. distances takes a picture
    and returns its distances, about in metres, see Scene.depth. Only distances give warnings. view_degrees is what the
    camera sees along the longer side of its pictures, so it stays the same if somebody turns the camera upright."""

    def __init__(self, detector, distances=None, *, view_degrees=65.0, camera_metres=1.4, session=None):
        self.detector, self.distances = detector, distances
        self.session, self._own = session or Sensation(), session is None
        self.scene, self.seen = None, []
        self.dropped = 0  # pictures whose names came too late to say anything about now
        self._form, self._view, self._height = None, view_degrees, camera_metres
        self._tracks, self._due, self._wanted, self._newest = [], 0, None, None
        self._steps, self._last, self._count = deque(maxlen=30), None, 0

    def __enter__(self):
        return self

    def __exit__(self, *args):
        self.close()

    def close(self):
        if self.scene is not None:
            self.scene.close()
        if self._own:
            self.session.close()

    def __call__(self, captured, picture, clock=now_ms):
        """Takes the next picture. captured is its time in milliseconds on the same clock as clock, now_ms() if you give none.

        A picture that is older than the last one is left out. After a much older one everything begins again, because
        then it is another clock."""
        captured, older = int(captured), 0 if self._newest is None else self._newest - int(captured)
        if 0 < older < 1000:
            return self.seen
        if older >= 1000:
            self._form = None
        elif self._newest == captured:
            captured += 1  # some clocks stand still for some milliseconds
        self._newest = captured
        height, width = picture.shape[:2]
        if self._form != (height, width):
            view = self._view if width >= height else math.degrees(2 * math.atan(math.tan(math.radians(self._view / 2)) * width / height))
            form = dict(view_degrees=view, aspect=height / width, camera_metres=self._height)
            scene = Scene(self.detector.names, street=getattr(self.distances, "STREET", None), **form)
            scene.look_for(self._wanted)
            # Another thread may still ask the old scene, so it is not closed here but forgotten.
            self.scene, self._form, self._tracks, self._due = scene, (height, width), [], 0
            self.session.reset()
        if self.distances is not None:
            self.scene.depth(captured, self.distances(picture))
        if captured >= self._due:
            begin = clock()
            boxes = _inside(self.detector(picture))
            now = max(clock(), captured)
            # Distances matter more than names. So names get at most a third of the time.
            self._due = captured + 3 * (now - begin) if self.distances is not None else 0
            try:
                self._tracks = self.session.track(int(now), captured, boxes)
            except ValueError:
                self._tracks, self.dropped = [], self.dropped + 1
            self._keep_pace(captured, now)
        self.seen = self.scene.update(int(clock()), self._tracks)
        return self.seen

    def _keep_pace(self, captured, now):
        """Slow computers get longer limits for the age of a picture, instead of throwing all of them away."""
        self._steps.append(max(now - captured, captured - (captured if self._last is None else self._last)))
        self._last, self._count = captured, self._count + 1
        if self._count in (1, 2, 5, 20) or self._count % 50 == 0:
            self.session.pace(int(statistics.median(self._steps)))

    def say(self, now, *, speaking=0) -> Say | None:
        return self.scene.say(now, speaking=speaking) if self.scene is not None else None

    @property
    def knows_the_way(self) -> bool:
        """Is there an answer to what is ahead? Not without distances, not if they are too old, and not if no ground is visible."""
        return self.scene is not None and self.scene.ahead is not None

    def look_for(self, name):
        self._wanted = name
        if self.scene is not None:
            self.scene.look_for(name)


def _inside(boxes) -> list:
    """Many detectors draw a little over the edge of the picture, and that must not cost the names of everything else."""
    out = []
    for kind, sure, *corners in boxes:
        x, y, r, b = (min(max(float(v), 0.0), 1.0) for v in corners)
        if r > x and b > y and sure >= 0:
            out.append((kind, min(float(sure), 1.0), x, y, r, b))
    return out if len(out) <= 64 else sorted(out, key=lambda o: -o[1])[:64]
