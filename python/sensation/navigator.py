"""Camera, positions, voice and questions together. What is said and what comes first is decided in the engine: this file
runs the devices and the models for it, each on a thread of its own.

The engine tells what the map expects and what the camera recognizes. It never tells that a way is free or that somebody
can cross. If the camera, the position or the light fails, it says so, because silence must not sound like safety."""

import calendar
import json
import math
import queue
import threading
import time
from dataclasses import asdict, dataclass, field
from pathlib import Path

from . import _native as n
from . import install, system, walk
from .camera import Camera, Pictures, now_ms
from .core import Handle, Proposal
from .look import Look
from .questions import Eye
from .runtime import Steady
from .scene import view
from .voice import Voice

_KINDS = ("camera", "map", "answer", "status", "problem")
_CAMERA, _POSITION = 0, 1


@dataclass(frozen=True)
class Event:
    """Something to say or show.

    kind: camera, map, answer, status or problem. level: 0 for a screen only, 1 worth knowing, 2 important, 3 a warning
    that interrupts. degrees is the direction, negative is left. pattern is for vibration: milliseconds on, off, on, ...
    proposal is a command that this package does not carry out, such as an alarm: the program around it can."""

    kind: str
    text: str
    level: int = 1
    degrees: float | None = None
    pattern: tuple[int, ...] = ()
    detail: str = ""
    proposal: Proposal | None = None
    time: float = field(default_factory=time.time)

    def as_dict(self) -> dict:
        return {k: v for k, v in asdict(self).items() if v not in (None, "", ())}


class Navigator(Handle):
    """Runs camera, positions and voice on threads of their own. Everything that it says arrives as an Event."""

    def __init__(self, *, camera=None, gps=None, map=None, config=None, detector=None, distances=None, voice=None, on_event=None, fps=12, view_degrees=65.0, camera_metres=1.3, up=None, calm=False, eye=None, places=None, no_steps=False, alone=False):  # fmt: skip
        """camera: a number, a file, an address or a Pictures object that your program fills. gps: see Receiver, or walk.gpx.
        detector: anything that takes a picture and returns (class_id, confidence, x1, y1, x2, y2), with .names.
        distances: anything that takes a picture and returns its distances in the form (height, width) in metres, see
        Scene.depth. For both, None takes what the setup has installed, and False goes without it. Without distances the
        camera names things and never warns. Without a detector it warns and does not say about what.
        view_degrees: what the camera sees along the longer side of its pictures. camera_metres: about how high it is above the ground.
        up: takes the time of a picture and says which way was up, see Look. Only a device that feels it has that.
        voice: a Voice, or None for text only. calm leaves out everything below level 2 from the camera.
        places: the file for named places, usually places.json in the data folder.
        no_steps: plan ways without steps if there are any.
        alone: no program around it carries out proposals, so somebody hears that this does not work."""
        self.config = config or install.Config.load() or install.Config()
        self.guide = walk.Guide(map) if map else None
        self.eye = eye or (Eye(install.home() / "models/eye", max(2, self.config.threads)) if self.config.questions else None)
        self._own(n.navigator_open((camera is not None) | 2 * bool(calm) | 4 * bool(no_steps) | 8 * (self.eye is not None) | 16 * bool(alone)), n.navigator_close)
        if self.guide is not None:
            self.guide._cleanup.detach()
            n.navigator_map(self._handle, self.guide._handle)
            self.guide._borrow(n.navigator_guide(self._handle), self)
        self._file = Path(places or install.home() / "places.json")
        self._changes = self._read_places()
        self._form, self._fps = dict(view_degrees=view_degrees, camera_metres=camera_metres, up=up), max(1, min(30, fps))
        self.pictures = camera if camera is None or isinstance(camera, Pictures) else Camera(camera)
        self._detector, self._distances = detector, distances
        self._receiver = walk.positions(gps) if isinstance(gps, str) else gps
        self.voice, self._problem, self._on_event = voice or Voice(), "", on_event
        self._events, self._threads = queue.Queue(maxsize=1000), []
        self._stop, self._waits = threading.Event(), threading.Event()
        self._shot, self._taken = None, -1

    # ---- life ----

    def start(self):
        for name, work, needed in (("look", self._look, self.pictures), ("walk", self._walk, self._receiver), ("voice", self._speak, True), ("battery", self._battery, system.charge())):
            if needed is not None:
                t = threading.Thread(target=work, name=name, daemon=True)
                t.start()
                self._threads.append(t)
        return self

    def close(self):
        self._stop.set()
        self._waits.set()
        if self.pictures is not None:
            self.pictures.close()
        for t in self._threads:
            t.join(5)
        for x in (self._receiver, self.guide, self.voice, self.eye):
            if x is not None:
                x.close()
        super().close()

    def __enter__(self):
        return self.start()

    def finished(self) -> bool:
        """True when a recorded video and a recorded walk are over. Never with a real camera or receiver."""
        camera = self.pictures is None or self.pictures.finished
        return camera and (self._receiver is None or getattr(self._receiver, "finished", False))

    # ---- what comes out ----

    def _do(self, step):
        """One step of the engine, and then everything that comes out of it: orders for the voice, and events."""
        events, out = [], n.Event()
        with self._lock:
            nav, busy = self._active(), self.voice.busy()
            n.navigator_speaks(nav, -1 if busy is None else busy)
            result = step(nav)
            while order := n.navigator_order(nav):
                self.voice.stop() if order == 1 else self.voice.say(n.text(n.navigator_text, nav))
            if self.voice.problem != self._problem:
                self._problem = self.voice.problem
                n.navigator_voice_fails(nav, *_text(self._problem))
            while n.navigator_event(nav, out) > 0:
                events.append(self._event(nav, out))
            if n.navigator_waits(nav):
                self._waits.set()
        for e in events:
            self._publish(e)
        return result

    def _publish(self, e: Event):
        try:
            self._events.put_nowait(e)
        except queue.Full:  # nobody reads them, and the newest matter most
            self._events.get_nowait()
            self._events.put_nowait(e)
        if self._on_event:
            self._on_event(e)

    @staticmethod
    def _event(nav, e) -> Event:
        detail, tool, argument, status, text = n.text(n.navigator_text, nav).split("\t", 4)
        proposal = Proposal(tool, argument, status) if tool else None
        return Event(_KINDS[e.kind], text, e.level, None if math.isnan(e.degrees) else round(e.degrees, 1), tuple(p for p in e.pattern if p), detail, proposal)

    def events(self, wait=None):
        """Yields events as they come. Ends when nothing came for `wait` seconds, or when the navigator is closed."""
        while not self._stop.is_set():
            try:
                yield self._events.get(timeout=wait or 0.5)
            except queue.Empty:
                if wait:
                    return

    def _speak(self):
        """The sentence that waits gets its turn. This also notices a model that hangs."""
        while not self._stop.wait(0.05):
            self._waits.wait(0.4)
            self._waits.clear()
            self._do(lambda nav: n.navigator_tick(nav, now_ms()))

    def _battery(self):
        """Somebody has to know that it gets empty, because after that nothing warns any more."""
        while now := system.charge():
            self._do(lambda nav: n.navigator_battery(nav, *now, now_ms()))
            if self._stop.wait(30):
                return

    def _guarded(self, part, work):
        """A part that stops must be heard, not only logged. It is started again, because a graphics driver can come back."""
        pause = 3
        while not self._stop.is_set():
            try:
                return work()
            except Exception as e:
                why, end = _text(e), time.monotonic() + pause
                while time.monotonic() < end and not self._stop.wait(0.1):
                    self._do(lambda nav: n.navigator_stopped(nav, part, *why, now_ms()))
                pause = min(2 * pause, 60)

    # ---- positions ----

    def fix(self, fix: walk.Fix):
        """A new position, from the receiver or from your own program."""
        if self._do(lambda nav: n.navigator_fix(nav, n.Fix(fix.lat, fix.lon, fix.accuracy, fix.time), now_ms())) != 0:
            raise ValueError(f"Not a position: {fix}")

    def facing(self, degrees: float):
        """The compass of the device in degrees from north."""
        if self.guide is not None:
            self.guide.facing(degrees)

    def _walk(self):
        self._guarded(_POSITION, self._receive)

    def _receive(self):
        while not self._stop.is_set():
            fix, over = self._receiver.next(0.5), getattr(self._receiver, "finished", False)
            raw = fix and n.Fix(fix.lat, fix.lon, fix.accuracy, fix.time)
            self._do(lambda nav: n.navigator_received(nav, raw, *_text(self._receiver.problem or ""), over, now_ms()))

    # ---- the camera ----

    def _look(self):
        self._guarded(_CAMERA, self._watch)

    def _camera(self, *form):
        """The engine follows the pictures itself. Look works with what belongs to it."""
        usual = self.config.ms + self.config.distance_ms
        ready = self._do(lambda nav: n.navigator_camera(nav, *form, usual)) == 0
        return n.navigator_look(self._active()) if ready else None

    def _watch(self):
        detector = install.open_detector(self.config) if self._detector is None else self._detector or None
        distances = install.open_distances(self.config) if self._distances is None else self._distances or None
        for model in (detector, distances):
            if isinstance(model, Steady):  # nobody has to hear that, but a screen or a log can show it
                model.tell = lambda text: self._publish(Event("status", text, 0))
        look = Look(detector, distances, **self._form, _navigator=self)
        # The first picture takes longer, because a model is prepared for it. That says nothing about this computer.
        cold = [m for m, given in ((detector, self._detector), (distances, self._distances)) if m is not None and given is None]
        while not self._stop.is_set():
            begin = time.monotonic()
            self._do(lambda nav: n.navigator_watch(nav, now_ms()))
            shot = self.pictures.newest(self._taken, 0.5)
            if shot is None:
                if self.pictures.finished:
                    return
                self._do(lambda nav: n.navigator_no_picture(nav, *_text(self.pictures.problem or ""), now_ms()))
                continue
            while cold:
                cold.pop()(shot[1])
                shot = self.pictures.newest(self._taken, 0) or shot
            self._do(lambda nav: n.navigator_picture(nav, now_ms()))
            self._taken, picture = shot
            blind = view(picture).blind
            look(self._taken, picture)
            self._shot = picture
            self._do(lambda nav: n.navigator_looked(nav, self._taken, blind, now_ms()))
            self._stop.wait(max(0.0, 1 / self._fps - (time.monotonic() - begin)))

    # ---- questions ----

    def ask(self, text: str) -> Event:
        """Answers a sentence in English or German, typed or recognized from speech. Never crosses a street for anybody."""
        out, clock = n.Event(), calendar.timegm(time.localtime())

        def question(nav):
            model = n.navigator_ask(nav, *_text(text[:4000]), clock, now_ms(), out)
            return model == 1, self._event(nav, out)

        model, e = self._do(question)
        self._write_places()
        if not model:
            return e
        try:  # this takes some seconds, and everything else goes on
            words, failed = _text(self.eye.ask(self._shot, e.text or None, read=e.detail == "read")), 0
        except (RuntimeError, OSError) as why:
            words, failed = _text(why), 1

        def answer(nav):
            n.navigator_answered(nav, *words, failed, now_ms(), out)
            return self._event(nav, out)

        return self._do(answer)

    @property
    def places(self) -> dict[str, tuple[float, float]]:
        """Places that somebody has named, such as home. They lie in one file on this computer and nowhere else."""
        with self._lock:
            n.navigator_places(self._active())
            lines = [line.split("\t") for line in n.text(n.navigator_text, self._handle).splitlines()]
        return {name: (float(lat), float(lon)) for name, lat, lon in lines}

    def _read_places(self):
        try:
            for name, at in json.loads(self._file.read_text("utf8")).items():
                n.navigator_place(self._handle, *_text(name), float(at[0]), float(at[1]))
        except (OSError, ValueError, TypeError, AttributeError, IndexError, KeyError):
            pass
        return n.navigator_places(self._handle)

    def _write_places(self):
        with self._lock:
            if (changes := n.navigator_places(self._active())) == self._changes:
                return
            places, self._changes = self.places, changes
        self._file.parent.mkdir(parents=True, exist_ok=True)
        part = self._file.with_suffix(".part")
        part.write_text(json.dumps(places, ensure_ascii=False, indent=1), "utf8")
        part.replace(self._file)

    def state(self) -> dict:
        """How it is going, for a status line or a log. warns: could it warn right now?"""
        s = n.State()
        with self._lock:
            n.navigator_state(self._active(), now_ms(), s)
            wanted, going = n.text(n.navigator_text, self._handle).split("\t", 1)
        return dict(
            pictures=s.pictures,
            too_old=s.too_old,
            warns=bool(s.warns),
            latency_ms=s.latency if s.pictures else None,
            latency_p95_ms=s.latency_95 if s.pictures else None,
            position=bool(s.position),
            looking_for=wanted or None,
            going=going or None,
        )


def _text(words) -> tuple[bytes, int]:
    data = str(words).encode()
    return data, len(data)
