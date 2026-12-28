"""Everything together: camera, map, positions, spoken commands and sentences, without any window.

    with Navigator(camera=0, gps="auto", map="bremen.map", on_event=print) as nav:
        nav.ask("What is in front of me?")

It tells what the map expects and what the camera recognizes. It never tells that a way is free or that somebody can
cross. If the camera, the position or the light fails, it says so, because silence must not sound like safety."""

import json
import queue
import re
import statistics
import threading
import time
from collections import deque
from dataclasses import asdict, dataclass, field
from pathlib import Path

from . import install, walk
from .camera import Camera, Pictures, now_ms
from .core import Proposal, Sensation
from .look import Look
from .questions import Eye
from .scene import THINGS, thing, view
from .voice import Voice

# Milliseconds on, off, on, ... for a phone or a vibrating belt.
PATTERNS = {3: (180, 60, 180, 60, 180), 2: (220,), 1: (), 0: ()}
CANNOT = "I cannot tell whether the way is free or whether you can cross. Please use your cane, your dog, your ears or ask somebody."
HELP = (
    "You can ask: What is in front of me? What comes next? Where am I? What is around me? "
    "Where is the nearest pharmacy? Take me there. Take me to Main Street 7. How far is it? Stop the route. "
    "Remember this place as home. Take me home. Take me back. "
    "Find a chair. Stop looking. Read the text. What time is it? Repeat. Be quiet."
)
NO_MAP = "I have no map. Load one with: sensation-edge map, and the name of your region."
NO_POSITION = "I have no position yet."
NO_WARNINGS = "The camera names things, but it does not warn you. For that it needs distances, see sensation-edge setup."
NO_GROUND = "I do not see the ground, so I cannot warn you. Point the camera a little lower."


@dataclass(frozen=True)
class Event:
    """Something to say or show.

    kind: camera, map, answer, status or problem. level: 0 for a screen only, 1 worth knowing, 2 important, 3 a warning
    that interrupts. degrees is the direction, negative is left. pattern is for vibration. proposal is a command
    that this package does not carry out, such as an alarm: the program around it can."""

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


# What people call the things that a camera can find, in both languages.
_CALLED = {
    "tür": "door", "türe": "door", "ausgang": "door", "eingang": "door", "exit": "door", "entrance": "door", "treppe": "stairs", "stufen": "stairs",
    "steps": "stairs", "staircase": "stairs", "rolltreppe": "escalator", "aufzug": "elevator", "fahrstuhl": "elevator", "lift": "elevator",
    "bank": "bench", "sitzbank": "bench", "stuhl": "chair", "sitzplatz": "chair", "seat": "chair", "empty seat": "chair", "hocker": "stool",
    "tisch": "table", "bett": "bed", "sofa": "couch", "ampel": "traffic light", "traffic lights": "traffic light", "zebrastreifen": "crosswalk",
    "übergang": "crosswalk", "crossing": "crosswalk", "zebra crossing": "crosswalk", "pedestrian crossing": "crosswalk", "bushaltestelle": "bus stop",
    "haltestelle": "bus stop", "bus": "bus", "auto": "car", "taxi": "car", "zug": "train", "fahrrad": "bicycle", "bike": "bicycle", "hund": "dog",
    "person": "person", "mensch": "person", "somebody": "person", "someone": "person", "people": "person", "jemand": "person", "jemanden": "person",
    "mülleimer": "trash can", "papierkorb": "trash can", "bin": "trash can", "trash bin": "trash can", "garbage can": "trash can", "rubbish bin": "trash can",
    "toilette": "toilet", "waschbecken": "sink", "koffer": "suitcase", "rucksack": "backpack", "flasche": "bottle", "tasse": "cup", "becher": "cup",
    "handy": "phone", "telefon": "phone", "smartphone": "phone", "cellphone": "phone", "schlüssel": "key", "keys": "key", "laterne": "street light",
    "straßenlaterne": "street light", "lamp post": "street light", "kinderwagen": "stroller", "rollstuhl": "wheelchair", "schuhe": "shoes",
    "geländer": "handrail", "handlauf": "handrail", "poller": "bollard", "pfosten": "pole", "mast": "pole", "bordstein": "curb",
    "bordsteinkante": "curb", "absperrung": "barrier", "schranke": "barrier", "baum": "tree", "leiter": "ladder",
}  # fmt: skip
_SAFETY = re.compile(
    r"\b(can|may|should|could|is it|am i|are we)\b.*\b(cross|safe|safely|clear|go now|walk now)\b|\b(way|road|street|path) (is )?(clear|free)\b"
    r"|\b(kann|darf|soll|ist es|bin ich)\b.*\b(überqueren|rüber|hinüber|sicher|frei|losgehen)\b|\b(weg|straße) (ist )?frei\b",
    re.IGNORECASE,
)


_NO_STEPS = re.compile(r"\s+(without (any )?(steps|stairs)|ohne (treppen?|stufen))$")
# The camera knows these too, but the map knows them farther away. A bank can also be one for sitting, in German.
_ON_THE_MAP = {"toilet", "elevator", "taxi", "train", "bus", "bus stop", "bank"}
_SIDES = {"ahead": "ahead", "behind you": "behind you", "left": "to your left", "right": "to your right"}


class SavedPlaces:
    """Places that somebody has named, such as home. They lie in one file on this computer and nowhere else."""

    def __init__(self, path):
        self._path = Path(path)
        try:
            self._all = {str(k): (float(v[0]), float(v[1])) for k, v in json.loads(self._path.read_text("utf8")).items()}
        except (OSError, ValueError, TypeError, AttributeError, IndexError, KeyError):
            self._all = {}

    def __iter__(self):
        return iter(self._all)

    def get(self, name) -> "walk.Place | None":
        at = self._all.get(name)
        return walk.Place(name, *at) if at else None

    def set(self, name, at):
        """at is latitude and longitude, or None to forget the place."""
        if at is None:
            self._all.pop(name, None)
        else:
            self._all[name] = at
        self._path.parent.mkdir(parents=True, exist_ok=True)
        part = self._path.with_suffix(".part")
        part.write_text(json.dumps(self._all, ensure_ascii=False, indent=1), "utf8")
        part.replace(self._path)


class Navigator:
    """Runs camera, positions and voice on threads of their own. Everything that it says arrives as an Event."""

    def __init__(self, *, camera=None, gps=None, map=None, config=None, detector=None, distances=None, voice=None, on_event=None, fps=12, view_degrees=65.0, camera_metres=1.4, calm=False, eye=None, places=None, no_steps=False):  # fmt: skip
        """camera: a number, a file, an address or a Pictures object that your program fills. gps: see Receiver, or walk.gpx.
        detector: anything that takes a picture and returns (class_id, confidence, x1, y1, x2, y2), with .names.
        distances: anything that takes a picture and returns its distances in the form (height, width), in any unit.
        None takes what the setup has installed. Without distances the camera names things and never warns.
        view_degrees: what the camera sees from left to right. camera_metres: how high it is above the ground.
        voice: a Voice, or None for text only. calm leaves out everything below level 2 from the camera.
        places: the file for named places, usually places.json in the data folder.
        no_steps: plan ways without steps if there are any."""
        self.config = config or install.Config.load() or install.Config()
        self.guide = walk.Guide(map) if map else None
        self.session, self._eyes = Sensation(), None
        self._view, self._height, self._calm, self._fps = view_degrees, camera_metres, calm, max(1, min(30, fps))
        self.pictures = camera if camera is None or isinstance(camera, Pictures) else Camera(camera)
        self._detector, self._distances = detector, distances
        self._places = walk.positions(gps) if isinstance(gps, str) else gps
        self.voice, self._on_event = voice or Voice(), on_event
        self.eye = eye or (Eye(install.home() / "models/eye", max(2, self.config.threads)) if self.config.questions else None)
        self._events, self._lock = queue.Queue(maxsize=1000), threading.RLock()
        self._stop, self._threads = threading.Event(), []
        self._said, self._guiding, self._last_fix = "", True, None
        self.places = SavedPlaces(places or install.home() / "places.json")
        self._fix, self._start, self._found, self._no_steps = None, None, None, no_steps
        self._shot, self._wanted, self._late = None, None, False
        self.latency = deque(maxlen=200)  # milliseconds from the picture to its sentence
        self.looked = 0

    # ---- life ----

    def start(self):
        for name, work, needed in (("look", self._look, self.pictures), ("walk", self._walk, self._places)):
            if needed is not None:
                t = threading.Thread(target=self._guarded, args=(work,), name=name, daemon=True)
                t.start()
                self._threads.append(t)
        return self

    def close(self):
        self._stop.set()
        if self.pictures is not None:
            self.pictures.close()
        for t in self._threads:
            t.join(5)
        for x in (self._places, self.guide, self._eyes, self.session, self.voice, self.eye):
            if x is not None:
                x.close()

    def __enter__(self):
        return self.start()

    def __exit__(self, *args):
        self.close()

    def _guarded(self, work):
        """A thread that ends must be heard, not only logged."""
        try:
            work()
        except Exception as e:
            if not self._stop.is_set():
                what = "camera" if work == self._look else "position"
                self._emit(Event("problem", f"The part for the {what} has stopped. {e}", 3, pattern=PATTERNS[3], detail=type(e).__name__))

    def finished(self) -> bool:
        """True when a recorded video and a recorded walk are over. Never with a real camera or receiver."""
        camera = self.pictures is None or self.pictures.finished
        return camera and (self._places is None or getattr(self._places, "finished", False))

    # ---- what comes out ----

    def _emit(self, e: Event):
        if e.level > 0 and e.text:
            self._said = e.text if e.kind != "status" else self._said
            self.voice.say(e.text, e.level)
        try:
            self._events.put_nowait(e)
        except queue.Full:
            # Nobody reads them. The newest matter most.
            self._events.get_nowait()
            self._events.put_nowait(e)
        if self._on_event:
            self._on_event(e)

    def events(self, wait=None):
        """Yields events as they come. Ends when nothing came for `wait` seconds, or when the navigator is closed."""
        while not self._stop.is_set():
            try:
                yield self._events.get(timeout=wait or 0.5)
            except queue.Empty:
                if wait:
                    return

    # ---- positions ----

    def fix(self, fix: walk.Fix):
        """A new position, from the receiver or from your own program."""
        with self._lock:
            self._last_fix, self._fix = time.monotonic(), fix
            if self._start is None and fix.accuracy < 20:
                self._start = walk.Place("the start", fix.lat, fix.lon)
            if self.guide is None:
                return
            news = self.guide.update(fix)
        for n in news:
            if self._guiding or n.kind in ("position", "turn", "route", "arrival"):
                level = 2 if n.kind in ("crossing", "steps", "rails", "position", "turn", "route", "arrival") else 1
                more = self._confirmed(n)
                if n.kind == "arrival" and self._camera_name("door"):
                    self._look_for("door")
                    more = " The camera looks for a door now."
                self._emit(Event("map", n.text + more, level, n.degrees, PATTERNS[level], n.kind))

    def _confirmed(self, n) -> str:
        """The camera can add what it sees right now. If it sees nothing, nothing is said about it."""
        if n.look and self.scene is not None and self.latency:
            wanted = {"crossing": ("traffic light", "crosswalk"), "steps": ("stairs", "escalator")}[n.look]
            if name := next((s.name for s in self._seen if s.name in wanted), None):
                return f" The camera sees {'' if name == 'stairs' else 'an ' if name[0] in 'aeiou' else 'a '}{name}."
        return ""

    def facing(self, degrees: float):
        """The compass of the device in degrees from north."""
        with self._lock:
            if self.guide is not None:
                self.guide.facing(degrees)

    def _walk(self):
        told, start = False, time.monotonic()
        while not self._stop.is_set():
            fix = self._places.next(0.5)
            if self._places.problem:
                self._emit(Event("problem", self._places.problem, 2, pattern=PATTERNS[2]))
                told = True
            elif fix is not None:
                if told:
                    self._emit(Event("status", "I have a position again."))
                    told = False
                self.fix(fix)
            elif not told and time.monotonic() - (self._last_fix or start) > 15 and not getattr(self._places, "finished", False):
                self._emit(Event("problem", "I have no position. The map is silent until I have one.", 2, pattern=PATTERNS[2]))
                told = True

    # ---- the camera ----

    _seen = ()

    @property
    def scene(self):
        """What the camera sees now, or None as long as there was no picture."""
        return self._eyes.scene if self._eyes else None

    def _look(self):
        if self._detector is None:
            self._detector = install.open_detector(self.config)
        if self._distances is None:
            self._distances = install.open_distances(self.config)
        with self._lock:
            self._eyes = Look(self._detector, self._distances or None, view_degrees=self._view, camera_metres=self._height, session=self.session)
            self._eyes.look_for(self._wanted)
        if not self._distances:
            self._emit(Event("status", NO_WARNINGS, 2))
        last, silent, blind, lost, told = -1, time.monotonic(), None, None, ""
        step = 1 / self._fps
        while not self._stop.is_set():
            begin = time.monotonic()
            shot = self.pictures.newest(last, 0.5)
            if shot is None:
                if self.pictures.finished:
                    return
                if time.monotonic() - silent > 3:
                    problem = self.pictures.problem or "The camera gives no pictures."
                    if problem != told:
                        told = problem
                        self._seen = ()
                        self._emit(Event("problem", f"{problem} I see nothing now.", 3, pattern=PATTERNS[3]))
                continue
            silent = time.monotonic()
            if told:
                told = ""
                self._emit(Event("status", "The camera works again.", 2))
            last, picture = shot
            shows = view(picture)
            self._one(last, picture)
            # A finger on the lens for a moment is nothing. Two seconds are.
            if shows.blind:
                blind = blind or time.monotonic()
                if blind > 0 and time.monotonic() - blind > 2:
                    self._emit(Event("problem", "The camera sees nothing. It is dark or covered.", 3, pattern=PATTERNS[3]))
                    blind = -1.0
            elif blind is not None:
                if blind < 0:
                    self._emit(Event("status", "The camera sees again.", 2))
                blind = None
            # Without the ground nobody knows how far away anything is, and silence must not sound like safety.
            if not self._distances or shows.blind or self._eyes.knows_the_way:
                if lost is not None and lost < 0 and not shows.blind:
                    self._emit(Event("status", "I see the ground again."))
                lost = None
            elif lost is None:
                lost = time.monotonic()
            elif lost > 0 and time.monotonic() - lost > 4:
                self._emit(Event("problem", NO_GROUND, 2, pattern=PATTERNS[2]))
                lost = -1.0
            self._stop.wait(max(0.0, step - (time.monotonic() - begin)))

    def _one(self, captured, picture):
        """One picture: measure, find, follow, and say what is worth it."""
        self._seen = self._eyes(captured, picture)
        self._shot, now = picture, now_ms()
        say = self._eyes.say(now, speaking=self.voice.speaking)
        self.latency.append(now - captured)
        self.looked += 1
        if self.looked in (5, 20) or self.looked % 50 == 0:
            self._watch_the_time()
        if say is not None and (say.level > 1 or not self._calm or self._wanted):
            ahead = self.scene.ahead if say.level > 1 else max(self._seen, key=lambda s: s.level, default=None)
            self._emit(Event("camera", say.text, say.level, round(ahead.degrees, 1) if ahead else None, PATTERNS[say.level]))

    def _watch_the_time(self):
        """If the camera becomes much slower than it was, for example because the computer is hot, that is said."""
        typical = statistics.median(list(self.latency)[-50:])
        late = typical > max(400, 4 * (self.config.ms + self.config.distance_ms))
        if late and not self._late:
            self._emit(Event("problem", f"The camera is slow now. Warnings come {typical / 1000:.1f} seconds late.", 2, pattern=PATTERNS[2]))
        elif self._late and not late:
            self._emit(Event("status", "The camera is fast again."))
        self._late = late

    # ---- questions ----

    def ask(self, text: str) -> Event:
        """Answers a sentence in English or German, typed or recognized from speech. Never crosses a street for anybody."""
        e = self._answer(" ".join(text.split()))
        if e.text:
            self._emit(e)
        return e

    def _answer(self, text) -> Event:
        answer = lambda t, level=2, **more: Event("answer", t, level, **more)
        if not text:
            return answer("", 0)
        if _SAFETY.search(text):
            return answer(CANNOT)
        if re.match(r"^(stop looking|stop searching|cancel|never ?mind|hör auf zu suchen|abbrechen)\b", text, re.IGNORECASE):
            self._look_for(None)
            return answer("I stopped looking.")
        if len(text.encode()) > 1024:
            return answer("That was too long for me.")
        p = self.session.route(text)
        match p.tool:
            case "find":
                return self._find(p.argument)
            case "goto":
                return self._go(p.argument)
            case "far":
                with self._lock:
                    return answer(self.guide.rest() if self.guide else NO_MAP)
            case "leave":
                return self._leave()
            case "remember" | "forget" | "places":
                return self._remember(p.tool, p.argument)
            case "look":
                if self.eye and re.search(r"\b(describe|beschreib\w*)\b", text, re.IGNORECASE):
                    return self._picture(None)
                return answer(self._now())
            case "ahead" | "next" if self.guide:
                with self._lock:
                    return answer(self.guide.next())
            case "around" if self.guide and not self._wants_camera(text):
                with self._lock:
                    return answer(self.guide.around())
            case "where" if self.guide:
                with self._lock:
                    return answer(self.guide.here())
            case "ahead" | "next" | "around" if self.pictures is not None:
                return answer(self._now())
            case "ahead" | "next" | "around" | "where":
                return answer(NO_MAP)
            case "guideoff" if self.guide and self.guide.way:
                return self._leave()
            case "guideon" | "guideoff":
                self._guiding = p.tool == "guideon"
                return answer("I announce what the map expects." if self._guiding else "The map is quiet now. The camera still warns.")
            case "readphoto" | "readwindow" | "photo" | "screen" if self.eye:
                return self._picture(None, read=p.tool.startswith("read"))
            case "readphoto" | "readwindow":
                return answer("I cannot read text with this setup. That needs: sensation-edge setup --level full.")
            case "photo" | "screen":
                return answer(self._now())
            case "repeat":
                return answer(self._said or "I have said nothing yet.")
            case "stop" | "end" | "mute":
                self.voice.stop()
                self._look_for(None)
                return answer("", 0)
            case "help":
                return answer(HELP)
            case "time":
                return answer(time.strftime("It is %H:%M."))
            case "date":
                return answer(time.strftime("It is %A, %B ") + str(int(time.strftime("%d"))) + ".")
            case "none":
                question = text.endswith("?") or re.match(r"(what|which|who|how|is|are|does|was|welche|wer|wie|ist|sind)\b", text, re.IGNORECASE)
                if self.eye and self._shot is not None and question:
                    return self._picture(text)
                return answer("I did not understand that. Say help to hear what I know.")
            case _:
                return Event("answer", "", 0, detail=p.tool, proposal=p)

    def _wants_camera(self, text) -> bool:
        return self.pictures is not None and re.search(r"\b(camera|see|kamera|siehst)\b", text, re.IGNORECASE) is not None

    def _now(self) -> str:
        if self.pictures is None:
            return "I have no camera."
        if self.scene is None or not self.latency:
            return "I have no picture yet."
        return self.scene.describe()

    def _look_for(self, name):
        with self._lock:
            self._wanted = name
            if self._eyes is not None:
                self._eyes.look_for(name)

    def _camera_name(self, words) -> str | None:
        """What the camera calls this thing, if it can find it."""
        names = {t.name for t in self.scene.things} if self.scene else set()
        name = _CALLED.get(words, words)
        return next((n for n in (name, name.removesuffix("s"), thing(name).name) if n in names), None)

    @staticmethod
    def _on_the_map(words) -> bool:
        """Doors and chairs are looked for with the camera only, whether there is one or not."""
        name = _CALLED.get(words, words)
        if words in _ON_THE_MAP or name in _ON_THE_MAP:
            return True
        return words not in _CALLED and not any(n in THINGS for n in (name, name.removesuffix("s")))

    def _find(self, words) -> Event:
        """The camera looks for things that are here, and the map for places that are farther away."""
        answer = lambda t, **more: Event("answer", t, 2, **more)
        known, places, on_the_map = self._camera_name(words), [], self._on_the_map(words)
        if self.guide and self._fix and on_the_map:
            with self._lock:
                places = self.guide.find(words, 3)
        if known:
            self._look_for(known)
        if places:
            self._found = places[0]
            all_ = [f"{p}, {_about(p.metres)} {_SIDES.get(p.direction, 'to the ' + p.direction)}" for p in places]
            text = f"{all_[0]}. {''.join(f'Then {a}. ' for a in all_[1:])}To go to {'the first one' if places[1:] else 'it'}, say: take me there."
            text = text[0].upper() + text[1:] if places[0].exact else f"I find nothing with the name {words}, but this: {text}"
            return answer(text + (f" The camera looks for a {known} too." if known else ""), detail="places")
        if known:
            return answer(f"I am looking for the {known}. Turn slowly. Say stop looking to end this.")
        if self.eye and self._shot is not None:
            return self._picture(f"Where in the picture is the {words}? Say left, right or middle.")
        if self.guide and on_the_map and self._fix:
            return answer(f"I find nothing with the name {words} on the map.")
        if self.scene is None:
            return answer(NO_POSITION if self.guide and on_the_map else self._now())
        return answer(f"I do not know how to recognize {words}." + (" Without a position I cannot look on the map either." if self.guide and on_the_map else ""))

    def _go(self, words) -> Event:
        """Plans the way to a place. No words mean the one that was found last."""
        answer = lambda t: Event("answer", t, 2, detail="route")
        plain = _NO_STEPS.sub("", words)
        if plain and self.places.get(plain) is None and not self._on_the_map(plain):
            return self._find(plain)
        if self.guide is None:
            return self._find(plain) if self._camera_name(plain) else answer(NO_MAP)
        with self._lock:
            if self._fix is None:
                return answer(NO_POSITION)
            place = self.places.get(plain) or (self._start if plain == "start" else None if plain else self._found)
            if place is None and plain == "home":
                return answer("I do not know where your home is. When you are there, say: remember this place as home.")
            if place is None and not plain:
                return answer("Which place? Say for example: take me to the nearest pharmacy.")
            place = place or next(iter(self.guide.find(plain, 1)), None)
            if place is None:
                return answer(f"I find nothing with the name {plain} on the map.")
            self._found = place
            if not place.exact and plain:
                return answer(f"I find nothing with the name {plain}. Do you mean {place}, {_about(place.metres)} away? Then say: take me there.")
            try:
                return answer(self.guide.go(place, no_steps=self._no_steps or plain != words))
            except ValueError as e:
                return answer(str(e))

    def _leave(self) -> Event:
        with self._lock:
            going = bool(self.guide and self.guide.way)
            if going:
                self.guide.leave()
        text = "I stopped the way. The map still announces what comes." if going else "I am not guiding you to a place."
        return Event("answer", text, 2, detail="route")

    def _remember(self, tool, name) -> Event:
        answer = lambda t: Event("answer", t, 2, detail="places")
        if tool == "places":
            return answer(f"I know these places: {', '.join(self.places)}." if list(self.places) else "You have not saved a place. Say for example: remember this place as home.")
        if tool == "forget":
            there = self.places.get(name) is not None
            if there:
                self.places.set(name, None)
            return answer(f"I have forgotten {name}." if there else f"I know no place with the name {name}.")
        if self._fix is None or time.monotonic() - self._last_fix > 10:
            return answer(NO_POSITION)
        if self._fix.accuracy > 30:
            return answer("The position is too inaccurate now. Please try it again outside.")
        self.places.set(name, (self._fix.lat, self._fix.lon))
        return answer(f"I remember this place as {name}. It can be wrong by {max(5, round(self._fix.accuracy / 5) * 5)} meters.")

    def _picture(self, question, read=False) -> Event:
        if self._shot is None:
            return Event("answer", self._now(), 2)
        try:
            return Event("answer", self.eye.ask(self._shot, question, read=read), 2, detail="picture")
        except (RuntimeError, OSError) as e:
            return Event("problem", str(e), 2)

    def state(self) -> dict:
        """How it is going, for a status line or a log."""
        ages = sorted(self.latency)
        return dict(
            pictures=self.looked,
            too_old=self._eyes.dropped if self._eyes else 0,
            warns=bool(self._distances),
            latency_ms=round(ages[len(ages) // 2]) if ages else None,
            latency_p95_ms=round(ages[len(ages) * 95 // 100]) if ages else None,
            position=self._last_fix is not None and time.monotonic() - self._last_fix < 5,
            looking_for=self._wanted,
            going=self.guide.rest() if self.guide and self.guide.way else None,
        )


def _about(metres) -> str:
    """Distances as people say them."""
    if metres >= 1000:
        return f"{metres / 1000:.1f} kilometers"
    step = 5 if metres < 100 else 10
    return f"{max(5, round(metres / step) * step)} meters"
