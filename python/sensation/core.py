"""Commands and object tracks: one session per camera or microphone."""

import ctypes as c
import weakref
from dataclasses import dataclass
from pathlib import Path
from threading import RLock

from . import _native as n


class Handle:
    """Something that the compiled core owns. Closing twice is fine, using it afterwards is an error."""

    def _own(self, handle, close):
        self._lock = RLock()
        self._handle = handle
        self._cleanup = weakref.finalize(self, close, handle)

    def _borrow(self, handle, owner):
        """The same for something that another one owns and closes."""
        self._lock, self._handle, self._cleanup = owner._lock, handle, lambda: None

    def _active(self):
        if not self._handle:
            raise RuntimeError("Session is closed")
        return self._handle

    def close(self):
        with self._lock:
            self._cleanup()
            self._handle = None

    def __enter__(self):
        return self

    def __exit__(self, *args):
        self.close()


@dataclass(frozen=True)
class Proposal:
    """What a sentence asks for. status is propose, confirm, clarify or abstain."""

    tool: str
    argument: str
    status: str


@dataclass(frozen=True)
class Track:
    """One thing in the newest picture with a number that stays the same from picture to picture."""

    id: int
    class_id: int
    confidence: float
    xyxy: tuple[float, float, float, float]
    velocity: tuple[float, float]
    observations: int


class Sensation(Handle):
    """One session per stream. Use a context manager or close() when finished."""

    def __init__(self, models=None, *, ram_mib=0, fps=30):
        if not 0 <= ram_mib < 2**64 or not 1 <= fps <= 120:
            raise ValueError("Invalid memory budget or target FPS")
        directory = b"" if models is None else str(Path(models)).encode()
        handle = n.open_(directory, len(directory), ram_mib, fps)
        if not handle:
            raise OSError("Could not load SENSATION router models")
        self._own(handle, n.close)

    @property
    def profile(self):
        with self._lock:
            return {1: "compact", 2: "standard"}[n.profile(self._active())]

    @property
    def width(self):
        """Suggested detector input width for subsequent frames."""
        with self._lock:
            return n.width(self._active())

    def route(self, text: str) -> Proposal:
        """The tool that an English or German sentence asks for. Nothing is carried out.

        The argument is a time, a program or a place: "Take me to the nearest pharmacy" gives goto and pharmacy."""
        data = text.encode()
        out = n.Proposal()
        with self._lock:
            if n.route(self._active(), data, len(data), c.byref(out)) != 0:
                raise ValueError("Expected at most 1024 UTF-8 bytes")
        return Proposal(out.tool.decode(), out.argument.decode(), out.status.decode())

    def reset(self):
        """Forget all tracks after a change of the camera or the clock."""
        with self._lock:
            n.reset(self._active())

    def pace(self, ms_per_frame: int):
        """For computers that need longer than 150 ms per picture. Warnings come later then, so tell the user."""
        with self._lock:
            n.pace(self._active(), min(max(int(ms_per_frame), 0), 60_000))

    def track(self, now_ms: int, captured_ms: int, boxes) -> list[Track]:
        """Pass up to 64 (class_id, confidence, x1, y1, x2, y2) normalized detections."""
        if not 0 <= now_ms < 2**64 or not 0 <= captured_ms < 2**64:
            raise ValueError("Bad timestamp")
        count = len(boxes)
        if count > 64:
            raise ValueError("At most 64 boxes per frame")
        raw = (n.Box * count)()
        for i, (cls, score, x, y, r, b) in enumerate(boxes):
            if not 0 <= cls < 2**32:
                raise ValueError("Invalid class")
            raw[i] = n.Box(int(cls), score, (x, y, r, b))
        out = (n.Track * count)()
        with self._lock:
            found = n.track(self._active(), now_ms, captured_ms, raw, count, out)
        if found < 0:
            raise ValueError(
                {
                    -1: "Invalid box",
                    -2: "Stale frame",
                    -3: "Future frame",
                    -4: "Out of order frame",
                }.get(found, "Native error")
            )
        return [
            Track(
                t.id,
                t.observation.class_id,
                t.observation.confidence,
                tuple(t.observation.xyxy),
                tuple(t.velocity),
                t.observations,
            )
            for t in out[:found]
        ]
