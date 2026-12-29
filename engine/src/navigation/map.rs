//! An offline map made for people who walk without seeing: streets, crossings, traffic lights, steps, bollards,
//! rails, stops, shops and house numbers from OpenStreetMap.
//!
//! A region is loaded once and turned into one file of small tiles. While walking only the nine tiles around
//! the position are in memory. Nobody outside learns where the user is.

#[cfg(feature = "import")]
use osmpbf::{Element, ElementReader};
use std::collections::HashMap;
#[cfg(any(feature = "import", test))]
use std::io::Write;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;

const MAGIC: &[u8; 8] = b"SENSMAP1";
/// Tiles per degree. A tile is about 550 metres high.
const ROWS: f64 = 200.0;
const COLUMNS: f64 = 100.0;

#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(u8)]
pub enum Kind {
    Crossing,
    Rails,
    Stop,
    Bollard,
    Gate,
    /// Barriers that force a zigzag, blocks, chains, turnstiles.
    Obstacle,
    Lift,
    Junction,
    Works,
    Place,
    House,
}

const KINDS: [Kind; 11] = [Kind::Crossing, Kind::Rails, Kind::Stop, Kind::Bollard, Kind::Gate, Kind::Obstacle, Kind::Lift, Kind::Junction, Kind::Works, Kind::Place, Kind::House];

pub const LIGHTS: u16 = 1;
pub const SOUND: u16 = 2;
pub const NO_SOUND: u16 = 4;
pub const PAVING: u16 = 8;
pub const NO_PAVING: u16 = 16;
pub const ISLAND: u16 = 32;
pub const ZEBRA: u16 = 64;
pub const RAIL_LEFT_OR_RIGHT: u16 = 128;
pub const NO_HANDRAIL: u16 = 256;
pub const MOVING: u16 = 512;
/// Upwards in the direction in which the line is stored.
pub const UP: u16 = 1024;
pub const DOWN: u16 = 2048;
/// Known to have no traffic light. Without this flag and without LIGHTS nobody has noted it.
pub const NO_LIGHTS: u16 = 4096;
/// The crossing leads only over a cycle path.
pub const CYCLE: u16 = 8192;
/// Driveways, parking areas and field tracks.
pub const MINOR: u16 = 16384;
/// The building of this place has an entrance on the map, and the point is there.
pub const ENTRANCE: u16 = 32768;

// These are for roads, paths and steps only, and share their bits with the ones for points above.
/// Nobody may walk here.
pub const CLOSED: u16 = 1;
/// A road with much traffic.
pub const BUSY: u16 = 2;
/// There is a pavement at the side of the road.
pub const PAVEMENT: u16 = 4;
/// Known to have no pavement.
pub const NO_PAVEMENT: u16 = 32;
/// The pavement is a way of its own on the map.
pub const BESIDE: u16 = 64;

/// Something at one point.
#[derive(Debug, Clone, PartialEq)]
pub struct Spot {
    pub kind: Kind,
    pub at: (i32, i32),
    /// Direction of the road or the rails that are crossed, in degrees from 0 to 179.
    pub road: Option<u8>,
    pub flags: u16,
    /// Name of the place or stop, the road that is crossed, or the street of a house. All streets of a junction, separated by |.
    pub name: String,
    /// House number, or what kind of place it is. For the streets of a junction the directions in which they leave.
    pub more: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(u8)]
pub enum Way {
    Road,
    Path,
    Steps,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub way: Way,
    pub flags: u16,
    /// Number of steps, 0 if unknown.
    pub steps: u8,
    pub name: String,
    pub points: Vec<(i32, i32)>,
}

/// A part of a town, a town or a state with its borders, or only the middle of a place that has none on the map.
#[derive(Debug, Clone, PartialEq)]
pub struct Area {
    /// As in OpenStreetMap: 4 is a state, 6 a county, 8 a town, and 9 to 11 are its parts.
    pub level: u8,
    /// How many hundred metres around its middle people call by this name. 0 if the borders are known.
    pub reach: u8,
    pub name: String,
    /// Closed lines, and what is inside of an odd number of them belongs to the area. Or one line with only the middle.
    pub rings: Vec<Vec<(i32, i32)>>,
}

impl Area {
    fn has(&self, p: (i32, i32)) -> bool {
        let mut inside = false;
        for r in self.rings.iter().filter(|r| r.len() > 2) {
            let mut a = r[r.len() - 1];
            for &b in r {
                if (a.0 > p.0) != (b.0 > p.0) && (p.1 as f64) < a.1 as f64 + (b.1 as f64 - a.1 as f64) * (p.0 as f64 - a.0 as f64) / (b.0 as f64 - a.0 as f64) {
                    inside = !inside;
                }
                a = b;
            }
        }
        inside
    }
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Tile {
    pub lines: Vec<Line>,
    pub spots: Vec<Spot>,
}

/// Degrees as they are stored.
pub fn fixed(lat: f64, lon: f64) -> (i32, i32) {
    ((lat * 1e7).round() as i32, (lon * 1e7).round() as i32)
}

fn tile_of(p: (i32, i32)) -> (i32, i32) {
    ((p.0 as f64 / 1e7 * ROWS).floor() as i32, (p.1 as f64 / 1e7 * COLUMNS).floor() as i32)
}

// ---- the file ----

#[cfg(any(feature = "import", test))]
fn put(out: &mut Vec<u8>, mut n: u64) {
    while n >= 128 {
        out.push(n as u8 | 128);
        n >>= 7;
    }
    out.push(n as u8);
}

#[cfg(any(feature = "import", test))]
fn put_signed(out: &mut Vec<u8>, n: i64) {
    put(out, ((n << 1) ^ (n >> 63)) as u64);
}

#[cfg(any(feature = "import", test))]
fn put_text(out: &mut Vec<u8>, s: &str) {
    put(out, s.len() as u64);
    out.extend(s.as_bytes());
}

/// Every point as the way from the one before.
#[cfg(any(feature = "import", test))]
fn put_points(out: &mut Vec<u8>, points: &[(i32, i32)]) {
    put(out, points.len() as u64);
    let mut last = (0, 0);
    for p in points {
        put_signed(out, p.0 as i64 - last.0 as i64);
        put_signed(out, p.1 as i64 - last.1 as i64);
        last = *p;
    }
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    /// How many entries follow. A damaged file cannot announce more than it has bytes left.
    fn count(&mut self) -> usize {
        self.number().min(self.0.len() as u64) as usize
    }
    fn number(&mut self) -> u64 {
        let (mut n, mut shift) = (0u64, 0);
        while let Some((b, rest)) = self.0.split_first() {
            self.0 = rest;
            n |= ((b & 127) as u64) << shift;
            shift += 7;
            if b & 128 == 0 || shift > 63 {
                break;
            }
        }
        n
    }
    fn signed(&mut self) -> i64 {
        let n = self.number();
        (n >> 1) as i64 ^ -((n & 1) as i64)
    }
    fn text(&mut self) -> String {
        let n = (self.number() as usize).min(self.0.len());
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        String::from_utf8_lossy(a).into_owned()
    }
}

impl Tile {
    #[cfg(any(feature = "import", test))]
    fn write(&self) -> Vec<u8> {
        let mut o = vec![];
        put(&mut o, self.lines.len() as u64);
        for l in &self.lines {
            o.extend([l.way as u8, l.steps]);
            put(&mut o, l.flags as u64);
            put_text(&mut o, &l.name);
            put_points(&mut o, &l.points);
        }
        put(&mut o, self.spots.len() as u64);
        for s in &self.spots {
            o.extend([s.kind as u8, s.road.unwrap_or(255)]);
            put(&mut o, s.flags as u64);
            put_signed(&mut o, s.at.0 as i64);
            put_signed(&mut o, s.at.1 as i64);
            put_text(&mut o, &s.name);
            put_text(&mut o, &s.more);
        }
        o
    }

    fn read(b: &[u8]) -> Tile {
        let mut r = Reader(b);
        let mut t = Tile::default();
        for _ in 0..r.count() {
            let (way, steps) = (r.number_byte(), r.number_byte());
            let (flags, name) = (r.number() as u16, r.text());
            t.lines.push(Line { way: [Way::Road, Way::Path, Way::Steps][(way as usize).min(2)], steps, flags, name, points: r.points() });
        }
        for _ in 0..r.count() {
            let (kind, road) = (r.number_byte(), r.number_byte());
            let flags = r.number() as u16;
            let at = (r.signed() as i32, r.signed() as i32);
            t.spots.push(Spot { kind: KINDS[(kind as usize).min(KINDS.len() - 1)], road: (road != 255).then_some(road), flags, at, name: r.text(), more: r.text() });
        }
        t
    }
}

impl Reader<'_> {
    fn points(&mut self) -> Vec<(i32, i32)> {
        let mut last = (0i64, 0i64);
        (0..self.count()).map(|_| {
            last = (last.0.wrapping_add(self.signed()), last.1.wrapping_add(self.signed()));
            (last.0 as i32, last.1 as i32)
        }).collect()
    }

    fn number_byte(&mut self) -> u8 {
        let b = self.0.first().copied().unwrap_or(0);
        self.0 = self.0.get(1..).unwrap_or(&[]);
        b
    }
}

pub struct Map {
    file: std::fs::File,
    /// Tile, place in the file, length.
    index: Vec<((i32, i32), u64, u32)>,
    pub region: String,
    pub date: String,
    /// Does it know where people may walk? Maps of older versions do not.
    pub routes: bool,
    /// The districts, towns and states. Maps of older versions have none.
    pub areas: Vec<Area>,
    loaded: HashMap<(i32, i32), Arc<Tile>>,
}

impl Map {
    pub fn open(path: &Path) -> Result<Map, String> {
        let e = |e: std::io::Error| format!("The map {} cannot be read: {e}", path.display());
        let mut file = std::fs::File::open(path).map_err(e)?;
        let mut head = [0u8; 12];
        file.read_exact(&mut head).map_err(e)?;
        if &head[..8] != MAGIC {
            return Err(format!("{} is not a map of this program.", path.display()));
        }
        let n = u32::from_le_bytes(head[8..].try_into().unwrap()) as usize;
        let size = file.metadata().map_err(e)?.len();
        if n as u64 + 12 > size {
            return Err(format!("The map {} is incomplete. Please make it again.", path.display()));
        }
        let mut b = vec![0; n];
        file.read_exact(&mut b).map_err(e)?;
        let mut r = Reader(&b);
        let (region, date) = (r.text(), r.text());
        let mut at = 12 + n as u64;
        let index: Vec<_> = (0..r.count()).map(|_| {
            let (tile, length) = ((r.signed() as i32, r.signed() as i32), r.number() as u32);
            at += length as u64;
            (tile, at - length as u64, length)
        }).collect();
        if at > size {
            return Err(format!("The map {} is incomplete. Please make it again.", path.display()));
        }
        // What comes after the list of tiles is new. Older versions of this program do not look at it.
        let routes = r.number() > 0;
        let areas = (0..r.count()).map(|_| {
            let (level, reach, name) = (r.number_byte(), r.number_byte(), r.text());
            let rings = (0..r.count()).map(|_| r.points()).collect();
            Area { level, reach, name, rings }
        }).collect();
        Ok(Map { file, index, region, date, routes, areas, loaded: HashMap::new() })
    }

    /// The middle of the map, which is where somebody was when it was made.
    pub fn middle(&self) -> (i32, i32) {
        let part = |f: fn(&(i32, i32)) -> i32, size: f64| {
            let (from, to) = self.index.iter().map(|i| f(&i.0)).fold((i32::MAX, i32::MIN), |a, v| (a.0.min(v), a.1.max(v)));
            if from > to { 0.0 } else { (from as f64 + to as f64 + 1.0) / 2.0 / size }
        };
        fixed(part(|t| t.0, ROWS), part(|t| t.1, COLUMNS))
    }

    /// Where a point belongs: "in Tiergarten, Mitte, Berlin". Without borders on the map it is "near" the middle of
    /// something. Empty if the map does not know it.
    pub fn belongs(&self, p: (i32, i32)) -> String {
        let mut inside: Vec<&Area> = self.areas.iter().filter(|a| a.reach == 0 && a.has(p)).collect();
        inside.sort_by_key(|a| std::cmp::Reverse(a.level));
        let level = |from: u8, to: u8, most: usize| inside.iter().filter(move |a| (from..=to).contains(&a.level)).take(most).map(|a| a.name.as_str());
        // Two parts of a town say where in it. What lies between a town, its county and its state has names that nobody uses.
        let mut names: Vec<&str> = level(9, 11, 2).chain(level(7, 8, 1)).chain(level(6, 6, 1)).chain(level(4, 4, 1)).collect();
        let mut seen = std::collections::HashSet::new();
        names.retain(|n| seen.insert(n.to_lowercase()));
        let near = |parts: bool| {
            let far = |a: &Area| {
                let (x, y) = offset(p, *a.rings.first()?.first()?);
                Some(x.hypot(y) / (a.reach as f32 * 100.0)).filter(|d| *d <= 1.0)
            };
            let all = self.areas.iter().filter(|a| a.reach > 0 && (a.level > 8) == parts && !names.iter().any(|n| n.eq_ignore_ascii_case(&a.name)));
            all.filter_map(|a| Some((far(a)?, a.name.as_str()))).min_by(|a, b| a.0.total_cmp(&b.0)).map(|a| a.1)
        };
        let has = |from: u8, to: u8| inside.iter().any(|a| (from..=to).contains(&a.level));
        // Berlin is a state and has no other border, but everybody knows that it is a town.
        let town = has(6, 8) || self.areas.iter().any(|a| a.reach > 0 && a.level == 8 && names.iter().any(|n| n.eq_ignore_ascii_case(&a.name)));
        let mut close: Vec<&str> = vec![];
        close.extend(near(true).filter(|_| !has(9, 11)));
        close.extend(near(false).filter(|_| !town));
        let mut out = vec![];
        if !close.is_empty() {
            out.push(format!("near {}", close.join(", ")));
        }
        if !names.is_empty() {
            out.push(format!("in {}", names.join(", ")));
        }
        out.join(", ")
    }

    fn read(&mut self, i: usize) -> Option<Tile> {
        let (_, from, length) = self.index[i];
        let mut b = vec![0; length as usize];
        self.file.seek(SeekFrom::Start(from)).and_then(|_| self.file.read_exact(&mut b)).ok()?;
        Some(Tile::read(&b))
    }

    /// Goes through the tiles within so many metres, the nearest first, until `look` returns false. It gets each tile
    /// with the smallest possible distance to it. Nothing of this stays in memory.
    pub fn search(&mut self, at: (i32, i32), metres: f32, look: &mut dyn FnMut(&Tile, f32) -> bool) {
        let (lat, lon) = (at.0 as f64 / 1e7, at.1 as f64 / 1e7);
        let east = 111_320.0 * lat.to_radians().cos().max(0.01);
        let mut near: Vec<(f32, usize)> = vec![];
        for (i, ((y, x), ..)) in self.index.iter().enumerate() {
            let gap = |v: f64, tile: i32, size: f64| (tile as f64 / size - v).max(v - (tile + 1) as f64 / size).max(0.0);
            let d = (gap(lat, *y, ROWS) * 110_574.0).hypot(gap(lon, *x, COLUMNS) * east) as f32;
            if d <= metres {
                near.push((d, i));
            }
        }
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (d, i) in near {
            if let Some(t) = self.read(i)
                && !look(&t, d)
            {
                return;
            }
        }
    }

    /// All tiles that touch the area between two corners.
    pub fn area(&mut self, a: (i32, i32), b: (i32, i32)) -> Vec<Tile> {
        let (from, to) = (tile_of((a.0.min(b.0), a.1.min(b.1))), tile_of((a.0.max(b.0), a.1.max(b.1))));
        let inside: Vec<usize> = (0..self.index.len()).filter(|i| {
            let (y, x) = self.index[*i].0;
            (from.0..=to.0).contains(&y) && (from.1..=to.1).contains(&x)
        }).collect();
        inside.into_iter().filter_map(|i| self.read(i)).collect()
    }

    /// The tile with this position and its eight neighbours.
    pub fn around(&mut self, at: (i32, i32)) -> Vec<Arc<Tile>> {
        let c = tile_of(at);
        let near = |t: &(i32, i32)| (t.0 - c.0).abs() <= 1 && (t.1 - c.1).abs() <= 1;
        self.loaded.retain(|t, _| near(t));
        let mut out = vec![];
        for (y, x) in (0..9).map(|i| (c.0 + i / 3 - 1, c.1 + i % 3 - 1)) {
            if let Some(t) = self.loaded.get(&(y, x)) {
                out.push(t.clone());
                continue;
            }
            let Ok(i) = self.index.binary_search_by_key(&(y, x), |i| i.0) else { continue };
            if let Some(t) = self.read(i).map(Arc::new) {
                self.loaded.insert((y, x), t.clone());
                out.push(t);
            }
        }
        out
    }
}

#[cfg(any(feature = "import", test))]
fn save(path: &Path, region: &str, date: &str, tiles: &HashMap<(i32, i32), Tile>, areas: &[Area]) -> std::io::Result<()> {
    let mut keys: Vec<_> = tiles.keys().copied().collect();
    keys.sort();
    let (mut head, mut body) = (vec![], vec![]);
    put_text(&mut head, region);
    put_text(&mut head, date);
    put(&mut head, keys.len() as u64);
    for k in keys {
        let b = tiles[&k].write();
        put_signed(&mut head, k.0 as i64);
        put_signed(&mut head, k.1 as i64);
        put(&mut head, b.len() as u64);
        body.extend(b);
    }
    put(&mut head, 1); // it knows where people may walk
    put(&mut head, areas.len() as u64);
    for a in areas {
        head.extend([a.level, a.reach]);
        put_text(&mut head, &a.name);
        put(&mut head, a.rings.len() as u64);
        a.rings.iter().for_each(|r| put_points(&mut head, r));
    }
    // A half written map must never replace a good one.
    let part = path.with_extension("part");
    let mut f = std::fs::File::create(&part)?;
    f.write_all(MAGIC)?;
    f.write_all(&(head.len() as u32).to_le_bytes())?;
    f.write_all(&head)?;
    f.write_all(&body)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(part, path)
}

// ---- from OpenStreetMap ----

#[cfg(any(feature = "import", test))]
type Tags<'a> = HashMap<&'a str, &'a str>;

#[cfg(any(feature = "import", test))]
fn yes_no(t: &Tags, key: &str, yes: u16, no: u16) -> u16 {
    match t.get(key).copied() {
        None => 0,
        Some("no") => no,
        Some(_) => yes,
    }
}

/// The name that an English voice can say. Many places write it in another alphabet, and most of them have it twice.
#[cfg(any(feature = "import", test))]
fn called<'a>(t: &Tags<'a>) -> &'a str {
    let name = t.get("name").copied().unwrap_or("");
    let latin = |n: &str| n.chars().any(|c| c.is_alphabetic() && c < '\u{250}') || !n.chars().any(char::is_alphabetic);
    if latin(name) {
        return name;
    }
    let other = || t.iter().filter(|(k, n)| k.starts_with("name:") && latin(n)).min().map(|n| *n.1);
    ["name:en", "int_name"].iter().find_map(|k| t.get(k).copied().filter(|n| latin(n))).or_else(other).unwrap_or(name)
}

/// The middle of a town, a village or a district: what level it has, and how many hundred metres around it are called so.
#[cfg(any(feature = "import", test))]
fn middle(t: &Tags, at: (i32, i32)) -> Option<Area> {
    let (level, reach) = match *t.get("place")? {
        "city" => (8, 120),
        "town" => (8, 50),
        "village" => (8, 25),
        "suburb" | "borough" => (9, 20),
        "quarter" => (10, 12),
        "neighbourhood" => (11, 8),
        "hamlet" => (11, 10),
        _ => return None,
    };
    let name = called(t);
    (!name.is_empty()).then(|| Area { level, reach, name: name.into(), rings: vec![vec![at]] })
}

/// Puts the pieces of a border together, so that every line ends where it begins. None if a piece is missing, because the
/// file does not have the whole area. Then nobody could say what is inside.
#[cfg(any(feature = "import", test))]
fn closed(mut pieces: Vec<Vec<i64>>) -> Option<Vec<Vec<i64>>> {
    let mut out = vec![];
    while let Some(mut ring) = pieces.pop() {
        while ring.first() != ring.last() {
            let end = ring.last();
            let i = pieces.iter().position(|p| p.first() == end || p.last() == end)?;
            let mut p = pieces.swap_remove(i);
            if p.first() != ring.last() {
                p.reverse();
            }
            ring.extend(&p[1..]);
        }
        out.push(ring);
    }
    (!out.is_empty()).then_some(out)
}

/// The part of a closed line that lies between two corners. What is outside gets as flat as the edge, so the points between
/// the corners are still on the same side of it.
#[cfg(any(feature = "import", test))]
fn clip(ring: &[(i32, i32)], low: (i32, i32), high: (i32, i32)) -> Vec<(i32, i32)> {
    let mut ring: Vec<(f64, f64)> = ring.iter().map(|p| (p.0 as f64, p.1 as f64)).collect();
    for (first, sign, edge) in [(true, 1.0, low.0), (true, -1.0, high.0), (false, 1.0, low.1), (false, -1.0, high.1)] {
        let deep = |p: &(f64, f64)| sign * ((if first { p.0 } else { p.1 }) - edge as f64);
        let mut out = vec![];
        for i in 0..ring.len() {
            let (a, b) = (ring[(i + ring.len() - 1) % ring.len()], ring[i]);
            let (da, db) = (deep(&a), deep(&b));
            if (da >= 0.0) != (db >= 0.0) {
                let k = da / (da - db);
                out.push((a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k));
            }
            if db >= 0.0 {
                out.push(b);
            }
        }
        ring = out;
    }
    ring.iter().map(|p| (p.0.round() as i32, p.1.round() as i32)).collect()
}

#[cfg(any(feature = "import", test))]
fn place(t: &Tags) -> Option<String> {
    /// These are worth knowing without a name too. Of benches and bins there are too many.
    const USEFUL: [&str; 26] = [
        "toilets", "atm", "pharmacy", "bank", "hospital", "clinic", "doctors", "dentist", "police", "post_office", "post_box", "taxi", "drinking_water",
        "supermarket", "bakery", "butcher", "hairdresser", "kiosk", "convenience", "cafe", "restaurant", "fast_food", "townhall", "library", "place_of_worship", "playground",
    ];
    if t.get("aeroway") == Some(&"terminal") {
        return Some("airport".into());
    }
    let what = ["shop", "amenity", "tourism", "healthcare", "office", "leisure"].iter().find_map(|k| t.get(k).copied())?;
    if what == "toilets" && t.get("access").is_some_and(|a| matches!(*a, "private" | "no")) {
        return None;
    }
    (t.contains_key("name") || USEFUL.contains(&what)).then(|| if what == "yes" { String::new() } else { what.replace('_', " ") })
}

/// What somebody who walks has to know about a road or a path.
#[cfg(any(feature = "import", test))]
fn walking(t: &Tags, highway: &str) -> u16 {
    let has = |k: &str, any: &[&str]| t.get(k).is_some_and(|v| any.contains(v));
    let side = |any: &[&str]| ["sidewalk", "sidewalk:both", "sidewalk:left", "sidewalk:right"].iter().any(|k| has(k, any));
    let welcome = has("foot", &["yes", "designated", "permissive", "destination", "customers", "official"]);
    let mut f = 0;
    if has("foot", &["no", "private", "use_sidepath"])
        || has("motorroad", &["yes"])
        || !welcome && (has("access", &["no", "private"]) || matches!(highway, "busway" | "bus_guideway"))
        || highway == "steps" && has("disused", &["yes"])
    {
        f |= CLOSED;
    }
    if highway == "steps" {
        return f;
    }
    f |= match highway {
        "trunk" | "trunk_link" | "primary" | "primary_link" | "secondary" | "secondary_link" | "tertiary" | "tertiary_link" => BUSY,
        "service" | "track" => MINOR,
        "cycleway" if !welcome => CYCLE,
        _ => 0,
    };
    f | if side(&["both", "left", "right", "yes"]) { PAVEMENT } else if side(&["separate"]) { BESIDE } else if side(&["no", "none"]) { NO_PAVEMENT } else { 0 }
}

/// What a tagged point means. The name of the road comes later.
#[cfg(any(feature = "import", test))]
fn spot(t: &Tags, at: (i32, i32)) -> Vec<Spot> {
    let mut out = vec![];
    let mut add = |kind, flags, name: &str, more: String| out.push(Spot { kind, at, road: None, flags, name: name.into(), more });
    let name = called(t);
    let is = |k: &str, v: &str| t.get(k).is_some_and(|x| *x == v);
    if is("highway", "crossing") && !is("crossing", "no") {
        let mut f = yes_no(t, "tactile_paving", PAVING, NO_PAVING);
        if is("crossing", "traffic_signals") || is("crossing:signals", "yes") {
            f |= LIGHTS | yes_no(t, "traffic_signals:sound", SOUND, NO_SOUND);
        }
        if is("crossing:signals", "no") || ["uncontrolled", "unmarked", "marked", "zebra", "informal"].iter().any(|v| is("crossing", v)) {
            f |= NO_LIGHTS;
        }
        if is("crossing", "zebra") || is("crossing_ref", "zebra") || is("crossing:markings", "zebra") {
            f |= ZEBRA;
        }
        f |= yes_no(t, "crossing:island", ISLAND, 0);
        add(Kind::Crossing, f, "", String::new());
    }
    match t.get("railway").copied() {
        Some("tram_stop") => add(Kind::Stop, 0, name, "tram stop".into()),
        Some("station" | "halt") => add(Kind::Stop, 0, name, "station".into()),
        Some("subway_entrance") => add(Kind::Stop, 0, name, "subway entrance".into()),
        _ => {}
    }
    if is("highway", "bus_stop") {
        add(Kind::Stop, yes_no(t, "tactile_paving", PAVING, NO_PAVING), name, "bus stop".into());
    }
    match t.get("barrier").copied() {
        Some("bollard") => add(Kind::Bollard, 0, "", String::new()),
        Some("gate" | "lift_gate" | "swing_gate" | "sliding_gate") => add(Kind::Gate, 0, "", String::new()),
        Some("cycle_barrier" | "block" | "chain" | "turnstile" | "jersey_barrier" | "stile" | "kissing_gate") => add(Kind::Obstacle, 0, "", String::new()),
        _ => {}
    }
    if is("highway", "elevator") {
        add(Kind::Lift, 0, name, String::new());
    }
    if let Some(what) = place(t) {
        add(Kind::Place, 0, name, what);
    }
    if let Some(n) = t.get("addr:housenumber") {
        add(Kind::House, 0, t.get("addr:street").copied().unwrap_or(""), n.to_string());
    }
    out
}

/// Metres east and north from one point to another one that is not far away.
pub fn offset(from: (i32, i32), to: (i32, i32)) -> (f32, f32) {
    let x = (to.1 as f64 - from.1 as f64) * 0.011_132 * (from.0 as f64 / 1e7).to_radians().cos();
    (x as f32, ((to.0 as f64 - from.0 as f64) * 0.011_057_4) as f32)
}

/// Direction from one point to the next in degrees, 0 is north, 90 is east.
pub fn bearing(a: (i32, i32), b: (i32, i32)) -> f32 {
    let x = (b.1 as f64 - a.1 as f64) * (a.0 as f64 / 1e7).to_radians().cos();
    let y = b.0 as f64 - a.0 as f64;
    (x.atan2(y).to_degrees() as f32).rem_euclid(360.0)
}

#[cfg(feature = "import")]
struct Found {
    way: Way,
    flags: u16,
    steps: u8,
    name: String,
    nodes: Vec<i64>,
    works: bool,
    minor: bool,
    cycle: bool,
}

/// The part of a region that becomes a map: so many kilometres around a point in all four directions.
#[cfg(feature = "import")]
#[derive(Clone, Copy, Debug)]
pub struct Around {
    pub lat: f64,
    pub lon: f64,
    pub km: f64,
}

#[cfg(feature = "import")]
impl Around {
    fn has(&self, p: (i32, i32)) -> bool {
        let degrees = self.km / 111.32;
        // On both sides of the line where the date changes, 179.9 and -179.9 degrees are neighbours.
        let east = (p.1 as f64 / 1e7 - self.lon + 540.0).rem_euclid(360.0) - 180.0;
        (p.0 as f64 / 1e7 - self.lat).abs() <= degrees && east.abs() <= degrees / self.lat.to_radians().cos()
    }

    fn corners(&self) -> ((i32, i32), (i32, i32)) {
        let (y, x) = (self.km / 111.32, self.km / 111.32 / self.lat.to_radians().cos());
        (fixed(self.lat - y, (self.lon - x).max(-180.0)), fixed(self.lat + y, (self.lon + x).min(180.0)))
    }
}

/// What the first look at a file finds: the points of the wanted part, and the borders with the ways that they are made of.
#[cfg(feature = "import")]
#[derive(Default)]
struct First {
    near: Vec<i64>,
    borders: Vec<(u8, String, Vec<i64>)>,
}

/// Turns a file in the usual format of OpenStreetMap (.osm.pbf) into a map of this program. Returns what is in it. The whole
/// file needs about ten times its size in memory. With `around` it is much less, so a phone can do it too.
#[cfg(feature = "import")]
pub fn import(from: &Path, to: &Path, region: &str, around: Option<Around>, say: &mut dyn FnMut(&str)) -> Result<String, String> {
    let e = |e: osmpbf::Error| format!("{} cannot be read: {e}", from.display());
    let mut date = String::new();
    if let Ok(mut r) = osmpbf::BlobReader::from_path(from)
        && let Some(Ok(b)) = r.next()
        && let Ok(osmpbf::BlobDecode::OsmHeader(h)) = b.decode()
        && let Some(t) = h.osmosis_replication_timestamp()
    {
        date = crate::navigation::clock::date(t);
    }

    // The points in this part, because a way does not say itself where it is.
    let inside = |at: (i32, i32)| around.is_none_or(|a| a.has(at));
    let one = |id, at| First { near: if around.is_some() && inside(at) { vec![id] } else { vec![] }, ..First::default() };
    let First { mut near, borders } = ElementReader::from_path(from).map_err(e)?.par_map_reduce(|x| match x {
        Element::Node(n) => one(n.id(), (n.decimicro_lat(), n.decimicro_lon())),
        Element::DenseNode(n) => one(n.id(), (n.decimicro_lat(), n.decimicro_lon())),
        Element::Relation(r) => {
            let t: Tags = r.tags().collect();
            let level = t.get("admin_level").and_then(|l| l.parse().ok()).filter(|l| (4..=11).contains(l) && t.get("boundary") == Some(&"administrative"));
            let (Some(level), name) = (level, called(&t)) else { return First::default() };
            let ways: Vec<i64> = r.members().filter(|m| m.member_type == osmpbf::RelMemberType::Way && m.role().is_ok_and(|r| matches!(r, "outer" | "inner" | ""))).map(|m| m.member_id).collect();
            First { borders: if name.is_empty() || ways.is_empty() { vec![] } else { vec![(level, name.into(), ways)] }, ..First::default() }
        }
        _ => First::default(),
    }, First::default, |mut a, mut b| {
        a.near.append(&mut b.near);
        a.borders.append(&mut b.borders);
        a
    }).map_err(e)?;
    if around.is_some() && near.is_empty() {
        return Err(format!("{region} does not contain this place."));
    }
    near.sort_unstable();
    let mut pieces: HashMap<i64, Vec<i64>> = borders.iter().flat_map(|b| b.2.iter().map(|w| (*w, vec![]))).collect();

    // First the ways, to know which points matter. Houses are often drawn as outlines; one corner is good enough for them.
    let mut ways: Vec<Found> = vec![];
    let mut outlines: Vec<(Vec<i64>, Vec<Spot>)> = vec![];
    let mut tracks: Vec<(bool, Vec<i64>)> = vec![];
    // Two opposite points of every way. Big buildings are made of several ways, and their middle is found with them.
    let mut rings: Vec<(i64, i64, i64)> = vec![];
    // Houses name their street in its own alphabet only.
    let mut voiced: HashMap<String, String> = HashMap::new();
    ElementReader::from_path(from).map_err(e)?.for_each(|x| {
        if let Element::Relation(r) = &x {
            let t: Tags = r.tags().collect();
            let s = if t.get("type").is_some_and(|t| *t == "multipolygon") { spot(&t, (0, 0)) } else { vec![] };
            if !s.is_empty() {
                let outer = r.members().filter(|m| m.member_type == osmpbf::RelMemberType::Way && m.role().is_ok_and(|r| r != "inner"));
                let points = outer.filter_map(|m| rings.binary_search_by_key(&m.member_id, |w| w.0).ok()).flat_map(|i| [rings[i].1, rings[i].2]).collect();
                outlines.push((points, s));
            }
        }
        let Element::Way(w) = x else { return };
        if let Some(p) = pieces.get_mut(&w.id()) {
            *p = w.refs().collect();
        }
        if around.is_some() && !w.refs().any(|n| near.binary_search(&n).is_ok()) {
            return;
        }
        let mut nodes = w.refs();
        let n = nodes.len();
        if n > 2
            && let (Some(a), Some(b)) = (nodes.next(), nodes.nth(n / 2 - 1))
        {
            // The ways of a file are sorted by their number.
            rings.push((w.id(), a, b));
        }
        let t: Tags = w.tags().collect();
        if t.is_empty() {
            return;
        }
        let name = called(&t).to_string();
        if let Some(h) = t.get("highway").copied() {
            if let Some(own) = t.get("name").filter(|n| **n != name) {
                voiced.insert(own.to_string(), name.clone());
            }
            let way = match h {
                "steps" => Way::Steps,
                "footway" | "path" | "pedestrian" | "cycleway" | "bridleway" | "corridor" => Way::Path,
                "motorway" | "motorway_link" | "proposed" | "raceway" | "platform" | "rest_area" | "services" | "abandoned" | "razed" => return,
                _ => Way::Road,
            };
            let mut flags = walking(&t, h);
            if way == Way::Steps {
                flags |= yes_no(&t, "handrail", RAIL_LEFT_OR_RIGHT, NO_HANDRAIL) | yes_no(&t, "conveying", MOVING, 0) | yes_no(&t, "tactile_paving", PAVING, NO_PAVING);
                flags |= match t.get("incline").copied() { Some("up") => UP, Some("down") => DOWN, _ => 0 };
            }
            let steps = t.get("step_count").and_then(|s| s.parse().ok()).unwrap_or(0);
            ways.push(Found { way, flags, steps, name, nodes: w.refs().collect(), works: h == "construction", minor: matches!(h, "service" | "track"), cycle: h == "cycleway" });
        } else if let Some(k @ ("rail" | "tram" | "light_rail" | "narrow_gauge")) = t.get("railway").copied() {
            tracks.push((k == "tram", w.refs().collect()));
        } else {
            let s = spot(&t, (0, 0));
            if !s.is_empty() {
                outlines.push((w.refs().collect(), s));
            }
        }
    }).map_err(e)?;
    drop((rings, near));
    say("I have the streets. Now the crossings and places.");

    let mut wanted: Vec<i64> = ways.iter().flat_map(|w| w.nodes.iter()).chain(outlines.iter().flat_map(|o| o.0.iter())).chain(tracks.iter().flat_map(|t| t.1.iter())).chain(pieces.values().flatten()).copied().collect();
    wanted.sort_unstable();
    wanted.dedup();
    let mut places: Vec<(i32, i32)> = vec![(i32::MIN, 0); wanted.len()];
    let mut tagged: Vec<(i64, Vec<Spot>)> = vec![];
    // Doors of buildings, and how good they are for somebody who comes on foot.
    let mut doors: HashMap<i64, u8> = HashMap::new();
    let mut areas: Vec<Area> = vec![];
    let wide = around.map(|a| Around { km: a.km + 10.0, ..a }); // the middle of the own town may be outside of the map
    let mut node = |id: i64, at: (i32, i32), t: Tags| {
        if let Ok(i) = wanted.binary_search(&id) {
            places[i] = at;
        }
        if wide.is_none_or(|a| a.has(at)) {
            areas.extend(middle(&t, at));
        }
        if !t.is_empty() && inside(at) {
            if let Some(rank) = t.get("entrance").and_then(|e| match *e { "main" => Some(3), "yes" | "shop" => Some(2), "entrance" | "staircase" | "home" => Some(1), _ => None }) {
                doors.insert(id, rank);
            }
            let s = spot(&t, at);
            if !s.is_empty() {
                tagged.push((id, s));
            }
        }
    };
    ElementReader::from_path(from).map_err(e)?.for_each(|x| match x {
        Element::Node(n) => node(n.id(), (n.decimicro_lat(), n.decimicro_lon()), n.tags().collect()),
        Element::DenseNode(n) => node(n.id(), (n.decimicro_lat(), n.decimicro_lon()), n.tags().collect()),
        _ => {}
    }).map_err(e)?;
    let at = |id: i64| wanted.binary_search(&id).ok().map(|i| places[i]).filter(|p| p.0 != i32::MIN);
    for (level, name, ways) in borders {
        let whole = closed(ways.iter().map(|w| pieces[w].clone()).filter(|p| p.len() > 1).collect());
        let points = |r: &Vec<i64>| r.iter().map(|n| at(*n)).collect::<Option<Vec<_>>>();
        // A piece that is not in the file at all is missing too.
        let Some(lines) = whole.filter(|_| ways.iter().all(|w| pieces[w].len() > 1)).and_then(|w| w.iter().map(points).collect::<Option<Vec<_>>>()) else { continue };
        let lines: Vec<_> = match around.map(|a| a.corners()) {
            Some((low, high)) => lines.iter().map(|l| clip(l, low, high)).filter(|l| l.len() > 2).collect(),
            None => lines,
        };
        if !lines.is_empty() {
            areas.push(Area { level, reach: 0, name, rings: lines });
        }
    }
    drop(pieces);

    // Which streets meet at a point?
    let mut meet: HashMap<i64, Vec<usize>> = HashMap::new();
    for (i, w) in ways.iter().enumerate() {
        for n in &w.nodes {
            meet.entry(*n).or_default().push(i);
        }
    }
    let direction = |nodes: &[i64], n: i64| {
        let i = nodes.iter().position(|x| *x == n)?;
        let (a, b) = (at(nodes[i.saturating_sub(1)])?, at(nodes[(i + 1).min(nodes.len() - 1)])?);
        Some((bearing(a, b) % 180.0) as u8)
    };
    // In which directions does a street leave a point? Looks 12 metres far, because the first metres often turn.
    let leaves = |nodes: &[i64], n: i64| {
        let mut out: Vec<u32> = vec![];
        let Some(from) = at(n) else { return out };
        for i in (0..nodes.len()).filter(|i| nodes[*i] == n) {
            let far = |p: &(i32, i32)| (p.0 - from.0).abs().max((p.1 - from.1).abs() / 2) > 1100;
            let one = |points: &mut dyn Iterator<Item = &i64>| {
                let mut last = None;
                for p in points.filter_map(|n| at(*n)) {
                    last = Some(p);
                    if far(&p) {
                        break;
                    }
                }
                last.map(|p| bearing(from, p) as u32)
            };
            out.extend(one(&mut nodes[..i].iter().rev()));
            out.extend(one(&mut nodes[i + 1..].iter()));
        }
        out
    };

    let mut tiles: HashMap<(i32, i32), Tile> = HashMap::new();
    let mut count: HashMap<Kind2, usize> = HashMap::new();
    let mut add = |tiles: &mut HashMap<(i32, i32), Tile>, mut s: Spot| {
        if s.kind == Kind::House
            && let Some(name) = voiced.get(&s.name)
        {
            s.name.clone_from(name);
        }
        *count.entry(Kind2(s.kind as u8)).or_default() += 1;
        tiles.entry(tile_of(s.at)).or_default().spots.push(s);
    };
    for (id, spots) in tagged {
        let here = meet.get(&id);
        let road = here.and_then(|w| w.iter().map(|i| &ways[*i]).filter(|w| w.way == Way::Road).max_by_key(|w| !w.name.is_empty()));
        for mut s in spots {
            match s.kind {
                Kind::Crossing => {
                    let cycle = || here.and_then(|w| w.iter().map(|i| &ways[*i]).find(|w| w.cycle));
                    if let Some(r) = road.or_else(cycle) {
                        s.name = r.name.clone();
                        s.road = direction(&r.nodes, id);
                        s.flags |= if r.cycle { CYCLE } else if r.minor { MINOR } else { 0 };
                    }
                }
                // Only what stands in the way matters, not the bollards beside it.
                Kind::Bollard | Kind::Gate | Kind::Obstacle if here.is_none() => continue,
                _ => {}
            }
            add(&mut tiles, s);
        }
    }
    for (nodes, spots) in outlines {
        let p: Vec<(i32, i32)> = nodes.iter().filter_map(|n| at(*n)).collect();
        if p.is_empty() {
            continue;
        }
        let mean = |f: fn(&(i32, i32)) -> i32| (p.iter().map(|q| f(q) as i64).sum::<i64>() / p.len() as i64) as i32;
        let middle = (mean(|q| q.0), mean(|q| q.1));
        let door = nodes.iter().filter_map(|n| Some((*doors.get(n)?, at(*n)?))).max_by_key(|d| d.0).map(|d| d.1);
        for mut s in spots {
            s.at = door.unwrap_or(middle);
            s.flags |= if door.is_some() { ENTRANCE } else { 0 };
            add(&mut tiles, s);
        }
    }
    for (tram, nodes) in &tracks {
        for n in nodes.iter().filter(|n| meet.contains_key(n)) {
            if let Some(p) = at(*n) {
                add(&mut tiles, Spot { kind: Kind::Rails, at: p, road: direction(nodes, *n), flags: 0, name: String::new(), more: if *tram { "tram tracks" } else { "railway tracks" }.into() });
            }
        }
    }
    for (n, w) in &meet {
        let roads: Vec<&Found> = w.iter().map(|i| &ways[*i]).filter(|w| w.way == Way::Road && !w.works).collect();
        let mut streets: Vec<(&str, bool, Vec<u32>)> = vec![];
        for r in roads {
            let l = leaves(&r.nodes, *n);
            match streets.iter_mut().find(|s| s.0 == r.name && s.1 == r.minor) {
                Some(s) => s.2.extend(l),
                None => streets.push((&r.name, r.minor, l)),
            }
        }
        let minor = |s: &(&str, bool, Vec<u32>)| s.1 && s.0.is_empty();
        let count: usize = streets.iter().map(|s| s.2.len()).sum();
        if count < 3 && streets.len() < 2 {
            continue; // just a bend
        }
        streets.sort_by_key(|s| (minor(s), s.0));
        for part in streets.chunk_by(|a, b| minor(a) == minor(b)) {
            // A driveway is a junction of its own, so that it can be left out.
            if let Some(p) = at(*n)
                && (minor(&part[0]) || part.len() > 1 || part[0].2.len() > 2)
            {
                let directions = |s: &(&str, bool, Vec<u32>)| s.2.iter().map(u32::to_string).collect::<Vec<_>>().join(" ");
                let flags = if minor(&part[0]) { MINOR } else { 0 };
                let name = part.iter().map(|s| s.0).collect::<Vec<_>>().join("|");
                add(&mut tiles, Spot { kind: Kind::Junction, at: p, road: None, flags, name, more: part.iter().map(directions).collect::<Vec<_>>().join("|") });
            }
        }
    }
    let mut steps = 0;
    for w in &ways {
        let p: Vec<(i32, i32)> = w.nodes.iter().filter_map(|n| at(*n)).collect();
        if p.len() < 2 {
            continue;
        }
        if w.works {
            add(&mut tiles, Spot { kind: Kind::Works, at: p[p.len() / 2], road: None, flags: 0, name: w.name.clone(), more: String::new() });
            continue;
        }
        steps += (w.way == Way::Steps) as usize;
        // Every tile gets the part of the line that touches it, with one point beyond its border.
        let mut touched: Vec<(i32, i32)> = p.iter().map(|q| tile_of(*q)).collect();
        touched.sort();
        touched.dedup();
        if w.way == Way::Steps {
            // Steps stay whole, because it matters where they begin.
            for t in touched {
                tiles.entry(t).or_default().lines.push(Line { way: w.way, flags: w.flags, steps: w.steps, name: w.name.clone(), points: p.clone() });
            }
            continue;
        }
        for t in touched {
            let mut part: Vec<(i32, i32)> = vec![];
            for i in 0..p.len() {
                let inside = |j: usize| p.get(j).is_some_and(|q| tile_of(*q) == t);
                if inside(i) || inside(i + 1) || (i > 0 && inside(i - 1)) {
                    part.push(p[i]);
                } else if part.len() > 1 {
                    let points = std::mem::take(&mut part);
                    tiles.entry(t).or_default().lines.push(Line { way: w.way, flags: w.flags, steps: w.steps, name: w.name.clone(), points });
                } else {
                    part.clear();
                }
            }
            if part.len() > 1 {
                tiles.entry(t).or_default().lines.push(Line { way: w.way, flags: w.flags, steps: w.steps, name: w.name.clone(), points: part });
            }
        }
    }
    save(to, region, &date, &tiles, &areas).map_err(|e| format!("{} cannot be written: {e}", to.display()))?;
    let n = |k: Kind| count.get(&Kind2(k as u8)).copied().unwrap_or(0);
    Ok(format!("{} crossings, {steps} flights of steps, {} stops, {} places and {} house numbers.", n(Kind::Crossing), n(Kind::Stop), n(Kind::Place), n(Kind::House)))
}

#[cfg(feature = "import")]
#[derive(PartialEq, Eq, Hash)]
struct Kind2(u8);

/// A small town for the tests: places in metres east and north of one point.
#[cfg(test)]
pub(crate) mod town {
    use super::*;

    pub fn at(east: f32, north: f32) -> (i32, i32) {
        fixed(53.0 + north as f64 / 110_574.0, 8.0 + east as f64 / (111_320.0 * 53f64.to_radians().cos()))
    }

    pub fn line(way: Way, flags: u16, name: &str, points: &[(f32, f32)]) -> Line {
        Line { way, flags, steps: 0, name: name.into(), points: points.iter().map(|p| at(p.0, p.1)).collect() }
    }

    pub fn spot(kind: Kind, flags: u16, name: &str, more: &str, east: f32, north: f32) -> Spot {
        Spot { kind, at: at(east, north), road: None, flags, name: name.into(), more: more.into() }
    }

    /// Writes the file, opens it and removes it from the folder when the map is dropped.
    pub struct Town(pub Map, std::path::PathBuf);

    impl Town {
        pub fn new(name: &str, lines: &[Line], spots: &[Spot]) -> Town {
            Town::with(name, lines, spots, &[])
        }

        pub fn with(name: &str, lines: &[Line], spots: &[Spot], areas: &[Area]) -> Town {
            let mut tiles: HashMap<(i32, i32), Tile> = HashMap::new();
            for l in lines {
                let mut t: Vec<_> = l.points.windows(2).flat_map(|w| (0..=20).map(move |i| tile_of((w[0].0 + (w[1].0 - w[0].0) / 20 * i, w[0].1 + (w[1].1 - w[0].1) / 20 * i)))).collect();
                t.sort();
                t.dedup();
                t.into_iter().for_each(|t| tiles.entry(t).or_default().lines.push(l.clone()));
            }
            spots.iter().for_each(|s| tiles.entry(tile_of(s.at)).or_default().spots.push(s.clone()));
            let path = std::env::temp_dir().join(format!("sensation-{name}-{}.map", std::process::id()));
            save(&path, "Test", "2026-12-27", &tiles, areas).unwrap();
            Town(Map::open(&path).unwrap(), path)
        }

        /// The same map once more, for something that keeps it.
        pub fn map(&self) -> Map {
            Map::open(&self.1).unwrap()
        }
    }

    impl Drop for Town {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_somebody_may_walk() {
        let f = |highway: &str, v: &[(&'static str, &'static str)]| walking(&v.iter().copied().collect::<Tags>(), highway);
        assert_eq!((f("residential", &[]), f("primary", &[]), f("service", &[])), (0, BUSY, MINOR));
        assert_eq!((f("footway", &[("access", "private")]), f("footway", &[("access", "private"), ("foot", "yes")])), (CLOSED, 0));
        assert_eq!((f("residential", &[("foot", "no")]), f("trunk", &[("motorroad", "yes")]), f("busway", &[])), (CLOSED, BUSY | CLOSED, CLOSED));
        assert_eq!((f("residential", &[("sidewalk", "both")]), f("secondary", &[("sidewalk", "no")]), f("tertiary", &[("sidewalk:left", "separate")])), (PAVEMENT, BUSY | NO_PAVEMENT, BUSY | BESIDE));
        assert_eq!((f("cycleway", &[]), f("cycleway", &[("foot", "designated")])), (CYCLE, 0));
    }

    #[test]
    fn the_nearest_tiles_first() {
        use town::*;
        let mut t = Town::new("search", &[], &[spot(Kind::Place, 0, "near", "bakery", 5.0, 5.0), spot(Kind::Place, 0, "far", "bakery", 0.0, 3000.0), spot(Kind::Place, 0, "farther", "bakery", 0.0, 9000.0)]);
        let mut names = vec![];
        t.0.search(at(0.0, 0.0), 5000.0, &mut |t, d| {
            names.push((t.spots[0].name.clone(), d < 100.0));
            true
        });
        assert_eq!(names, [("near".to_string(), true), ("far".to_string(), false)]);
        assert_eq!((t.0.area(at(-9.0, -9.0), at(9.0, 9.0)).len(), t.0.area(at(-9.0, -9.0), at(9.0, 9500.0)).len()), (1, 3));
    }

    #[test]
    fn a_tile_survives_the_file() {
        let t = Tile {
            lines: vec![Line { way: Way::Steps, flags: UP | RAIL_LEFT_OR_RIGHT, steps: 12, name: "Treppe am Ufer".into(), points: vec![(530_000_000, 88_000_000), (530_000_100, 87_999_000)] }],
            spots: vec![
                Spot { kind: Kind::Crossing, at: (530_000_050, 88_000_001), road: Some(93), flags: LIGHTS | SOUND, name: "Am Wall".into(), more: String::new() },
                Spot { kind: Kind::House, at: (-1, 5), road: None, flags: 0, name: "Straße".into(), more: "12a".into() },
            ],
        };
        assert_eq!(Tile::read(&t.write()), t);
        let path = std::env::temp_dir().join(format!("sensation-map-test-{}", std::process::id()));
        let tiles: HashMap<_, _> = [(tile_of((530_000_050, 88_000_001)), t.clone())].into();
        let part = Area { level: 10, reach: 0, name: "Schnoor".into(), rings: vec![vec![(1, 2), (3, 40_000_000), (-5, 6)], vec![(7, 8)]] };
        save(&path, "Test", "2026-12-27", &tiles, std::slice::from_ref(&part)).unwrap();
        let mut m = Map::open(&path).unwrap();
        assert_eq!((m.region.as_str(), m.date.as_str(), m.routes, &m.areas[..]), ("Test", "2026-12-27", true, &[part][..]));
        assert_eq!(*m.around((530_000_050, 88_000_001))[0], t);
        assert!(m.around((10, 10)).is_empty());
        drop(m);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn borders() {
        // Four pieces of a border, two of them the other way round, and a lake in the middle that is a line of its own.
        let ring = closed(vec![vec![1, 2, 3], vec![5, 4, 3], vec![7, 8, 7 + 2, 7], vec![5, 6, 1]]).unwrap();
        assert_eq!(ring.iter().map(|r| (r.len(), r.first() == r.last())).collect::<Vec<_>>(), [(7, true), (4, true)]);
        assert!(closed(vec![vec![1, 2, 3], vec![3, 4, 5]]).is_none() && closed(vec![]).is_none(), "a piece is missing");
        // A state that goes on far outside of the map, with a corner that reaches into it.
        let area = |ring: &[(i32, i32)]| Area { level: 4, reach: 0, name: String::new(), rings: vec![ring.to_vec()] };
        let state = [(-900, -900), (50, -900), (50, 40), (20, 40), (20, 900), (-900, 900), (-900, -900)];
        let part = clip(&state, (0, 0), (100, 100));
        assert!(part.iter().all(|p| (0..=100).contains(&p.0) && (0..=100).contains(&p.1)), "{part:?}");
        for p in [(10, 10), (45, 30), (45, 50), (10, 90), (90, 10), (30, 39), (30, 41)] {
            assert_eq!(area(&part).has(p), area(&state).has(p), "{p:?}");
        }
        assert!(clip(&[(200, 200), (300, 200), (300, 300)], (0, 0), (100, 100)).is_empty());
    }

    #[test]
    fn where_a_point_belongs() {
        use town::*;
        let square = |level: u8, name: &str, from: (f32, f32), to: (f32, f32)| Area {
            level, reach: 0, name: name.into(), rings: vec![[(from.0, from.1), (to.0, from.1), (to.0, to.1), (from.0, to.1)].iter().map(|p| at(p.0, p.1)).collect()],
        };
        let middle = |level: u8, reach: u8, name: &str, east: f32| Area { level, reach, name: name.into(), rings: vec![vec![at(east, 0.0)]] };
        let all = [
            square(4, "Bremen", (-9000.0, -9000.0), (9000.0, 9000.0)),
            square(5, "Nobody says this", (-9000.0, -9000.0), (9000.0, 9000.0)),
            square(6, "BREMEN", (-9000.0, -9000.0), (9000.0, 9000.0)),
            square(9, "Mitte", (-900.0, -900.0), (900.0, 900.0)),
            square(10, "Schnoor", (-90.0, -90.0), (90.0, 90.0)),
            middle(8, 120, "bremen", 0.0),
            middle(8, 25, "Village", 9500.0),
            middle(9, 20, "Harbour", 3000.0),
        ];
        let town = Town::with("areas", &[], &[spot(Kind::House, 0, "A", "1", 0.0, 0.0)], &all);
        let b = |east: f32| town.0.belongs(at(east, 0.0));
        assert_eq!([b(10.0), b(500.0), b(2000.0), b(6000.0)], ["in Schnoor, Mitte, BREMEN", "in Mitte, BREMEN", "near Harbour, in BREMEN", "in BREMEN"]);
        assert_eq!([b(9400.0), b(20_000.0)], ["near Village", ""]);
        // A state that is a town has no border of a town, and the village next to it is not where somebody is.
        let town = Town::with("state", &[], &[], &[square(4, "Bremen", (-9000.0, -9000.0), (9000.0, 9000.0)), middle(8, 120, "Bremen", 0.0), middle(8, 25, "Village", 9500.0)]);
        assert_eq!(town.0.belongs(at(8500.0, 0.0)), "in Bremen");
        let (lat, lon) = Town::new("middle", &[], &[spot(Kind::House, 0, "A", "1", -3000.0, -3000.0), spot(Kind::House, 0, "A", "1", 3000.0, 3000.0)]).0.middle();
        assert!((lat - at(0.0, 0.0).0).abs() < 50_000 && (lon - at(0.0, 0.0).1).abs() < 90_000);
    }

    #[test]
    fn names_that_a_voice_can_say() {
        let t = |v: &[(&'static str, &'static str)]| called(&v.iter().copied().collect::<Tags>());
        assert_eq!([t(&[("name", "Osterstraße"), ("name:en", "Easter Street")]), t(&[("name", "Οδός Ερμού"), ("name:en", "Ermou Street")]), t(&[("name", "мост")])], ["Osterstraße", "Ermou Street", "мост"]);
        assert_eq!([t(&[("name", "নেতাজি সড়ক"), ("name:hi", "नेताजी"), ("name:sv", "Netaji Sarani")]), t(&[("name", "17")]), t(&[])], ["Netaji Sarani", "17", ""]);
    }

    #[test]
    fn meaning_of_tags() {
        let t = |v: &[(&'static str, &'static str)]| v.iter().copied().collect::<Tags>();
        let s = spot(&t(&[("highway", "crossing"), ("crossing", "traffic_signals"), ("traffic_signals:sound", "yes"), ("tactile_paving", "no")]), (0, 0));
        assert_eq!((s[0].kind, s[0].flags), (Kind::Crossing, LIGHTS | SOUND | NO_PAVING));
        assert_eq!(spot(&t(&[("highway", "crossing")]), (0, 0))[0].flags, 0, "nobody noted whether there is a light");
        assert_eq!(spot(&t(&[("highway", "crossing"), ("crossing", "unmarked")]), (0, 0))[0].flags, NO_LIGHTS);
        assert!(spot(&t(&[("highway", "crossing"), ("crossing", "no")]), (0, 0)).is_empty());
        assert!(spot(&t(&[("amenity", "bench")]), (0, 0)).is_empty());
        let s = spot(&t(&[("shop", "bakery"), ("name", "Backhaus"), ("addr:housenumber", "3"), ("addr:street", "Am Markt")]), (0, 0));
        assert_eq!((s.len(), s[0].more.as_str(), s[1].more.as_str()), (2, "bakery", "3"));
    }

    #[test]
    fn directions() {
        assert!((bearing((0, 0), (100, 0)) - 0.0).abs() < 0.1);
        assert!((bearing((0, 0), (0, 100)) - 90.0).abs() < 0.1);
        assert!((bearing((0, 0), (-100, -100)) - 225.0).abs() < 0.1);
    }
}
