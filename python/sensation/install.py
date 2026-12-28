"""Checks the computer, shows the options, installs one of them and measures that it really works.

pip cannot run anything of its own while it installs a package. So this is the second step after pip:
`sensation setup`, or simply `sensation`, which starts it when it is needed."""

import hashlib
import importlib
import importlib.metadata
import importlib.util
import json
import os
import shutil
import ssl
import subprocess
import sys
import tarfile
import time
import urllib.error
import urllib.request
import zipfile
from dataclasses import asdict, dataclass, fields, replace
from pathlib import Path

from . import options, runtime, vision
from .catalog import DETECTORS, DISTANCES, EYE, SERVER, Detector, File
from .scene import FRESH
from .system import System, probe

# Milliseconds for the names in one picture. Up to FAST the camera keeps up with somebody who walks. Up to SLOW it is
# still useful, but later.
FAST, SLOW = 60, 250
# The same for distances and names together. On recorded walks nine of ten close encounters were announced in time with up
# to GOOD, four of five with FAIR, two of three with LATE. Beyond that nobody is warned.
GOOD, FAIR, LATE = 200, 330, 500
# As long as the distances need less than this, no other way of running their model is tried on the way.
STEADY = 150


class SetupError(RuntimeError):
    """A problem that somebody can solve, in plain words."""


def home() -> Path:
    """Where models, maps and settings are, also those of the voice assistant. SENSATION_HOME changes it."""
    if folder := os.environ.get("SENSATION_HOME"):
        return Path(folder)
    if sys.platform == "win32":
        return Path(os.environ.get("LOCALAPPDATA") or Path.home() / "AppData/Local") / "Sensation"
    return Path(os.environ.get("XDG_DATA_HOME") or Path.home() / ".local/share") / "sensation"


@dataclass
class Config:
    """What the setup found out. Lies in setup.json in the data folder."""

    option: str = "core"
    detector: str = ""
    size: int = 0
    backend: str = "cpu"
    threads: int = 0
    ms: float = 0.0  # one picture, median
    cpu_ms: float = 0.0  # processor time for it
    spare: str = ""  # another correct way, if the first one gets slow or fails
    spare_ms: float = 0.0
    distances: str = ""  # the way of running the model for distances, empty if there is none
    distance_ms: float = 0.0
    distance_spare: str = ""
    distance_spare_ms: float = 0.0
    p95: float = 0.0  # 95 of 100 pictures need less for distances and names together
    questions: bool = False
    machine: str = ""  # empty as long as only a map was chosen
    map: str = ""

    @classmethod
    def load(cls, folder=None) -> "Config | None":
        try:
            raw = json.loads((Path(folder or home()) / "setup.json").read_text("utf8"))
            known = {f.name: type(f.default) for f in fields(cls)}
            return cls(**{k: known[k](v) for k, v in raw.items() if k in known})
        except (OSError, ValueError, TypeError, AttributeError):
            return None

    @property
    def ready(self) -> bool:
        """Has the setup been here? A map can be loaded before it."""
        return bool(self.machine)

    @property
    def camera(self) -> bool:
        """Is there a model for the camera? One can be missing: the one for names or the one for distances."""
        return bool(self.detector or self.distances)

    def save(self, folder=None):
        path = Path(folder or home()) / "setup.json"
        path.parent.mkdir(parents=True, exist_ok=True)
        part = path.with_suffix(".part")
        part.write_text(json.dumps(asdict(self), indent=1), "utf8")
        part.replace(path)


def _open(request):
    try:
        return urllib.request.urlopen(request, timeout=60)
    except urllib.error.URLError as e:
        if not isinstance(e.reason, ssl.SSLCertVerificationError):
            raise
        # Some Python installations on macOS know no certificates. pip brings its own.
        from pip._vendor import certifi

        return urllib.request.urlopen(request, timeout=60, context=ssl.create_default_context(cafile=certifi.where()))


def _checksum(path: Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        while block := f.read(1 << 20):
            h.update(block)
    return h.hexdigest()


def fetch(file: File, to: Path, say=print) -> Path:
    """Loads a file, goes on where it stopped before and compares it with its checksum."""
    if to.is_file() and to.stat().st_size == file.size and _checksum(to) == file.sha256:
        return to
    to.parent.mkdir(parents=True, exist_ok=True)
    part, name = to.with_name(to.name + ".part"), file.url.rsplit("/", 1)[1]
    problem = None
    for attempt in range(4):
        have = part.stat().st_size if part.exists() else 0
        if have > file.size:
            part.unlink()
            have = 0
        try:
            if have < file.size:
                request = urllib.request.Request(file.url, headers={"Range": f"bytes={have}-"} if have else {})
                with _open(request) as answer:
                    if have and answer.status != 206:
                        have = 0  # the server starts again from the beginning
                    told = 100 * have // file.size // 25
                    with open(part, "ab" if have else "wb") as f:
                        while block := answer.read(1 << 18):
                            f.write(block)
                            have += len(block)
                            if file.size > 50_000_000 and 100 * have // file.size // 25 > told and have < file.size:
                                told = 100 * have // file.size // 25
                                say(f"{told * 25} percent.")
            if have == file.size:
                break
        except (OSError, urllib.error.URLError) as e:
            problem = e
        time.sleep(1 + attempt)
    else:
        raise SetupError(f"{name} could not be loaded ({problem}). Is there a connection? The setup goes on where it stopped.")
    if _checksum(part) != file.sha256:
        part.unlink()
        raise SetupError(f"{name} is not the expected file, so I deleted it. Please start the setup again.")
    part.replace(to)
    return to


def _unpack(archive: Path, to: Path):
    """Unpacks an archive with checked paths. Most have one folder around everything, which is left out."""
    new = to.with_name(to.name + ".new")
    shutil.rmtree(new, ignore_errors=True)
    new.mkdir(parents=True)
    if archive.name.endswith(".zip"):
        with zipfile.ZipFile(archive) as z:
            z.extractall(new)
    else:
        with tarfile.open(archive) as t:
            t.extractall(new, filter="data")
    inside = list(new.iterdir())
    root = inside[0] if len(inside) == 1 and inside[0].is_dir() else new
    shutil.rmtree(to, ignore_errors=True)
    root.replace(to)
    shutil.rmtree(new, ignore_errors=True)


def names(packages) -> str:
    return ", ".join(n.split("=")[0].strip("<>") for n in packages)


def missing(packages) -> list[str]:
    """Which of these requirements are not installed? Other builds of the same module count, because two of them
    in one environment overwrite each other."""
    out = []
    for need in packages:
        name = need.replace(">", "=").replace("<", "=").split("=")[0]
        module = {"opencv-python-headless": "cv2", "numpy": "numpy", "onnxruntime": "onnxruntime"}.get(name)
        if module:
            importlib.invalidate_caches()
            if importlib.util.find_spec(module) is None:
                out.append(need)
            continue
        try:
            found = importlib.metadata.version(name)
        except importlib.metadata.PackageNotFoundError:
            found = None
        if found is None or "==" in need and found != need.split("==")[1]:
            out.append(need)
    return out


def lacks(config: Config) -> list[str]:
    """What this setup needs and this Python does not have. The setup lies in the data folder, but the packages
    are gone after an update of Python, or in another environment."""
    if config.option == "core":
        return []
    ways = [runtime.BACKENDS[b].needs for b in (config.backend, config.distances) if b in runtime.BACKENDS]
    return missing([*options.RUNTIME, *dict.fromkeys(filter(None, ways))])


def pip(packages, say=print):
    """Installs ready packages into this Python. Never builds anything from source."""
    if importlib.util.find_spec("pip"):
        command = [sys.executable, "-m", "pip", "install", "--disable-pip-version-check", "--no-input", "--quiet"]
    elif uv := shutil.which("uv"):
        command = [uv, "pip", "install", "--quiet", "--python", sys.executable]
    else:
        raise SetupError(f"There is no pip here. Please install these packages yourself: {' '.join(packages)}")
    done = subprocess.run([*command, "--only-binary", ":all:", *packages], stdin=subprocess.DEVNULL, capture_output=True)
    importlib.invalidate_caches()
    if done.returncode:
        text = (done.stderr or done.stdout).decode("utf8", "replace").strip()
        lines = [line for line in text.splitlines() if "error" in line.lower()] or text.splitlines()[-2:]
        raise SetupError("pip could not install the packages. " + " ".join(lines)[:600])


def own(folder=None) -> dict[str, Detector]:
    """Detectors that somebody gave to the setup as files, the newest first."""
    out = {}
    for path in sorted((Path(folder or home()) / "models/detect/own").glob("*.onnx"), key=lambda p: -p.stat().st_mtime):
        try:
            about = vision.about(path)
            quality = {int(k): float(v) for k, v in json.loads(about.get("quality") or "{}").items()}
        except (OSError, ValueError, AttributeError):
            continue
        # Without numbers a bigger input counts as better.
        quality = quality or {640: 3.0, 512: 2.0, 416: 1.0}
        out[path.stem] = Detector(path.stem, "", File("", path.stat().st_size, "", f"models/detect/own/{path.name}"), quality, "")
    return out


def _take(models, folder: Path):
    """Copies detectors of somebody into the data folder. "none" goes back to the public ones."""
    to = folder / "models/detect/own"
    if "none" in map(str, models):
        for path in to.glob("*.onnx"):
            path.unlink()
        return
    for k, path in enumerate(map(Path, models)):
        try:
            vision.labels(path), vision.limits_of(path)
            if path.suffix != ".onnx" or path.stem in DETECTORS:
                raise ValueError(f"{path.name} needs another name that ends with .onnx")
        except (OSError, ValueError) as e:
            raise SetupError(f"I cannot use this model. {getattr(e, 'strerror', None) or e}.") from e
        if path.resolve() != (to / path.name).resolve():
            to.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(path, to / "part")
            (to / "part").replace(to / path.name)
        # What somebody names now comes before what was there, and the first one before the second.
        os.utime(to / path.name, (time.time() - k, time.time() - k))


def model_of(name: str, folder=None) -> tuple[Path, list[str]] | None:
    """The file and the classes of a detector. None if it is not there."""
    folder = Path(folder or home())
    d = DETECTORS.get(name) or own(folder).get(name)
    path = folder / d.file.to if d else None
    if path is None or not path.is_file() or path.stat().st_size != d.file.size:
        return None
    return path, vision.labels(d.labels or path)


@dataclass(frozen=True)
class Choice:
    detector: str
    size: int
    backend: str
    ms: float
    cpu_ms: float


def choose(detectors: list[Detector], measure, ways, say=print) -> Choice | None:
    """Takes the best model and size that is fast enough and finds the same things as the plain processor.

    `measure(detector, backend, sizes)` returns results. If nothing is fast, the fastest correct way wins."""
    slowest = None
    for d in detectors:
        fast = []
        for way in ways:
            for r in measure(d, way, sorted(d.quality, reverse=True)):
                if r.error:
                    say(f"{d.name} on {way}: does not work here. {r.error.splitlines()[0][:120]}")
                    break
                if not r.ok:
                    say(f"{d.name} with {r.size} pixels on {way}: wrong results, {r.same} of {r.total} things found. Not used.")
                    continue
                say(f"{d.name} with {r.size} pixels on {way}: {r.ms:.0f} ms.")
                c = Choice(d.name, r.size, way, r.ms, r.cpu_ms)
                if r.ms <= FAST:
                    fast.append(c)
                if slowest is None or c.ms < slowest.ms:
                    slowest = c
            # Nothing can be better than the best size in a third of the time, so the other ways need no test.
            if any(c.ms <= FAST / 3 and d.quality[c.size] >= max(d.quality.values()) - 0.3 for c in fast):
                break
        if fast:
            # The size with the best quality, and then the way that needs the least time.
            best = max(d.quality[c.size] for c in fast)
            return min((c for c in fast if d.quality[c.size] >= best - 0.3), key=lambda c: c.ms)
    return slowest


def _ask(s: System, best: str, say, ask, aloud, wait) -> str:
    """Which option does somebody want? Enter takes the recommended one."""
    there = options.possible(s)
    others = [n for n in there if n != best]
    more = f", or type {', '.join(others[:-1])} or {others[-1]}" if others else ""
    question = f"Press Enter for {best}{more}. Type no to stop"
    if wait:
        question += f". Without an answer I take {best} after {wait} seconds"
    aloud(f"{question}.")
    for _ in range(3):
        try:
            answer = ask(f"{question}: ").strip().lower()
        except EOFError:  # nobody is there to answer. Windows calls even an empty input a terminal
            return best
        if answer in ("", "y", "yes", "j", "ja"):
            return best
        if answer in there:
            return answer
        if answer in ("n", "no", "nein", "stop", "quit", "exit"):
            break
        say(f"There is no option {answer} here.")
        aloud(f"There is no option {answer} here. {question}.")
    raise SetupError("Stopped. Nothing was installed.")


def setup(option=None, *, models=(), folder=None, yes=False, say=print, ask=input, aloud=None, wait=0, system: System | None = None) -> Config:
    """Checks the computer, shows the options and recommends one, installs what is chosen and measures it.

    With a name it installs that option. `yes` asks nothing and takes the recommended one if no name is given.
    models are files with detectors of your own. They are tried before the public ones, now and in every later setup.
    say gets every line. aloud gets a short version of them, for somebody who only hears it. wait is after how many
    seconds ask returns nothing, so that somebody without a keyboard knows it."""
    folder, show, aloud = Path(folder or home()), say, aloud or (lambda text: None)

    def tell(text):
        show(text)
        aloud(text)

    _take(models, folder)
    if not option:
        aloud("Welcome to SENSATION. I look at this computer first.")
    s = system or probe(folder)
    advice, name = options.recommend(s), option
    if option and option not in options.OPTIONS:
        raise SetupError(f"There is no option {option}. The options are {', '.join(options.OPTIONS)}.")
    if option and option not in options.possible(s):
        raise SetupError(f"Only the option core works here. {s.runtime}")
    for line in options.describe(s):
        say(line)
    if not option and not yes:
        from .desktop import about

        for x in options.possible(s):
            say(options.one(s, x))
        say(about(s, folder))
    say(f"Recommended for this computer: {advice.option}. {' '.join(advice.reasons)}")
    if not option:
        mb = options.megabytes(s, advice.option)
        aloud(f"I recommend the option {advice.option}. {' '.join(advice.reasons)} {f'I have to load up to {mb} megabytes for it, only this time.' if mb else ''}")
        name = advice.option if yes else _ask(s, advice.option, say, ask, aloud, wait)
    x, needs = options.OPTIONS[name], options.packages(s, name)
    say(f"I set up the option {name}. {x.gives}")
    aloud(f"I set up the option {name}. {'This takes some minutes, and I tell you when it is ready.' if x.detectors else ''}")
    if option and needs and not yes:
        question = f"I load up to {options.megabytes(s, name)} MB. Press Enter to go on, or type no"
        if wait:
            question += f". Without an answer I go on after {wait} seconds"
        aloud(f"{question}.")
        try:
            answer = ask(f"{question}: ").strip().lower()
        except EOFError:
            answer = ""
        if answer not in ("", "y", "yes", "j", "ja"):
            raise SetupError("Stopped. Nothing was installed.")
    old = Config.load(folder)
    config = Config(option=name, machine=s.key(), map=old.map if old else "")
    if x.detectors:
        if new := missing(needs):
            say(f"Installing {names(new)}.")
            # The plug-ins are a bonus. Without one of them the rest still works.
            must = [n for n in new if n in options.RUNTIME]
            if must:
                pip(must, say)
            for n in [n for n in new if n not in must]:
                try:
                    pip([n], say)
                except SetupError as e:
                    say(f"{n.split('=')[0]} is not available here and is left out. {str(e)[:160]}")
        config = _camera(config, x, s, folder, say, tell)
    if x.questions and config.option != "core":
        config.questions = _questions(s, folder, say)
    config.save(folder)
    say(f"Everything is ready in {folder}.")
    aloud("Everything is ready.")
    return config


def _camera(config: Config, x: options.Option, s: System, folder: Path, say, tell) -> Config:
    there, threads = runtime.installed(), options.threads(s)
    ways = [w for w in options.backends(s, x.name) if w in there]
    # Somebody who has CUDA installed already can use it.
    if "cuda" in there and "nvidia" not in ways:
        ways.insert(0, "cuda")
    model = _distance_model(folder, say)
    tell("Measuring how fast this computer is. This takes about a minute.")

    found = {}

    def measure(d, way, sizes):
        path = fetch(d.file, folder / d.file.to, say) if d.file.url else folder / d.file.to
        results = runtime.measure(path, vision.labels(d.labels or path), way, sizes, threads=threads)
        for r in results:
            found.setdefault((d.name, r.size), {})[way] = r
        return results

    def distances(way):
        found.setdefault("distances", {})[way] = r = runtime.measure(model, None, way, [vision.Distances.SHORT], threads=threads)[0]
        return r

    best = choose([*own(folder).values(), *(DETECTORS[d] for d in x.detectors)], measure, ways, say)
    far = fastest(distances, ways, say)
    unnamed = unwarned = ""  # why there are no names, and why there are no warnings
    if best is None:
        unnamed = "No model for names gives correct results here."
    elif best.ms > SLOW:
        unnamed = f"The names in one picture take {best.ms:.0f} ms, and that is too slow for somebody who walks."
    if far is None:
        unwarned = "No way of measuring distances gives correct results here."
    elif far.ms > LATE:
        unwarned = f"Measuring the distances in one picture takes {far.ms:.0f} ms, and that is too slow for a warning."
    if unnamed and unwarned:
        tell(f"{unnamed} {unwarned} I set up the option core without the camera.")
        return Config(option="core", machine=config.machine, map=config.map)
    whole = (0 if unnamed else best.ms) + (0 if unwarned else far.ms)
    if not unnamed and not unwarned:
        if whole <= LATE:
            say("Now both together for some seconds, because many computers get slower when they get warm.")
            if warm := runtime.together(*model_of(best.detector, folder), best.backend, best.size, model, far.backend, threads=threads):
                best, far, whole = replace(best, ms=warm["ms"]), replace(far, ms=warm["distance_ms"]), warm["ms"] + warm["distance_ms"]
                if warm["p95"] > FRESH:
                    unnamed = f"Distances and names often take {warm['p95']:.0f} ms for a picture."
                config.p95 = warm["p95"]
            else:
                unnamed = "The two models do not run together here."
        if whole > LATE:
            unnamed = f"Distances and names take {whole:.0f} ms for a picture."
        if unnamed:  # warnings matter more than names
            whole, config.p95 = far.ms, 0.0
    config.threads = threads
    if unnamed:
        tell(f"{unnamed} So the camera warns you about things in the way, but it does not say what they are.")
    else:
        way = runtime.BACKENDS[best.backend].title
        say(f"I use the model {best.detector} with {best.size} pixels on {way}: {best.ms:.0f} ms for a picture.")
        config.detector, config.size, config.backend = best.detector, best.size, best.backend
        config.ms, config.cpu_ms = best.ms, best.cpu_ms
        config.spare, config.spare_ms = spare(found[best.detector, best.size], best.backend, SLOW)
    if unwarned:
        tell(f"{unwarned} So the camera names things, but it does not warn you.")
    else:
        say(f"Distances for the warnings come from {runtime.BACKENDS[far.backend].title}: {far.ms:.0f} ms for a picture.")
        config.distances, config.distance_ms = far.backend, far.ms
        config.distance_spare, config.distance_spare_ms = spare(found["distances"], far.backend, LATE)
        if whole > GOOD:
            part = "one of five" if whole <= FAIR else "one of three"
            tell(f"One picture takes {whole:.0f} ms. This is slow: {part} warnings will come too late or not at all.")
    # Prepares the first start for the usual forms of a picture.
    open_detector(config, folder)
    if measure := open_distances(config, folder):
        import numpy

        for height, width in ((480, 640), (360, 640)):
            measure(numpy.zeros((height, width, 3), numpy.uint8))
    return config


def fastest(measure, ways, say=print):
    """The fastest way that gives the same distances as the plain processor. None if there is none."""
    best = None
    for way in ways:
        r = measure(way)
        if r.error:
            say(f"distances on {way}: does not work here. {r.error.splitlines()[0][:120]}")
        elif not r.ok:
            say(f"distances on {way}: wrong results at {r.total - r.same} of {r.total} places. Not used.")
        else:
            say(f"distances on {way}: {r.ms:.0f} ms.")
            if best is None or r.ms < best.ms:
                best = r
            if r.ms <= FAST / 3:
                break  # fast enough, so the other ways need no test
    return best


def spare(results: dict[str, runtime.Result], best: str, most: float) -> tuple[str, float]:
    """The best other way that gives correct results and needs at most so many milliseconds. The plain processor always
    gives correct results, because all others are compared with it."""
    others = {way: r.ms for way, r in results.items() if way != best and r.ok}
    if best != "cpu" and results[best].plain_ms:
        others.setdefault("cpu", results[best].plain_ms)
    return min(((way, ms) for way, ms in others.items() if ms <= most), key=lambda w: w[1], default=("", 0.0))


def _distance_model(folder: Path, say) -> Path:
    """The model for distances: how to calculate comes with this package, and the numbers for it are loaded."""
    weights = fetch(DISTANCES, folder / DISTANCES.to, say)
    own, here = Path(__file__).with_name("distance.onnx"), weights.with_name("distance.onnx")
    if not here.is_file() or here.read_bytes() != own.read_bytes():
        shutil.copyfile(own, here.with_suffix(".part"))
        here.with_suffix(".part").replace(here)
    return here


def open_distances(config: Config, folder=None):
    """The model for distances, or None if the setup has found that this computer cannot use it."""
    folder = Path(folder or home())
    weights = folder / DISTANCES.to
    if not config.distances:
        return None
    if not weights.is_file() or weights.stat().st_size != DISTANCES.size:
        raise SetupError("The model for distances is missing. Please run: sensation setup")
    model, more = weights.with_name("distance.onnx"), dict(threads=config.threads, cache=folder / "models/ready")
    ways = {config.distances: config.distance_ms, config.distance_spare: config.distance_spare_ms}
    return _steady("The distances", ways, lambda way: vision.Distances(model, backend=way, **more), STEADY)


def open_detector(config: Config, folder=None):
    """The detector that the setup has chosen, or None if this computer only has the time for distances."""
    folder = Path(folder or home())
    if config.distances and not config.detector:
        return None
    there = model_of(config.detector, folder)
    if there is None:
        raise SetupError("The model for the camera is missing. Please run: sensation setup")
    more = dict(size=config.size, threads=config.threads, cache=folder / "models/ready")
    ways = {config.backend: config.ms, config.spare: config.spare_ms}
    return _steady("The names", ways, lambda way: vision.Detector(*there, backend=way, **more), FAST)


def _steady(what, ways, open_, enough):
    ways = {way: ms for way, ms in ways.items() if way}
    return runtime.Steady(what, ways, open_, enough) if len(ways) > 1 else open_(*ways)


def _questions(s: System, folder: Path, say) -> bool:
    """Loads the picture model, unless the voice assistant has done that already."""
    server = SERVER.get((s.os, s.machine, "graphics"))
    if server is None:
        say("Questions about pictures are not available on this system.")
        return False
    say("Loading the model for questions about pictures.")
    from .questions import Eye

    ready, eye = folder / server.to / "ready.txt", Eye(folder / "models/eye")
    try:
        for f in EYE:
            fetch(f, folder / f.to, say)
        if not (ready.exists() and eye.installed):
            archive = fetch(server, folder / "models/loading" / server.url.rsplit("/", 1)[1], say)
            _unpack(archive, folder / server.to)
            ready.write_text(archive.name, "utf8")
            archive.unlink()
        if problem := eye.problem():
            raise SetupError(problem if problem.endswith((".", "libgomp1")) else problem + ".")
    except SetupError as e:
        say(str(e))
        say("Everything else works without it. After that has been solved, please run the setup again.")
        return False
    return True
