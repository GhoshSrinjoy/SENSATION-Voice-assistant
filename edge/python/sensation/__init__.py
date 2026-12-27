"""Offline SENSATION proposals and track association. All calls are local."""

import ctypes as c
from dataclasses import dataclass
from pathlib import Path
import sys
from threading import RLock
import weakref

_ext = (
    ".dll"
    if sys.platform == "win32"
    else ".dylib"
    if sys.platform == "darwin"
    else ".so"
)
_native = c.CDLL(str(Path(__file__).with_name("native" + _ext)))


class _Box(c.Structure):
    _fields_ = [
        ("class_id", c.c_uint32),
        ("confidence", c.c_float),
        ("xyxy", c.c_float * 4),
    ]


class _Track(c.Structure):
    _fields_ = [
        ("id", c.c_uint64),
        ("observation", _Box),
        ("velocity", c.c_float * 2),
        ("observations", c.c_uint32),
    ]


class _Proposal(c.Structure):
    _fields_ = [
        ("tool", c.c_char * 32),
        ("status", c.c_char * 16),
        ("argument", c.c_char * 1025),
    ]


def _function(name, result, *args):
    f = getattr(_native, "sensation_" + name)
    f.restype = result
    f.argtypes = list(args)
    return f


_H = c.c_void_p
_open = _function("open", _H, c.c_char_p, c.c_size_t, c.c_uint64, c.c_uint32)
_close = _function("close", None, _H)
_width = _function("width", c.c_uint32, _H)
_profile = _function("profile", c.c_uint32, _H)
_reset = _function("reset", None, _H)
_route = _function("route", c.c_int32, _H, c.c_char_p, c.c_size_t, c.POINTER(_Proposal))
_track = _function(
    "track",
    c.c_int32,
    _H,
    c.c_uint64,
    c.c_uint64,
    c.POINTER(_Box),
    c.c_size_t,
    c.POINTER(_Track),
)


@dataclass(frozen=True)
class Proposal:
    tool: str
    argument: str
    status: str


@dataclass(frozen=True)
class Track:
    id: int
    class_id: int
    confidence: float
    xyxy: tuple[float, float, float, float]
    velocity: tuple[float, float]
    observations: int


class Sensation:
    """One session per stream. Use a context manager or close() when finished."""

    def __init__(self, models=None, *, ram_mib=0, fps=30):
        if not 0 <= ram_mib < 2**64 or not 1 <= fps <= 120:
            raise ValueError("Invalid memory budget or target FPS")
        directory = b"" if models is None else str(Path(models)).encode()
        self._lock = RLock()
        self._handle = _open(directory, len(directory), ram_mib, fps)
        if not self._handle:
            raise OSError("Could not load SENSATION router models")
        self._cleanup = weakref.finalize(self, _close, self._handle)

    def close(self):
        with self._lock:
            self._cleanup()
            self._handle = None

    def __enter__(self):
        return self

    def __exit__(self, *args):
        self.close()

    def _active(self):
        if not self._handle:
            raise RuntimeError("Session is closed")
        return self._handle

    @property
    def profile(self):
        with self._lock:
            return {1: "compact", 2: "standard"}[_profile(self._active())]

    @property
    def width(self):
        """Suggested detector input width for subsequent frames."""
        with self._lock:
            return _width(self._active())

    def route(self, text: str) -> Proposal:
        data = text.encode()
        out = _Proposal()
        with self._lock:
            if _route(self._active(), data, len(data), c.byref(out)) != 0:
                raise ValueError("Expected at most 1024 UTF-8 bytes")
        return Proposal(out.tool.decode(), out.argument.decode(), out.status.decode())

    def reset(self):
        with self._lock:
            _reset(self._active())

    def track(self, now_ms: int, captured_ms: int, boxes) -> list[Track]:
        """Pass up to 64 (class_id, confidence, x1, y1, x2, y2) normalized detections."""
        if not 0 <= now_ms < 2**64 or not 0 <= captured_ms < 2**64:
            raise ValueError("Bad timestamp")
        n = len(boxes)
        if n > 64:
            raise ValueError("At most 64 boxes per frame")
        raw = (_Box * n)()
        for i, (cls, score, x, y, r, b) in enumerate(boxes):
            if not 0 <= cls < 2**32:
                raise ValueError("Invalid class")
            raw[i] = _Box(cls, score, (x, y, r, b))
        out = (_Track * n)()
        with self._lock:
            count = _track(self._active(), now_ms, captured_ms, raw, n, out)
        if count < 0:
            raise ValueError(
                {
                    -1: "Invalid box",
                    -2: "Stale frame",
                    -3: "Future frame",
                    -4: "Out of order frame",
                }.get(count, "Native error")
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
            for t in out[:count]
        ]
