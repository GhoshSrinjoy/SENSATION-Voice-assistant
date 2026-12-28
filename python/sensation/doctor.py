"""Finds out what does not work and says what to do about it. Changes nothing."""

import os
import subprocess
import time
from pathlib import Path

from . import desktop, install, maps, options, runtime, walk
from .system import probe

AGAIN = "Please run: sensation setup"


def look_into(config, folder, *, camera="0", gps="auto", map=None, voice=True):
    """Yields (works, sentence) for one part after the other. camera and gps can be "none"."""
    folder, s = Path(folder), probe(folder)
    if s.free_mib < 500:
        yield False, f"Only {s.free_mib} MB of memory are free. Please close other programs."
    if s.disk_mib < 500:
        yield False, f"Only {s.disk_mib} MB of disk space are free in {folder}."
    if config is None or not config.ready:
        yield False, f"Nothing is set up yet. {AGAIN}"
    elif config.option != "core":
        yield from _models(config, folder, s)
        if camera != "none" and not install.lacks(config):
            yield _camera(camera)
    yield _map(map or (config.map if config else ""), folder)
    if gps != "none":
        yield _position(gps)
    if voice:
        yield _voice()
    if config and config.questions:
        from .questions import Eye

        why = Eye(folder / "models/eye").problem()
        yield not why, why or "Questions about pictures work."
    if there := desktop.program(folder):
        yield _desktop(there, folder)


def _models(config, folder, s):
    if gone := install.lacks(config):
        yield False, f"This Python does not have {install.names(gone)}. {AGAIN}"
        return
    if config.machine != s.key():
        yield False, f"This computer has changed since the setup, so its speed was never measured. {AGAIN}"
    there = install.model_of(config.detector, folder)
    known = options.DETECTORS.get(config.detector)
    if config.distances and not config.detector:
        yield True, "This setup has no names for things, so the camera warns you and does not say about what. Another option or a faster computer can change that."
    elif there is None or known and install._checksum(there[0]) != known.file.sha256:
        yield False, f"The model {config.detector} is missing or damaged. {AGAIN}"
    else:
        yield _speed(f"The model {config.detector}", config.ms, runtime.measure(*there, config.backend, [config.size], threads=config.threads)[0])
    if not config.distances:
        yield False, "This setup measures no distances, so the camera names things and never warns. Another option or a faster computer can change that."
        return
    weights = folder / install.DISTANCES.to
    if not weights.is_file() or install._checksum(weights) != install.DISTANCES.sha256:
        yield False, f"The model for distances is missing or damaged. {AGAIN}"
        return
    result = runtime.measure(weights.with_name("distance.onnx"), None, config.distances, [252], threads=config.threads)[0]
    yield _speed("The model for distances", config.distance_ms, result)


def _speed(what, usual, r):
    if r.error or not r.ok:
        return False, f"{what} {f'does not run. {r.error}' if r.error else 'gives wrong results'} on {runtime.BACKENDS[r.backend].title}. {AGAIN}"
    if r.ms > 2 * usual + 20:
        return False, f"{what} needs {r.ms:.0f} ms for a picture, and it was {usual:.0f} at the setup. Maybe the computer is hot, its battery is low, or other programs need it."
    return True, f"{what} works and needs {r.ms:.0f} ms for a picture."


def _camera(source):
    from .camera import Camera
    from .scene import view

    camera = Camera(source)
    try:
        shot = camera.newest(-1, 8)
        for _ in range(15):  # the first pictures are dark until the camera has adapted to the light
            shot = camera.newest(shot[0], 1) or shot if shot else None
        if shot is None:
            return False, f"{camera.problem or 'The camera gives no pictures.'} Is it connected, and does another program use it?"
    finally:
        camera.close()
    if view(shot[1]).blind:
        return False, "The camera sees nothing. It is dark or covered."
    return True, f"The camera gives pictures with {shot[1].shape[1]} times {shot[1].shape[0]} points."


def _map(name, folder):
    there = maps.installed(folder)
    if not name and len(there) != 1:
        return False, "No map is chosen. Load one with: sensation map, and the name of your region."
    try:
        with walk.Guide(maps.choose(name, folder) if name else next(iter(there.values()))) as guide:
            return True, f"The map of {guide.region} is from {guide.date}."
    except (OSError, install.SetupError) as e:
        return False, f"The map cannot be used. {e}"


def _position(source):
    receiver = walk.positions(source)
    try:
        why, end = "", time.monotonic() + 15
        while time.monotonic() < end:
            if fix := receiver.next(1):
                return True, f"There is a position. It can be wrong by {fix.accuracy:.0f} meters."
            why = receiver.problem or why
        return False, f"There is no position. {why or 'Outdoors the first one can take some minutes.'}"
    finally:
        receiver.close()


def _voice():
    from .voice import system_voice

    try:
        voice = system_voice()
        voice.say("This is my voice.")
        end = time.monotonic() + 10
        time.sleep(1)
        while voice.busy() and time.monotonic() < end:
            time.sleep(0.1)
        voice.close()
        return True, "The voice has just said: This is my voice."
    except OSError as e:
        return False, f"I cannot speak. {e}"


def _desktop(there, folder):
    try:
        done = subprocess.run(desktop.command(there, []), env={**os.environ, "SENSATION_HOME": str(folder)}, stdin=subprocess.DEVNULL, capture_output=True, timeout=30)
        why = done.stderr.decode("utf8", "replace").strip()[-200:] if done.returncode else ""
    except (OSError, subprocess.TimeoutExpired) as e:
        why = str(e)
    return not why, f"The voice assistant for the desktop does not start. {why}" if why else "The voice assistant for the desktop starts."
