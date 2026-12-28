"""Everything that the setup can load, with fixed versions, sizes and checksums. Nothing here is loaded by itself."""

from dataclasses import dataclass


@dataclass(frozen=True)
class File:
    url: str
    size: int
    sha256: str
    to: str  # place inside the data folder


@dataclass(frozen=True)
class Detector:
    name: str
    labels: str
    file: File
    # Mean average precision at an overlap of 0.5 for people, vehicles, traffic lights, stop signs and hydrants on
    # 1,704 street pictures of Open Images with boxes drawn by people, for every input size that is worth using.
    quality: dict[int, float]
    source: str


def _detector(repository, revision, size, sha256, name):
    url = f"https://huggingface.co/onnx-community/{repository}/resolve/{revision}/onnx/model.onnx"
    return File(url, size, sha256, f"models/detect/{name}.onnx")


# D-FINE by Peng and others, Apache License 2.0.
DETECTORS = {
    d.name: d
    for d in (
        Detector(
            "medium",
            "objects365",
            _detector(
                "dfine_m_obj365-ONNX",
                "f78e69849ffb6dfacbc648b61a11b3af83a06204",
                79212285,
                "2fb7d73e2df5be2b1032381d191d6d26d1bca44b23d3eb79af1cbd9e3b19356c",
                "medium",
            ),
            {640: 87.8},
            "https://huggingface.co/ustc-community/dfine_m_obj365",
        ),
        Detector(
            "small",
            "objects365",
            _detector(
                "dfine_s_obj365-ONNX",
                "a61e4cdfe4f9d3188a305d91e37dbf38688ffbb8",
                42123225,
                "372feaa33ac6ba67d7df8589628f6abc395b3c6981c4edc70dfcfe2949751120",
                "small",
            ),
            {512: 85.8, 416: 84.4},  # 640 pixels need twice the time for 86.0
            "https://huggingface.co/ustc-community/dfine_s_obj365",
        ),
        Detector(
            "nano",
            "coco",
            _detector(
                "dfine-nano-coco-ONNX",
                "89df95b0e8575ff9879f13351bafe69bbe8e6823",
                15434994,
                "f7febe9695cd6f71120abbeb0642d3d6b6c6bcc36f0ba1d79b66d302b5860814",
                "nano",
            ),
            {640: 80.3, 512: 77.8, 416: 72.3},
            "https://huggingface.co/ustc-community/dfine-nano-coco",
        ),
    )
}

# Depth Anything V2 Small by Yang and others, trained for metres outdoors, Apache License 2.0. This is the original file
# with its weights. It is never opened as a Python object: distance.onnx in this package says how to calculate and at
# which byte of this file every number lies.
DISTANCES = File(
    "https://huggingface.co/depth-anything/Depth-Anything-V2-Metric-VKITTI-Small/resolve/"
    "c725b8589bdf6ab04072cab74c0467830db80d6d/depth_anything_v2_metric_vkitti_vits.pth",
    99221808,
    "9203e538d35255c90dda4b7fedb47ff33fe725497bcca3b1e53b3a65ee63f0cb",
    "models/distance/depth_anything_v2_metric_vkitti_vits.pth",
)

_EYE = "https://huggingface.co/qvac/VisionPsy2-850M-GGUF/resolve/b5bc085688ccfa7000829ebfdc23dee970940b05/"
_SERVER = "https://github.com/ggml-org/llama.cpp/releases/download/b13729/llama-b13729-bin-"

# Answers questions about a picture. Apache License 2.0. The desktop program uses the same files in the same place.
EYE = (
    File(
        _EYE + "VisionPsy2-850M-q4_0.gguf",
        501452768,
        "0bc4d4b1dcc7bf8e5a011eeee34cda4495dcce6915efb037fcc5a3cfb7178de6",
        "models/eye/model.gguf",
    ),
    File(
        _EYE + "mmproj-VisionPsy2-850M-q8.gguf",
        113564288,
        "fb80f1cd24bc14b359cc19e5507bcd27b002b52bf82efe9e2810fed435cbc5d8",
        "models/eye/eyes.gguf",
    ),
)
# The program that runs it (MIT License), for the processor and for graphics.
SERVER = {
    key: File(_SERVER + name, size, sha256, "models/eye/server")
    for key, (name, size, sha256) in {
        ("Windows", "x86_64", "cpu"): (
            "win-cpu-x64.zip",
            27791543,
            "3b6294cce190079e62d8d331557991d0ce88108451f1d34b4b187679eb6e1f4a",
        ),
        ("Windows", "x86_64", "graphics"): (
            "win-vulkan-x64.zip",
            31196067,
            "7d44fb73f38344cdcf69d92e1617586d34074e32ac7ec53c9c27d924f772edb2",
        ),
        ("Windows", "arm64", "cpu"): (
            "win-cpu-arm64.zip",
            15610397,
            "6458c9d8e45d3ca20daaefdc8b240ae61b1de189b198e7fd6b67e09bf7e07b85",
        ),
        ("Windows", "arm64", "graphics"): (
            "win-vulkan-arm64.zip",
            20379855,
            "63c55ce5bafda7e18fdd07991168b5c114a66fdd4645078dfb9a8711a0a7cda6",
        ),
        ("Linux", "x86_64", "cpu"): (
            "ubuntu-x64.tar.gz",
            24831894,
            "13beb4f4e63e957da0488131eaf19358097f2870ecb690e42eac845575c65d9e",
        ),
        ("Linux", "x86_64", "graphics"): (
            "ubuntu-vulkan-x64.tar.gz",
            29531390,
            "5d42555c3cb8ca9094cde56b158dd30bad2e4f192a163d0b479c6bb621465817",
        ),
        ("Linux", "arm64", "cpu"): (
            "ubuntu-arm64.tar.gz",
            20266499,
            "9529997e39e36e0be8deb77e5bcb1c932148e1c433cbb5008878c7ed8258e5c8",
        ),
        ("Linux", "arm64", "graphics"): (
            "ubuntu-vulkan-arm64.tar.gz",
            24961736,
            "796c65a757728d4cb2ba5192a54f9522e51262480ef24e01054374e3dbc4955b",
        ),
        ("macOS", "arm64", "graphics"): (
            "macos-arm64.tar.gz",
            17924220,
            "3b8458cfc42f940fd9d13c442674900f20f5c143701e153ab706698689225bbf",
        ),
    }.items()
}
