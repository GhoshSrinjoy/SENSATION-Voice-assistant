"""Finds things in a picture and measures how far away they are.

Needs numpy and onnxruntime, which `sensation setup` installs."""

import ctypes as c
import json
import math
import weakref
from pathlib import Path

from . import _native, runtime


def about(model) -> dict[str, str]:
    """What a model file (ONNX) says about itself. Reads only its outer fields, so the size does not matter."""
    out, path = {}, Path(model)
    with open(path, "rb") as f:

        def number():
            value = shift = 0
            while byte := f.read(1):
                value |= (byte[0] & 127) << shift
                shift += 7
                if byte[0] < 128:
                    return value
            raise EOFError

        end = path.stat().st_size
        try:
            while f.tell() < end:
                key = number()
                field, kind = key >> 3, key & 7
                if kind not in (0, 1, 2, 5) or not field:
                    raise EOFError
                size = {0: 0, 1: 8, 5: 4}.get(kind)
                if size is None:
                    size = number()
                elif kind == 0:
                    number()
                if f.tell() + size > end:
                    raise EOFError
                if field != 14:  # everything except the notes
                    f.seek(size, 1)
                    continue
                note, stop = {}, f.tell() + size
                while f.tell() < stop:
                    which = number() >> 3
                    note[which] = f.read(number()).decode("utf8", "replace")
                out[note.get(1, "")] = note.get(2, "")
        except EOFError:
            raise ValueError(f"{path.name} is not a complete model file (ONNX)") from None
    return out


def labels(name) -> list[str]:
    """The class names of a detector in the order of its numbers: a list of this package, or from a model file.

    A model file needs a note "labels" with a list in JSON."""
    if Path(name).suffix != ".onnx":
        room, known = c.create_string_buffer(32768), str(name).encode()
        if _native.labels(known, len(known), room, len(room)) < 0:
            raise ValueError(f"I know no list of names that is called {name}.")
        return room.value.decode().splitlines()
    names = json.loads(about(name).get("labels") or "[]")
    if not names or not isinstance(names, list):
        raise ValueError(f"{Path(name).name} does not say what its classes are called. It needs a note labels with a list in JSON.")
    return [str(n) for n in names]


def limits_of(name) -> dict[str, float]:
    """The classes for which a model file wants more certainty than usual, from its note "limits"."""
    note = about(name).get("limits") or "{}"
    try:
        return {str(k): float(v) for k, v in json.loads(note).items()}
    except (AttributeError, TypeError, ValueError):
        raise ValueError(f"{Path(name).name} has a note limits that is no JSON with names and numbers.") from None


class Detector:
    """Finds things in one picture after the other and returns (class_id, confidence, x1, y1, x2, y2) from 0 to 1.

    names are the classes of the model in the order of its numbers. Without them, the model file has to know them.
    minimum is how sure it has to be, and limits says for which classes that is not enough, such as {"Pole": 0.65}.
    Without them, a note "limits" in the model file counts. An empty list means that nothing was recognized. It never
    means that the way is free."""

    def __init__(self, model, names=None, *, backend="cpu", size=512, threads=0, minimum=0.5, limits=None, cache=None):
        import numpy

        if size % 32 or not 128 <= size <= 1280:
            raise ValueError("The size must be a multiple of 32 from 128 to 1280")
        self._np = numpy
        self.names = list(names if names is not None else labels(model))
        self.size, self.minimum, self.backend = size, minimum, backend
        fixed = dict(batch_size=1, num_channels=3, height=size, width=size)
        self._session = runtime.session(model, backend, sizes=fixed, threads=threads, cache=cache)
        self._input = self._session.get_inputs()[0].name
        self._picture = numpy.empty((1, 3, size, size), numpy.float32)
        self._zero, self._one = (c.c_float * 3)(0, 0, 0), (c.c_float * 3)(1, 1, 1)
        limits = limits_of(model) if limits is None else limits
        texts = "\n".join(self.names).encode(), "".join(f"{name}\t{least}\n" for name, least in limits.items()).encode()
        self._finder = _native.finder_open(texts[0], len(texts[0]), minimum, texts[1], len(texts[1]))
        if not self._finder:
            raise ValueError("The names or the limits of this detector cannot be used.")
        weakref.finalize(self, _native.finder_close, self._finder)

    def __call__(self, picture, *, bgr=True) -> list[tuple[int, float, float, float, float, float]]:
        """picture has the form (height, width, 3) with bytes. bgr is right for OpenCV, use False for Pillow."""
        np = self._np
        out = self._picture
        _prepare(picture, bgr, self._zero, self._one, out)
        logits, boxes = self._session.run(["logits", "pred_boxes"], {self._input: out})
        logits, boxes = (np.ascontiguousarray(x[0], np.float32) for x in (logits, boxes))
        if logits.shape != (len(boxes), len(self.names)) or boxes.shape[1] != 4:
            raise ValueError(f"This detector knows {logits.shape[1]} things, but it has {len(self.names)} names.")
        found = (_native.Box * 64)()
        count = _native.finder_find(self._finder, logits.ctypes.data, boxes.ctypes.data, len(boxes), found)
        return [(b.class_id, b.confidence, *b.xyxy) for b in found[:count]]


def _prepare(picture, bgr, mean, spread, out):
    """Changes the size of a picture to the one of out and writes its colours one after the other."""
    address, count, width, height, stride, channels, hold = _native.pixels(picture)
    code = _native.prepare(
        address, count, width, height, stride, channels, bgr, mean, spread, out.ctypes.data, out.shape[3], out.shape[2]
    )
    del hold
    if code != 0:
        raise ValueError("The picture is too small or has a wrong form")


class Distances:
    """How far away is every point of a picture? Returns metres in the form (height, width), for every second point of what
    the model sees.

    One camera cannot see that exactly. Usually everything in a picture is too near or too far by the same part, about OFF.
    Scene.depth finds the ground in it and makes that better. The model is part of this package."""

    MODEL = Path(__file__).with_name("distance.onnx")
    LONG = 384  # points on the long side
    OFF = 0.12
    OWN = True  # it wants to know what the camera sees

    def __init__(self, model=MODEL, *, backend="cpu", threads=0, cache=None):
        import numpy

        self._np, self.backend = numpy, backend
        self._open = lambda sizes: runtime.session(model, backend, sizes=sizes, threads=threads, cache=cache)
        self._session, self._picture = None, numpy.empty((0, 0, 0, 0))
        self._zero, self._one = (c.c_float * 3)(0, 0, 0), (c.c_float * 3)(1, 1, 1)

    @classmethod
    def size(cls, width, height) -> tuple[int, int]:
        """Height and width for the model: nearly the form of the picture, in steps of 32 points."""
        short = lambda ratio: min(cls.LONG, max(cls.LONG // 2, round(cls.LONG * ratio / 32) * 32))
        return (short(height / width), cls.LONG) if width >= height else (cls.LONG, short(width / height))

    def covers(self, picture, *, bgr=True):
        """The logarithm of how many metres one point of its picture covers. The model does not know the lens, and that is what
        it can see without it."""
        high, wide = self.size(picture.shape[1], picture.shape[0])
        if self._picture.shape[2:] != (high, wide):
            self._session = self._open(dict(batch_size=1, height=high, width=wide))
            self._picture = self._np.empty((1, 3, high, wide), self._np.float32)
        _prepare(picture, bgr, self._zero, self._one, self._picture)
        return self._session.run(["covers"], {"pixel_values": self._picture})[0][0]

    def __call__(self, picture, *, view_degrees=65.0, bgr=True):
        """picture has the form (height, width, 3) with bytes. bgr is right for OpenCV, use False for Pillow. view_degrees is
        what the camera sees along the longer side of its pictures.

        The first picture of every form takes longer, because the model is prepared for it."""
        focal = 0.5 * self.LONG / math.tan(math.radians(view_degrees) / 2)
        return self._np.exp(self.covers(picture, bgr=bgr) + self._np.float32(math.log(focal)))
