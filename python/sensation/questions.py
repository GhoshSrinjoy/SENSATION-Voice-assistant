"""Answers questions about one picture, with a small model that runs as a program of its own on this computer.

It takes some seconds without a graphics processor. It is not a warning system: small models miss steps and cars."""

import atexit
import base64
import ctypes
import http.client
import json
import os
import queue
import re
import secrets
import socket
import subprocess
import sys
import threading
import time
from pathlib import Path

from . import _native

DESCRIBE = "Describe what is in front of the camera for a blind person in two short sentences. Name the most important things and where they are. Do not guess."
_HIDDEN = {"creationflags": 0x08000000} if sys.platform == "win32" else {}  # no console window
READ = "Read out all text in this image exactly as it is written, line by line. If there is no readable text, answer only: no text."


def _with_us(process):
    """The helper ends together with this program, even if somebody kills it. Otherwise a gigabyte would stay in use."""
    if sys.platform != "win32":
        return None

    class Limits(ctypes.Structure):
        _fields_ = [("times", ctypes.c_int64 * 2), ("flags", ctypes.c_uint32), ("rest", ctypes.c_byte * 200)]

    k = ctypes.windll.kernel32
    k.CreateJobObjectW.restype = ctypes.c_void_p
    job, limits = k.CreateJobObjectW(None, None), Limits(flags=0x2000)  # ends its processes when it is closed
    size = 144 if ctypes.sizeof(ctypes.c_void_p) == 8 else 112
    k.SetInformationJobObject(ctypes.c_void_p(job), 9, ctypes.byref(limits), size)
    k.AssignProcessToJobObject(ctypes.c_void_p(job), ctypes.c_void_p(int(process._handle)))
    return job


def _die_with_parent():
    ctypes.CDLL(None).prctl(1, 9)  # Linux: end this process when its parent ends


class Eye:
    def __init__(self, folder, threads=4):
        """folder is the one with model.gguf, eyes.gguf and server, made by `sensation setup full`."""
        self._folder, self._threads, self._process, self._job = Path(folder), threads, None, None
        self._exe = self._folder / "server" / ("llama-server.exe" if sys.platform == "win32" else "llama-server")
        atexit.register(self.close)

    @property
    def installed(self) -> bool:
        return self._exe.is_file() and (self._folder / "model.gguf").is_file() and (self._folder / "eyes.gguf").is_file()

    def problem(self) -> str:
        """Why the program cannot start on this system. Empty if it can."""
        try:
            done = subprocess.run([str(self._exe), "--version"], stdin=subprocess.DEVNULL, capture_output=True, text=True, errors="replace", timeout=60, **_HIDDEN)
        except (OSError, subprocess.TimeoutExpired) as e:
            return f"The program for questions about pictures cannot start. {e}"
        if done.returncode == 0:
            return ""
        if not (file := re.search(r"(\S+\.so\S*): cannot open", done.stderr)):
            return f"The program for questions about pictures cannot start. {done.stderr.strip()[-200:]}"
        how = " On Debian, Ubuntu and Raspberry Pi: sudo apt install libgomp1" if "gomp" in file[1] else ""
        return f"The program for questions about pictures needs {file[1]}, which this system does not have.{how}"

    def _call(self, method, path, body=None, wait=120):
        c = http.client.HTTPConnection("127.0.0.1", self._port, timeout=wait)
        try:
            c.request(method, path, body, {"Authorization": f"Bearer {self._key}", "Content-Type": "application/json"})
            answer = c.getresponse()
            return answer.status, answer.read()
        finally:
            c.close()

    def wake(self):
        """Starts the model. Takes some seconds the first time."""
        if self._process and self._process.poll() is None:
            return
        if not self.installed:
            raise RuntimeError("The model for questions is not installed. Please run: sensation setup full")
        with socket.socket() as s:
            s.bind(("127.0.0.1", 0))
            self._port = s.getsockname()[1]
        # Only this program knows the key, so no other one on this computer can use the model.
        self._key = secrets.token_hex(16)
        t = str(self._threads)
        command = [str(self._exe), "-m", str(self._folder / "model.gguf"), "--mmproj", str(self._folder / "eyes.gguf"), "-c", "4096", "-np", "1"]
        command += ["--host", "127.0.0.1", "--port", str(self._port), "--jinja", "--no-webui", "-cram", "0", "--reasoning-budget", "0"]
        command += ["-t", t, "-tb", t, "-ngl", "99"]
        self._start(command)
        end = time.monotonic() + 60
        while time.monotonic() < end:
            if self._process.poll() is not None:
                raise RuntimeError(self.problem() or "The model for questions stopped right after its start. Maybe there is not enough free memory.")
            try:
                if self._call("GET", "/health", wait=5)[0] == 200:
                    return
            except OSError:
                pass
            time.sleep(0.06)
        self.close()
        raise RuntimeError("The model for questions takes too long to start.")

    def _start(self, command):
        extra = {"preexec_fn": _die_with_parent} if sys.platform == "linux" else _HIDDEN
        nothing, begun = subprocess.DEVNULL, queue.Queue()

        def life():
            try:
                p = subprocess.Popen(command, env={**os.environ, "LLAMA_API_KEY": self._key}, stdin=nothing, stdout=nothing, stderr=nothing, **extra)
            except OSError as e:
                return begun.put(e)
            begun.put(p)
            p.wait()

        # Linux ends the helper together with the thread that started it. So that is a thread which stays.
        threading.Thread(target=life, name="questions", daemon=True).start()
        got = begun.get()
        if isinstance(got, OSError):
            raise RuntimeError(f"The program for questions about pictures cannot start. {got}")
        self._process, self._job = got, _with_us(got)

    def ask(self, picture, question=None, *, read=False) -> str:
        """Describes a picture, reads its text or answers a question. picture is as from OpenCV, blue first.

        Whether a way is free, what a traffic light shows or whether a car is coming is never asked: it says that nobody
        here can tell."""
        if question and not read:
            words, out = question.encode(), ctypes.create_string_buffer(300)
            if _native.cannot(words, len(words), out, len(out)) > 0:
                return out.value.decode()
        import cv2

        self.wake()
        side, tokens = (1024, 300) if read else (512, 80 if question else 110)
        prompt = READ if read else f"{question}\nAnswer in one short sentence. If the image does not show it, answer: I cannot see that." if question else DESCRIBE
        height, width = picture.shape[:2]
        if max(height, width) > side:
            f = side / max(height, width)
            picture = cv2.resize(picture, (max(1, round(width * f)), max(1, round(height * f))), interpolation=cv2.INTER_AREA)
        ok, jpeg = cv2.imencode(".jpg", picture, [cv2.IMWRITE_JPEG_QUALITY, 90])
        if not ok:
            raise RuntimeError("The picture cannot be used.")
        image = "data:image/jpeg;base64," + base64.b64encode(jpeg.tobytes()).decode()
        content = [{"type": "image_url", "image_url": {"url": image}}, {"type": "text", "text": prompt}]
        # Repeated lines are the typical way in which small models get stuck.
        body = dict(messages=[dict(role="user", content=content)], max_tokens=tokens, temperature=0, repeat_penalty=1.05, cache_prompt=True)
        status, answer = self._call("POST", "/v1/chat/completions", json.dumps(body))
        if status != 200:
            raise RuntimeError(f"The model for questions reports error {status}.")
        return json.loads(answer)["choices"][0]["message"]["content"].strip()

    def close(self):
        if self._process and self._process.poll() is None:
            self._process.kill()
            self._process.wait(5)
        self._process = None
