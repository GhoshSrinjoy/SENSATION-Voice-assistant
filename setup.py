"""Builds the engine and puts it into a wheel that works with every Python version of one system.

The voice assistant for the desktop is not built here, because it takes minutes and some gigabytes. Its sources come
along with those of the engine, and `sensation setup desktop` builds it for whoever wants it.

What was built somewhere else can be packed too: SENSATION_LIBRARY is the path of the engine, SENSATION_DESKTOP the path
of the voice assistant, and SENSATION_PLATFORM the name of the system, for example manylinux_2_28_aarch64."""

import json
import os
import platform
import shutil
import subprocess
import sys
from pathlib import Path

from setuptools import Distribution, setup
from setuptools.command.bdist_wheel import bdist_wheel
from setuptools.command.build_py import build_py


class Package(build_py):
    def run(self):
        super().run()
        folder = Path(self.build_lib) / "sensation"
        engine = os.environ.get("SENSATION_LIBRARY") or self.build_engine()
        for old in folder.glob("native.*"):
            old.unlink()
        shutil.copyfile(engine, folder / f"native{Path(engine).suffix}")
        for part in ("engine", "assistant"):  # the assistant needs the engine next to it
            shutil.rmtree(folder / part, ignore_errors=True)
            shutil.copytree(part, folder / part, ignore=shutil.ignore_patterns("target"))
        assistant = folder / "assistant"
        if program := os.environ.get("SENSATION_DESKTOP"):
            to = assistant / f"sensation-desktop{Path(program).suffix}"
            shutil.copyfile(program, to)
            to.chmod(0o755)

    def build_engine(self):
        if not shutil.which("cargo"):
            raise SystemExit("Building this package from source needs Rust 1.94 or newer: https://rustup.rs")
        if sys.platform == "darwin":
            os.environ.setdefault("MACOSX_DEPLOYMENT_TARGET", "11.0")
        command = ["cargo", "build", "--release", "--lib", "--locked", "--manifest-path", "engine/Cargo.toml", "--features", "import,location"]
        done = subprocess.run([*command, "--message-format=json-render-diagnostics"], stdout=subprocess.PIPE, encoding="utf-8")
        if done.returncode:
            raise SystemExit("The engine could not be built. The reason is above.")
        end = {"win32": ".dll", "darwin": ".dylib"}.get(sys.platform, ".so")
        return next(
            file
            for message in map(json.loads, done.stdout.splitlines())
            if message.get("reason") == "compiler-artifact" and message["target"]["name"] == "sensation_engine"
            for file in message["filenames"]
            if file.endswith(end)
        )


class Native(Distribution):
    def has_ext_modules(self):
        return True


class PlatformWheel(bdist_wheel):
    def get_tag(self):
        # The engine has a C interface, so it depends on the system and not on the version of Python.
        system = "macosx_11_0_" + platform.machine() if sys.platform == "darwin" else super().get_tag()[2]
        return "py3", "none", os.environ.get("SENSATION_PLATFORM") or system


setup(distclass=Native, cmdclass={"build_py": Package, "bdist_wheel": PlatformWheel})
