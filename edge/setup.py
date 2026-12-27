"""Build the Rust library once and include it in a Python platform wheel."""

from pathlib import Path
import json
import shutil
import subprocess
import sys
from setuptools import setup
from setuptools.command.bdist_wheel import bdist_wheel
from setuptools.command.build_py import build_py


class NativeLibrary(build_py):
    def run(self):
        super().run()
        args = [
            "cargo",
            "build",
            "--release",
            "--lib",
            "--locked",
            "--offline",
            "--message-format=json-render-diagnostics",
        ]
        lines = subprocess.check_output(args, text=True, encoding="utf-8").splitlines()
        ext = (
            ".dll"
            if sys.platform == "win32"
            else ".dylib"
            if sys.platform == "darwin"
            else ".so"
        )
        library = next(
            Path(file)
            for msg in map(json.loads, lines)
            if msg.get("reason") == "compiler-artifact"
            and msg["target"]["name"] == "sensation_edge"
            for file in msg["filenames"]
            if file.endswith(ext)
        )
        shutil.copyfile(library, Path(self.build_lib) / "sensation" / ("native" + ext))


class PlatformWheel(bdist_wheel):
    def finalize_options(self):
        super().finalize_options()
        self.root_is_pure = False

    def get_tag(self):
        return "py3", "none", super().get_tag()[2]


setup(cmdclass={"build_py": NativeLibrary, "bdist_wheel": PlatformWheel})
