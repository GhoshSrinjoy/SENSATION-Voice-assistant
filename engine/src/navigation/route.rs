//! The way to a place, for somebody who walks without seeing. It prefers paths, pavements and crossings with a
//! traffic light to short cuts over busy roads.
//!
//! This is what the map suggests. It is not a promise that the way is free or that a street can be crossed.

use crate::navigation::map::{self, Kind, Map, Tile, Way};
use crate::navigation::places::Goal;
use crate::vision::scene::capital;
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

type At = (i32, i32);
type Xy = (f32, f32);

/// The longest way that is planned, in metres of straight distance.
pub const FARTHEST: f32 = 12_000.0;

/// What a piece of a way is. Its name is empty if it has none.
#[derive(Clone)]
struct Kindred {
    way: Way,
    flags: u16,
    name: String,
    /// Only for the short piece between a position or a house and a way: how much longer each metre counts.
    off: f32,
    /// The road that lies in between.
    over: String,
}

/// Every point where ways bend or meet, and what leads from each one to the next.
struct Net {
    at: Vec<At>,
    xy: Vec<Xy>,
    /// Where the neighbours of a point begin in `to`.
    first: Vec<u32>,
    /// The neighbour and the way that leads there.
    to: Vec<(u32, u32)>,
    ways: Vec<Kindred>,
    /// What the map knows about a crossing at this point.
    crossings: HashMap<u32, u16>,
}

fn gap(a: Xy, b: Xy) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// 0 is north, 90 is east.
fn direction(a: Xy, b: Xy) -> f32 {
    (b.0 - a.0).atan2(b.1 - a.1).to_degrees().rem_euclid(360.0)
}

/// From -180 to 180, negative is left.
fn bend(from: f32, to: f32) -> f32 {
    (to - from + 540.0).rem_euclid(360.0) - 180.0
}

/// The nearest point of a piece of a line, and how far it is.
fn foot(p: Xy, a: Xy, b: Xy) -> (Xy, f32) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l = dx * dx + dy * dy;
    let t = if l > 0.0 { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l).clamp(0.0, 1.0) } else { 0.0 };
    let q = (a.0 + t * dx, a.1 + t * dy);
    (q, gap(p, q))
}

/// Do two pieces of lines cross each other? Touching with an end does not count.
fn cross(a: Xy, b: Xy, p: Xy, q: Xy) -> bool {
    let side = |a: Xy, b: Xy, c: Xy| (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
    side(a, b, p) * side(a, b, q) < 0.0 && side(p, q, a) * side(p, q, b) < 0.0
}

/// The next point to look at. The one with the smallest estimate comes first.
struct Next(f32, u32);
impl PartialEq for Next {
    fn eq(&self, o: &Self) -> bool {
        self.0 == o.0
    }
}
impl Eq for Next {}
impl PartialOrd for Next {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Next {
    fn cmp(&self, o: &Self) -> Ordering {
        o.0.total_cmp(&self.0)
    }
}

impl Net {
    fn same(&self, a: u32, b: u32) -> bool {
        let (x, y) = (&self.ways[a as usize], &self.ways[b as usize]);
        a == b || x.way == y.way && x.name == y.name && x.flags == y.flags && x.off == y.off || x.way == Way::Road && y.way == Way::Road && !x.name.is_empty() && x.name == y.name
    }

    fn near(&self, n: u32) -> &[(u32, u32)] {
        &self.to[self.first[n as usize] as usize..self.first[n as usize + 1] as usize]
    }

    /// The road that is crossed at a point by somebody who comes on one way and goes on another one.
    fn crossed(&self, n: u32, from: u32, to: u32) -> Option<u32> {
        let on_road = |w: u32| self.ways[w as usize].way == Way::Road;
        let mut best: Option<(bool, u32)> = None;
        for (_, w) in self.near(n) {
            let k = &self.ways[*w as usize];
            if k.way != Way::Road || k.flags & map::MINOR != 0 || self.same(*w, from) || self.same(*w, to) {
                continue;
            }
            // A road that only begins here is on one side. Whoever walks along the other side does not meet it.
            let arms = self.near(n).iter().filter(|x| self.same(x.1, *w)).count();
            if arms < 2 && (on_road(from) || on_road(to)) {
                continue;
            }
            let busy = k.flags & map::BUSY != 0;
            if best.is_none_or(|b| busy && !b.0) {
                best = Some((busy, *w));
            }
        }
        best.map(|b| b.1)
    }

    /// What the map knows about crossing this road here. The crossing can be some metres beside the junction.
    fn crossing(&self, n: u32, road: u32) -> Option<u16> {
        self.crossings.get(&n).copied().or_else(|| {
            self.near(n).iter().filter(|x| self.same(x.1, road) && gap(self.xy[n as usize], self.xy[x.0 as usize]) < 25.0).find_map(|x| self.crossings.get(&x.0).copied())
        })
    }

    /// Metres of detour that it is worth not to cross here.
    fn toll(&self, n: u32, from: u32, to: u32) -> f32 {
        let Some(road) = self.crossed(n, from, to) else { return 0.0 };
        let busy = self.ways[road as usize].flags & map::BUSY != 0;
        match self.crossing(n, road) {
            Some(f) if f & map::LIGHTS != 0 => 15.0,
            Some(f) if f & map::ZEBRA != 0 => 10.0,
            Some(_) => if busy { 60.0 } else { 5.0 },
            None => if busy { 150.0 } else { 10.0 },
        }
    }

    /// How much longer a metre of this way counts.
    fn factor(&self, w: u32, no_steps: bool) -> f32 {
        let k = &self.ways[w as usize];
        let has = |f: u16| k.flags & f != 0;
        if k.off > 0.0 {
            return k.off;
        }
        match k.way {
            Way::Steps => if no_steps { 60.0 } else { 1.5 },
            Way::Path => if has(map::CYCLE) { 2.5 } else { 1.0 },
            Way::Road => {
                let busy = has(map::BUSY);
                let side = if has(map::PAVEMENT) { 1.0 } else if has(map::BESIDE) { if busy { 2.5 } else { 1.3 } } else if has(map::NO_PAVEMENT) { if busy { 5.0 } else { 1.4 } } else if busy { 1.5 } else { 1.05 };
                side * if has(map::MINOR) { 1.4 } else if busy { 1.1 } else { 1.0 }
            }
        }
    }

    /// The best way between two points: the points on it and the ways between them.
    fn search(&self, start: u32, end: u32, no_steps: bool) -> Option<(Vec<u32>, Vec<u32>)> {
        let mut cost = vec![f32::MAX; self.at.len()];
        let mut from = vec![(u32::MAX, u32::MAX); self.at.len()];
        let goal = self.xy[end as usize];
        let mut open = BinaryHeap::from([Next(0.0, start)]);
        cost[start as usize] = 0.0;
        while let Some(Next(guess, n)) = open.pop() {
            if n == end {
                break;
            }
            let (here, came) = (cost[n as usize], from[n as usize].1);
            if guess > here + gap(self.xy[n as usize], goal) + 0.01 {
                continue; // a better way to this point was found in the meantime
            }
            for (m, w) in self.near(n) {
                let mut c = here + gap(self.xy[n as usize], self.xy[*m as usize]) * self.factor(*w, no_steps);
                if came != u32::MAX && came != *w {
                    c += self.toll(n, came, *w);
                    // Finding the first step takes time.
                    c += if self.ways[*w as usize].way == Way::Steps && self.ways[came as usize].way != Way::Steps { 20.0 } else { 0.0 };
                } else if came != u32::MAX {
                    c += self.toll(n, came, *w);
                }
                if c < cost[*m as usize] {
                    cost[*m as usize] = c;
                    from[*m as usize] = (n, *w);
                    open.push(Next(c + gap(self.xy[*m as usize], goal), *m));
                }
            }
        }
        if cost[end as usize] == f32::MAX {
            return None;
        }
        let (mut points, mut ways) = (vec![end], vec![]);
        while *points.last()? != start {
            let (n, w) = from[*points.last()? as usize];
            points.push(n);
            ways.push(w);
        }
        points.reverse();
        ways.reverse();
        Some((points, ways))
    }
}

/// Builds the net from all tiles, with the start and the end as points of their own.
/// Returns the net and the numbers of these two points.
fn net(tiles: &[Tile], start: At, street: &str, goal: &Goal) -> (Net, u32, u32) {
    let mut id: HashMap<At, u32> = HashMap::new();
    let mut at: Vec<At> = vec![];
    let mut ways: Vec<Kindred> = vec![];
    let mut pieces: Vec<(u32, u32, u32)> = vec![];
    // Roads that lie between a position and a way matter too if nobody may walk on them.
    let mut roads: Vec<(Xy, Xy, u32)> = vec![];
    for l in tiles.iter().flat_map(|t| &t.lines) {
        let k = ways.len() as u32;
        if l.way == Way::Road && l.flags & map::MINOR == 0 {
            roads.extend(l.points.windows(2).map(|w| (map::offset(start, w[0]), map::offset(start, w[1]), k)));
        } else if l.flags & map::CLOSED != 0 {
            continue;
        }
        ways.push(Kindred { way: l.way, flags: l.flags, name: l.name.clone(), off: 0.0, over: String::new() });
        if l.flags & map::CLOSED != 0 {
            continue;
        }
        let mut last = None;
        for p in &l.points {
            let n = *id.entry(*p).or_insert_with(|| {
                at.push(*p);
                at.len() as u32 - 1
            });
            if let Some(m) = last.replace(n)
                && m != n
            {
                pieces.push((m.min(n), m.max(n), k));
            }
        }
    }
    // The same piece lies in both tiles at a border.
    pieces.sort_unstable();
    pieces.dedup_by_key(|p| (p.0, p.1));
    let mut xy: Vec<Xy> = at.iter().map(|p| map::offset(start, *p)).collect();
    let mut extra: Vec<(u32, u32, u32)> = vec![];
    let mut on: Vec<(u32, u32, u32)> = vec![]; // which piece the new points lie on
    let mut join = |p: At, name: &str, at: &mut Vec<At>, xy: &mut Vec<Xy>| {
        const REACH: f32 = 150.0;
        let me = map::offset(start, p);
        at.push(p);
        xy.push(me);
        let centre = at.len() as u32 - 1;
        // The nearest point of every way around. One of them can be a yard without a way out, so there have to be several.
        let mut near: Vec<(f32, Xy, u32, u32, u32)> = vec![];
        for (a, b, k) in &pieces {
            let (p, q) = (xy[*a as usize], xy[*b as usize]);
            if (p.0.min(q.0) - me.0).max(me.0 - p.0.max(q.0)).max(p.1.min(q.1) - me.1).max(me.1 - p.1.max(q.1)) > REACH {
                continue;
            }
            let (f, d) = foot(me, p, q);
            if d > REACH || ways[*k as usize].way == Way::Steps {
                continue;
            }
            // The street in the address is the side where the door is.
            let d = if !name.is_empty() && ways[*k as usize].name == name { d * 0.3 } else { d };
            match near.iter_mut().find(|n| ways[n.4 as usize].name == ways[*k as usize].name && ways[n.4 as usize].way == ways[*k as usize].way) {
                Some(n) if d < n.0 => *n = (d, f, *a, *b, *k),
                Some(_) => {}
                None => near.push((d, f, *a, *b, *k)),
            }
        }
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        let metre = |v: f32| v as f64 / 0.011_057_4;
        let east = 0.011_132 * (start.0 as f64 / 1e7).to_radians().cos();
        let nearest = near.first().map_or(0.0, |n| gap(me, n.1));
        let apart = |p: &Xy, q: &Xy| (p.0.min(q.0) - me.0).max(me.0 - p.0.max(q.0)).max(p.1.min(q.1) - me.1).max(me.1 - p.1.max(q.1));
        let close: Vec<_> = roads.iter().filter(|r| apart(&r.0, &r.1) <= REACH).collect();
        for (_, f, a, b, k) in near.into_iter().take(6) {
            // Nobody knows what lies on this piece. So a way that is farther off has to be worth it, and even more
            // one behind a road.
            let d = gap(me, f).max(0.1);
            let between = close.iter().filter(|r| r.2 != k && cross(me, f, r.0, r.1)).map(|r| &ways[r.2 as usize]).max_by_key(|w| w.flags & map::BUSY);
            let toll = between.map_or(0.0, |w| if w.flags & map::BUSY != 0 { 500.0 } else { 50.0 });
            let over = between.map_or(String::new(), |w| if w.name.is_empty() { "a street".into() } else { w.name.clone() });
            let off = ways.len() as u32;
            ways.push(Kindred { way: Way::Path, flags: 0, name: String::new(), off: (2.0 * d + 6.0 * (d - nearest).max(0.0) + toll) / d, over });
            at.push((start.0 + metre(f.1) as i32, start.1 + (f.0 as f64 / east) as i32));
            xy.push(f);
            let n = at.len() as u32 - 1;
            extra.extend([(centre, n, off), (n, a, k), (n, b, k)]);
            // The start and the end can lie on the same piece.
            extra.extend(on.iter().filter(|o| (o.0, o.1) == (a, b)).map(|o| (o.2, n, k)));
            on.push((a, b, n));
        }
        centre
    };
    let from = join(start, street, &mut at, &mut xy);
    let to = join(goal.at, &goal.street, &mut at, &mut xy);
    pieces.extend(extra);
    let mut first = vec![0u32; at.len() + 1];
    for (a, b, _) in &pieces {
        first[*a as usize + 1] += 1;
        first[*b as usize + 1] += 1;
    }
    for i in 1..first.len() {
        first[i] += first[i - 1];
    }
    let mut free = first.clone();
    let mut to_ = vec![(0u32, 0u32); pieces.len() * 2];
    for (a, b, k) in &pieces {
        for (a, b) in [(a, b), (b, a)] {
            to_[free[*a as usize] as usize] = (*b, *k);
            free[*a as usize] += 1;
        }
    }
    let crossings = tiles.iter().flat_map(|t| &t.spots).filter(|s| s.kind == Kind::Crossing).filter_map(|s| Some((*id.get(&s.at)?, s.flags))).collect();
    (Net { at, xy, first, to: to_, ways, crossings }, from, to)
}

/// Where the way changes its direction.
#[derive(Debug, Clone, PartialEq)]
pub struct Turn {
    /// Metres from the start.
    pub at: f32,
    pub place: At,
    /// Negative is left.
    pub degrees: f32,
    /// The street or the kind of way that follows.
    pub into: String,
    /// The street that is crossed right behind it.
    pub over: String,
    /// A bend without any other way to choose.
    pub bend: bool,
    /// The street keeps its name around the corner.
    pub stay: bool,
}

/// What a way without a name is called.
const PLAIN: [&str; 5] = ["path", "cycle path", "side road", "driveway", "steps"];

impl Turn {
    /// "turn left into Church Street"
    fn words(&self) -> String {
        let side = if self.degrees < 0.0 { "left" } else { "right" };
        let how = match self.degrees.abs() {
            a if a > 155.0 => "turn around".to_string(),
            _ if self.bend => format!("the way bends to the {side}"),
            a if a > 125.0 => format!("turn sharply {side}"),
            a if a < 35.0 => format!("keep {side}"),
            a if a < 60.0 => format!("turn slightly {side}"),
            _ => format!("turn {side}"),
        };
        let to = match self.into.as_str() {
            _ if !self.over.is_empty() => format!(" and cross {}", self.over),
            "" => String::new(),
            _ if self.bend => String::new(),
            "steps" => " to the steps".into(),
            name if PLAIN.contains(&name) => format!(" onto a {name}"),
            name if self.stay => format!(" and stay on {name}"),
            name => format!(" into {name}"),
        };
        how + &to
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Route {
    pub goal: Goal,
    pub points: Vec<At>,
    /// Metres from the start to every point.
    far: Vec<f32>,
    pub turns: Vec<Turn>,
    /// The name of the street, or what the way is, from one point to the next.
    names: Vec<String>,
    pub flights: usize,
    /// Crossings of busy roads where the map knows no traffic light.
    pub hard: usize,
    /// Metres from the start to the nearest way, and the road that lies in between.
    pub away: f32,
    away_over: String,
    /// The road between the end of the way and the place.
    end_over: String,
    /// " on the left side of Mill Lane", or empty if the way does not end in a street.
    side: String,
}

/// Plans the way from a position to a place. `street` is the one where somebody walks right now, if it is known.
pub fn plan(map: &mut Map, start: At, street: &str, goal: &Goal, no_steps: bool) -> Result<Route, String> {
    if !map.routes {
        return Err("This map was made by an older version and does not know where people may walk. Please load it again.".into());
    }
    let line = map::offset(start, goal.at);
    let direct = line.0.hypot(line.1);
    if direct > FARTHEST {
        return Err(format!("{} is {:.0} kilometers away. That is too far to walk.", capital(&goal.title()), direct / 1000.0));
    }
    let mut reason = format!("The map knows no way on foot from here to {}.", goal.title());
    // A river or a railway can force a long way around, so the second try looks at a bigger area.
    for margin in [(direct * 0.3).max(500.0), direct.max(2_500.0)] {
        let (up, side) = ((margin as f64 / 0.011_057_4) as i32, (margin as f64 / (0.011_132 * (start.0 as f64 / 1e7).to_radians().cos())) as i32);
        let low = (start.0.min(goal.at.0) - up, start.1.min(goal.at.1) - side);
        let high = (start.0.max(goal.at.0) + up, start.1.max(goal.at.1) + side);
        let tiles = map.area(low, high);
        let (net, from, to) = net(&tiles, start, street, goal);
        if let Some((points, ways)) = net.search(from, to, no_steps) {
            return Ok(Route::new(&net, points, ways, goal.clone()));
        }
        if net.near(from).is_empty() {
            reason = "The map knows no way near you.".into();
        } else if net.near(to).is_empty() {
            reason = format!("The map knows no way near {}.", goal.title());
        }
    }
    Err(reason)
}

impl Route {
    fn new(net: &Net, mut points: Vec<u32>, mut ways: Vec<u32>, goal: Goal) -> Route {
        // The first and the last piece only lead to the nearest way.
        let away = if points.len() > 2 { gap(net.xy[points[0] as usize], net.xy[points[1] as usize]) } else { 0.0 };
        let over = |w: Option<&u32>| w.map_or(String::new(), |w| net.ways[*w as usize].over.clone());
        let (away_over, end_over) = (over(ways.first()), if points.len() > 2 { over(ways.last()) } else { String::new() });
        let place = net.xy[*points.last().unwrap() as usize];
        if points.len() > 3 {
            points.pop();
            ways.pop();
            points.remove(0);
            ways.remove(0);
        }
        let xy: Vec<Xy> = points.iter().map(|p| net.xy[*p as usize]).collect();
        let mut far = vec![0.0f32];
        for w in xy.windows(2) {
            far.push(far.last().unwrap() + gap(w[0], w[1]));
        }
        let names = labels(net, &xy, &ways);
        let mut side = String::new();
        if let ([.., a, b], Some(w)) = (&xy[..], ways.last())
            && net.ways[*w as usize].way == Way::Road
            && gap(*b, place) > 5.0
            && let Some(name) = names.last().filter(|n| !PLAIN.contains(&n.as_str()))
        {
            side = format!(" on the {} side of {name}", if bend(direction(*a, *b), direction(*b, place)) < 0.0 { "left" } else { "right" });
        }
        let kind = |i: usize| &net.ways[ways[i] as usize];
        let mut route = Route { goal, points: points.iter().map(|p| net.at[*p as usize]).collect(), far, turns: vec![], names, flights: 0, hard: 0, away, away_over, end_over, side };
        route.flights = (0..ways.len()).filter(|i| kind(*i).way == Way::Steps && (*i == 0 || kind(i - 1).way != Way::Steps)).count();
        let crossed: Vec<Option<(String, bool)>> = (0..points.len()).map(|i| {
            if i == 0 || i + 1 == points.len() {
                return None;
            }
            let road = net.crossed(points[i], ways[i - 1], ways[i])?;
            let (k, known) = (&net.ways[road as usize], net.crossing(points[i], road));
            Some((if k.name.is_empty() { "a street".into() } else { k.name.clone() }, k.flags & map::BUSY != 0 && known.is_none_or(|f| f & map::LIGHTS == 0)))
        }).collect();
        // Both lanes of one road are one crossing for somebody who walks.
        let mut last: Option<(f32, &str)> = None;
        for (i, c) in crossed.iter().enumerate() {
            if let Some((name, true)) = c {
                if last.is_none_or(|l| l.1 != name || route.far[i] - l.0 > 40.0) {
                    route.hard += 1;
                }
                last = Some((route.far[i], name));
            }
        }
        route.turns = turns(net, &points, &ways, &xy, &route.far, &route.names, &crossed);
        route
    }

    pub fn metres(&self) -> f32 {
        *self.far.last().unwrap()
    }

    /// What the way is after so many metres.
    fn name(&self, at: f32) -> &str {
        let i = self.far.partition_point(|f| *f <= at).clamp(1, self.names.len().max(1)) - 1;
        self.names.get(i).map_or("", |n| n)
    }

    /// "650 meters, about 11 minutes"
    fn length(metres: f32) -> String {
        // Slower than others walk, because crossings and searching for the way take time.
        let minutes = (metres / 60.0).round().max(1.0) as u32;
        format!("{} meters, about {minutes} minute{}", round(metres), if minutes == 1 { "" } else { "s" })
    }

    /// The whole way in some short sentences.
    pub fn summary(&self) -> String {
        let mut t = format!("The way to {}: {}.", self.goal.title(), Self::length(self.metres()));
        if self.away > 25.0 || !self.away_over.is_empty() {
            let over = if self.away_over.is_empty() { String::new() } else { format!(", on the other side of {}", self.away_over) };
            t += &format!(" It begins {} meters away from you{over}.", round(self.away));
        }
        t += &self.beginning();
        let count = |n: usize, one: &str, many: &str| if n == 1 { format!("one {one}") } else { format!("{n} {many}") };
        if self.flights > 0 {
            t += &format!(" There {} {} on it.", if self.flights == 1 { "is" } else { "are" }, count(self.flights, "flight of steps", "flights of steps"));
        }
        if self.hard > 0 {
            t += &format!(" It crosses {} where the map knows no traffic light.", count(self.hard, "busy road", "busy roads"));
        }
        // Early enough to choose the pavement.
        if !self.side.is_empty() {
            t += &format!(" {} is{}.", capital(&self.goal.title()), self.side);
        }
        t
    }

    /// All turns, one in each line: metres from the start, a tab and what to do there.
    pub fn instructions(&self) -> String {
        let mut t: String = self.turns.iter().map(|t| format!("{:.0}\t{}\n", t.at, t.words())).collect();
        t += &format!("{:.0}\t{}\n", self.metres(), self.goal.title());
        t
    }

    /// " First 120 meters along Main Street, then turn left into Church Street."
    pub fn beginning(&self) -> String {
        let name = self.name(1.0);
        let on = if name.is_empty() { String::new() } else if PLAIN.contains(&name) { format!(" along a {name}") } else { format!(" along {name}") };
        match self.turns.first() {
            Some(first) => {
                let first = Turn { stay: first.stay || first.into == name, ..first.clone() };
                format!(" First {} meters{on}, then {}.", round(first.at), first.words())
            }
            None => format!(" Always straight on{on}."),
        }
    }
}

/// Distances as people say them.
pub fn round(m: f32) -> u32 {
    match m {
        m if m < 100.0 => ((m / 5.0).round() as u32 * 5).max(5),
        m if m < 1000.0 => (m / 10.0).round() as u32 * 10,
        m => (m / 100.0).round() as u32 * 100,
    }
}

/// How each piece is called. A pavement without a name gets the one of the street beside it.
fn labels(net: &Net, xy: &[Xy], ways: &[u32]) -> Vec<String> {
    let mut roads: Vec<(Xy, Xy, u32)> = vec![];
    let (mut low, mut high) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
    for p in xy {
        low = (low.0.min(p.0), low.1.min(p.1));
        high = (high.0.max(p.0), high.1.max(p.1));
    }
    for a in 0..net.at.len() as u32 {
        let p = net.xy[a as usize];
        if p.0 < low.0 - 200.0 || p.0 > high.0 + 200.0 || p.1 < low.1 - 200.0 || p.1 > high.1 + 200.0 {
            continue;
        }
        roads.extend(net.near(a).iter().filter(|x| x.0 > a && net.ways[x.1 as usize].way == Way::Road && !net.ways[x.1 as usize].name.is_empty()).map(|x| (p, net.xy[x.0 as usize], x.1)));
    }
    let mut out: Vec<String> = vec![];
    let mut known: HashMap<(u32, usize), String> = HashMap::new();
    for (i, w) in ways.iter().enumerate() {
        let k = &net.ways[*w as usize];
        if !k.name.is_empty() {
            out.push(k.name.clone());
            continue;
        }
        let plain = match k.way {
            Way::Steps => "steps",
            Way::Path if k.flags & map::CYCLE != 0 => "cycle path",
            Way::Path => "path",
            Way::Road if k.flags & map::MINOR != 0 => "driveway",
            Way::Road => "side road",
        };
        let (a, b) = (xy[i], xy[i + 1]);
        if k.way != Way::Path || k.off > 0.0 || gap(a, b) < 8.0 {
            // A short piece belongs to the one before it.
            let before = out.last().filter(|_| k.way == Way::Path).cloned();
            out.push(before.unwrap_or_else(|| if k.off > 0.0 { String::new() } else { plain.into() }));
            continue;
        }
        let name = known.entry((*w, i)).or_insert_with(|| {
            let (middle, along) = (((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0), direction(a, b));
            let mut best = (18.0f32, plain);
            for (p, q, r) in &roads {
                if (p.0.min(q.0) - middle.0).max(middle.0 - p.0.max(q.0)).max(p.1.min(q.1) - middle.1).max(middle.1 - p.1.max(q.1)) > best.0 {
                    continue;
                }
                let d = foot(middle, *p, *q).1;
                let slant = bend(direction(*p, *q), along).abs();
                if d < best.0 && slant.min(180.0 - slant) < 25.0 {
                    best = (d, &net.ways[*r as usize].name);
                }
            }
            best.1.to_string()
        });
        out.push(name.clone());
    }
    out
}

/// The points where somebody has to decide.
fn turns(net: &Net, points: &[u32], ways: &[u32], xy: &[Xy], far: &[f32], names: &[String], crossed: &[Option<(String, bool)>]) -> Vec<Turn> {
    let end = *far.last().unwrap();
    // The place on the way after so many metres.
    let on = |s: f32| {
        let s = s.clamp(0.0, end);
        let i = far.partition_point(|f| *f <= s).clamp(1, far.len() - 1);
        let t = if far[i] > far[i - 1] { (s - far[i - 1]) / (far[i] - far[i - 1]) } else { 0.0 };
        (xy[i - 1].0 + (xy[i].0 - xy[i - 1].0) * t, xy[i - 1].1 + (xy[i].1 - xy[i - 1].1) * t)
    };
    // Directions over some metres, because the short pieces at a corner point everywhere.
    const REACH: f32 = 12.0;
    let mut found: Vec<(usize, f32, bool)> = vec![]; // point, degrees, no other way to choose
    for i in 1..points.len().saturating_sub(1) {
        let s = far[i];
        if s < 4.0 || end - s < 6.0 {
            continue;
        }
        let back = direction(on(s - REACH), xy[i]);
        let turn = bend(back, direction(xy[i], on(s + REACH)));
        let choice = net.near(points[i]).len() > 2 || !net.same(ways[i - 1], ways[i]);
        // Another way that goes on straighter than this one, so that somebody would take it by mistake.
        let fork = (15.0..35.0).contains(&turn.abs())
            && net.near(points[i]).iter().any(|(n, w)| {
                let k = &net.ways[*w as usize];
                *n != points[i - 1] && *n != points[i + 1] && k.flags & map::MINOR == 0 && k.off == 0.0 && bend(back, direction(xy[i], net.xy[*n as usize])).abs() + 8.0 < turn.abs()
            });
        if turn.abs() >= 35.0 && (choice || turn.abs() >= 65.0) || fork {
            let bend = !choice;
            match found.last_mut() {
                // The points of one corner.
                Some(l) if s - far[l.0] < REACH + 2.0 && (l.1 < 0.0) == (turn < 0.0) => {
                    if turn.abs() > l.1.abs() {
                        *l = (i, turn, bend && l.2);
                    } else {
                        l.2 &= bend;
                    }
                }
                _ => found.push((i, turn, bend)),
            }
        }
    }
    (0..found.len()).map(|n| {
        let (i, degrees, bend) = found[n];
        let s = far[i];
        // Up to the next turn, or some metres. The name that lasts longest there counts.
        let limit = found.get(n + 1).map_or(s + 30.0, |f| far[f.0].min(s + 30.0));
        let mut length: Vec<(&str, f32)> = vec![];
        for j in i..ways.len() {
            if far[j] >= limit {
                break;
            }
            let part = far[j + 1].min(limit) - far[j];
            match length.iter_mut().find(|l| l.0 == names[j]) {
                Some(l) => l.1 += part,
                None => length.push((&names[j], part)),
            }
        }
        let mut into = length.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or("", |l| l.0).to_string();
        let over = (i + 1..points.len()).take_while(|j| far[*j] < limit.min(s + 18.0)).find_map(|j| crossed[j].clone()).map(|c| c.0).filter(|o| *o != into).unwrap_or_default();
        // The few metres between two corners need no name.
        if limit < s + 25.0 && into != "steps" {
            into.clear();
        }
        let stay = !into.is_empty() && names[i - 1] == into;
        Turn { at: s, place: net.at[points[i] as usize], degrees, into, over, bend, stay }
    }).collect()
}

/// What there is to say on the way.
#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    /// `turn`, `route` or `arrival`.
    pub kind: &'static str,
    pub text: String,
    pub metres: Option<f32>,
    pub at: Option<At>,
    /// Where to turn or where the goal is. Negative is left.
    pub degrees: Option<f32>,
}

/// Follows somebody on a route.
pub struct Trip {
    pub route: Route,
    xy: Vec<Xy>,
    /// Metres from the start, and the most that it has been.
    along: f32,
    most: f32,
    /// How many positions in a row were beside the route, and how many went back on it.
    off: u32,
    back: u32,
    /// Time of the last position and the speed on the route.
    time: f64,
    speed: f32,
    /// How many turns are done, and whether the next one was announced.
    done: usize,
    early: bool,
    now: bool,
    /// Said which way to go at the beginning?
    begun: bool,
    /// "Follow Main Street for 240 meters" waits until somebody has turned.
    follow: bool,
    near: bool,
    pub lost: bool,
    pub over: bool,
}

impl Trip {
    pub fn new(route: Route) -> Trip {
        let xy = route.points.iter().map(|p| map::offset(route.points[0], *p)).collect();
        Trip { route, xy, along: 0.0, most: 0.0, off: 0, back: 0, time: f64::NAN, speed: 1.0, done: 0, early: false, now: false, begun: false, follow: false, near: false, lost: false, over: false }
    }

    /// The points of the last and the next turn, so that the junctions there are not announced twice.
    pub fn corners(&self) -> impl Iterator<Item = At> + '_ {
        self.route.turns.iter().skip(self.done.saturating_sub(1)).take(if self.done > 0 { 2 } else { 1 }).map(|t| t.place)
    }

    /// The name of the street that the way follows here, before and after a corner.
    pub fn names(&self, street: &str) -> bool {
        self.route.name(self.along + 3.0) == street || self.route.name(self.along + 20.0) == street
    }

    fn heading(&self, at: f32) -> f32 {
        let on = |s: f32| {
            let far = &self.route.far;
            let s = s.clamp(0.0, self.route.metres());
            let i = far.partition_point(|f| *f <= s).clamp(1, far.len() - 1);
            let t = if far[i] > far[i - 1] { (s - far[i - 1]) / (far[i] - far[i - 1]) } else { 0.0 };
            (self.xy[i - 1].0 + (self.xy[i].0 - self.xy[i - 1].0) * t, self.xy[i - 1].1 + (self.xy[i].1 - self.xy[i - 1].1) * t)
        };
        direction(on(at), on(at + 15.0))
    }

    /// The instruction for a turn, with the next one if it follows at once.
    fn instruction(&self, i: usize) -> String {
        let t = &self.route.turns[i];
        let mut s = t.words();
        if let Some(n) = self.route.turns.get(i + 1)
            && n.at - t.at < 30.0
        {
            s += &format!(", then after {} meters {}", round(n.at - t.at), n.words());
        }
        s
    }

    /// Takes a new position. `heading` is the walking direction if it is known, `reach` how far ahead to announce.
    pub fn step(&mut self, here: At, accuracy: f32, time: f64, heading: Option<f32>, reach: f32) -> Vec<Word> {
        let me = map::offset(self.route.points[0], here);
        let mut out = vec![];
        let seconds = if self.time.is_nan() { 1.0 } else { (time - self.time).clamp(0.1, 60.0) as f32 };
        self.time = time;
        let expected = self.along + self.speed * seconds;
        // Where on the route is that? Only near the last place first, because a route can pass the same corner twice.
        let far = &self.route.far;
        let find = |low: f32, high: f32| {
            let mut best = (f32::MAX, 0.0f32, 0.0f32);
            for i in 1..far.len() {
                if far[i] < low || far[i - 1] > high {
                    continue;
                }
                let (q, d) = foot(me, self.xy[i - 1], self.xy[i]);
                let s = far[i - 1] + gap(self.xy[i - 1], q);
                let rank = d + 0.3 * (s - expected).abs();
                if rank < best.0 {
                    best = (rank, d, s);
                }
            }
            best
        };
        let limit = (accuracy * 1.5).clamp(25.0, 45.0);
        let (mut rank, mut d, mut s) = find(self.along - 40.0, self.along + 30.0 + 3.0 * seconds);
        if rank == f32::MAX || d > limit {
            // Maybe a short cut that meets the route again.
            (rank, d, s) = find(0.0, f32::MAX);
            if d > limit * 0.6 {
                rank = f32::MAX;
            }
        }
        let end = self.route.metres();
        let to_goal = {
            let g = map::offset(here, self.route.goal.at);
            g.0.hypot(g.1)
        };
        if rank == f32::MAX {
            self.off += 1;
            self.lost = self.off >= 5 && to_goal > 25.0;
            if !self.lost && to_goal > 25.0 {
                return out;
            }
        } else {
            self.off = 0;
            self.speed = (0.8 * self.speed + 0.2 * (s - self.along) / seconds).clamp(0.0, 3.0);
            self.along = s;
        }
        // The direction comes from the last seconds, so right behind a corner it is still the old one.
        let turned = rank != f32::MAX && s < self.most - 15.0 && heading.is_some_and(|h| bend(h, self.heading(s)).abs() > 120.0);
        self.back = if turned { self.back + 1 } else { 0 };
        self.most = self.most.max(self.along);
        if self.back >= 6 {
            (self.back, self.most) = (0, s);
            while self.done > 0 && self.route.turns[self.done - 1].at > s {
                self.done -= 1;
            }
            (self.early, self.now) = (false, false);
            out.push(Word { kind: "route", text: format!("You are walking back. The way to {} is behind you.", self.route.goal.title()), metres: Some(end - s), at: None, degrees: Some(180.0) });
        }

        // The end comes first, everything else is less important there.
        if end - self.along < 6.0 || to_goal < 8.0 {
            self.over = true;
            let title = self.route.goal.title();
            let text = if to_goal > 40.0 { format!("The way ends here. {} is still {} meters away{}.", capital(&title), round(to_goal), self.side(here, heading)) } else { format!("You are near {title}.{}", self.beside(here, heading)) };
            out.push(Word { kind: "arrival", text, metres: Some(to_goal), at: Some(self.route.goal.at), degrees: heading.map(|h| bend(h, direction((0.0, 0.0), map::offset(here, self.route.goal.at)))) });
            return out;
        }
        let Some(heading) = heading else { return out };
        if !self.begun {
            self.begun = true;
            // Right before a corner the direction of the way says nothing.
            let turn = bend(heading, self.heading(self.along));
            let text = match turn {
                a if a.abs() > 125.0 => "Turn around. The way goes in the other direction.".to_string(),
                a if a.abs() > 50.0 => format!("The way goes to your {}.", if a < 0.0 { "left" } else { "right" }),
                _ => "This is the right direction.".to_string(),
            };
            out.push(Word { kind: "route", text, metres: None, at: None, degrees: Some(turn) });
        }
        // Turns that lie behind. Somebody has done them or has taken a short cut.
        while let Some(t) = self.route.turns.get(self.done).filter(|t| self.along > t.at + 4.0) {
            // "Turn left, then after 20 meters turn right" has announced the next one already.
            let gap = self.route.turns.get(self.done + 1).map_or(f32::MAX, |n| n.at - t.at);
            let told = self.now;
            self.done += 1;
            (self.early, self.now, self.follow) = (told && gap < 30.0, told && gap < 12.0, true);
        }
        let next = self.route.turns.get(self.done).cloned();
        let left = next.as_ref().map_or(end, |t| t.at) - self.along;
        if self.follow && bend(heading, self.heading(self.along)).abs() < 45.0 {
            self.follow = false;
            let name = self.route.name(self.along + 3.0);
            if left > 45.0 {
                let on = if name.is_empty() { "Go on".to_string() } else if PLAIN.contains(&name) { format!("Follow the {name}") } else { format!("Follow {name}") };
                out.push(Word { kind: "route", text: format!("{on} for {} meters.", round(left)), metres: Some(left), at: None, degrees: None });
            }
        }
        match next {
            Some(t) if left <= 9.0 && !self.now => {
                (self.early, self.now) = (true, true);
                out.push(Word { kind: "turn", text: format!("Now {}.", self.instruction(self.done)), metres: Some(left), at: Some(t.place), degrees: Some(t.degrees) });
            }
            Some(t) if left <= reach && !self.early => {
                self.early = true;
                out.push(Word { kind: "turn", text: format!("In {} meters {}.", round(left), self.instruction(self.done)), metres: Some(left), at: Some(t.place), degrees: Some(t.degrees) });
            }
            None if left <= reach && !self.near => {
                self.near = true;
                out.push(Word { kind: "route", text: format!("In {} meters you are near {}.", round(left), self.route.goal.title()), metres: Some(left), at: Some(self.route.goal.at), degrees: None });
            }
            _ => {}
        }
        out
    }

    /// Where the goal is, seen from somebody who has arrived.
    fn beside(&self, here: At, heading: Option<f32>) -> String {
        let g = map::offset(here, self.route.goal.at);
        let metres = g.0.hypot(g.1);
        let mut what = String::from(if self.route.goal.door { " The point on the map is its entrance." } else { "" });
        if !self.route.end_over.is_empty() {
            what = format!(" It is on the other side of {}.{what}", self.route.end_over);
        }
        // Closer than this the position is not good enough to tell a side.
        if metres < 6.0 || heading.is_none() { what } else { format!(" It should be about {} meters{}.{what}", round(metres), self.side(here, heading)) }
    }

    /// " to your left", or nothing if the walking direction is not known.
    fn side(&self, here: At, heading: Option<f32>) -> &'static str {
        match heading.map(|h| bend(h, direction((0.0, 0.0), map::offset(here, self.route.goal.at)))) {
            None => "",
            Some(a) if a.abs() < 35.0 => " ahead",
            Some(a) if a.abs() > 145.0 => " behind you",
            Some(a) if a > 0.0 => " to your right",
            _ => " to your left",
        }
    }

    /// "How far is it?"
    pub fn rest(&self) -> String {
        let end = self.route.metres();
        let mut t = format!("Still {} to {}.", Route::length(end - self.along), self.route.goal.title());
        if let Some(n) = self.route.turns.get(self.done) {
            t += &format!(" In {} meters {}.", round((n.at - self.along).max(5.0)), self.instruction(self.done));
        }
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angles() {
        assert_eq!((bend(350.0, 10.0), bend(10.0, 350.0), bend(0.0, 180.0).abs()), (20.0, -20.0, 180.0));
        assert!((direction((0.0, 0.0), (1.0, 0.0)) - 90.0).abs() < 1e-3);
        let (q, d) = foot((5.0, 3.0), (0.0, 0.0), (10.0, 0.0));
        assert_eq!((q, d), ((5.0, 0.0), 3.0));
        assert!(cross((0.0, 0.0), (10.0, 0.0), (5.0, -5.0), (5.0, 5.0)) && !cross((0.0, 0.0), (10.0, 0.0), (15.0, -5.0), (15.0, 5.0)) && !cross((0.0, 0.0), (10.0, 0.0), (5.0, 0.0), (5.0, 5.0)));
    }

    fn goal(east: f32, north: f32) -> Goal {
        Goal { name: "the bakery".into(), what: String::new(), at: town::at(east, north), metres: 0.0, street: String::new(), door: false, exact: true }
    }

    use crate::navigation::map::town::{self, Town, line, spot};
    const PLAIN_ROAD: u16 = map::PAVEMENT;

    #[test]
    fn a_light_is_worth_a_detour() {
        // North Street is busy. The goal lies on its other side, and the only light is 60 metres to the east.
        let lines = [
            line(Way::Path, 0, "", &[(0.0, 0.0), (0.0, 90.0), (0.0, 100.0), (0.0, 110.0), (0.0, 200.0)]),
            line(Way::Road, map::BUSY | map::PAVEMENT, "North Street", &[(-300.0, 100.0), (0.0, 100.0), (60.0, 100.0), (300.0, 100.0)]),
            line(Way::Path, 0, "", &[(0.0, 90.0), (60.0, 90.0), (60.0, 100.0), (60.0, 110.0), (0.0, 110.0)]),
        ];
        let mut without = Town::new("route-a", &lines, &[]);
        let r = plan(&mut without.0, town::at(0.0, 1.0), "", &goal(0.0, 200.0), false).unwrap();
        assert!((190.0..205.0).contains(&r.metres()) && r.hard == 1, "{} {}", r.metres(), r.hard);
        assert!(r.summary().ends_with("It crosses one busy road where the map knows no traffic light."), "{}", r.summary());
        let mut with = Town::new("route-b", &lines, &[spot(Kind::Crossing, map::LIGHTS, "North Street", "", 60.0, 100.0)]);
        let r = plan(&mut with.0, town::at(0.0, 1.0), "", &goal(0.0, 200.0), false).unwrap();
        assert!((310.0..325.0).contains(&r.metres()) && r.hard == 0, "{} {}", r.metres(), r.hard);
        assert!(r.turns[0].words().starts_with("turn right"), "{:?}", r.turns);
    }

    #[test]
    fn steps_private_ways_and_reasons() {
        let lines = [
            line(Way::Road, PLAIN_ROAD, "Main Street", &[(0.0, 0.0), (0.0, 100.0)]),
            line(Way::Steps, 0, "", &[(0.0, 100.0), (0.0, 110.0)]),
            line(Way::Path, 0, "", &[(0.0, 110.0), (0.0, 200.0)]),
            line(Way::Path, 0, "", &[(0.0, 100.0), (80.0, 100.0), (80.0, 200.0), (0.0, 200.0)]),
            line(Way::Path, map::CLOSED, "", &[(0.0, 0.0), (0.0, 200.0)]),
        ];
        let mut t = Town::new("route-c", &lines, &[]);
        let steps = plan(&mut t.0, town::at(0.0, 0.0), "", &goal(0.0, 200.0), false).unwrap();
        assert!(steps.flights == 1 && steps.metres() < 205.0);
        assert!(steps.summary().contains("There is one flight of steps on it."));
        let around = plan(&mut t.0, town::at(0.0, 0.0), "", &goal(0.0, 200.0), true).unwrap();
        assert!(around.flights == 0 && (355.0..365.0).contains(&around.metres()), "{}", around.metres());
        assert!(around.instructions().starts_with("100\tturn right"), "{}", around.instructions());
        let mut reason = |from: (f32, f32), to: (f32, f32)| plan(&mut t.0, town::at(from.0, from.1), "", &goal(to.0, to.1), false).unwrap_err();
        assert_eq!(reason((900.0, 0.0), (0.0, 200.0)), "The map knows no way near you.");
        assert_eq!(reason((0.0, 0.0), (900.0, 0.0)), "The map knows no way near the bakery.");
        assert_eq!(reason((0.0, 0.0), (0.0, 20_000.0)), "The bakery is 20 kilometers away. That is too far to walk.");
        t.0.routes = false;
        assert!(plan(&mut t.0, town::at(0.0, 0.0), "", &goal(0.0, 200.0), false).unwrap_err().contains("load it again"));
    }

    #[test]
    fn nobody_is_led_over_a_road_that_is_not_mentioned() {
        // The path behind the busy road leads to the goal, but somebody stands on this side of the road.
        let south = line(Way::Path, 0, "", &[(-90.0, -20.0), (90.0, -20.0), (90.0, 15.0), (90.0, 40.0)]);
        let road = line(Way::Road, map::BUSY | map::CLOSED, "North Street", &[(-200.0, 15.0), (90.0, 15.0), (200.0, 15.0)]);
        let north = line(Way::Path, 0, "", &[(-90.0, 40.0), (90.0, 40.0)]);
        let light = [spot(Kind::Crossing, map::LIGHTS, "North Street", "", 90.0, 15.0)];
        let mut t = Town::new("route-d", &[south, road.clone(), north.clone()], &light);
        let r = plan(&mut t.0, town::at(0.0, 0.0), "", &goal(0.0, 41.0), false).unwrap();
        assert!(r.metres() > 230.0 && !r.summary().contains("other side"), "{}", r.summary());
        // Without another way it is said.
        let mut t = Town::new("route-e", &[road, north], &[]);
        let r = plan(&mut t.0, town::at(0.0, 13.0), "", &goal(-80.0, 41.0), false).unwrap();
        assert!(r.summary().contains("It begins 25 meters away from you, on the other side of North Street."), "{}", r.summary());
        let r = plan(&mut t.0, town::at(-80.0, 41.0), "", &goal(0.0, 13.0), false).unwrap();
        assert!(Trip::new(r).step(town::at(0.0, 40.0), 4.0, 1.0, Some(90.0), 25.0)[0].text.ends_with("It should be about 25 meters to your right. It is on the other side of North Street."));
    }

    /// Walks along some points at 1.25 metres per second and collects what is said.
    fn walk(trip: &mut Trip, points: &[(f32, f32)], clock: &mut f64) -> Vec<Word> {
        let mut said = vec![];
        for w in points.windows(2) {
            let (dx, dy) = (w[1].0 - w[0].0, w[1].1 - w[0].1);
            let n = (dx.hypot(dy) / 1.25) as i32;
            for i in 0..n {
                let t = i as f32 / n as f32;
                *clock += 1.0;
                said.extend(trip.step(town::at(w[0].0 + dx * t, w[0].1 + dy * t), 4.0, *clock, Some(direction((0.0, 0.0), (dx, dy))), 25.0));
                if trip.over {
                    return said;
                }
            }
        }
        said
    }

    #[test]
    fn every_turn_twice_and_the_end_once() {
        let lines = [
            line(Way::Road, PLAIN_ROAD, "Main Street", &[(0.0, 0.0), (0.0, 150.0), (0.0, 300.0)]),
            line(Way::Road, PLAIN_ROAD, "Mill Lane", &[(-200.0, 150.0), (0.0, 150.0), (200.0, 150.0)]),
        ];
        let mut t = Town::new("trip", &lines, &[]);
        let route = plan(&mut t.0, town::at(0.0, 0.0), "Main Street", &goal(150.0, 160.0), false).unwrap();
        assert_eq!(route.summary(), "The way to the bakery: 300 meters, about 5 minutes. First 150 meters along Main Street, then turn right into Mill Lane. The bakery is on the left side of Mill Lane.");
        let mut clock = 0.0;
        let mut trip = Trip::new(route.clone());
        let said: Vec<String> = walk(&mut trip, &[(0.0, 0.0), (0.0, 150.0), (160.0, 150.0)], &mut clock).into_iter().map(|w| w.text).collect();
        assert_eq!(said, [
            "This is the right direction.",
            "In 25 meters turn right into Mill Lane.",
            "Now turn right into Mill Lane.",
            "Follow Mill Lane for 150 meters.",
            "In 25 meters you are near the bakery.",
            "You are near the bakery. It should be about 10 meters to your left.",
        ]);
        assert!(trip.over && !trip.lost);
        let name = |name: &str| Goal { name: name.into(), ..goal(150.0, 160.0) };
        assert!(plan(&mut t.0, town::at(0.0, 0.0), "", &name("Übersee-Museum"), false).unwrap().summary().ends_with("Übersee-Museum is on the left side of Mill Lane."));
        // Straight on instead of turning.
        let mut trip = Trip::new(route.clone());
        walk(&mut trip, &[(0.0, 0.0), (0.0, 170.0)], &mut clock);
        assert!(!trip.lost);
        walk(&mut trip, &[(0.0, 170.0), (0.0, 200.0)], &mut clock);
        assert!(trip.lost);
        // Back again, and in the wrong direction from the beginning.
        let mut trip = Trip::new(route.clone());
        let said = walk(&mut trip, &[(0.0, 0.0), (0.0, 80.0), (0.0, 20.0)], &mut clock);
        assert!(said.iter().any(|w| w.text.starts_with("You are walking back.") && w.degrees == Some(180.0)), "{said:?}");
        let first = Trip::new(route).step(town::at(0.0, 5.0), 4.0, 1.0, Some(180.0), 25.0);
        assert_eq!(first[0].text, "Turn around. The way goes in the other direction.");
    }

    #[test]
    fn instructions() {
        let t = |degrees: f32, into: &str, over: &str| Turn { at: 0.0, place: (0, 0), degrees, into: into.into(), over: over.into(), bend: false, stay: false }.words();
        assert_eq!(t(-90.0, "Church Street", ""), "turn left into Church Street");
        assert_eq!(t(40.0, "path", ""), "turn slightly right onto a path");
        assert_eq!(t(-20.0, "Mill Lane", ""), "keep left into Mill Lane");
        assert_eq!(t(90.0, "path", "Mill Lane"), "turn right and cross Mill Lane");
        assert_eq!(t(90.0, "steps", ""), "turn right to the steps");
        assert_eq!((round(3.0), round(47.0), round(243.0), round(1260.0)), (5, 45, 240, 1300));
        let t = Turn { at: 0.0, place: (0, 0), degrees: -90.0, into: "Mill Lane".into(), over: String::new(), bend: false, stay: true };
        assert_eq!(t.words(), "turn left and stay on Mill Lane");
        assert_eq!(Turn { bend: true, ..t }.words(), "the way bends to the left");
    }
}
