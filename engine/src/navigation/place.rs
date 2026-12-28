//! Where are we? Positions come from a GPS receiver, from a phone in the same network, from gpsd, from the
//! location service of Windows or from a recorded track. They are used here and sent nowhere.

use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::net::{TcpStream, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
#[repr(C)]
pub struct Fix {
    pub lat: f64,
    pub lon: f64,
    /// Metres that the position may be wrong.
    pub accuracy: f32,
    /// Seconds, counted from any moment.
    pub time: f64,
}

/// Puts the sentences of a GPS receiver (NMEA 0183) together.
#[derive(Default)]
pub struct Nmea {
    accuracy: Option<f32>,
}

fn angle(text: &str, side: &str) -> Option<f64> {
    // 5304.1234 means 53 degrees and 4.1234 minutes.
    let dot = text.find('.').unwrap_or(text.len());
    let (degrees, minutes) = text.split_at(dot.checked_sub(2)?);
    let v = degrees.parse::<f64>().ok()? + minutes.parse::<f64>().ok()? / 60.0;
    Some(if side == "S" || side == "W" { -v } else { v })
}

impl Nmea {
    pub fn line(&mut self, line: &str) -> Option<Fix> {
        let body = line.trim().strip_prefix('$')?;
        let (body, sum) = body.split_once('*')?;
        if u8::from_str_radix(sum.get(..2)?, 16).ok()? != body.bytes().fold(0, |a, b| a ^ b) {
            return None; // damaged on the way
        }
        let f: Vec<&str> = body.split(',').collect();
        match f[0].get(2..)? {
            "GGA" => {
                // The dilution of precision times the usual error of a good receiver.
                self.accuracy = f.get(8).and_then(|h| h.parse::<f32>().ok()).map(|h| (h * 5.0).max(3.0));
                None
            }
            "RMC" if f.get(2) == Some(&"A") => {
                let t = f[1];
                let n = |r: std::ops::Range<usize>| t.get(r).and_then(|x| x.parse::<f64>().ok());
                let time = n(0..2)? * 3600.0 + n(2..4)? * 60.0 + t.get(4..)?.parse::<f64>().ok()?;
                Some(Fix { lat: angle(f.get(3)?, f.get(4)?)?, lon: angle(f.get(5)?, f.get(6)?)?, accuracy: self.accuracy.unwrap_or(10.0), time })
            }
            _ => None,
        }
    }
}

/// The points of a recorded track (GPX).
pub fn gpx(text: &str) -> Vec<Fix> {
    text.split("<trkpt").skip(1).filter_map(|p| {
        let p = p.split("</trkpt>").next()?;
        let attribute = |name: &str| {
            let rest = &p[p.find(&format!("{name}="))? + name.len() + 1..];
            rest[1..].split(rest.chars().next()?).next()?.parse::<f64>().ok()
        };
        let tag = |name: &str| p.split(&format!("<{name}>")).nth(1)?.split('<').next().map(str::trim);
        let time = crate::navigation::clock::seconds(tag("time")?)?;
        Some(Fix { lat: attribute("lat")?, lon: attribute("lon")?, accuracy: tag("hdop").and_then(|h| h.parse::<f32>().ok()).map_or(8.0, |h| (h * 5.0).max(3.0)), time })
    }).collect()
}

/// Reads positions on a thread of its own, about one per second, and starts again after an interruption.
/// Dropping it ends the thread as soon as the source answers or runs into its time limit.
pub struct Receiver {
    news: mpsc::Receiver<Result<Fix, String>>,
    go: Arc<AtomicBool>,
}

/// Where the thread puts what it reads, and whether somebody still wants it.
struct Out {
    news: mpsc::Sender<Result<Fix, String>>,
    go: Arc<AtomicBool>,
}

impl Out {
    fn wanted(&self) -> bool {
        self.go.load(Ordering::Relaxed)
    }
    fn send(&self, x: Result<Fix, String>) {
        let _ = self.news.send(x);
    }
}

impl Drop for Receiver {
    fn drop(&mut self) {
        self.go.store(false, Ordering::Relaxed);
    }
}

impl Receiver {
    /// `source`: `com3`, `/dev/ttyACM0`, `gpsd`, `gpsd:192.168.1.20`, `tcp:192.168.1.5:11123`, `udp:10110`, `windows` or `auto`.
    pub fn open(source: &str) -> std::io::Result<Receiver> {
        let (tell, news) = mpsc::channel();
        let go = Arc::new(AtomicBool::new(true));
        let out = Out { news: tell, go: go.clone() };
        let source = source.to_string();
        std::thread::Builder::new().name("place".into()).spawn(move || {
            let mut told = String::new();
            while out.wanted() {
                // The same problem is reported once, not every three seconds.
                if let Err(e) = read(&source, &out)
                    && e != told
                {
                    told = e.clone();
                    out.send(Err(e));
                }
                for _ in 0..30 {
                    if out.wanted() {
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
            }
        })?;
        Ok(Receiver { news, go })
    }

    /// The newest position. What came before it is thrown away, because only the present counts. A problem stays in line.
    pub fn next(&self, wait: Duration) -> Option<Result<Fix, String>> {
        let mut last = self.news.recv_timeout(wait).ok()?;
        while last.is_ok()
            && let Ok(newer) = self.news.try_recv()
        {
            last = newer;
        }
        Some(last)
    }
}

fn read(source: &str, out: &Out) -> Result<(), String> {
    let (kind, rest) = source.split_once(':').unwrap_or((source, ""));
    let mut nmea = Nmea::default();
    let mut lines = |r: &mut dyn BufRead| {
        let (mut b, mut silent) = (vec![], 0);
        while out.wanted() {
            match r.read_until(b'\n', &mut b) {
                Ok(0) => break,
                Ok(_) => {}
                // The time limit is only there to look whether somebody still listens. The start of a line stays in `b`.
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) && silent < 10 => {
                    silent += 1;
                    continue;
                }
                Err(_) => break,
            }
            silent = 0;
            if let Some(f) = nmea.line(&String::from_utf8_lossy(&b)) {
                out.send(Ok(f));
            }
            b.clear();
        }
    };
    match kind {
        "auto" if cfg!(windows) => read("windows", out),
        "auto" => {
            if TcpStream::connect("127.0.0.1:2947").is_ok() {
                return read("gpsd", out);
            }
            let device = std::fs::read_dir("/dev").ok().into_iter().flatten().flatten().map(|f| f.path().to_string_lossy().into_owned()).find(|p| p.starts_with("/dev/ttyACM") || p.starts_with("/dev/ttyUSB"));
            read(&device.ok_or("I find no GPS receiver.")?, out)
        }
        "gpsd" | "tcp" => {
            let to = match (kind, rest) { ("gpsd", "") => "127.0.0.1:2947".into(), ("gpsd", h) if !h.contains(':') => format!("{h}:2947"), (_, h) => h.to_string() };
            let mut s = TcpStream::connect(&to).map_err(|_| format!("I cannot reach the GPS at {to}."))?;
            let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
            if kind == "gpsd" {
                let _ = s.write_all(b"?WATCH={\"enable\":true,\"nmea\":true};\n");
            }
            lines(&mut BufReader::new(s));
            Err("The connection to the GPS is interrupted.".into())
        }
        "udp" => {
            let s = UdpSocket::bind(("0.0.0.0", rest.parse().map_err(|_| "The port of the GPS must be a number.")?)).map_err(|e| format!("I cannot listen for the GPS: {e}"))?;
            let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
            let mut b = [0; 4096];
            while out.wanted() {
                match s.recv(&mut b) {
                    Ok(n) => lines(&mut &b[..n]),
                    Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                    Err(e) => return Err(format!("The connection to the GPS is interrupted: {e}")),
                }
            }
            Ok(())
        }
        "windows" => service(out),
        _ => {
            let (port, speed) = source.split_once('@').unwrap_or((source, "9600"));
            let path = if cfg!(windows) { format!("\\\\.\\{port}") } else { port.to_string() };
            // The system tools set the speed. Receivers with USB ignore it anyway.
            let _ = if cfg!(windows) { std::process::Command::new("mode.com").args([&format!("{port}:"), &format!("baud={speed}"), "parity=n", "data=8", "stop=1"]).output() } else { std::process::Command::new("stty").args(["-F", port, speed, "raw", "-echo"]).output() };
            let f = std::fs::File::open(&path).map_err(|_| format!("I cannot open the GPS receiver at {port}."))?;
            lines(&mut BufReader::new(f));
            Err("The GPS receiver is gone.".into())
        }
    }
}

#[cfg(not(all(windows, feature = "location")))]
fn service(_out: &Out) -> Result<(), String> {
    Err("The location service of Windows is not part of this build.".into())
}

/// The location service of Windows. Good outdoors with a built-in receiver, otherwise it only knows the block.
#[cfg(all(windows, feature = "location"))]
fn service(out: &Out) -> Result<(), String> {
    use windows::Devices::Geolocation::{Geolocator, PositionAccuracy};
    let e = |_| "Windows does not tell me the position. Please switch on location for desktop apps in the settings.".to_string();
    let g = Geolocator::new().map_err(e)?;
    g.SetDesiredAccuracy(PositionAccuracy::High).map_err(e)?;
    let start = std::time::Instant::now();
    while out.wanted() {
        let c = g.GetGeopositionAsync().and_then(|a| a.join()).and_then(|p| p.Coordinate()).map_err(e)?;
        let p = c.Point().and_then(|p| p.Position()).map_err(e)?;
        out.send(Ok(Fix { lat: p.Latitude, lon: p.Longitude, accuracy: c.Accuracy().unwrap_or(50.0) as f32, time: start.elapsed().as_secs_f64() }));
        std::thread::sleep(Duration::from_millis(900));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentences_of_a_receiver() {
        // Examples from the documentation of the format.
        let mut n = Nmea::default();
        assert_eq!(n.line("$GPGGA,123519,4807.038,N,01131.000,E,1,08,0.9,545.4,M,46.9,M,,*47"), None);
        let f = n.line("$GPRMC,123519,A,4807.038,N,01131.000,E,022.4,084.4,230394,003.1,W*6A").unwrap();
        assert!((f.lat - 48.1173).abs() < 1e-4 && (f.lon - 11.516667).abs() < 1e-4 && (f.accuracy - 4.5).abs() < 0.01, "{f:?}");
        assert_eq!(f.time, 12.0 * 3600.0 + 35.0 * 60.0 + 19.0);
        assert_eq!(n.line("$GPRMC,123519,A,4807.039,N,01131.000,E,022.4,084.4,230394,003.1,W*6A"), None, "wrong checksum");
        assert_eq!(n.line("$GPRMC,123519,V,4807.038,N,01131.000,E,022.4,084.4,230394,003.1,W*7D"), None, "no position yet");
    }

    #[test]
    fn a_receiver_in_the_network() {
        let phone = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let r = Receiver::open(&format!("tcp:{}", phone.local_addr().unwrap())).unwrap();
        let (mut s, _) = phone.accept().unwrap();
        // The line comes in two pieces, as it happens in a network.
        s.write_all(b"noise\r\n$GPRMC,123519,A,4807.038,N,0113").unwrap();
        assert_eq!(r.next(Duration::from_millis(50)), None);
        s.write_all(b"1.000,E,022.4,084.4,230394,003.1,W*6A\r\n").unwrap();
        let f = r.next(Duration::from_secs(5)).unwrap().unwrap();
        assert!((f.lat - 48.1173).abs() < 1e-4, "{f:?}");
        drop(s);
        assert_eq!(r.next(Duration::from_secs(5)), Some(Err("The connection to the GPS is interrupted.".into())));
        let r = Receiver::open("udp:nothing").unwrap();
        assert!(r.next(Duration::from_secs(5)).unwrap().is_err());
    }

    #[test]
    fn recorded_track() {
        let t = "<gpx><trkseg><trkpt lat=\"53.1\" lon=\"8.8\"><ele>3</ele><time>2020-01-01T10:00:00Z</time></trkpt><trkpt lon='8.9' lat='53.2'><time>2020-01-01T10:00:02.5Z</time></trkpt><trkpt lat=\"1\" lon=\"2\"/></trkseg></gpx>";
        let p = gpx(t);
        assert_eq!(p.len(), 2);
        assert_eq!((p[1].lat, p[1].lon, p[1].time - p[0].time), (53.2, 8.9, 2.5));
    }
}
