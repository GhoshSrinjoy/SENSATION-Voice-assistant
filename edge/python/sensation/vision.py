"""Finds things in a picture and measures how far away they are.

Needs numpy and onnxruntime, which `sensation-edge setup` installs."""

import ctypes as c
import json
from pathlib import Path

from . import _native, runtime
from .scene import thing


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
        return Path(__file__).with_name("labels").joinpath(f"{name}.txt").read_text("utf8").splitlines()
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
        # A sports car and a car are the same thing for somebody who walks, so they get the same number.
        first = {}
        self._same = [first.setdefault(thing(name).name, i) for i, name in enumerate(self.names)]
        fixed = dict(batch_size=1, num_channels=3, height=size, width=size)
        self._session = runtime.session(model, backend, sizes=fixed, threads=threads, cache=cache)
        self._input = self._session.get_inputs()[0].name
        self._picture = numpy.empty((1, 3, size, size), numpy.float32)
        self._zero, self._one = (c.c_float * 3)(0, 0, 0), (c.c_float * 3)(1, 1, 1)
        limits = limits_of(model) if limits is None else limits
        least = numpy.array([min(max(minimum, limits.get(name, 0)), 0.99) for name in self.names], numpy.float32)
        # A score of 0.5 is 0 before the logistic function. Comparing there saves the function for 100,000 numbers.
        self._floors = numpy.log(least / (1 - least))

    def __call__(self, picture, *, bgr=True) -> list[tuple[int, float, float, float, float, float]]:
        """picture has the form (height, width, 3) with bytes. bgr is right for OpenCV, use False for Pillow."""
        np = self._np
        out = self._picture
        _prepare(picture, bgr, self._zero, self._one, out)
        logits, boxes = self._session.run(["logits", "pred_boxes"], {self._input: out})
        logits, boxes = np.where(logits[0] > self._floors, logits[0], -np.inf), boxes[0]
        best = logits.max(1)
        keep = np.nonzero(best > -np.inf)[0]
        keep = keep[np.argsort(-best[keep])][:128]
        if not len(keep):
            return []
        scores = 1 / (1 + np.exp(-best[keep]))
        classes = logits[keep].argmax(1)
        middle, half = boxes[keep, :2], boxes[keep, 2:] / 2
        corners = np.clip(np.concatenate([middle - half, middle + half], 1), 0, 1)
        found = []
        for k, s, (x, y, r, b) in zip(classes.tolist(), scores.tolist(), corners.tolist()):
            k = self._same[k]
            # The same thing with two names, such as car and van, is said once. The surer name wins.
            if r > x and b > y and not any(_overlap((x, y, r, b), f[2:]) > 0.8 for f in found):
                found.append((k, min(s, 1.0), x, y, r, b))
        return found[:64]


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
    """How far away is every point of a picture? Returns numbers in the form (height, width).

    Their unit is not reliable, because one camera cannot know it. Scene.depth finds the street in them, and with it the
    unit. The model belongs next to its file with the weights, as `sensation-edge setup` puts them."""

    SHORT = 252  # points on the short side. Fewer are faster, but then the distances are often wrong by a third.
    # What the model says about a level street one picture height below the horizon. It does not know the lens, so this is
    # nearly the same for all of them: 3.6 to 4.3 on walks in seven towns with seven forms and sizes of the picture.
    STREET = 4.1

    def __init__(self, model, *, backend="cpu", threads=0, cache=None):
        import numpy

        self._np, self.backend = numpy, backend
        self._open = lambda sizes: runtime.session(model, backend, sizes=sizes, threads=threads, cache=cache)
        self._session, self._picture = None, numpy.empty((0, 0, 0, 0))
        # The colours as the model has learned them.
        self._mean, self._spread = (c.c_float * 3)(0.485, 0.456, 0.406), (c.c_float * 3)(0.229, 0.224, 0.225)

    @classmethod
    def size(cls, width, height) -> tuple[int, int]:
        """Height and width for the model: nearly the form of the picture, in steps of 14 points."""
        long = lambda ratio: min(56, max(18, round(cls.SHORT * ratio / 14))) * 14
        return (cls.SHORT, long(width / height)) if width >= height else (long(height / width), cls.SHORT)

    def __call__(self, picture, *, bgr=True):
        """picture has the form (height, width, 3) with bytes. bgr is right for OpenCV, use False for Pillow.

        The first picture of every form takes longer, because the model is prepared for it."""
        high, wide = self.size(picture.shape[1], picture.shape[0])
        if self._picture.shape[2:] != (high, wide):
            self._session = self._open(dict(batch_size=1, height=high, width=wide))
            self._picture = self._np.empty((1, 3, high, wide), self._np.float32)
        _prepare(picture, bgr, self._mean, self._spread, self._picture)
        return self._session.run(["depth"], {"pixel_values": self._picture})[0][0]


def _overlap(a, b):
    w, h = min(a[2], b[2]) - max(a[0], b[0]), min(a[3], b[3]) - max(a[1], b[1])
    if w <= 0 or h <= 0:
        return 0.0
    return w * h / ((a[2] - a[0]) * (a[3] - a[1]) + (b[2] - b[0]) * (b[3] - b[1]) - w * h)
