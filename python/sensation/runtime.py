"""Runs a model on the fastest part of this computer, after checking that it gives the same results there.

Speed alone is not enough. A graphics driver can be fast and find nothing, and then a street looks empty.
So every way of running a model has to find the same things as the plain processor before it is used."""

import ctypes
import importlib
import importlib.util
import json
import os
import subprocess
import sys
import threading
import time
import weakref
import zlib
from dataclasses import asdict, dataclass
from pathlib import Path

from . import _native


@dataclass(frozen=True)
class Backend:
    name: str
    title: str
    module: str = ""  # Python module of the plug-in
    needs: str = ""  # what pip has to install for it
    kind: str = ""  # CPU, GPU or NPU
    megabytes: int = 0


# Exact versions of the plug-ins, because one release worked here and the next one did not.
BACKENDS = {
    b.name: b
    for b in (
        Backend("cpu", "the processor"),
        Backend("openvino", "the processor with OpenVINO", "onnxruntime_ep_openvino", "onnxruntime-ep-openvino==1.9.0", "CPU", 78),
        Backend("openvino-gpu", "Intel graphics with OpenVINO", "onnxruntime_ep_openvino", "onnxruntime-ep-openvino==1.9.0", "GPU", 78),
        Backend("openvino-npu", "the Intel neural processor", "onnxruntime_ep_openvino", "onnxruntime-ep-openvino==1.9.0", "NPU", 78),
        Backend("webgpu", "graphics with WebGPU", "onnxruntime_ep_webgpu", "onnxruntime-ep-webgpu==0.5.0", "GPU", 14),
        Backend(
            "nvidia", "NVIDIA graphics", "onnxruntime_ep_nv_tensorrt_rtx", "onnxruntime-ep-nv-tensorrt-rtx-cu12==0.5.1", "GPU", 170
        ),
        Backend("cuda", "NVIDIA graphics with CUDA", kind="GPU"),
        Backend("coreml", "Apple graphics and neural engine", kind="GPU"),
    )
}
_BUILT_IN = {"cpu": "CPUExecutionProvider", "cuda": "CUDAExecutionProvider", "coreml": "CoreMLExecutionProvider"}
_registered = set()


def _open():
    """The runtime for the models. It would send its makers how it is used, and nothing may leave this computer."""
    os.environ.setdefault("ORT_DISABLE_TELEMETRY", "1")  # counts only before it starts
    import onnxruntime as ort

    ort.disable_telemetry_events()  # Windows collects that in another way
    return ort


def installed() -> list[str]:
    """The backends whose packages are there. Whether they work is another question, see measure()."""
    if importlib.util.find_spec("onnxruntime") is None or importlib.util.find_spec("numpy") is None:
        return []
    have = _open().get_available_providers()
    return [b.name for b in BACKENDS.values() if (importlib.util.find_spec(b.module) if b.module else _BUILT_IN[b.name] in have)]


def _devices(b: Backend):
    ort = _open()
    if not hasattr(ort, "register_execution_provider_library"):
        raise RuntimeError("This version of onnxruntime is too old for plug-ins.")
    plugin = importlib.import_module(b.module)
    path = plugin.get_library_path()
    if b.module not in _registered:
        for file in Path(path).parent.glob("libcudart.so.*"):
            ctypes.CDLL(str(file), ctypes.RTLD_GLOBAL)  # on Linux the plug-in does not find the library next to it
        ort.register_execution_provider_library(plugin.get_ep_name(), path)
        _registered.add(b.module)
    mine = [d for d in ort.get_ep_devices() if d.ep_metadata.get("library_path") == path and d.device.type.name == b.kind]
    # The fastest graphics processor first, as Windows sorts them.
    return sorted(mine, key=lambda d: int(d.device.metadata.get("DxgiHighPerformanceIndex", 0)))


def session(model, backend="cpu", *, sizes=None, threads=0, cache=None):
    """Opens a model. sizes fixes named dimensions, which most graphics processors need.

    cache is a folder where NVIDIA graphics keep the prepared model. The next start then takes half a second, not six."""
    ort = _open()
    b = BACKENDS[backend]
    options = ort.SessionOptions()
    options.log_severity_level = 4
    for name, value in (sizes or {}).items():
        options.add_free_dimension_override_by_name(name, value)
    if threads:
        options.intra_op_num_threads = threads
    # Waiting in a loop for the next picture would cost battery and heat.
    options.add_session_config_entry("session.intra_op.allow_spinning", "0")
    if not b.module:
        provider = _BUILT_IN[backend]
        if provider not in ort.get_available_providers():
            raise RuntimeError(f"onnxruntime has no {provider} here.")
        if backend == "cuda" and hasattr(ort, "preload_dlls"):
            ort.preload_dlls()
        settings = {"ModelFormat": "MLProgram"} if backend == "coreml" else {}
        s = ort.InferenceSession(str(model), options, providers=[(provider, settings), "CPUExecutionProvider"][: 1 if backend == "cpu" else 2])
        if provider not in s.get_providers():
            raise RuntimeError(f"{b.title} cannot be used.")
        return s
    devices = _devices(b)
    if not devices:
        raise RuntimeError(f"There is no {b.kind} that {b.title} can use.")
    settings = {}
    if backend == "openvino" and threads:
        # The number of threads above does not reach the plug-in.
        settings["load_config"] = json.dumps({"CPU": {"INFERENCE_NUM_THREADS": str(threads)}})
    ready = None
    if backend == "nvidia" and cache:
        folder = Path(cache)
        folder.mkdir(parents=True, exist_ok=True)
        version = devices[0].ep_metadata.get("version", "")
        ready = folder / "-".join([Path(model).stem, *(str(v) for v in (sizes or {}).values()), version, ort.__version__ + ".onnx"])
        settings["nv_runtime_cache_path"] = str(folder / "nvidia")
    options.add_provider_for_devices(devices[:1], settings)
    if ready is None:
        return ort.InferenceSession(str(model), options)
    if ready.exists() and ready.stat().st_mtime >= Path(model).stat().st_mtime:
        try:
            return ort.InferenceSession(str(ready), options)
        except Exception:
            pass  # made by another driver, so it is made again
    # Under a name of its own first, because another program may prepare the same model right now.
    part = ready.with_name(f"{os.getpid()}-{threading.get_ident()}-{ready.name}")
    options.add_session_config_entry("ep.context_enable", "1")
    options.add_session_config_entry("ep.context_embed_mode", "1")
    options.add_session_config_entry("ep.context_file_path", str(part))
    try:
        s = ort.InferenceSession(str(model), options)
        part.replace(ready)
    except PermissionError:
        pass  # the other one was faster and uses its file, which is just as good
    finally:
        part.unlink(missing_ok=True)
    return s


@dataclass(frozen=True)
class Result:
    """How a model runs with one backend and one input size."""

    backend: str
    size: int
    ok: bool = False
    ms: float = 0.0  # median per picture, with preparation
    p95: float = 0.0
    cpu_ms: float = 0.0  # processor time per picture, a measure for heat and battery
    load_s: float = 0.0
    same: int = 0  # how many things of the reference it finds
    total: int = 0
    extra: int = 0  # how many it finds in addition
    plain_ms: float = 0.0  # what the plain processor needed for the same pictures
    error: str = ""


class Steady:
    """A model with more than one correct way of running it. If the present one gets slow or fails, it goes on with another
    one. The engine decides when."""

    _model = None

    def __init__(self, what: str, ways: dict[str, float], open_, enough: float, tell=None):
        """ways: backends and the milliseconds that they needed at the setup, the best one first. open_ takes a backend and
        returns the model. As long as a picture needs less than enough, nothing changes. tell gets a sentence about a change."""
        self._what, self._ways, self._open, self.tell = what, list(ways), open_, tell
        times = (ctypes.c_float * len(ways))(*ways.values())
        self._rule = _native.ways_open(times, len(times), enough)
        weakref.finalize(self, _native.ways_close, self._rule)
        self._now = lambda: int(1000 * time.monotonic())
        self._present, self._other, self._ready = 0, None, threading.Event()
        try:
            self._model = open_(self._ways[0])
        except Exception as e:
            self._go_on(e)

    def __getattr__(self, name):
        return getattr(self._model, name)

    def __call__(self, picture, **more):
        if self._ready.is_set():
            self._ready.clear()
            (way, model), self._other = self._other, None
            if model is not None:
                self._went(way, "became slow")
                self._model = model
        while True:
            begin = time.perf_counter()
            try:
                found = self._model(picture, **more)
                break
            except ValueError:  # this picture is wrong, and not the way
                raise
            except Exception as e:
                self._go_on(e)
        better = _native.ways_took(self._rule, 1000 * (time.perf_counter() - begin), self._now())
        if better >= 0 and self._other is None:
            self._other = better, None
            threading.Thread(target=self._prepare, args=(better, picture, more), name="another way", daemon=True).start()
        return found

    def _prepare(self, way, picture, more):
        """The first picture takes longer, so the present way goes on until the other one is ready."""
        try:
            model = self._open(self._ways[way])
            model(picture, **more)
            self._other = way, model
        except Exception:
            pass  # then the present one stays
        self._ready.set()

    def _went(self, way, why):
        before, self._present = self._present, way
        _native.ways_went(self._rule, way, self._now())
        if self.tell:
            now, was = (BACKENDS[self._ways[w]].title for w in (way, before))
            self.tell(f"{self._what} now come from {now}, because {was} {why}.")

    def _go_on(self, error):
        """The present way has failed. Goes on with the best other one that works."""
        while (way := _native.ways_failed(self._rule, self._now())) >= 0:
            self._went(way, "failed")
            try:
                self._model = self._open(self._ways[way])
                return
            except Exception:
                continue
        raise error


def pictures():
    """The test pictures: a street crossing by Tony Alter (CC BY 2.0, flickr.com/photos/78428166@N00/4825346691),
    also mirrored, darker and in part, so that a lucky hit is not enough."""
    import numpy as np

    a = np.frombuffer(zlib.decompress(Path(__file__).with_name("crossing.bin").read_bytes()), np.uint8).reshape(300, 400, 3)
    return [a, a[:, ::-1], a // 2, a[60:270, 0:280], a[30:240, 120:400]]


def compare(reference, found) -> tuple[int, int, int]:
    """How many boxes are the same, how many there should be and how many are too many."""

    def overlap(a, b):
        w, h = min(a[4], b[4]) - max(a[2], b[2]), min(a[5], b[5]) - max(a[3], b[3])
        if w <= 0 or h <= 0:
            return 0.0
        return w * h / ((a[4] - a[2]) * (a[5] - a[3]) + (b[4] - b[2]) * (b[5] - b[3]) - w * h)

    # What the reference is not sure about may be missing or added without harm.
    sure = [r for r in reference if r[1] >= 0.55]
    same = sum(any(f[0] == r[0] and overlap(r, f) > 0.85 for f in found) for r in sure)
    extra = sum(f[1] >= 0.6 and not any(f[0] == r[0] and overlap(r, f) > 0.7 for r in reference) for f in found)
    return same, len(sure), extra


def compare_distances(reference, found) -> tuple[int, int, int]:
    """The same for distances: at how many of 100 places are they within three percent of each other?"""
    import numpy as np

    if reference.shape != found.shape or not np.isfinite(found).all():
        return 0, 100, 0
    # The same factor everywhere does no harm, because the street gives the scale. So it is not counted as a mistake.
    ratio = found / np.maximum(reference, 1e-6)
    middle = float(np.median(ratio))
    return int(100 * np.mean(np.abs(ratio - middle) < 0.03 * abs(middle))) if middle > 0 else 0, 100, 0


HOPELESS = 3000  # milliseconds for a picture. The setup gives up long before that, at SLOW and LATE


def _together(job):
    """Both models as somebody uses them who walks, for some seconds, because many devices get slower when they get warm."""
    from .vision import Detector, Distances

    shots = pictures()
    names = Detector(job["model"], job["labels"], backend=job["backend"], size=job["sizes"][0], threads=job["threads"], limits={})
    far = Distances(job["distances"], backend=job["distances_on"], threads=job["threads"])
    wide = [s[:157, :280] for s in shots]
    for _ in range(2):
        names(shots[0], bgr=False), far(wide[0], bgr=False)
    rows, due, begin = [], 0.0, time.perf_counter()
    while (t := time.perf_counter()) - begin < job["seconds"] or len(rows) < 9:
        far(wide[len(rows) % 5], bgr=False)
        a = b = time.perf_counter()
        if t >= due:
            names(shots[len(rows) % 5], bgr=False)
            b = time.perf_counter()
            due = t + 3 * (b - a)  # as in the engine: names get at most a third of the time
        rows.append((1000 * (a - t), 1000 * (b - a)))
        time.sleep(max(0.0, 1 / 12 - (time.perf_counter() - t)))
    warm = rows[len(rows) // 3 :]
    middle = lambda values: round(sorted(values)[len(values) // 2], 1)
    whole = sorted(d + n for d, n in warm)
    out = dict(distance_ms=middle([d for d, _ in warm]), ms=middle([n for _, n in warm if n] or [0.0]), p95=round(whole[len(whole) * 95 // 100], 1))
    print(json.dumps(dict(together=out)), flush=True)


def _measure(job):
    """Runs in a process of its own and prints one line per size."""
    from .vision import Detector, Distances

    if job.get("distances"):
        return _together(job)
    shots = pictures()
    if job["labels"] is None:  # a model for distances
        # All test pictures get the same form, the wide one of most cameras. A wide picture takes longer than a narrow one.
        shots = [s[:157, :280] for s in shots]

        class Detector(Distances):
            def __init__(self, model, labels, *, backend="cpu", size=0, threads=0, minimum=0, limits=None):
                super().__init__(model, backend=backend, threads=threads)

        compare_ = compare_distances
    else:
        compare_ = compare
    for size in job["sizes"]:
        r = {"backend": job["backend"], "size": size}
        try:
            t = time.perf_counter()
            sure = dict(size=size, minimum=0.4, limits={})  # the same for all classes, because only the difference matters here
            d = Detector(job["model"], job["labels"], backend=job["backend"], threads=job["threads"], **sure)
            d(shots[0], bgr=False)  # the first picture takes longer, because something is prepared for it
            r["load_s"], t = round(time.perf_counter() - t, 2), time.perf_counter()
            found = [d(shots[0], bgr=False)]
            first = 1000 * (time.perf_counter() - t)
            if first > HOPELESS:
                # Nobody should wait for minutes to learn the exact number.
                r["ms"], r["p95"], r["ok"] = round(first, 1), round(first, 1), job["backend"] == "cpu"
                r["error"] = "" if r["ok"] else f"It needs {first / 1000:.0f} seconds for a picture."
                print(json.dumps(r), flush=True)
                continue
            found += [d(p, bgr=False) for p in shots[1:]]
            plain, took = None if job["backend"] == "cpu" else Detector(job["model"], job["labels"], threads=job["threads"], **sure), []
            for p, f in zip(shots, found):
                t = time.perf_counter()
                same, total, extra = compare_(plain(p, bgr=False) if plain else f, f)
                took.append(1000 * (time.perf_counter() - t))
                r["same"], r["total"], r["extra"] = r.get("same", 0) + same, r.get("total", 0) + total, r.get("extra", 0) + extra
            r["plain_ms"] = round(sorted(took)[len(took) // 2], 1) if plain else 0.0
            times, work, end = [], time.process_time(), time.perf_counter() + job["seconds"]
            while time.perf_counter() < end or len(times) < 5:
                t = time.perf_counter()
                d(shots[len(times) % len(shots)], bgr=False)
                times.append(1000 * (time.perf_counter() - t))
            r["cpu_ms"] = round(1000 * (time.process_time() - work) / len(times), 1)
            times.sort()
            r["ms"], r["p95"] = round(times[len(times) // 2], 1), round(times[len(times) * 95 // 100], 1)
            r["ok"] = r["total"] > 0 and r["same"] >= 0.95 * r["total"] and r["extra"] <= 0.05 * r["total"]
        except Exception as e:
            r["error"] = f"{type(e).__name__}: {e}"[:300]
        print(json.dumps(r), flush=True)


def measure(model, labels, backend, sizes, *, threads=0, seconds=1.0, wait=120) -> list[Result]:
    """Speed and correctness of one backend, in a process of its own, so that a crash of a driver does no harm.

    labels is None for a model for distances."""
    job = dict(model=str(model), labels=labels and list(labels), backend=backend, sizes=list(sizes), threads=threads, seconds=seconds)
    out, error = _alone(job, wait)
    results = [Result(**json.loads(line)) for line in out.splitlines() if line.startswith('{"backend"')]
    done_sizes = {r.size for r in results}
    return results + [Result(backend, s, error=error or "stopped") for s in sizes if s not in done_sizes]


def together(model, labels, backend, size, distances, distances_on, *, threads=0, seconds=12.0, wait=120) -> dict | None:
    """What both models need when they run together for some seconds: ms for the names, distance_ms, and p95 for a whole
    picture. Twelve pictures a second are enough, so faster devices rest in between. None if that fails."""
    job = dict(model=str(model), labels=list(labels), backend=backend, sizes=[size], distances=str(distances), distances_on=distances_on, threads=threads, seconds=seconds)
    lines = [line for line in _alone(job, wait)[0].splitlines() if line.startswith('{"together"')]
    return json.loads(lines[0])["together"] if lines else None


def _alone(job, wait) -> tuple[str, str]:
    """Runs a job in a process of its own. Returns what it has printed, and what went wrong."""
    out, error = "", ""
    try:
        done = subprocess.run(
            [sys.executable, "-m", "sensation.runtime"],
            input=json.dumps(job).encode(),
            capture_output=True,
            timeout=wait,
            cwd=Path(__file__).resolve().parent.parent,
        )
        out, error = done.stdout.decode("utf8", "replace"), done.stderr.decode("utf8", "replace").strip()[-300:]
        if done.returncode and not error:
            error = f"stopped with code {done.returncode}"
    except subprocess.TimeoutExpired as e:
        out, error = (e.stdout or b"").decode("utf8", "replace"), f"no answer after {wait} seconds"
    return out, error


def as_dict(r: Result) -> dict:
    return asdict(r)


if __name__ == "__main__":
    _measure(json.load(sys.stdin))
