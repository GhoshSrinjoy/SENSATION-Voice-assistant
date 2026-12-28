"""What is this computer? Uses only the standard library, opens no camera and no microphone, and sends nothing."""

import ctypes as c
import os
import platform
import re
import shutil
import subprocess
import sys
from dataclasses import asdict, dataclass, field
from pathlib import Path


@dataclass(frozen=True)
class Graphics:
    name: str
    maker: str  # nvidia, amd, intel, apple, qualcomm, arm or other
    mib: int = 0  # own memory, 0 if it shares the memory of the processor or nobody knows
    free_mib: int = 0


@dataclass(frozen=True)
class System:
    os: str
    machine: str  # x86_64 or arm64
    processor: str
    cores: int
    threads: int
    ram_mib: int
    free_mib: int
    graphics: tuple[Graphics, ...] = ()
    board: str = ""  # for example Raspberry Pi 5
    battery: bool = False
    python: str = field(default_factory=lambda: ".".join(map(str, sys.version_info[:3])))
    runtime: str = ""  # why there is no package to run models here, empty if there is one
    disk_mib: int = 0

    def best_graphics(self) -> Graphics | None:
        return max(self.graphics, key=lambda g: (g.mib, g.maker == "apple"), default=None)

    def key(self) -> str:
        """Changes when a measurement of speed is no longer worth anything."""
        return "|".join([self.os, self.machine, self.processor, *(g.name for g in self.graphics)])

    def as_dict(self) -> dict:
        return asdict(self)


def _run(*command, wait=6) -> str:
    """The output of a small tool of the system, or nothing if it is missing or slow."""
    try:
        flags = {"creationflags": 0x08000000} if sys.platform == "win32" else {}
        done = subprocess.run(command, capture_output=True, timeout=wait, stdin=subprocess.DEVNULL, **flags)
        return done.stdout.decode("utf8", "replace").strip() if done.returncode == 0 else ""
    except (OSError, subprocess.SubprocessError):
        return ""


def _read(path) -> str:
    try:
        return Path(path).read_text("utf8", "replace").strip("\0\n ")
    except OSError:
        return ""


def _number(text) -> int:
    digits = "".join(ch for ch in str(text).split(".")[0] if ch.isdigit())
    return int(digits) if digits else 0


def _maker(name: str) -> str:
    low = name.lower()
    for maker, words in {
        "nvidia": ("nvidia", "geforce", "quadro", "tesla", "rtx"),
        "amd": ("amd", "radeon", "advanced micro"),
        "intel": ("intel", "iris", "arc("),
        "apple": ("apple",),
        "qualcomm": ("qualcomm", "adreno", "snapdragon"),
        "arm": ("mali", "videocore", "broadcom", "v3d"),
    }.items():
        if any(w in low for w in words):
            return maker
    return "other"


def _nvidia() -> list[Graphics]:
    tool = shutil.which("nvidia-smi") or r"C:\Windows\System32\nvidia-smi.exe"
    out = _run(tool, "--query-gpu=name,memory.total,memory.free", "--format=csv,noheader,nounits")
    rows = [line.split(", ") for line in out.splitlines()]
    return [Graphics(r[0].strip(), "nvidia", _number(r[1]), _number(r[2])) for r in rows if len(r) == 3]


def _windows_graphics() -> list[Graphics]:
    import winreg as reg

    found = {}
    root = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}"
    for i in range(16):
        try:
            with reg.OpenKey(reg.HKEY_LOCAL_MACHINE, rf"{root}\{i:04d}") as key:
                name = reg.QueryValueEx(key, "DriverDesc")[0]
                try:
                    size = reg.QueryValueEx(key, "HardwareInformation.qwMemorySize")[0]
                except OSError:
                    size = 0
        except OSError:
            continue
        # Mirror drivers and remote desktops are not graphics processors.
        if _maker(name) != "other":
            found[name] = Graphics(name, _maker(name), int(size) >> 20 if isinstance(size, int) else 0)
    return list(found.values())


def _linux_graphics() -> list[Graphics]:
    makers = {"0x10de": "nvidia", "0x1002": "amd", "0x8086": "intel", "0x5143": "qualcomm", "0x13b5": "arm", "0x14e4": "arm"}
    out = []
    for card in sorted(Path("/sys/class/drm").glob("card[0-9]")):
        device = card / "device"
        maker = makers.get(_read(device / "vendor"))
        # The graphics of small boards have no vendor number but a driver with a telling name.
        driver = os.path.basename(os.path.realpath(device / "driver"))
        maker = maker or ("arm" if driver in ("v3d", "vc4-drm", "panfrost", "panthor", "lima") else None)
        if maker:
            size = _number(_read(device / "mem_info_vram_total")) >> 20
            out.append(Graphics(f"{maker.upper()} {driver}", maker, size if size > 1024 else 0))
    return out


def _windows_memory() -> int:
    class Memory(c.Structure):
        _fields_ = [("length", c.c_uint32), ("load", c.c_uint32), ("numbers", c.c_uint64 * 7)]

    memory = Memory(length=64)
    c.windll.kernel32.GlobalMemoryStatusEx(c.byref(memory))
    return memory.numbers[0] >> 20


def charge() -> tuple[int, bool] | None:
    """How full the battery is in percent, and whether the computer is plugged in. None without a battery."""
    if sys.platform == "win32":
        raw = (c.c_ubyte * 12)()  # plugged in, flags, percent and more
        c.windll.kernel32.GetSystemPowerStatus(c.byref(raw))
        return None if raw[1] in (128, 255) or raw[2] > 100 else (raw[2], raw[0] == 1)
    if sys.platform == "darwin":
        text = _run("/usr/bin/pmset", "-g", "batt")
        full = re.search(r"(\d+)%", text)
        return (int(full[1]), "AC Power" in text) if full else None
    for p in Path("/sys/class/power_supply").glob("*"):
        # A battery with the scope "Device" belongs to a mouse or to headphones.
        if _read(p / "type") == "Battery" and _read(p / "scope") != "Device" and _read(p / "capacity").isdigit():
            return int(_read(p / "capacity")), _read(p / "status") != "Discharging"
    return None


def _runtime(name: str, machine: str) -> str:
    """Is there a ready package that runs models on this system?"""
    if c.sizeof(c.c_void_p) != 8 or machine not in ("x86_64", "arm64"):
        return "It needs a 64 bit Python on an x86 or ARM processor."
    if sys.implementation.name != "cpython":
        return "It needs the usual Python (CPython)."
    if hasattr(sys, "getandroidapilevel"):
        return "There is no ready package for Python on Android. Use the C interface in an app."
    if name == "Linux":
        kind, version = platform.libc_ver()
        if kind != "glibc":
            return "There is no ready package for this Linux, because it does not use glibc."
        if tuple(map(int, version.split(".")[:2])) < (2, 28):
            return f"This Linux is too old: it has glibc {version} and needs 2.28."
    elif name not in ("Windows", "macOS"):
        return f"There is no ready package for {name}."
    return ""


def screen_reader() -> bool:
    """Does a screen reader run? It reads every line of the output, so a second voice would only disturb."""
    if sys.platform == "win32":
        on = c.c_int()
        return bool(c.windll.user32.SystemParametersInfoW(0x46, 0, c.byref(on), 0) and on.value)
    if sys.platform == "darwin":
        return _run("defaults", "read", "com.apple.universalaccess", "voiceOverOnOffKey") == "1"
    return _run("gsettings", "get", "org.gnome.desktop.a11y.applications", "screen-reader-enabled") == "true"


def probe(folder=None) -> System:
    """Looks at the computer. Takes less than a second."""
    from . import _native

    name = {"Darwin": "macOS"}.get(platform.system(), platform.system())
    machine = {"amd64": "x86_64", "aarch64": "arm64"}.get(platform.machine().lower(), platform.machine().lower())
    threads = os.cpu_count() or 1
    if hasattr(os, "sched_getaffinity"):
        threads = len(os.sched_getaffinity(0))
    processor, cores, ram, board, graphics = platform.processor(), 0, 0, "", []
    if name == "Windows":
        import winreg as reg

        with reg.OpenKey(reg.HKEY_LOCAL_MACHINE, r"HARDWARE\DESCRIPTION\System\CentralProcessor\0") as key:
            processor = reg.QueryValueEx(key, "ProcessorNameString")[0]
        ram = _windows_memory()
        size = c.c_uint32()
        c.windll.kernel32.GetLogicalProcessorInformationEx(0, None, c.byref(size))
        buffer = (c.c_ubyte * max(size.value, 1))()
        if c.windll.kernel32.GetLogicalProcessorInformationEx(0, buffer, c.byref(size)):
            at = 0
            while at < size.value:  # one entry per core, its length is the second number
                cores += 1
                at += int.from_bytes(bytes(buffer[at + 4 : at + 8]), "little") or size.value
        graphics = _windows_graphics()
    elif name == "macOS":
        read = lambda key: _run("/usr/sbin/sysctl", "-n", key)
        processor, ram, cores = read("machdep.cpu.brand_string"), _number(read("hw.memsize")) >> 20, _number(read("hw.physicalcpu"))
        if machine == "arm64":
            graphics = [Graphics(processor or "Apple", "apple")]
    else:
        info = _read("/proc/cpuinfo")
        lines = [line.split(":", 1) for line in info.splitlines() if ":" in line]
        first = {k.strip(): v.strip() for k, v in reversed(lines)}
        board = _read("/proc/device-tree/model")
        processor = first.get("model name") or first.get("Hardware") or board or processor
        places = {(_read(p / "physical_package_id"), _read(p / "core_id")) for p in Path("/sys/devices/system/cpu").glob("cpu[0-9]*/topology")}
        cores = len(places)
        ram = _number(next((line for line in _read("/proc/meminfo").splitlines() if line.startswith("MemTotal")), "")) >> 10
        graphics = _linux_graphics()
    if name in ("Windows", "Linux"):
        nvidia = _nvidia()
        if nvidia:
            graphics = [g for g in graphics if g.maker != "nvidia"] + nvidia
    free = _native.free_mib()
    if name == "Linux":
        # A container may use less than the computer has.
        limit, used = _read("/sys/fs/cgroup/memory.max"), _number(_read("/sys/fs/cgroup/memory.current"))
        if limit.isdigit():
            ram, free = min(ram, int(limit) >> 20), min(free, max(int(limit) - used, 0) >> 20)
    where = Path(folder or Path.home())
    while not where.exists() and where != where.parent:
        where = where.parent
    return System(
        os=name,
        machine=machine,
        processor=" ".join(processor.split()),
        cores=min(cores or threads, threads),
        threads=threads,
        ram_mib=ram,
        free_mib=free,
        graphics=tuple(graphics),
        board=board,
        battery=charge() is not None,
        runtime=_runtime(name, machine),
        disk_mib=shutil.disk_usage(where).free >> 20,
    )
