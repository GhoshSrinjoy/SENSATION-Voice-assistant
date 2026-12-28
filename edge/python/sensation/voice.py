"""Speaks with the voice of the system, so nothing has to be installed. A warning interrupts everything else."""

import base64
import shutil
import subprocess
import sys
import threading
import time

_WINDOWS = """
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Speech
$v = New-Object System.Speech.Synthesis.SpeechSynthesizer
try { $v.SelectVoiceByHints('NotSet', 'NotSet', 0, 'en-US') } catch {}
$file = 'FILE'
if ($file) { $v.SetOutputToWaveFile($file) }
[Console]::Out.WriteLine('ready')
while ($null -ne ($line = [Console]::In.ReadLine())) {
  $what, $text = $line -split ' ', 2
  switch ($what) {
    'say'   { $null = $v.SpeakAsync([Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($text))) }
    'stop'  { $v.SpeakAsyncCancelAll() }
    'rate'  { $v.Rate = [int]$text }
    'state' { [Console]::Out.WriteLine($v.State) }
  }
}
$v.Dispose()
"""


class _Windows:
    """One helper process stays open, because starting it for every sentence would take half a second."""

    def __init__(self, rate, file=""):
        script = _WINDOWS.replace("FILE", str(file).replace("'", "''"))
        code = base64.b64encode(script.encode("utf-16-le")).decode()
        self._p = subprocess.Popen(
            [r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe", "-NoProfile", "-NonInteractive", "-EncodedCommand", code],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            creationflags=0x08000000,
            text=True,
        )
        if self._p.stdout.readline().strip() != "ready":
            raise OSError("Windows has no voice for me.")
        self._send(f"rate {max(-10, min(10, rate))}")

    def _send(self, line):
        self._p.stdin.write(line + "\n")
        self._p.stdin.flush()

    def say(self, text):
        self._send("say " + base64.b64encode(text.encode()).decode())

    def stop(self):
        self._send("stop")

    def busy(self):
        self._send("state")
        return self._p.stdout.readline().strip() == "Speaking"

    def close(self):
        try:
            self._p.stdin.close()
            self._p.wait(3)
        except (OSError, subprocess.TimeoutExpired):
            self._p.kill()


class _Command:
    """A program that speaks one sentence and ends."""

    def __init__(self, command):
        self._command, self._p = command, None

    def say(self, text):
        # The two dashes keep a sentence that starts with a dash from being an option.
        self._p = subprocess.Popen([*self._command, "--", text], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    def stop(self):
        if self._p and self._p.poll() is None:
            self._p.terminate()

    def busy(self):
        return self._p is not None and self._p.poll() is None

    def close(self):
        self.stop()


class _Silent:
    """For text output. A sentence takes as long as reading it aloud would, so the next one does not come too early."""

    def __init__(self):
        self._end = 0.0

    def say(self, text):
        self._end = time.monotonic() + 0.4 + len(text) / 16

    def stop(self):
        self._end = 0.0

    def busy(self):
        return time.monotonic() < self._end

    def close(self):
        pass


def system_voice(rate=2, file=""):
    """The voice of this system. rate goes from -10 to 10. OSError if there is none."""
    if sys.platform == "win32":
        return _Windows(rate, file)
    words = 175 + 20 * rate
    if sys.platform == "darwin":
        return _Command(["/usr/bin/say", "-r", str(words)])
    for name in ("espeak-ng", "espeak"):
        if path := shutil.which(name):
            return _Command([path, "-v", "en", "-s", str(words)])
    if path := shutil.which("spd-say"):
        return _Command([path, "--wait", "-l", "en", "-r", str(10 * rate)])
    raise OSError("I find no voice. On Debian, Ubuntu and Raspberry Pi: sudo apt install espeak-ng")


class Voice:
    """Decides what is spoken. Levels are 0 to 3 as in Scene, and answers to a question count as 2.

    A higher level interrupts a lower one. What has to wait is thrown away if it is not true any more when its turn comes."""

    def __init__(self, engine=None):
        self._engine = engine or _Silent()
        self._lock, self._wake = threading.RLock(), threading.Event()
        self._level, self._waiting, self._open = 0, None, True
        self._thread = threading.Thread(target=self._run, name="voice", daemon=True)
        self._thread.start()

    @property
    def speaking(self) -> int:
        """The level of the sentence that is being spoken or comes next, 0 for silence."""
        with self._lock:
            if not self._engine.busy():
                return 0
            return max(self._level, self._waiting[1] if self._waiting else 0)

    def say(self, text: str, level=1) -> bool:
        """Speaks now, or as soon as the current sentence is over. False if something more important is waiting already."""
        with self._lock:
            if not self._engine.busy():
                self._start(text, level)
            elif level > self._level:
                self._engine.stop()
                self._start(text, level)
            elif self._waiting is None or level >= self._waiting[1]:
                self._waiting = (text, level, time.monotonic())
                self._wake.set()
            else:
                return False
            return True

    def _start(self, text, level):
        self._engine.say(text)
        self._level = level

    def _run(self):
        while self._open:
            self._wake.wait()
            time.sleep(0.05)
            with self._lock:
                if self._waiting is None:
                    self._wake.clear()
                elif not self._engine.busy():
                    (text, level, since), self._waiting = self._waiting, None
                    if time.monotonic() - since < (6 if level >= 2 else 3):
                        self._start(text, level)

    def stop(self):
        """Silence. The next sentence is spoken again."""
        with self._lock:
            self._waiting = None
            self._engine.stop()

    def close(self):
        self._open = False
        self._wake.set()
        with self._lock:
            self._waiting = None
            self._engine.close()
