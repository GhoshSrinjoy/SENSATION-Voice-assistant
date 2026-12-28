//! What the names of a detector mean for somebody who walks: how it is called, what it is and how big it usually is.

use crate::vision::scene::{Class, Group};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// The names of the public detectors in the order of their numbers.
pub fn labels(name: &str) -> Option<Vec<&'static str>> {
    let list = match name {
        "coco" => include_str!("labels/coco.txt"),
        "objects365" => include_str!("labels/objects365.txt"),
        _ => return None,
    };
    Some(list.lines().collect())
}

/// The names of people, animals, vehicles and obstacles.
pub fn often_in_the_way() -> impl Iterator<Item = &'static str> {
    let lines = include_str!("things.txt").lines().filter(|l| !l.starts_with(['#', '=']));
    lines.filter_map(|l| l.split_once('|')).filter(|l| ["person", "vehicle", "obstacle"].iter().any(|g| l.1.trim_start().starts_with(g))).map(|l| l.0.trim_end())
}

struct Table {
    known: HashMap<String, Class>,
    /// What people say, and the name for it.
    said: HashMap<&'static str, &'static str>,
    /// The other 250 names that the public models know, from apple to zebra. Nobody walks into one of these. If one seems
    /// to be in the way, it is something else that looks like it, and then "something" confuses less than "donut".
    never: HashSet<String>,
    /// Names of things that stand only in buildings.
    inside: HashSet<String>,
}

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| {
        let (mut known, mut said, mut large, mut inside) = (HashMap::new(), HashMap::new(), HashSet::new(), HashSet::new());
        for line in include_str!("things.txt").lines().filter(|l| !l.starts_with('#')) {
            if let Some(names) = line.strip_prefix("= ") {
                large.extend(names.split(',').map(plain));
                continue;
            }
            if let Some(names) = line.strip_prefix("- ") {
                inside.extend(names.split(',').map(plain));
                continue;
            }
            let mut parts = line.split('|').map(str::trim).chain(["", ""]);
            let [name, what, others, words] = [(); 4].map(|_| parts.next().unwrap_or(""));
            let what: Vec<&str> = what.split_whitespace().collect();
            let size = |i: usize| what.get(i).and_then(|v| v.parse().ok()).unwrap_or(0.0);
            let group = ["quiet", "obstacle", "person", "vehicle", "landmark", "worn"].iter().position(|g| Some(g) == what.first());
            let class = Class { name: name.into(), group: Group::from_number(group.unwrap_or(0) as u32).unwrap_or(Group::Quiet), width: size(1), height: size(2) };
            for n in std::iter::once(name).chain(others.split(',').map(str::trim)).filter(|n| !n.is_empty()) {
                known.insert(n.to_string(), class.clone());
            }
            said.extend(words.split(',').map(str::trim).filter(|w| !w.is_empty()).map(|w| (w, name)));
        }
        let all = ["coco", "objects365"].into_iter().filter_map(labels).flatten().map(plain);
        let never = all.filter(|n| !known.contains_key(n) && !large.contains(n)).collect();
        Table { known, said, never, inside }
    })
}

fn plain(label: &str) -> String {
    label.to_lowercase().replace('_', " ").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What the label of a detector means. Unknown labels are quiet and keep their name.
pub fn thing(label: &str) -> Class {
    let (key, t) = (plain(label), table());
    t.known.get(&key).cloned().unwrap_or_else(|| Class {
        name: key.split('/').next().unwrap_or("").into(),
        group: Group::Quiet,
        width: 0.0,
        height: if t.never.contains(&key) { 0.1 } else { 0.0 },
    })
}

/// Does this stand only in buildings?
pub fn only_inside(label: &str) -> bool {
    table().inside.contains(&plain(label))
}

/// Is this the name of a thing that a camera can find in a street or a building?
pub fn is_known(name: &str) -> bool {
    table().known.contains_key(name)
}

/// The name of what people call by another word, also in German: "Tür" and "exit" are a door.
pub fn called(words: &str) -> &str {
    table().said.get(words).copied().unwrap_or(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_sizes() {
        for (label, name, group, height) in [
            ("Sports Car", "car", Group::Vehicle, 1.5),
            ("traffic_light", "traffic light", Group::Landmark, 0.0),
            ("Donut", "donut", Group::Quiet, 0.1),
            ("Cabinet/shelf", "cabinet", Group::Quiet, 0.0),
            ("Leather Shoes", "shoes", Group::Worn, 0.0),
            ("Spaceship", "spaceship", Group::Quiet, 0.0),
        ] {
            let t = thing(label);
            assert_eq!((t.name.as_str(), t.group, t.height), (name, group, height), "{label}");
        }
        assert_eq!((labels("coco").unwrap().len(), labels("objects365").unwrap().len()), (80, 366));
        assert!(is_known("sofa") && !is_known("donut"));
        assert_eq!(["Refrigerator", "bed", "person", "couch"].map(only_inside), [true, true, false, false]);
        assert!(table().inside.iter().all(|n| ["coco", "objects365"].iter().any(|l| labels(l).unwrap().iter().any(|m| plain(m) == *n))), "a name that no detector gives");
        assert_eq!([called("tür"), called("exit"), called("schlüssel"), called("unicorn"), called("")], ["door", "door", "key", "unicorn", ""]);
    }
}
