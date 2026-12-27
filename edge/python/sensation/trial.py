"""Compares a recorded walk with what a person has marked in it: what was announced, how early, and what was wrong.

Numbers about single pictures do not show whether a warning comes in time. With this, everybody can measure it with
videos of their own streets, on their own computer or as if it was a slower one."""

import statistics
import time
from dataclasses import dataclass

from .core import Sensation
from .scene import Scene, thing

EARLY = 6.0  # seconds before the contact in which a sentence still belongs to it


@dataclass(frozen=True)
class Mark:
    """At this second of the video somebody touches the thing or has to go around it. The name can be empty."""

    seconds: float
    name: str = ""


@dataclass(frozen=True)
class Heard:
    """A sentence, the second when it came and the thing that it is about."""

    seconds: float
    level: int
    text: str
    name: str = ""


def clock(seconds: float) -> str:
    return f"{int(seconds // 60)}:{seconds % 60:04.1f}"


def read_marks(path) -> list[Mark]:
    """One mark in each line, such as `12.4, pole` or `1:12.4, pole`. Lines that begin with # are notes."""
    out = []
    with open(path, encoding="utf-8-sig") as f:
        for number, line in enumerate(f, 1):
            line = line.strip()
            if not line or line.startswith("#"):
                continue
            first, _, name = line.replace(";", ",").replace("\t", ",").partition(",")
            try:
                seconds = 0.0
                for part in first.split(":"):
                    seconds = seconds * 60 + float(part)
            except ValueError:
                raise ValueError(f"Line {number} of {path} does not begin with a time such as 12.4 or 1:12.4") from None
            out.append(Mark(seconds, name.strip().strip('"')))
    return sorted(out, key=lambda m: m.seconds)


def video(path):
    """(milliseconds, picture) of a recorded video, as fast as it can be read."""
    import cv2

    v, step, last = cv2.VideoCapture(str(path)), 0.0, -1.0
    try:
        step = 1000 / (v.get(cv2.CAP_PROP_FPS) or 30)
        while True:
            ok, picture = v.read()
            if not ok:
                return
            # Phones record with a changing speed, so the time in the file counts, if there is one.
            t = v.get(cv2.CAP_PROP_POS_MSEC)
            last = t if t > last else last + step
            yield int(last), picture
    finally:
        v.release()


def replay(pictures, detector, *, fps=12, view_degrees=65.0, latency=None):
    """Goes through a video as if it was live. Returns the sentences and what a picture took in milliseconds.

    pictures gives (milliseconds, picture). The time for a picture counts: its sentence comes so much later, and
    pictures that arrive in the meantime are left out. latency replaces the time of this computer, to see how it
    would be on a slower one."""
    heard, took, scene, form, free, speaks = [], [], None, None, 0.0, 0.0
    with Sensation() as session:
        for captured, picture in pictures:
            if captured < free:
                continue
            height, width = picture.shape[:2]
            if form != (height, width):
                if scene:
                    scene.close()
                scene, form = Scene(detector.names, view_degrees=view_degrees, aspect=height / width), (height, width)
                session.reset()
            begin = time.perf_counter()
            view = scene.picture(captured, picture)
            boxes = detector(picture)
            took.append(latency or (time.perf_counter() - begin) * 1000)
            now, free = captured + max(1, round(took[-1])), captured + max(took[-1], 1000 / fps)
            if len(took) in (1, 5, 20) or len(took) % 50 == 0:
                session.pace(int(max(statistics.median(took[-50:]), 1000 / fps)))
            try:
                tracks = session.track(now, captured, boxes)
            except ValueError:  # this one took too long, so it says nothing about now
                continue
            seen = scene.update(now, captured, tracks, shift=view.shift[0] if view.shift else 0.0)
            if say := scene.say(now, speaking=now < speaks):
                speaks = now + 300 + 70 * len(say.text)  # a fast voice says about 14 letters in a second
                about = next((s.name for s in sorted(seen, key=lambda s: -s.level) if s.name in say.text.lower()), "")
                heard.append(Heard(now / 1000, say.level, say.text, about))
    if scene:
        scene.close()
    return heard, took


def compare(marks: list[Mark], heard: list[Heard], minutes: float) -> dict:
    """What was said about each mark in the six seconds before it.

    announced: a sentence named the thing, or a warning came if the mark has no name. other: there was only a warning
    about something else. chance: how many marks would count as announced if they lay at random moments of the video.
    A program that warns all the time announces everything, but no more than chance."""
    warnings = [h for h in heard if h.level == 3]
    out = dict(minutes=minutes, marks=len(marks), announced=0, warned=0, other=0, chance=0.0, lead=[], missed=[], warnings=len(warnings))
    right = set()
    for m in marks:
        name = thing(m.name).name if m.name else ""
        fits = [h for h in heard if (h.name == name and h.level > 0 if name else h.level == 3)]
        out["chance"] += _covered(fits, minutes * 60)
        near = [h for h in fits if m.seconds - EARLY <= h.seconds <= m.seconds]
        others = [h for h in warnings if m.seconds - EARLY <= h.seconds <= m.seconds]
        if near:
            out["announced"] += 1
            out["lead"].append(m.seconds - near[0].seconds)
            loud = [h for h in near if h.level == 3]
            out["warned"] += bool(loud)
            right.update(map(id, loud if name else loud[-1:]))
        elif others:
            out["other"] += 1
            right.add(id(others[-1]))
        else:
            out["missed"].append(m)
    return dict(out, wrong=[h for h in warnings if id(h) not in right])


def _covered(heard, seconds) -> float:
    """The part of the video in which a mark would find one of these sentences in the six seconds before it."""
    total, end = 0.0, 0.0
    for h in heard:
        a, b = max(h.seconds, end), min(h.seconds + EARLY, seconds)
        if b > a:
            total, end = total + b - a, b
    return total / seconds if seconds > 0 else 0.0


def sentences(r: dict) -> list[str]:
    a_minute = lambda n: f"{n / max(r['minutes'], 1e-9):.1f} in a minute"
    out = [f"{r['marks']} marks in {r['minutes']:.1f} minutes. {r['announced']} were announced before, {r['warned']} of them with a warning. At random moments it would have been {r['chance']:.1f}."]
    if r["other"]:
        out.append(f"{r['other']} more had only a warning about something else.")
    if r["lead"]:
        out.append(f"The first sentence came {statistics.median(r['lead']):.1f} seconds before the contact (median), and {min(r['lead']):.1f} at the latest.")
    out += [f"Missed: {clock(m.seconds)} {m.name}".rstrip() + "." for m in r["missed"]]
    out.append(f"{r['warnings']} warnings, {a_minute(r['warnings'])}. {len(r['wrong'])} of them had no mark, {a_minute(len(r['wrong']))}.")
    out += [f"No mark: {clock(h.seconds)} {h.text}" for h in r["wrong"]]
    return out
