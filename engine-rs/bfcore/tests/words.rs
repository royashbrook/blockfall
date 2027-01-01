//! What the game says to a child (#364): never cut off, and nothing to stumble over.
use bfcore::abi::*;
use std::path::Path;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// Words from the first hour that were too hard, or that only a grown-up game uses.
const HARD: [&str; 27] = [
    "ward", "settlement", "garrison", "portcullis", "palisade", "sanctuary", "assault", "siege", "charges", "conducts",
    "muster", "reinforce", "restore", "awaken", "reclaim", "donate", "craft ", "befriend", "gather", "acquire",
    "streets", "arc", "objective", "barrens", "accepted", "recovered", "eventually",
];

fn hard_words(text: &str) -> Vec<&'static str> {
    let low = format!(" {} ", text.to_lowercase().replace(|c: char| !c.is_alphanumeric(), " "));
    HARD.into_iter().filter(|w| low.contains(&format!(" {} ", w.trim()))).collect()
}

fn json(path: &str) -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(format!("{ROOT}/content/{path}")).unwrap()).unwrap()
}

/// Every text in quotes in the engine that is a sentence, outside of tests and comments.
fn sentences() -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut files = vec![Path::new(ROOT).join("engine-rs/bfcore/src/session.rs")];
    files.extend(std::fs::read_dir(format!("{ROOT}/engine-rs/bfcore/src/world")).unwrap().flatten().map(|f| f.path()));
    for file in files {
        let name = file.file_name().unwrap().to_str().unwrap().to_string();
        // The terminal has room for longer lines, and a player who likes to read them.
        if name.ends_with("_tests.rs") || name.starts_with("terminal") {
            continue;
        }
        let code = std::fs::read_to_string(&file).unwrap();
        let code = code.split("#[cfg(test)]").next().unwrap();
        for line in code.lines().map(str::trim).filter(|l| !l.starts_with("//") && !l.contains("assert") && !l.contains("expect(")) {
            for text in line.split('"').skip(1).step_by(2) {
                if text.contains(' ') && text.trim_end().ends_with(['.', '!', '?']) {
                    out.push((name.clone(), text.to_string()));
                }
            }
        }
    }
    out
}

#[test]
fn no_message_is_cut_off_and_all_are_plain() {
    let all = sentences();
    assert!(all.len() > 40, "control: the messages are found, {}", all.len());
    let mut bad = Vec::new();
    for (file, text) in &all {
        // Numbers and names go in where {} is.
        if text.len() + 12 > BF_MESSAGE_BYTES {
            bad.push(format!("{file}: does not fit: {text}"));
        }
        // One look has to be enough.
        if text.len() > 72 {
            bad.push(format!("{file}: too long, {}: {text}", text.len()));
        }
        for word in hard_words(text) {
            bad.push(format!("{file}: \"{word}\" in: {text}"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn quests_and_villagers_speak_plainly() {
    let mut bad = Vec::new();
    let mut check = |place: String, text: &str, most: usize| {
        if text.len() > most {
            bad.push(format!("{place}: too long, {}: {text}", text.len()));
        }
        bad.extend(hard_words(text).iter().map(|w| format!("{place}: \"{w}\" in: {text}")));
        for sentence in text.split_inclusive(['.', '!', '?']) {
            let words = sentence.split_whitespace().count();
            if words > 18 {
                bad.push(format!("{place}: a sentence of {words} words: {sentence}"));
            }
        }
    };
    for file in ["wake", "restore_color", "side_quests"] {
        for q in json(&format!("quests/{file}.json")).as_array().unwrap() {
            let id = &q["id"];
            check(format!("quest {id}"), q["title"].as_str().unwrap(), 30);
            for o in q["objectives"].as_array().unwrap() {
                check(format!("quest {id}"), o["objective_text"].as_str().unwrap(), 60);
            }
        }
    }
    for npc in json("dialogue/village_npcs.json").as_array().unwrap() {
        let name = npc["name"].as_str().unwrap();
        for node in npc["nodes"].as_array().unwrap() {
            for part in ["text", "doing", "ready"] {
                if let Some(text) = node[part].as_str() {
                    // Their name plate has a name of its own for each: "Pip the Woodcutter".
                    let named = text.split("I am ").skip(1).any(|rest| rest.starts_with(char::is_uppercase));
                    assert!(!named, "{name} says another name: {text}");
                    check(format!("{name}, {part} {}", node["id"]), text, 180);
                }
            }
            for c in node["choices"].as_array().unwrap() {
                check(format!("{name}, answer"), c["label"].as_str().unwrap(), 28);
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Nobody asks for something that is done, or for something the engine does not know they
/// asked for.
#[test]
fn villagers_only_ask_for_what_is_still_to_do() {
    let side: Vec<u64> = json("quests/side_quests.json").as_array().unwrap().iter().map(|q| q["id"].as_u64().unwrap()).collect();
    let mut asked = Vec::new();
    for npc in json("dialogue/village_npcs.json").as_array().unwrap() {
        let name = npc["name"].as_str().unwrap();
        let nodes = npc["nodes"].as_array().unwrap();
        let ids: Vec<i64> = nodes.iter().map(|n| n["id"].as_i64().unwrap()).collect();
        for node in nodes {
            if let Some(quest) = node["gives_quest"].as_u64() {
                assert!(side.contains(&quest), "{name} asks for quest {quest}, which the player can't accept");
                assert!(node["doing"].is_string() && node["ready"].is_string(), "{name} says the same thing again about {quest}");
                asked.push(quest);
            }
            for c in node["choices"].as_array().unwrap() {
                let to = c["goto"].as_i64().unwrap();
                assert!(to == -1 || ids.contains(&to), "{name}: an answer leads nowhere");
            }
        }
        // Whoever wants things for the wall has something else to say when it is built.
        if npc["npc_id"].as_i64().unwrap() >= 4 {
            let roots = npc["roots"].as_array().unwrap_or_else(|| panic!("{name} asks for the same thing for ever"));
            assert!(roots.len() >= 2 && roots[0]["tier"] == 0 && roots.iter().all(|r| ids.contains(&r["node"].as_i64().unwrap())));
        }
    }
    asked.sort();
    assert_eq!(asked, side, "every side quest has someone who asks for it");
}
