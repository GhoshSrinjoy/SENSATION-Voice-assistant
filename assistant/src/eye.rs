//! Looks at a picture, from the camera or from a file.
//!
//! The picture model runs as a program of its own on this computer (llama-server), reachable only from here.
//! If it crashes, listening and speaking go on. When it was not needed for a while its memory is free again.
//!
//! It answers questions about a picture. It is not a warning system: small models miss steps and cars.

use image::{DynamicImage, ImageEncoder, imageops::FilterType};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Longest side in pixels. More made no answer better in the tests, only slower.
const SIDE: u32 = 512;
/// Small print needs more pixels.
const READ_SIDE: u32 = 1024;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Quality {
    Good,
    Dark,
    Blurred,
}

pub struct Picture {
    full: DynamicImage,
    pub quality: Quality,
}

impl Picture {
    pub fn new(full: DynamicImage) -> Self {
        let quality = quality(&full);
        Picture { full, quality }
    }

    pub fn open(path: &Path) -> Result<Self, String> {
        use image::ImageDecoder;
        let e = |e: &dyn std::fmt::Display| format!("I cannot open the picture: {e}");
        let mut d = image::ImageReader::open(path).map_err(|x| e(&x))?.with_guessed_format().map_err(|x| e(&x))?.into_decoder().map_err(|x| e(&x))?;
        let turned = d.orientation().ok();
        let mut i = DynamicImage::from_decoder(d).map_err(|x| e(&x))?;
        if let Some(t) = turned {
            i.apply_orientation(t);
        }
        Ok(Self::new(i))
    }

    fn jpeg(&self, side: u32) -> Vec<u8> {
        let small = if self.full.width().max(self.full.height()) > side { self.full.resize(side, side, FilterType::Lanczos3) } else { self.full.clone() }.to_rgb8();
        let mut out = vec![];
        let _ = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90).write_image(&small, small.width(), small.height(), image::ExtendedColorType::Rgb8);
        out
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        self.full.to_rgb8().save(path).map_err(|e| format!("The photo could not be saved: {e}"))
    }
}

/// Too dark or completely blurred? The limits come from 864 photos taken by blind people. They only explain
/// afterwards why nothing was recognised. They never refuse a photo, because one in four blurred ones was fine.
fn quality(i: &DynamicImage) -> Quality {
    let g = i.resize(SIDE, SIDE, FilterType::Triangle).to_luma8();
    let (w, h) = (g.width() as usize, g.height() as usize);
    if w < 12 || h < 12 {
        return Quality::Blurred;
    }
    let p = g.as_raw();
    let mut count = [0usize; 256];
    p.iter().for_each(|v| count[*v as usize] += 1);
    let mut below = 0;
    let bright = (0..256).find(|v| { below += count[*v]; below * 100 >= p.len() * 95 }).unwrap_or(255);
    if bright < 40 {
        return Quality::Dark;
    }
    if sharpness_of(p, w, h) < 5.0 { Quality::Blurred } else { Quality::Good }
}

/// How sharp the sharpest part is.
pub fn sharpness(i: &DynamicImage) -> f32 {
    let g = i.resize(SIDE, SIDE, FilterType::Triangle).to_luma8();
    sharpness_of(g.as_raw(), g.width() as usize, g.height() as usize)
}

fn sharpness_of(p: &[u8], w: usize, h: usize) -> f32 {
    if w < 12 || h < 12 {
        return 0.0;
    }
    let at = |x: usize, y: usize| p[y * w + x] as f32;
    let mut sharpest = 0f32;
    for (row, column) in (0..16).map(|k| (k / 4, k % 4)) {
        let (mut sum, mut squares, mut n) = (0f32, 0f32, 0f32);
        for y in 1 + row * (h - 2) / 4..1 + (row + 1) * (h - 2) / 4 {
            for x in 1 + column * (w - 2) / 4..1 + (column + 1) * (w - 2) / 4 {
                let v = at(x - 1, y) + at(x + 1, y) + at(x, y - 1) + at(x, y + 1) - 4.0 * at(x, y);
                sum += v;
                squares += v * v;
                n += 1.0;
            }
        }
        sharpest = sharpest.max((squares / n - (sum / n).powi(2)).max(0.0).sqrt());
    }
    sharpest
}

pub enum Wish {
    Describe,
    Ask(String),
    Read,
}

struct Server {
    program: Child,
    port: u16,
    key: String,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.program.kill();
        let _ = self.program.wait();
    }
}

pub struct Eye {
    /// Folder with `model.gguf`, `eyes.gguf` and the folder `server`.
    folder: PathBuf,
    threads: i32,
    server: Option<Server>,
    used: Instant,
    pub last: Option<Picture>,
}

impl Eye {
    pub fn new(models: &Path, threads: i32) -> Self {
        Eye { folder: models.join("eye"), threads, server: None, used: Instant::now(), last: None }
    }

    pub fn installed(&self) -> bool {
        self.folder.join("model.gguf").exists() && self.exe().exists()
    }

    fn exe(&self) -> PathBuf {
        self.folder.join("server").join(if cfg!(windows) { "llama-server.exe" } else { "llama-server" })
    }

    /// Frees the memory if nobody asked for a while.
    pub fn rest(&mut self, after: Duration) {
        if self.server.is_some() && self.used.elapsed() > after {
            self.server = None;
        }
    }

    /// Starts the picture model unless it is running. Takes a few seconds the first time.
    pub fn wake(&mut self) -> Result<(), String> {
        self.used = Instant::now();
        if let Some(s) = &mut self.server {
            if s.program.try_wait().is_ok_and(|x| x.is_none()) {
                return Ok(());
            }
            self.server = None;
        }
        if !self.installed() {
            return Err("The picture model is not installed. Run the setup with: sensation setup desktop.".into());
        }
        // A free port and a key, so that no other program on this computer can use it.
        let port = TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map_err(|e| format!("No free port: {e}"))?.port();
        let random = || std::hash::BuildHasher::hash_one(&std::hash::RandomState::new(), port);
        let key = format!("{:016x}{:016x}", random(), random());
        let threads = self.threads.to_string();
        let mut c = Command::new(self.exe());
        c.arg("-m").arg(self.folder.join("model.gguf")).arg("--mmproj").arg(self.folder.join("eyes.gguf"));
        c.args(["-c", "4096", "-np", "1", "--host", "127.0.0.1", "--port", &port.to_string(), "--jinja", "--no-webui", "-cram", "0", "--reasoning-budget", "0"]);
        c.args(["-t", &threads, "-tb", &threads, "-ngl", "99"]).env("LLAMA_API_KEY", &key);
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        let program = crate::act::start_helper(&mut c).map_err(|e| format!("The picture model does not start: {e}"))?;
        let mut s = Server { program, port, key };
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(60) {
            if s.program.try_wait().is_ok_and(|x| x.is_some()) {
                return Err("The picture model stopped right after the start. Maybe there is not enough free memory.".into());
            }
            if s.call("GET", "/health", "", &mut |_| {}).is_ok_and(|code| code == 200) {
                self.server = Some(s);
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(60));
        }
        Err("The picture model takes too long to start.".into())
    }

    /// Asks about the picture in `last`. The answer comes piece by piece, so that it can be spoken while it grows.
    /// Whether a way is free, what a traffic light shows or whether a car is coming is never asked.
    pub fn ask(&mut self, wish: &Wish, piece: &mut dyn FnMut(&str)) -> Result<String, String> {
        if let Wish::Ask(q) = wish
            && let Some(why) = sensation_engine::language::safety::cannot(q)
        {
            piece(why);
            return Ok(why.into());
        }
        self.wake()?;
        let picture = self.last.as_ref().ok_or("There is no picture yet.")?;
        let (prompt, side, tokens) = match wish {
            Wish::Describe => ("Describe what is in front of the camera for a blind person in two short sentences. Name the most important things and where they are. Do not guess.".to_string(), SIDE, 110),
            Wish::Read => ("Read out all text in this image exactly as it is written, line by line. If there is no readable text, answer only: no text.".to_string(), READ_SIDE, 300),
            Wish::Ask(q) => (format!("{q}\nAnswer in one short sentence. If the image does not show it, answer: I cannot see that."), SIDE, 80),
        };
        let image = format!("data:image/jpeg;base64,{}", base64(&picture.jpeg(side)));
        let body = json!({
            "messages": [{"role": "user", "content": [{"type": "image_url", "image_url": {"url": image}}, {"type": "text", "text": prompt}]}],
            // Repeated lines are the typical way in which small models get stuck.
            "max_tokens": tokens, "temperature": 0, "repeat_penalty": 1.05, "stream": true, "cache_prompt": true,
        }).to_string();
        let mut answer = String::new();
        let mut line = String::new();
        let mut take = |text: &str| {
            line.push_str(text);
            while let Some(end) = line.find('\n') {
                let l: String = line.drain(..=end).collect();
                let Some(v) = l.trim().strip_prefix("data: ").and_then(|d| serde_json::from_str::<Value>(d).ok()) else { continue };
                if let Some(t) = v["choices"][0]["delta"]["content"].as_str() {
                    answer.push_str(t);
                    piece(t);
                }
            }
        };
        let code = self.server.as_ref().unwrap().call("POST", "/v1/chat/completions", &body, &mut take).map_err(|e| format!("The picture model does not answer: {e}"));
        self.used = Instant::now();
        match code? {
            200 => Ok(answer.trim().to_string()),
            c => Err(format!("The picture model reports error {c}.")),
        }
    }
}

impl Server {
    /// A small HTTP call to this computer. `take` gets the text of the answer as it arrives.
    fn call(&self, how: &str, path: &str, body: &str, take: &mut dyn FnMut(&str)) -> std::io::Result<u16> {
        let mut s = TcpStream::connect(("127.0.0.1", self.port))?;
        s.set_read_timeout(Some(Duration::from_secs(120)))?;
        s.set_nodelay(true)?;
        write!(s, "{how} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", self.key, body.len())?;
        s.write_all(body.as_bytes())?;
        let mut r = BufReader::new(s);
        let mut line = String::new();
        r.read_line(&mut line)?;
        let code = line.split(' ').nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
        let mut chunked = false;
        loop {
            line.clear();
            if r.read_line(&mut line)? == 0 || line.trim().is_empty() {
                break;
            }
            chunked |= line.to_ascii_lowercase().starts_with("transfer-encoding") && line.contains("chunked");
        }
        // A letter can be split between two pieces, so only complete ones are passed on.
        let mut rest: Vec<u8> = vec![];
        let mut pass = |b: &[u8]| {
            rest.extend(b);
            let good = match std::str::from_utf8(&rest) { Ok(_) => rest.len(), Err(e) => e.valid_up_to() };
            let done: Vec<u8> = rest.drain(..good).collect();
            take(std::str::from_utf8(&done).unwrap_or(""));
        };
        if !chunked {
            let mut all = vec![];
            r.read_to_end(&mut all)?;
            pass(&all);
            return Ok(code);
        }
        loop {
            line.clear();
            r.read_line(&mut line)?;
            let n = usize::from_str_radix(line.trim(), 16).unwrap_or(0);
            if n == 0 {
                return Ok(code);
            }
            let mut b = vec![0; n + 2]; // with the line end behind it
            r.read_exact(&mut b)?;
            pass(&b[..n]);
        }
    }
}

fn base64(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(b.len() * 4 / 3 + 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { A[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn some_questions_are_never_asked() {
        let mut eye = Eye::new(std::path::Path::new("nowhere"), 1);
        for q in ["Is the light green?", "Can I cross now?", "Is a car coming?"] {
            let mut heard = String::new();
            let answer = eye.ask(&Wish::Ask(q.into()), &mut |t| heard.push_str(t)).unwrap();
            assert!(answer.starts_with("I cannot tell") && answer == heard, "{q}");
        }
        assert!(eye.ask(&Wish::Ask("What color is the car?".into()), &mut |_| {}).unwrap_err().contains("not installed"));
    }

    #[test]
    fn base64_is_right() {
        assert_eq!([&b""[..], b"f", b"fo", b"foo", b"foobar"].map(base64), ["", "Zg==", "Zm8=", "Zm9v", "Zm9vYmFy"]);
    }

    #[test]
    fn dark_and_blurred() {
        let make = |f: fn(u32, u32) -> u8| DynamicImage::ImageLuma8(image::GrayImage::from_fn(640, 480, |x, y| image::Luma([f(x, y)])));
        assert_eq!(quality(&make(|x, _| (x % 30) as u8)), Quality::Dark);
        assert_eq!(quality(&make(|x, y| ((x + y) / 5) as u8)), Quality::Blurred);
        assert_eq!(quality(&make(|x, y| if (x / 40 + y / 40) % 2 == 0 { 30 } else { 220 })), Quality::Good);
    }
}
