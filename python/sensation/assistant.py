"""The voice assistant: a program of its own for the desktop. It listens and speaks, controls the computer and describes pictures.

Some packages bring it ready to use. All of them bring its sources, and `sensation setup assistant` builds it if somebody
wants it. Nothing else ever starts that, because it takes minutes and some gigabytes, which is too much for a small device."""

import os
import shutil
import subprocess
import sys
from contextlib import suppress
from pathlib import Path

from . import __version__
from .install import SetupError
from .system import System

NAME = "sensation-assistant" + (".exe" if sys.platform == "win32" else "")
OWN = Path(__file__).with_name("desktop")  # what the package brings
ROOM = 4000  # MB of disk space, only while it is built
SPEECH, PICTURES = 202, 612  # MB of models that it loads


def problem(s: System) -> str:
    """Why the assistant cannot be used on this computer. Empty if it can."""
    if s.os not in ("Windows", "Linux"):
        return f"It does not exist for {s.os}."
    if s.machine not in ("x86_64", "arm64"):
        return "It needs a 64 bit processor of the kind x86 or ARM."
    return ""


def program(folder) -> Path | None:
    """The program, if it is there. One that belongs to another version of this package does not count."""
    for path in (OWN / NAME, Path(folder) / "assistant" / __version__ / NAME):
        if path.is_file():
            if not os.access(path, os.X_OK):
                with suppress(OSError):  # then the start says what is wrong
                    path.chmod(0o755)
            return path
    return None


def about(s: System, folder) -> str:
    """One line about it, after the options."""
    text = "Extra assistant: The voice assistant for a desktop computer. It listens and speaks, controls the computer, reads text aloud and describes pictures. It understands English."
    if why := problem(s):
        return f"{text} It cannot be used here. {why}"
    if program(folder) and (Path(folder) / "models/voice/tokens.txt").is_file():
        return f"{text} It is installed. Start: sensation assistant"
    pictures = 0 if (Path(folder) / "models/eye/server/ready.txt").is_file() else PICTURES
    return f"{text} Loads up to {SPEECH + pictures} MB. Add it with: sensation setup assistant"


def command(there: Path, words) -> list[str]:
    """What is started for `sensation assistant` and the words behind it. Only `run` and `text real` carry something out,
    and nothing in here ever adds them."""
    return [str(there), *(words or ["help"])]


def _surroundings(folder) -> dict:
    return {**os.environ, "SENSATION_HOME": str(folder)}


def start(words, folder) -> int:
    """Hands over to the program and returns what it returns."""
    there = program(folder)
    if there is None:
        raise SetupError("The voice assistant is not installed. Add it with: sensation setup assistant")
    what = command(there, words)
    sys.stdout.flush()
    if sys.platform != "win32":
        os.execve(what[0], what, _surroundings(folder))
    process = subprocess.Popen(what, env=_surroundings(folder))
    while True:
        try:
            return process.wait()
        except KeyboardInterrupt:
            pass  # the program has heard it too and ends by itself


def setup(folder, s: System, say=print):
    """Builds the program if the package does not bring it, and loads its models."""
    if why := problem(s):
        raise SetupError(f"The voice assistant cannot be used here. {why}")
    there = program(folder) or build(folder, s, say)
    say("Loading the models of the voice assistant.")
    process = subprocess.Popen([str(there), "setup", "quiet"], env=_surroundings(folder), stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, encoding="utf8", errors="replace")
    for line in map(str.strip, process.stdout):
        if line:
            say(line)
    if process.wait():
        raise SetupError("The voice assistant is not complete. Please run this again: sensation setup assistant")
    say("The voice assistant is ready. Try it with: sensation assistant practice. Then it only says what it would do. With sensation assistant run it does it.")


def _cargo() -> str:
    there = shutil.which("cargo") or Path.home() / ".cargo/bin" / ("cargo.exe" if sys.platform == "win32" else "cargo")
    if not Path(there).is_file():
        raise SetupError("The voice assistant has to be built on this computer, and that needs Rust. Please install it from https://rustup.rs and run this again: sensation setup assistant")
    return str(there)


def build(folder, s: System, say=print) -> Path:
    """Builds the program from the sources in this package. Needs Rust, a connection and some minutes."""
    # In a copy of the repository the sources are two folders up.
    source = next((p for p in (OWN, Path(__file__).parents[2] / "assistant") if (p / "Cargo.toml").is_file()), None)
    if source is None:
        raise SetupError("This package has no voice assistant in it.")
    cargo = _cargo()
    if s.disk_mib < ROOM:
        raise SetupError(f"Only {s.disk_mib} MB of disk space are free. Building the voice assistant needs {ROOM} MB for some minutes.")
    if s.os == "Linux":
        tool = shutil.which("pkg-config")
        if not tool or subprocess.run([tool, "--exists", "alsa"], stdin=subprocess.DEVNULL).returncode:
            raise SetupError("Building the voice assistant needs pkg-config and the headers of ALSA. On Debian, Ubuntu and Raspberry Pi: sudo apt install pkg-config libasound2-dev")
    say("Building the voice assistant. This takes some minutes.")
    to = Path(folder) / "assistant"
    to.mkdir(parents=True, exist_ok=True)
    made, log = to / "build", to / "build.txt"
    try:
        with open(log, "wb") as out:
            process = subprocess.Popen([cargo, "build", "--release", "--locked", "--manifest-path", str(source / "Cargo.toml"), "--target-dir", str(made)], stdin=subprocess.DEVNULL, stdout=out, stderr=subprocess.STDOUT)
            minutes = 0
            while process.poll() is None:
                try:
                    process.wait(60)
                except subprocess.TimeoutExpired:
                    minutes += 1
                    say(f"Still building after {minutes} minute{'s' * (minutes > 1)}.")
        if process.returncode:
            wrong = [line for line in log.read_text("utf8", "replace").splitlines() if line.startswith("error")]
            raise SetupError(f"The voice assistant could not be built. {wrong[0][:300] if wrong else ''} The whole reason is in {log}")
        new = to / __version__ / NAME
        new.parent.mkdir(exist_ok=True)
        shutil.copy2(made / "release" / NAME, new)
        return new
    finally:
        shutil.rmtree(made, ignore_errors=True)
