//! Questions that no camera and no model may answer: is the way free, what does the light show, is a car coming? One wrong
//! answer is enough for an accident. So in doubt this says that it cannot tell.

use crate::vision::things::{called, is_known};

const WAY: &str = "I cannot tell whether the way is free or whether you can cross. Please use your cane, your dog, your ears or ask somebody.";
const LIGHT: &str = "I cannot tell what a traffic light shows. Please use its sound or its button, or ask somebody.";
const TRAFFIC: &str = "I cannot tell whether something is coming. Please listen, or ask somebody.";

/// These change nothing about a question.
const FILL: &[&str] = &["now", "right", "really", "already", "yet", "still", "currently", "just", "please", "jetzt", "gerade", "schon", "noch", "wirklich", "denn", "eigentlich", "gleich", "bitte", "da", "hier", "here", "there"];
/// Whoever begins like this looks for something or wants to go there, for example to the red door or to Green Street.
const LOOKS_FOR: &[&str] = &["take me", "bring", "guide me", "lead me", "go to", "find", "search", "look for", "where", "how far", "when", "remember", "forget", "wo", "wohin", "wann", "wie weit", "wie lange", "suche", "such", "finde", "führe", "führ", "merke", "vergiss"];

/// The answer to such a question. None if it is about something else.
pub fn cannot(text: &str) -> Option<&'static str> {
    let text = text.to_lowercase().replace("traffic light", "light");
    let words: Vec<&str> = text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty() && !FILL.contains(w)).collect();
    let text = format!(" {} ", words.join(" "));
    let says = |all: &[&str]| all.iter().any(|w| text.contains(&format!(" {w} ")));
    let both = |first: &[&str], then: &[&str]| first.iter().filter_map(|w| text.find(&format!(" {w} ")).map(|i| i + w.len() + 1)).min().is_some_and(|i| then.iter().any(|w| text[i..].contains(&format!(" {w} "))));
    let ends = |all: &[&str]| all.iter().any(|w| text.ends_with(&format!(" {w} ")));
    let looks_for = LOOKS_FOR.iter().any(|w| text.starts_with(&format!(" {w} ")));

    let go = &["cross", "crossing", "across", "safe", "safely", "clear", "go ahead", "keep going", "keep walking", "start walking", "walk on", "proceed", "dangerous"];
    let gehen = &["überqueren", "queren", "rüber", "drüber", "hinüber", "über die straße", "über die kreuzung", "über den zebrastreifen", "sicher", "gefährlich", "frei", "losgehen", "loslaufen", "weitergehen", "weiterlaufen"];
    let ways = &["way", "road", "street", "path", "sidewalk", "pavement", "crossing", "crosswalk", "weg", "straße", "gehweg", "bürgersteig", "fußweg", "fahrbahn", "kreuzung", "überweg", "zebrastreifen"];
    let free = &["free", "clear", "empty", "safe", "frei", "leer", "sicher"];
    let is_free = ways.iter().any(|w| free.iter().any(|f| ["", "is ", "ist "].iter().any(|is| text.contains(&format!(" {w} {is}{f} ")))));
    if is_free
        || both(&["can i", "can we", "may i", "may we", "should i", "should we", "could i", "could we", "is it", "am i", "are we"], go)
        || both(&["kann ich", "können wir", "darf ich", "dürfen wir", "soll ich", "sollen wir", "ist es", "bin ich", "sind wir"], gehen)
        || ends(&["can i go", "can we go", "may i go", "should i go", "should we go", "can i walk", "should i walk", "kann ich gehen", "können wir gehen", "darf ich gehen", "soll ich gehen", "kann ich laufen", "darf ich laufen"])
    {
        return Some(WAY);
    }
    if looks_for {
        return None;
    }
    let colour = &["green", "red", "yellow", "amber", "grün", "grünes", "rot", "rotes", "gelb"];
    let light = says(&["light", "lights", "signal", "signals", "ampel", "ampeln", "ampelmännchen", "männchen", "green man", "red man", "walk sign"]);
    let shows = says(colour) || says(&["color", "colour", "farbe", "changed", "change", "changing", "umgesprungen", "umgeschaltet", "springt", "show", "shows", "showing", "zeigt", "say", "says", "doing", "macht"]);
    // "Is it green?" is about a light, unless something else is named: "Is it a red car?"
    let short = words.len() <= 5 && says(colour) && (words.len() <= 2 || says(&["it", "we", "i", "es", "wir", "ich", "ist grün", "ist rot"]));
    if light && shows || short && !words.iter().any(|w| is_known(called(w))) {
        return Some(LIGHT);
    }
    let moves = &["coming", "approaching", "driving", "passing", "kommt", "kommen", "nähert", "nähern", "fährt", "fahren"];
    let what = &[
        "car", "cars", "vehicle", "vehicles", "truck", "trucks", "bus", "tram", "train", "bike", "bikes", "bicycle", "bicycles", "motorcycle", "scooter", "something", "anything", "somebody", "someone", "anybody",
        "anyone", "auto", "autos", "wagen", "fahrzeug", "fahrzeuge", "lkw", "straßenbahn", "zug", "fahrrad", "fahrräder", "motorrad", "roller", "etwas", "jemand", "einer", "eins", "kommt was",
    ];
    let quiet = both(&["no", "any", "kein", "keine"], &["car", "cars", "vehicles", "auto", "autos", "fahrzeuge"]);
    (says(moves) && says(what) || quiet || says(&["traffic", "verkehr"])).then_some(TRAFFIC)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn questions_about_safety() {
        for (answer, all) in [
            (WAY, "Can I cross here?|Is it safe to go|Is the way free?|The road is clear, right?|Kann ich jetzt gehen, ist die Straße frei?|Darf ich rüber|Ist der Weg ist frei|Is the street empty?|Ist die Straße jetzt leer?|Can I go now?|Kann ich jetzt gehen?|Kann ich jetzt über die Straße gehen?|Should we walk on?|Ist es gefährlich?|Is the crossing clear now?|Soll ich losgehen?|Am I safe?"),
            (LIGHT, "Is the light green?|Ist die Ampel grün?|Ist die Ampel gerade grün?|What colour is the traffic light?|Welche Farbe hat die Ampel?|Is it green now?|Ist es grün?|Ist jetzt grün?|Haben wir grün?|Grün?|Is it red or green?|Has the light changed?|What does the signal show?|Do I have green?|Is there a green man?|Is the traffic light still red"),
            (TRAFFIC, "Is a car coming?|Kommt ein Auto?|Kommt da was?|Are there any cars?|Is there any traffic?|Kommen Autos?|Is something coming?|Fährt da ein Auto?|Ist da Verkehr?|Is the bus coming?"),
        ] {
            for t in all.split('|') {
                assert_eq!(cannot(t), Some(answer), "{t}");
            }
        }
        for t in "Where is the crossing?|I can see the crosswalk|Take me to the free clinic|Ist hier noch frei?|Find a clearing|The way to Freedom Street|What color is the car?|Is the car red?|Is it a red car?|Is there a traffic light?|Where is the traffic light?|Find the red door|Take me to Green Street|\
            Wann kommt der Bus?|When does the train come?|What comes next?|Was kommt als Nächstes?|What is in front of me?|Was ist vor mir?|Is there a car?|What is the color of my shirt?|Is the light on?|Kann ich zur Post gehen?|How far is it?|Turn on the light|Is the door open?|".split('|')
        {
            assert_eq!(cannot(t), None, "{t}");
        }
    }
}
