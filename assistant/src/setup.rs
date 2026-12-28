//! `sensation setup assistant`: fetches the models once. Afterwards everything works without the internet.
//!
//! The voice comes first. From then on the setup says out loud what it is doing. Every file is compared with
//! its published checksum before anything is unpacked. Downloading and unpacking is done by curl and tar,
//! which Windows 10, Windows 11 and every Linux already have.

use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

struct Load {
    url: &'static str,
    megabytes: u64,
    sha: &'static str,
    /// What to take out of the archive and what to call it. `*` takes everything. Without an entry the file is not an archive.
    take: &'static [(&'static str, &'static str)],
    /// Name of a file that is not an archive.
    to: &'static str,
}

struct Part {
    name: &'static str,
    spoken: &'static str,
    /// Exists when the part is complete.
    proof: &'static str,
    loads: &'static [Load],
}

const PARTS: [Part; 4] = [
    Part {
        name: "voice", spoken: "my voice", proof: "voice/tokens.txt",
        loads: &[
            Load { url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/lexicon-en-us.txt", megabytes: 6, sha: "8b67ae549a465eee78f92ecb74644ad90c3c58ce65f19c68baf85878a10ef73a", take: &[], to: "voice/list.txt" },
            Load {
                url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/vits-piper-en_US-kristin-medium-int8.tar.bz2", megabytes: 20,
                sha: "16289d7ee8e6b2311a0a0af6531a55f498f82499644a1bb6fddb991fe6fa950c", to: "",
                take: &[("en_US-kristin-medium.onnx", "voice/model.onnx"), ("MODEL_CARD", "voice/MODEL_CARD"), ("tokens.txt", "voice/tokens.txt")],
            },
        ],
    },
    Part {
        name: "ears", spoken: "my ears", proof: "quick/tokens.txt",
        loads: &[
            Load { url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/silero_vad.onnx", megabytes: 1, sha: "9e2449e1087496d8d4caba907f23e0bd3f78d91fa552479bb9c23ac09cbb1fd6", take: &[], to: "vad.onnx" },
            Load {
                url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/kws-models/sherpa-onnx-kws-zipformer-gigaspeech-3.3M-2024-01-01.tar.bz2", megabytes: 17,
                sha: "f170013b4716e41b62b9bfd809687c207cef798ef9bc6534d524e17af9b6561a", to: "",
                take: &[
                    ("encoder-epoch-12-avg-2-chunk-16-left-64.int8.onnx", "wake/encoder.onnx"), ("decoder-epoch-12-avg-2-chunk-16-left-64.onnx", "wake/decoder.onnx"),
                    ("joiner-epoch-12-avg-2-chunk-16-left-64.int8.onnx", "wake/joiner.onnx"), ("tokens.txt", "wake/tokens.txt"),
                ],
            },
            Load {
                url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-streaming-zipformer-en-kroko-2025-08-06.tar.bz2", megabytes: 55,
                sha: "c8676e5ff9ac2a85296e53ee0fd4d5fb1db6770e7a7647166eeafe349ade6834", to: "",
                take: &[("encoder.onnx", "quick/encoder.onnx"), ("decoder.onnx", "quick/decoder.onnx"), ("joiner.onnx", "quick/joiner.onnx"), ("tokens.txt", "quick/tokens.txt")],
            },
        ],
    },
    Part {
        name: "careful", spoken: "a second pair of ears for difficult sentences", proof: "careful/tokens.txt",
        loads: &[Load {
            url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-nemo-parakeet_tdt_transducer_110m-en-36000-int8.tar.bz2", megabytes: 103,
            sha: "f628312e9fdf8686374cb01a69425c41732529d540860311f16f37cbc32cfe9b", to: "",
            take: &[
                ("encoder.int8.onnx", "careful/encoder.int8.onnx"), ("decoder.int8.onnx", "careful/decoder.int8.onnx"), ("joiner.int8.onnx", "careful/joiner.int8.onnx"),
                ("tokens.txt", "careful/tokens.txt"),
            ],
        }],
    },
    Part {
        name: "eye", spoken: "my eyes, for pictures", proof: "eye/server/ready.txt",
        loads: &[
            Load { url: "https://huggingface.co/qvac/VisionPsy2-850M-GGUF/resolve/main/VisionPsy2-850M-q4_0.gguf", megabytes: 478, sha: "0bc4d4b1dcc7bf8e5a011eeee34cda4495dcce6915efb037fcc5a3cfb7178de6", take: &[], to: "eye/model.gguf" },
            Load { url: "https://huggingface.co/qvac/VisionPsy2-850M-GGUF/resolve/main/mmproj-VisionPsy2-850M-q8.gguf", megabytes: 108, sha: "fb80f1cd24bc14b359cc19e5507bcd27b002b52bf82efe9e2810fed435cbc5d8", take: &[], to: "eye/eyes.gguf" },
            SERVER,
        ],
    },
];

macro_rules! server {
    ($name:literal, $megabytes:literal, $sha:literal) => {
        Load { url: concat!("https://github.com/ggml-org/llama.cpp/releases/download/b13729/llama-b13729-bin-", $name), megabytes: $megabytes, sha: $sha, take: &[("*", "eye/server")], to: "" }
    };
}

/// The program that runs the picture model. The usual one computes on the processor, the other one on almost any graphics card.
#[cfg(all(windows, target_arch = "x86_64"))]
const SERVER: Load = server!("win-cpu-x64.zip", 26, "3b6294cce190079e62d8d331557991d0ce88108451f1d34b4b187679eb6e1f4a");
#[cfg(all(windows, target_arch = "x86_64"))]
const GRAPHICS: Load = server!("win-vulkan-x64.zip", 30, "7d44fb73f38344cdcf69d92e1617586d34074e32ac7ec53c9c27d924f772edb2");
#[cfg(all(windows, target_arch = "aarch64"))]
const SERVER: Load = server!("win-cpu-arm64.zip", 15, "6458c9d8e45d3ca20daaefdc8b240ae61b1de189b198e7fd6b67e09bf7e07b85");
#[cfg(all(windows, target_arch = "aarch64"))]
const GRAPHICS: Load = server!("win-vulkan-arm64.zip", 19, "63c55ce5bafda7e18fdd07991168b5c114a66fdd4645078dfb9a8711a0a7cda6");
#[cfg(all(unix, target_arch = "x86_64"))]
const SERVER: Load = server!("ubuntu-x64.tar.gz", 24, "13beb4f4e63e957da0488131eaf19358097f2870ecb690e42eac845575c65d9e");
#[cfg(all(unix, target_arch = "x86_64"))]
const GRAPHICS: Load = server!("ubuntu-vulkan-x64.tar.gz", 28, "5d42555c3cb8ca9094cde56b158dd30bad2e4f192a163d0b479c6bb621465817");
#[cfg(all(unix, target_arch = "aarch64"))]
const SERVER: Load = server!("ubuntu-arm64.tar.gz", 19, "9529997e39e36e0be8deb77e5bcb1c932148e1c433cbb5008878c7ed8258e5c8");
#[cfg(all(unix, target_arch = "aarch64"))]
const GRAPHICS: Load = server!("ubuntu-vulkan-arm64.tar.gz", 24, "796c65a757728d4cb2ba5192a54f9522e51262480ef24e01054374e3dbc4955b");

/// The tools of the system, not others of the same name that happen to be in the search path.
fn tool(name: &str) -> Command {
    let mut c = if cfg!(windows) {
        let root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| "C:\\Windows".into());
        Command::new(root.join("System32").join(format!("{name}.exe")))
    } else {
        Command::new(name)
    };
    c.stdin(Stdio::null());
    c
}

fn checksum(path: &Path) -> std::io::Result<String> {
    let (mut f, mut h, mut b) = (std::fs::File::open(path)?, Sha256::new(), vec![0; 1 << 20]);
    loop {
        match f.read(&mut b)? {
            0 => return Ok(h.finalize().iter().map(|x| format!("{x:02x}")).collect()),
            n => h.update(&b[..n]),
        }
    }
}

fn fetch(l: &Load, models: &Path, say: &mut dyn FnMut(&str)) -> Result<(), String> {
    let name = l.url.rsplit('/').next().unwrap();
    let file = models.join("loading").join(name);
    let e = |e: std::io::Error| format!("{}: {e}", file.display());
    std::fs::create_dir_all(file.parent().unwrap()).map_err(e)?;
    if !checksum(&file).is_ok_and(|c| c == l.sha) {
        // Continues an interrupted download where it stopped.
        let mut c = tool("curl").args(["-L", "--fail", "--silent", "--show-error", "--retry", "5", "--retry-delay", "2", "-C", "-", "-o"]).arg(&file).arg(l.url).spawn().map_err(|e| format!("curl does not start: {e}"))?;
        let mut told = 0;
        let ok = loop {
            if let Some(s) = c.try_wait().map_err(e)? {
                break s.success();
            }
            std::thread::sleep(std::time::Duration::from_millis(400));
            let part = std::fs::metadata(&file).map_or(0, |m| m.len() >> 20) * 100 / l.megabytes.max(1);
            if l.megabytes > 50 && part >= told + 25 && part < 100 {
                told = part / 25 * 25;
                say(&format!("{told} percent."));
            }
        };
        if !checksum(&file).is_ok_and(|c| c == l.sha) {
            // A complete but wrong file must not be continued next time.
            if ok {
                let _ = std::fs::remove_file(&file);
                return Err(format!("{name} is not the expected file. I deleted it. Please start the setup again."));
            }
            return Err(format!("{name} could not be loaded. Is the internet connection working? The setup continues where it stopped."));
        }
    }
    let put = |from: &Path, to: &str| {
        let to = models.join(to);
        std::fs::create_dir_all(to.parent().unwrap()).and_then(|_| std::fs::rename(from, &to)).map_err(|e| format!("{}: {e}", to.display()))
    };
    if l.take.is_empty() {
        return put(&file, l.to);
    }
    let dir = models.join("loading").join("open");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(e)?;
    let done = tool("tar").arg("-xf").arg(&file).arg("-C").arg(&dir).status();
    if !done.is_ok_and(|s| s.success()) {
        return Err(format!("{name} could not be unpacked."));
    }
    // Most archives have one folder around everything.
    let inside: Vec<PathBuf> = std::fs::read_dir(&dir).map_err(e)?.flatten().map(|f| f.path()).collect();
    let root = if inside.len() == 1 && inside[0].is_dir() { inside[0].clone() } else { dir.clone() };
    for (from, to) in l.take {
        if *from == "*" {
            let _ = std::fs::remove_dir_all(models.join(to));
            put(&root, to)?;
            std::fs::write(models.join(to).join("ready.txt"), name).map_err(e)?;
        } else {
            put(&root.join(from), to)?;
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_file(&file);
    Ok(())
}

pub fn complete(models: &Path) -> bool {
    PARTS.iter().all(|p| models.join(p.proof).exists())
}

pub fn has_voice(models: &Path) -> bool {
    models.join(PARTS[0].proof).exists()
}

/// Without names everything that is missing. "graphics" replaces the program for pictures by the one for graphics cards.
pub fn run(models: &Path, wanted: &[String], say: &mut dyn FnMut(&str)) -> Result<(), String> {
    if wanted.iter().any(|w| w == "graphics") {
        say("I am loading the program that shows pictures to me with the graphics card.");
        fetch(&GRAPHICS, models, say)?;
        say("Done.");
        return Ok(());
    }
    let missing: Vec<&Part> = PARTS.iter().filter(|p| if wanted.is_empty() { !models.join(p.proof).exists() } else { wanted.iter().any(|w| w == p.name) }).collect();
    let all: u64 = missing.iter().flat_map(|p| p.loads).map(|l| l.megabytes).sum();
    if missing.is_empty() {
        say("Everything is installed.");
        return Ok(());
    }
    say(&format!("I am loading {all} megabytes, only this once."));
    for p in missing {
        say(&format!("Loading {}.", p.spoken));
        for l in p.loads {
            fetch(l, models, say)?;
        }
    }
    let _ = std::fs::remove_dir_all(models.join("loading"));
    say("Everything is installed.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_download_has_a_checksum_and_a_place() {
        for l in PARTS.iter().flat_map(|p| p.loads).chain([&GRAPHICS]) {
            assert!(l.sha.len() == 64 && l.sha.bytes().all(|b| b.is_ascii_hexdigit()), "{}", l.url);
            assert!(l.url.starts_with("https://") && (l.take.is_empty() != l.to.is_empty()), "{}", l.url);
        }
        for p in &PARTS {
            let made: Vec<&str> = p.loads.iter().flat_map(|l| l.take.iter().map(|t| t.1).chain([l.to])).collect();
            assert!(made.iter().any(|m| !m.is_empty() && p.proof.starts_with(m)), "{}", p.name);
        }
    }

    #[test]
    fn checksum_of_a_known_text() {
        let f = std::env::temp_dir().join("sensation-checksum-test");
        std::fs::write(&f, "abc").unwrap();
        assert_eq!(checksum(&f).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let _ = std::fs::remove_file(&f);
    }
}
