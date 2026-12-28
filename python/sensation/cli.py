"""sensation: checks the computer, shows the options, sets one up and runs without any window.

Every line of output is one plain sentence, so a screen reader or a braille display can follow it."""

import argparse
import json
import os
import queue
import sys
import threading
import time
from dataclasses import asdict
from pathlib import Path

from . import __version__, desktop, install, maps, options
from .system import probe, screen_reader

WAIT = 60  # seconds. Whoever starts it without a keyboard gets the recommended option after that
ABOUT = """Helps blind people to find their way on foot and to use a computer. Works offline, without any window.

  sensation                          sets up what is missing and starts to guide you
  sensation check                    what is this computer, and which option suits it best?
  sensation setup                    shows the options, and installs the one that you choose
  sensation setup edge               installs this option: core, edge, standard or full
  sensation map bremen               loads an offline map of a region
  sensation walk                     guides you on foot, with camera, positions and map
  sensation way --from 53.076,8.807 pharmacy     the way to a place
  sensation look picture.jpg         what is in this picture?
  sensation desktop                  the voice assistant that controls a computer
  sensation doctor                   finds out what does not work

While you walk, type a question and press Enter, for example: where am I, or: take me to the nearest pharmacy.
An empty line asks what is in front of you.
It never says that a way is free or that you can cross. Keep using your cane, your dog and your ears."""


def _say(text):
    print(text, flush=True)


def _note(text):
    print(text, file=sys.stderr, flush=True)


class Aloud:
    """Says one sentence after the other, for whoever starts this without a screen. Everything that it says is written too,
    so without a voice nothing gets lost."""

    def __init__(self, rate=2):
        from .voice import system_voice

        try:
            self._voice, self._since = system_voice(rate), 0.0
        except OSError:
            self._voice = None

    def __call__(self, text):
        self.wait()
        try:
            if self._voice:
                self._voice.say(text)
                self._since = time.monotonic()
        except OSError:
            self._voice = None

    def wait(self):
        """Until the last sentence is over. The first moment does not count, because a voice needs some time to begin."""
        try:
            while self._voice and self._since and ((t := time.monotonic() - self._since) < 1 or t < 30 and self._voice.busy()):
                time.sleep(0.1)
        except OSError:
            self._voice = None

    def close(self):
        self.wait()
        if self._voice:
            self._voice.close()


class Keyboard:
    """The lines that somebody types or another program sends. They are read on a thread, so nobody has to wait for them."""

    def __init__(self):
        self._lines, self._thread = queue.Queue(), None

    def _read(self):
        # Without a keyboard, for example as a service, the input ends at once.
        for line in sys.stdin if sys.stdin and not sys.stdin.closed else ():
            self._lines.put(line)
        self._lines.put(None)

    def _next(self, wait=None) -> str:
        if self._thread is None:
            self._thread = threading.Thread(target=self._read, name="input", daemon=True)
            self._thread.start()
        line = self._lines.get(timeout=wait)
        if line is None:
            self._lines.put(None)  # for whoever asks next
            raise EOFError
        return line

    def ask(self, question, wait=None) -> str:
        """An answer, or nothing after so many seconds. EOFError if there is nobody who could answer."""
        print(question, end="", flush=True)
        try:
            return self._next(wait)
        except queue.Empty:
            _say("")
            return ""

    def __iter__(self):
        while True:
            try:
                yield self._next()
            except EOFError:
                return


def _alone() -> bool:
    """Is nobody there who could answer a question, for example in a service?"""
    return not (sys.stdin and sys.stdin.isatty())


def check(args):
    folder = install.home()
    s, config = probe(folder), install.Config.load()
    advice, there = options.recommend(s), config.option if config and config.ready else ""
    if args.json:
        why = desktop.problem(s)
        found = dict(system=s.as_dict(), recommended=advice.option, reasons=advice.reasons, installed=there, backends=options.backends(s, advice.option))
        found["options"] = {n: dict(possible=n in options.possible(s), megabytes=options.megabytes(s, n), gives=x.gives) for n, x in options.OPTIONS.items()}
        found["desktop"] = dict(possible=not why, problem=why, installed=desktop.program(folder) is not None)
        return _say(json.dumps(found))
    for line in options.describe(s):
        _say(line)
    for name in options.possible(s):
        _say(options.one(s, name))
    _say(desktop.about(s, folder))
    _say(f"Recommended for this computer: {advice.option}. {' '.join(advice.reasons)}")
    _say(f"Installed: {there}, in {folder}." if there else "Nothing is set up yet. Start: sensation setup")


def _set_up(*option, quiet, **how):
    """The setup, and its short version aloud, unless a screen reader reads every line."""
    voice = None if quiet or screen_reader() else Aloud()
    try:
        return install.setup(*option, aloud=voice, **how)
    finally:
        if voice:
            voice.close()


def setup(args):
    names = [n.lower() for n in args.what]
    chosen = [n for n in names if n != "desktop"]
    if len(chosen) > 1:
        raise install.SetupError(f"Please name only one of {', '.join(options.OPTIONS)}.")
    # The voice assistant alone changes nothing about the rest.
    if chosen or args.model or "desktop" not in names:
        _set_up(*chosen, quiet=args.quiet or args.yes or _alone(), models=args.model or (), yes=args.yes or _alone(), say=_say)
    if "desktop" in names:
        folder = install.home()
        desktop.setup(folder, probe(folder), _say)


def desktop_(args):
    """The voice assistant for the desktop is a program of its own. It gets the words behind its name."""
    return desktop.start(args.words, install.home())


def _open_map(name, config):
    """The map that somebody asked for, or the only one that there is."""
    if name:
        return maps.choose(name)
    if config.map and Path(config.map).exists():
        return Path(config.map)
    there = list(maps.installed().values())
    return there[0] if len(there) == 1 else None


def walk(args):
    from .navigator import Navigator
    from .voice import Voice, system_voice

    config, keyboard = install.Config.load(), Keyboard()
    # Another program that reads the events cannot do anything with other lines, and it answers no questions.
    how = dict(yes=args.json or _alone(), say=_note if args.json else _say, ask=lambda question: keyboard.ask(question, WAIT), wait=WAIT, quiet=args.quiet or args.json)
    if args.camera == "none" and not (config and config.ready):
        config = config or install.Config()  # the map alone needs no setup
    elif config is None or not config.ready:
        config = _set_up(**how)
    elif args.camera != "none" and (gone := install.lacks(config)):
        how["say"](f"The setup has to run again, because this Python does not have {install.names(gone)}.")
        config = _set_up(config.option, **how)
    elif config.option != "core" and config.machine != probe(install.home()).key():
        _note("This computer has changed since the setup. Please run: sensation setup")
    camera = None if args.camera == "none" or config.option == "core" and args.camera is None else args.camera or "0"
    if camera is not None and not config.camera:
        raise install.SetupError("The option core has no camera. Another one has: sensation setup edge")
    gps = None if args.gps == "none" else args.gps or "auto"
    path = _open_map(args.map, config)
    voice = None
    if not args.quiet and not args.json:
        try:
            voice = Voice(system_voice(args.rate))
        except OSError as e:
            _note(f"{e} I write the sentences instead.")

    lock = threading.Lock()

    def show(e):
        with lock:
            if args.json:
                _say(json.dumps(e.as_dict(), ensure_ascii=False))
            elif e.level or e.kind == "problem":
                _say(e.text)

    nav = Navigator(camera=camera, gps=gps, map=path, config=config, voice=voice, on_event=show, fps=args.fps, view_degrees=args.view, camera_metres=args.height, calm=args.calm, no_steps=args.no_steps, alone=not args.json)
    if path:
        _note(f"Map: {nav.guide.region}, {nav.guide.date}. {maps.CREDIT}")
    else:
        _note("There is no map. Load one with: sensation map, and the name of your region.")
    _note("Ready. Type a question, or help. Type quit to end.")
    done = threading.Event()

    def listen():
        """Questions from the keyboard or from another program, one in each line."""
        for line in keyboard:
            line = line.strip()
            if line.lower() in ("quit", "exit", "q", "ende", "beenden"):
                break
            try:
                _command(nav, line, args.json)
            except (ValueError, KeyError, TypeError) as e:
                _note(f"I cannot use this line: {e}")
        done.set()

    # Without a keyboard, for example as a service, the input ends at once and nothing may stop then.
    if sys.stdin and not sys.stdin.closed:
        threading.Thread(target=listen, name="questions", daemon=True).start()
    with nav:
        try:
            while not (done.wait(0.2) and not args.stay):
                if nav.finished():
                    break
        except KeyboardInterrupt:
            pass
        if args.json:
            _say(json.dumps(dict(kind="state", **nav.state())))


def _command(nav, line, as_json):
    """A question, or with --json also positions and directions from another program such as a phone."""
    from .walk import Fix

    if as_json and line.startswith("{"):
        data = json.loads(line)
        if "ask" in data:
            nav.ask(str(data["ask"]))
        if "fix" in data:
            nav.fix(Fix(*map(float, data["fix"])))
        if "facing" in data:
            nav.facing(float(data["facing"]))
        return
    nav.ask(line or "What is in front of me?")


def look(args):
    """One picture, for trying it out and for other programs."""
    config = install.Config.load()
    if config is None or not config.camera:
        raise install.SetupError("The camera is not set up. Please run: sensation setup")
    import cv2
    import numpy

    from .look import Look
    from .questions import Eye

    try:
        picture = cv2.imdecode(numpy.fromfile(args.picture, numpy.uint8), cv2.IMREAD_COLOR)
    except OSError as e:
        raise install.SetupError(f"I cannot open {args.picture}. {e.strerror or e}.") from e
    if picture is None:
        raise install.SetupError(f"{args.picture} is not a picture that I can read.")
    if args.question or args.read:
        eye = Eye(install.home() / "models/eye", config.threads)
        try:
            return _say(eye.ask(picture, args.question, read=args.read))
        finally:
            eye.close()
    eyes = Look(install.open_detector(config), install.open_distances(config), view_degrees=args.view, camera_metres=args.height)
    try:
        seen = eyes(0, picture, lambda: 0)
        ahead = eyes.ahead
        if args.json:
            return _say(json.dumps(dict(seen=[asdict(s) for s in seen], ahead=ahead and asdict(ahead))))
        _say(eyes.describe())
    finally:
        eyes.close()


def replay(args):
    """What would the map have said on a recorded walk?"""
    from .walk import Guide, read_gpx

    with Guide(maps.choose(args.map)) as guide:
        track = read_gpx(args.walk)
        for fix in track:
            for n in guide.update(fix):
                t = int(fix.time - track[0].time)
                _say(json.dumps(dict(seconds=t, kind=n.kind, metres=n.metres, text=n.text)) if args.json else f"{t // 60}:{t % 60:02} {n.text}")


def way(args):
    """The way to a place, to look at it before the walk."""
    from .walk import Fix, Guide, positions

    with Guide(maps.choose(args.map) if args.map else _open_map(None, install.Config.load() or install.Config()) or maps.choose("")) as guide:
        if args.start:
            fix = Fix(*map(float, args.start.split(",")), 5.0)
        else:
            _note("I wait for a position.")
            receiver = positions(args.gps)
            fix = receiver.next(20)
            receiver.close()
            if fix is None:
                raise install.SetupError(f"I have no position. {receiver.problem or ''} You can give one with --from, for example --from 53.0759,8.8072")
        guide.update(fix)
        found = guide.find(" ".join(args.to), 1)
        if not found:
            raise install.SetupError(f"I find nothing with the name {' '.join(args.to)} on this map.")
        try:
            text = guide.go(found[0], no_steps=args.no_steps)
        except ValueError as e:
            raise install.SetupError(str(e)) from e
        if args.json:
            return _say(json.dumps(dict(place=asdict(found[0]), text=text, turns=guide.turns, points=guide.way), ensure_ascii=False))
        _say(text)
        for metres, what in guide.turns:
            _say(f"After {metres} meters: {what}.")


def map_(args):
    if not args.name:
        there = maps.installed()
        for name, path in there.items():
            _say(f"{name}, {path}")
        if not there:
            _say("There is no map yet. Load one with: sensation map, and the name of your region, for example bremen.")
        return
    name = " ".join(args.name)
    if name.endswith(".pbf"):
        from .walk import import_map

        target = install.home() / "maps" / (Path(name).name.split(".")[0].removesuffix("-latest") + ".map")
        target.parent.mkdir(parents=True, exist_ok=True)
        _say(import_map(name, target, args.title or target.stem.title()))
    else:
        found = maps.find(name)
        if not found:
            raise install.SetupError(f"I know no region with the name {name}. Try the name of the state or the country.")
        exact = [r for r in found if maps._plain(r.name) == maps._plain(name) or maps._plain(r.id) == maps._plain(name)]
        if len(exact) != 1 and len(found) > 1:
            _say(f"There are {len(found)} regions for {name}. Please use one of these names:")
            for r in found[:20]:
                _say(f"{r.id}: {r}")
            return
        region = (exact or found)[0]
        mb = maps.size(region) >> 20
        if mb > 400 and not args.yes:
            inside = [r for r in maps.regions() if r.parents and r.parents[0] == region.name]
            _say(f"{region} has {mb} MB and needs about {max(1, mb // 100)} GB of memory while the map is made.")
            if inside:
                _say(f"Smaller parts of it: {', '.join(r.id for r in inside[:30])}.")
            return _say("Add --yes to load it anyway.")
        target = maps.load(region, say=_say)
    config = install.Config.load() or install.Config()
    config.map = str(target)
    config.save()
    _say(f"I use this map from now on: {target}")


def ask(args):
    """What does a sentence mean? Nothing is carried out."""
    from .core import Sensation

    with Sensation() as s:
        for text in [" ".join(args.text)] if args.text else map(str.strip, sys.stdin):
            p = s.route(text)
            _say(json.dumps(asdict(p), ensure_ascii=False) if args.json else f"{p.tool} {p.argument} {p.status}".replace("  ", " "))


def bench(args):
    """How fast is this setup, from the picture to its boxes?"""
    from . import runtime, vision

    config = install.Config.load()
    there = install.model_of(config.detector) if config and config.detector else ()
    if config is None or there is None or not config.camera:
        raise install.SetupError("The camera is not set up. Please run: sensation setup")
    jobs = [(config.detector, *there, config.backend, config.size, "things found")] if there else []
    if config.distances:
        model = (install.home() / install.DISTANCES.to).with_name("distance.onnx")
        jobs.append(("distances", model, None, config.distances, vision.Distances.SHORT, "places measured"))
    for name, model, labels, backend, size, what in jobs:
        r = runtime.measure(model, labels, backend, [size], threads=config.threads, seconds=args.seconds)[0]
        if args.json:
            _say(json.dumps(dict(model=name, **runtime.as_dict(r))))
        elif r.error:
            _say(f"{name}: {r.error}")
        else:
            _say(f"{name} with {r.size} pixels on {runtime.BACKENDS[r.backend].title}: {r.ms:.1f} ms for a picture, {r.p95:.1f} ms in the slowest twentieth, {r.cpu_ms:.0f} ms of processor time. {r.same} of {r.total} {what} as they should be.")


def doctor(args):
    """What does not work? One sentence for each part, and what to do about it."""
    from .doctor import look_into

    found = []
    for works, text in look_into(install.Config.load(), install.home(), camera=args.camera, gps=args.gps, map=args.map, voice=not args.quiet):
        found.append(dict(works=works, text=text))
        if not args.json:
            _say(text if works else f"Problem: {text}")
    bad = sum(not f["works"] for f in found)
    _say(json.dumps(found) if args.json else f"{bad} problem{'s' * (bad > 1)}." if bad else "Everything works.")
    return 1 if bad else 0


def validate(args):
    """A recorded walk compared with what a person has marked in it."""
    from . import trial

    config = install.Config.load()
    if config is None or not config.camera:
        raise install.SetupError("The camera is not set up. Please run: sensation setup")
    try:
        marks = trial.read_marks(args.marks) if args.marks else []
    except ValueError as e:
        raise install.SetupError(f"{e}.") from e
    if not Path(args.video).is_file():
        raise install.SetupError(f"There is no video {args.video}.")
    end = 0

    def pictures():
        nonlocal end
        for end, picture in trial.video(args.video):
            yield end, picture

    models = install.open_detector(config), install.open_distances(config)
    heard, took = trial.replay(pictures(), *models, fps=args.fps, view_degrees=args.view, camera_metres=args.height, latency=args.latency)
    if not took:
        raise install.SetupError(f"I cannot read pictures from {args.video}.")
    result = trial.compare(marks, heard, end / 60_000)
    if args.json:
        plain = lambda x: asdict(x) if hasattr(x, "__dataclass_fields__") else x
        result = {k: [plain(x) for x in v] if isinstance(v, list) else v for k, v in result.items()}
        return _say(json.dumps(dict(result, heard=[asdict(h) for h in heard], milliseconds=sorted(took)[len(took) // 2]), ensure_ascii=False))
    for h in heard if args.all or not args.marks else ():
        _say(f"{trial.clock(h.seconds)} {h.text}")
    if args.marks:
        for line in trial.sentences(result):
            _say(line)


def main(argv=None):
    p = argparse.ArgumentParser("sensation", description=ABOUT, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--version", action="version", version=__version__)
    sub = p.add_subparsers(dest="command", metavar="command")

    def carried(q):
        q.add_argument("--view", type=float, default=65.0, help="how many degrees the camera sees along the longer side of its picture")
        q.add_argument("--height", type=float, default=1.4, metavar="M", help="how many metres the camera is above the ground, 1.4 on the chest")

    def add(name, work, text, *, as_json=True):
        q = sub.add_parser(name, help=text, description=text)
        q.set_defaults(work=work)
        if as_json:
            q.add_argument("--json", action="store_true", help="output for other programs")
        return q

    q = add("walk", walk, "guide somebody on foot: camera, positions, map and voice together")
    q.add_argument("--camera", help="number, video file, address or none. 0 is the first camera")
    q.add_argument("--gps", help="auto, com3, /dev/ttyACM0, gpsd, tcp:host:port, udp:port, windows, a recorded walk.gpx or none")
    q.add_argument("--map", help="name of a region or a map file")
    q.add_argument("--quiet", action="store_true", help="write the sentences and do not speak")
    q.add_argument("--rate", type=int, default=2, help="speed of the voice from -10 to 10")
    q.add_argument("--calm", action="store_true", help="the camera only says what is important")
    q.add_argument("--fps", type=int, default=12, help="most pictures in a second")
    carried(q)
    q.add_argument("--no-steps", action="store_true", help="plan ways without steps if there are any")
    q.add_argument("--stay", action="store_true", help="go on when the input ends, for example as a service")
    add("check", check, "what is this computer, and which option suits it best? Changes nothing")
    q = add("setup", setup, "show the options and install one of them", as_json=False)
    q.add_argument("what", nargs="*", metavar="option", help=f"{', '.join(options.OPTIONS)}, or desktop for the voice assistant. Without it, you are asked")
    q.add_argument("--yes", action="store_true", help="do not ask. Without an option, this takes the recommended one")
    q.add_argument("--quiet", action="store_true", help="do not speak. With a screen reader or --yes, only this output tells what happens")
    q.add_argument("--model", action="append", metavar="FILE", help="a detector of your own (ONNX), tried before the public ones. none removes it")
    q = add("map", map_, "load the offline map of a region, or list the maps", as_json=False)
    q.add_argument("name", nargs="*", help="a region such as bremen, or a file.osm.pbf")
    q.add_argument("--title", help="the name for a map from a file")
    q.add_argument("--yes", action="store_true", help="also load a very big region")
    q = add("look", look, "what is in a picture?")
    q.add_argument("picture")
    q.add_argument("question", nargs="?", help="a question about it, needs the option full")
    q.add_argument("--read", action="store_true", help="read its text, needs the option full")
    carried(q)
    q = add("replay", replay, "what would the map have said on a recorded walk?")
    q.add_argument("map")
    q.add_argument("walk", help="recording.gpx")
    q = add("validate", validate, "how many dangers in a recorded walk were announced in time?")
    q.add_argument("video", help="the recorded walk, such as walk.mp4")
    q.add_argument("marks", nargs="?", help="a text file with a time and a name in each line, such as 12.4, pole. Without it, all sentences are shown")
    q.add_argument("--all", action="store_true", help="show all sentences too")
    q.add_argument("--latency", type=float, metavar="MS", help="as if a picture took so many milliseconds, for example on a phone")
    q.add_argument("--fps", type=int, default=12, help="most pictures in a second")
    carried(q)
    q = add("way", way, "the way to a place, to look at it before the walk")
    q.add_argument("to", nargs="+", help="a kind of place, a name or an address")
    q.add_argument("--from", dest="start", metavar="LAT,LON", help="where to start. Without it, the receiver is asked")
    q.add_argument("--gps", default="auto", help="the receiver, as for walk")
    q.add_argument("--map", help="name of a region or a map file")
    q.add_argument("--no-steps", action="store_true", help="leave out steps if there is another way")
    q = add("ask", ask, "what does a sentence mean? Nothing is carried out")
    q.add_argument("text", nargs="*", help="without it, one sentence in each line of the input")
    q = add("bench", bench, "how fast is this setup?")
    q.add_argument("--seconds", type=float, default=5.0)
    q = add("doctor", doctor, "what does not work, and what to do about it? Uses the camera, the receiver and the voice for a moment")
    q.add_argument("--camera", default="0", help="as for walk, or none")
    q.add_argument("--gps", default="auto", help="as for walk, or none")
    q.add_argument("--map", help="name of a region or a map file")
    q.add_argument("--quiet", action="store_true", help="do not try the voice")
    q = add("desktop", desktop_, "the voice assistant that controls a computer. Without more words it tells what it can do", as_json=False)
    q.add_argument("words", nargs=argparse.REMAINDER, help="for example practice, run or text")

    argv = sys.argv[1:] if argv is None else argv
    for stream in (sys.stdout, sys.stderr, sys.stdin):
        if stream and hasattr(stream, "reconfigure"):
            stream.reconfigure(encoding="utf8", errors="replace")
    # Without a command it starts, because that is what somebody without a screen wants most of the time.
    args = p.parse_args(argv if argv and argv[0] in (*sub.choices, "-h", "--help", "--version") else ["walk", *argv])
    try:
        return args.work(args) or 0
    except KeyboardInterrupt:
        return 130
    except (install.SetupError, OSError, RuntimeError, ModuleNotFoundError) as e:
        if isinstance(e, BrokenPipeError) or isinstance(e, OSError) and e.errno == 22 and not e.filename:
            # The program that read the output has ended. Windows calls that an invalid argument.
            sys.stdout = open(os.devnull, "w")
            return 0
        text = f"The package {e.name} is missing. Please run: sensation setup" if isinstance(e, ModuleNotFoundError) else str(e)
        _note(text)
        if args.work is walk and not (args.quiet or args.json):
            voice = Aloud(args.rate)
            voice(text)
            voice.close()
        return 1
