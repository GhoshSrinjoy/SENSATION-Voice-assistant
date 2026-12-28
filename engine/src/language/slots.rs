//! Conservative phrase parsing for unseen slots. Requests needing more context return None.
use crate::language::router::{normal, number};
use std::collections::HashMap;
#[derive(Default)]
pub struct Names {
    apps: HashMap<String, String>,
    places: HashMap<String, String>,
}
impl Names {
    pub fn application(&self, key: &str) -> Option<&str> {
        self.apps.get(key).map(|name| name.as_str())
    }
    pub fn from_training(slots: &HashMap<String, (String, String)>) -> Self {
        let mut out = Self::default();
        for (t, a) in slots.values() {
            if a.is_empty() {
                continue;
            }
            let dict = match t.as_str() {
                "time" => &mut out.places,
                "open" | "close" | "switch" => &mut out.apps,
                _ => continue,
            };
            let k = normal(a);
            if !k.is_empty() {
                dict.entry(k)
                    .and_modify(|x| {
                        if a < x {
                            *x = a.clone()
                        }
                    })
                    .or_insert_with(|| a.clone());
            }
        }
        out
    }
    pub fn extract(&self, t: &str, w: &[&str]) -> Option<String> {
        let dict = if t == "time" {
            &self.places
        } else {
            &self.apps
        };
        let mut found: Option<String> = None;
        let mut i = 0;
        while i < w.len() {
            let mut j = i + 1;
            for k in (i + 1..=(i + 5).min(w.len())).rev() {
                let key = w[i..k].join(" ");
                if let Some(name) = dict.get(&key) {
                    if found.is_some() {
                        return None;
                    }
                    found = Some(name.clone());
                    j = k;
                    break;
                }
            }
            i = j;
        }
        found
    }
}

pub fn keys(w: &[&str]) -> Option<String> {
    let has = |words: &str| words.split(' ').any(|a| w.contains(&a));
    let code = if has("ctrl strg steuerung control") {
        let shift = has("shift umschalt umschalttaste");
        let last = *w.iter().rev().find(|x| {
            matches!(
                **x,
                "a" | "c"
                    | "s"
                    | "p"
                    | "z"
                    | "y"
                    | "n"
                    | "f"
                    | "x"
                    | "v"
                    | "w"
                    | "t"
                    | "home"
                    | "end"
                    | "ende"
                    | "pos1"
            )
        })?;
        let key = match last {
            "ende" => "end",
            "pos1" => "home",
            _ => last,
        };
        if shift && !matches!(key, "z" | "s" | "t") {
            return None;
        }
        return Some(format!("ctrl+{}{key}", if shift { "shift+" } else { "" }));
    } else if has("alt") {
        if has("tab tabulator") {
            "alt+tab"
        } else if has("left links") {
            "alt+left"
        } else if has("right rechts") {
            "alt+right"
        } else if has("f4") || has("f") && has("four vier 4") {
            "alt+f4"
        } else {
            return None;
        }
    } else if has("copy kopieren kopiere kopier") {
        "ctrl+c"
    } else if has("paste einfügen einfüge füge füg") {
        "ctrl+v"
    } else if has("cut ausschneiden schneide schneid") {
        "ctrl+x"
    } else if has("redo wiederherstellen") || has("stell stelle") && has("wieder") {
        "ctrl+y"
    } else if has("undo rückgängig widerrufe widerrufen") {
        "ctrl+z"
    } else if has("save speichern speicher speichere") {
        if has("as unter") {
            "ctrl+shift+s"
        } else {
            "ctrl+s"
        }
    } else if has("print drucken druck drucke") {
        "ctrl+p"
    } else if has("select markieren markiere markier wähle") && has("all alles gesamten ganze") {
        "ctrl+a"
    } else if has("find search suche suchen such") {
        "ctrl+f"
    } else if has("new neues neuen neuer neue") && has("tab registerkarte reiter") {
        "ctrl+t"
    } else if has("new neues neuen neuer neue") && has("window document dokument fenster") {
        "ctrl+n"
    } else if has("close schließe schließ schließen") && has("tab registerkarte reiter") {
        "ctrl+w"
    } else if has("tab tabulator tabulatortaste feld field") {
        if has("shift previous vorherigen back zurück umschalt umschalttaste") {
            "shift+tab"
        } else {
            "tab"
        }
    } else if has("esc escape") {
        "esc"
    } else if has("enter return eingabetaste eingabe") {
        "enter"
    } else if has("backspace rückschritt rückstelltaste")
        || has("last letzten letzte") && has("character letter buchstaben zeichen")
    {
        "backspace"
    } else if has("delete entfernen entf lösche lösch löschen") {
        "delete"
    } else if has("space spacebar leertaste leerzeichen") {
        "space"
    } else if has("zeilenanfang") || has("line zeile") && has("anfang start beginning") {
        "home"
    } else if has("zeilenende") || has("line zeile") && has("end ende") {
        "end"
    } else if has("top dokumentanfang")
        || has("anfang start beginning") && has("document dokuments dokument")
    {
        "ctrl+home"
    } else if has("bottom dokumentende") || has("ende end") && has("document dokuments dokument") {
        "ctrl+end"
    } else if has("browser") && has("forward vor weiter") {
        "alt+right"
    } else if has("browser") && has("back zurück") {
        "alt+left"
    } else if has("left links") {
        "left"
    } else if has("right rechts") {
        "right"
    } else if has("up oben hoch") {
        if has("page seite scroll scrolle") {
            "pageup"
        } else {
            "up"
        }
    } else if has("down unten") {
        if has("page seite scroll scrolle") {
            "pagedown"
        } else {
            "down"
        }
    } else if has("windows win startmenü") || has("start") && has("menu") {
        if has("e") { "win+e" } else { "win" }
    } else if has("reload refresh aktualisieren aktualisiere") || has("neu") && has("laden lade") {
        "f5"
    } else {
        for (i, s) in w.iter().enumerate() {
            let Some(x) = s.strip_prefix('f') else {
                continue;
            };
            let Some(n) = number(if x.is_empty() { w.get(i + 1)? } else { x }) else {
                continue;
            };
            if (1..=12).contains(&n) {
                return Some(format!("f{n}"));
            }
        }
        return None;
    };
    Some(code.to_owned())
}

pub fn alarm(t: &str, w: &[&str]) -> Option<String> {
    let has = |terms: &str| terms.split(' ').any(|x| w.contains(&x));
    let s = w.join(" ");
    if has(
        "halb halbe viertel quarter half vor nach to before after remember remind erinnerung erinnere every jeden täglich until snooze schlummern",
    ) && !s.contains("to wake")
    {
        return None;
    }
    if has(
        "januar january february februar march märz april may mai june juni july juli august september oktober october november dezember december",
    ) {
        return None;
    }
    let mut nums = Vec::new();
    for x in w {
        if matches!(*x, "a" | "an" | "einer" | "eine" | "einen" | "ein") {
            continue;
        }
        if let Some(n) = number(x) {
            nums.push(n)
        }
    }
    let mut day = "";
    for (alias, d) in [
        ("tomorrow morgen", "+1"),
        ("übermorgen", "+2"),
        ("monday montag", "mon"),
        ("tuesday dienstag", "tue"),
        ("wednesday mittwoch", "wed"),
        ("thursday donnerstag", "thu"),
        ("friday freitag", "fri"),
        ("saturday samstag", "sat"),
        ("sunday sonntag", "sun"),
    ] {
        if has(alias) && t == "alarm" && !(d == "+1" && s.contains("am morgen")) {
            if !day.is_empty() {
                return None;
            }
            day = d;
        }
    }
    if nums.is_empty() && has("noon mittag") {
        nums.push(12)
    }
    if nums.is_empty() && has("midnight mitternacht") {
        nums.push(0)
    }
    if nums.is_empty() && has("ein") && s.contains("ein uhr") {
        nums.push(1)
    }
    if nums.is_empty() {
        if has("uhr at um for für time") {
            return None;
        }
        if has("wecker alarm alarms") && w.len() <= 6 {
            return Some(day.to_owned());
        }
        return None;
    }
    if nums.len() > 2 {
        return None;
    }
    let mut hour = nums[0];
    let minute = nums.get(1).copied().unwrap_or(0);
    if hour > 23 || minute > 59 {
        return None;
    }
    let pm = has("pm evening afternoon tonight abend abends nachmittags nachmittag")
        || s.contains("p m");
    let am = has("morning mornings morgens früh")
        || s.contains("a m")
        || s.contains("am morgen")
        || (has("am")
            && !has(
                "uhr wecker alarmzeit um dienstag montag mittwoch donnerstag freitag samstag sonntag",
            ));
    if pm && am || (pm || am) && hour > 12 {
        return None;
    }
    let ambiguous =
        hour > 0 && hour <= 12 && !pm && !am && !has("noon mittag midnight mitternacht");
    if pm && hour < 12 {
        hour += 12
    } else if am && hour == 12 {
        hour = 0
    }
    let mut value = format!("{hour:02}:{minute:02}{}", if ambiguous { "?" } else { "" });
    if !day.is_empty() {
        value.push(' ');
        value.push_str(day)
    }
    Some(value)
}
