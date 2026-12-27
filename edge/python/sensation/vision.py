"""Finds things in a picture. Needs numpy and onnxruntime, which `sensation-edge setup` installs."""

import ctypes as c
from pathlib import Path

from . import _native, runtime
from .scene import thing


def labels(name: str) -> list[str]:
    """The class names of a detector in the order of its numbers."""
    return Path(__file__).with_name("labels").joinpath(f"{name}.txt").read_text("utf8").splitlines()


class Detector:
    """Finds things in one picture after the other and returns (class_id, confidence, x1, y1, x2, y2) from 0 to 1.

    An empty list means that nothing was recognized. It never means that the way is free."""

    def __init__(self, model, names, *, backend="cpu", size=512, threads=0, minimum=0.5, cache=None):
        import numpy

        if size % 32 or not 128 <= size <= 1280:
            raise ValueError("The size must be a multiple of 32 from 128 to 1280")
        self._np = numpy
        self.names, self.size, self.minimum, self.backend = list(names), size, minimum, backend
        # A sports car and a car are the same thing for somebody who walks, so they get the same number.
        first = {}
        self._same = [first.setdefault(thing(name).name, i) for i, name in enumerate(self.names)]
        fixed = dict(batch_size=1, num_channels=3, height=size, width=size)
        self._session = runtime.session(model, backend, sizes=fixed, threads=threads, cache=cache)
        self._input = self._session.get_inputs()[0].name
        self._picture = numpy.empty((1, 3, size, size), numpy.float32)
        self._zero, self._one = (c.c_float * 3)(0, 0, 0), (c.c_float * 3)(1, 1, 1)
        # A score of 0.5 is 0 before the logistic function. Comparing there saves the function for 100,000 numbers.
        self._floor = float(numpy.log(minimum / (1 - minimum)))

    def __call__(self, picture, *, bgr=True) -> list[tuple[int, float, float, float, float, float]]:
        """picture has the form (height, width, 3) with bytes. bgr is right for OpenCV, use False for Pillow."""
        np = self._np
        address, count, width, height, stride, channels, hold = _native.pixels(picture)
        out = self._picture
        code = _native.prepare(
            address, count, width, height, stride, channels, bgr, self._zero, self._one, out.ctypes.data, self.size, self.size
        )
        del hold
        if code != 0:
            raise ValueError("The picture is too small or has a wrong form")
        logits, boxes = self._session.run(["logits", "pred_boxes"], {self._input: out})
        logits, boxes = logits[0], boxes[0]
        best = logits.max(1)
        keep = np.nonzero(best > self._floor)[0]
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


def _overlap(a, b):
    w, h = min(a[2], b[2]) - max(a[0], b[0]), min(a[3], b[3]) - max(a[1], b[1])
    if w <= 0 or h <= 0:
        return 0.0
    return w * h / ((a[2] - a[0]) * (a[3] - a[1]) + (b[2] - b[0]) * (b[3] - b[1]) - w * h)
