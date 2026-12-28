"""What can be installed, and what suits this computer best? An option is a set of abilities that belong together."""

from dataclasses import dataclass

from .catalog import DETECTORS, DISTANCES, EYE, SERVER
from .runtime import BACKENDS
from .system import System


@dataclass(frozen=True)
class Option:
    name: str
    gives: str
    detectors: tuple[str, ...] = ()  # the best first
    questions: bool = False


OPTIONS = {
    x.name: x
    for x in (
        Option("core", "The walking guide with offline maps, and commands in English and German. No camera."),
        Option("edge", "For small computers that you carry. Everything of core, and the camera warns about what is in the way and names people, vehicles and common obstacles.", ("nano",)),
        Option("standard", "Everything of edge, with a better model that knows 365 kinds of things.", ("small", "nano")),
        Option("full", "Everything of standard, with the best model. It also reads text and answers questions about a picture.", ("medium", "small", "nano"), True),
    )
}
RUNTIME = ("numpy>=1.24", "onnxruntime>=1.20,<2", "opencv-python-headless>=4.8")
_RUNTIME_MB = 95


@dataclass(frozen=True)
class Advice:
    option: str
    reasons: tuple[str, ...]


def recommend(s: System) -> Advice:
    """The option that this computer should be able to run. The setup then measures whether it really can."""
    if s.runtime:
        return Advice("core", (f"The camera cannot be used here. {s.runtime}",))
    if s.free_mib and s.free_mib < 800:
        return Advice("core", (f"Only {s.free_mib} MB of memory are free. The camera needs about 800 MB.",))
    if s.cores < 2:
        return Advice("core", ("The camera needs at least two processor cores.",))
    if s.disk_mib < 700:
        return Advice("core", (f"Only {s.disk_mib} MB of disk space are free. The camera needs 700 MB.",))
    g = s.best_graphics()
    roomy = s.free_mib >= 4000 and s.disk_mib >= 4000 and (s.os, s.machine, "graphics") in SERVER
    if g and roomy and (g.mib >= 6000 and (not g.free_mib or g.free_mib >= 3000) or g.maker == "apple" and s.ram_mib >= 15000):
        own = f" with {round(g.mib / 1024)} GB" if g.mib else ""
        return Advice("full", (f"{g.name}{own} is fast enough for the best model and has room for questions about pictures.",))
    if g and g.maker in ("nvidia", "amd", "intel", "apple") and s.free_mib >= 1500:
        return Advice("standard", (f"{g.name} can help with the better model.",))
    if s.cores >= 6 and s.free_mib >= 1500:
        return Advice("standard", (f"{s.cores} processor cores are enough for the better model.",))
    return Advice("edge", (f"{s.cores} processor cores and {s.free_mib} MB of free memory suit the small model.",))


def possible(s: System) -> list[str]:
    """The options that can work on this computer at all."""
    return ["core"] if s.runtime else list(OPTIONS)


def backends(s: System, option: str) -> list[str]:
    """The ways of running a model that are worth trying here, the most promising first."""
    if s.runtime or not OPTIONS[option].detectors:
        return []
    makers, new = {g.maker for g in s.graphics}, tuple(map(int, s.python.split(".")[:2])) >= (3, 11)
    out = []
    if option != "edge" and new:
        if s.machine == "x86_64" and any(g.maker == "nvidia" and "RTX" in g.name.upper() for g in s.graphics):
            out.append("nvidia")
        if makers & {"nvidia", "amd", "intel", "apple", "qualcomm"}:
            out.append("webgpu")
    if s.os == "macOS":
        out.append("coreml")
    if s.os in ("Windows", "Linux") and s.machine == "x86_64" and new:
        out.append("openvino")
    return [*out, "cpu"]


def packages(s: System, option: str) -> list[str]:
    """What pip has to install for an option."""
    ways = backends(s, option)
    return [*RUNTIME, *dict.fromkeys(BACKENDS[b].needs for b in ways if BACKENDS[b].needs)] if ways else []


def megabytes(s: System, option: str) -> int:
    """About how much is loaded for an option."""
    x, ways = OPTIONS[option], backends(s, option)
    size = (sum(DETECTORS[d].file.size for d in x.detectors) + (DISTANCES.size if x.detectors else 0)) / 1e6
    size += sum({BACKENDS[b].module: BACKENDS[b].megabytes for b in ways}.values()) + (_RUNTIME_MB if ways else 0)
    if x.questions:
        server = SERVER.get((s.os, s.machine, "graphics"))
        size += (sum(f.size for f in EYE) + (server.size if server else 0)) / 1e6
    return round(size)


def threads(s: System) -> int:
    """Processor cores for the camera. Sound, positions and the rest of the computer need some too."""
    return 4 if s.cores >= 6 else max(1, s.cores - 1)


def describe(s: System) -> list[str]:
    """The computer in a few plain lines, good for screen readers."""
    gb = lambda mib: f"{mib / 1024:.0f} GB" if mib >= 2048 else f"{mib} MB"
    lines = [f"Computer: {s.board or s.processor or s.machine}, {s.cores} cores, {gb(s.ram_mib)} of memory, {gb(s.free_mib)} free."]
    names = [g.name + (f" with {gb(g.mib)}" if g.mib else "") for g in s.graphics]
    lines.append(f"Graphics: {', '.join(names) or 'none found'}.")
    lines.append(f"System: {s.os} on {s.machine}, Python {s.python}{', runs on battery' if s.battery else ''}.")
    return lines


def one(s: System, name: str) -> str:
    """One option in a line."""
    mb = megabytes(s, name)
    return f"Option {name}: {OPTIONS[name].gives} {f'Loads up to {mb} MB.' if mb else 'Loads nothing more.'}"
