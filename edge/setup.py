"""Builds the Rust library and puts it into a wheel that works with every Python version of one system.

A library that was built for another system can be packed too: SENSATION_LIBRARY is its path and SENSATION_PLATFORM the
name of the system, for example manylinux_2_28_aarch64."""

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


class NativeLibrary(build_py):
    def run(self):
        super().run()
        library = os.environ.get("SENSATION_LIBRARY") or self.build_library()
        folder = Path(self.build_lib) / "sensation"
        for old in folder.glob("native.*"):
            old.unlink()
        shutil.copyfile(library, folder / f"native{Path(library).suffix}")

    def build_library(self):
        if not shutil.which("cargo"):
            raise SystemExit("Building this package from source needs Rust 1.94 or newer: https://rustup.rs")
        if sys.platform == "darwin":
            os.environ.setdefault("MACOSX_DEPLOYMENT_TARGET", "11.0")
        command = ["cargo", "build", "--release", "--lib", "--locked", "--features", "import,location"]
        done = subprocess.run([*command, "--message-format=json-render-diagnostics"], stdout=subprocess.PIPE, encoding="utf-8")
        if done.returncode:
            raise SystemExit("The Rust part could not be built. The reason is above.")
        end = {"win32": ".dll", "darwin": ".dylib"}.get(sys.platform, ".so")
        return next(
            file
            for message in map(json.loads, done.stdout.splitlines())
            if message.get("reason") == "compiler-artifact" and message["target"]["name"] == "sensation_edge"
            for file in message["filenames"]
            if file.endswith(end)
        )


class Native(Distribution):
    def has_ext_modules(self):
        return True


class PlatformWheel(bdist_wheel):
    def get_tag(self):
        # The library has a C interface, so it depends on the system and not on the version of Python.
        system = "macosx_11_0_" + platform.machine() if sys.platform == "darwin" else super().get_tag()[2]
        return "py3", "none", os.environ.get("SENSATION_PLATFORM") or system


setup(distclass=Native, cmdclass={"build_py": NativeLibrary, "bdist_wheel": PlatformWheel})
