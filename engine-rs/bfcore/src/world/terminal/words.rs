//! Taking a line apart: words, numbers, `rand 1 100`, and names that are nearly right.

/// The dice of the terminal. The world has its own, and typing must not change how that rolls.
pub(super) struct Dice(u64);

impl Dice {
    pub(super) fn new(seed: u64) -> Dice {
        Dice(seed)
    }

    /// Splitmix64.
    pub(super) fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// 0 up to but not including 1.
    pub(super) fn roll(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    pub(super) fn below(&mut self, n: usize) -> usize {
        ((self.roll() * n as f64) as usize).min(n.saturating_sub(1))
    }

    /// Between these two, and a whole number if they both are.
    fn between(&mut self, a: f64, b: f64) -> f64 {
        let (low, high) = (a.min(b), a.max(b));
        if low.fract() == 0.0 && high.fract() == 0.0 && high - low < 9e15 {
            (low + (self.roll() * (high - low + 1.0)).floor()).min(high)
        } else {
            low * 0.5 + (high * 0.5 - low * 0.5) * 2.0 * self.roll() + low * 0.5
        }
    }
}

/// `Spawn 10 frog` is `spawn` and `10 frog`.
pub(super) fn first_word(line: &str) -> (String, &str) {
    let line = line.trim();
    let end = line.find(char::is_whitespace).unwrap_or(line.len());
    (line[..end].to_lowercase(), line[end..].trim())
}

/// 1000000 is easier to read as 1,000,000.
pub(super) fn count(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// What a player means by a word that should be a number: 5, -3.5, 1e9, 1,000,000.
pub(super) fn to_number(word: &str) -> Result<f64, String> {
    let plain = without_commas(&word.replace('_', ""))
        .ok_or_else(|| format!("I can't read `{word}`. Write 0.5 for a half, and 1000 for a thousand."))?;
    let sign = plain.trim_start_matches(['-', '+']).to_lowercase();
    if sign.starts_with("inf") {
        return Err("Infinity is not a number. It is what you get when nobody stops counting.".into());
    }
    if sign == "nan" {
        return Err("NaN means Not a Number. So, no.".into());
    }
    match plain.parse::<f64>() {
        Ok(v) if v.is_finite() => Ok(v),
        // 1e999 is a number, but not one that fits.
        Ok(_) => Err("That number is so big that it fell off the end of my memory.".into()),
        Err(_) => Err(format!("`{word}` is not a number.")),
    }
}

/// Signs that fill their whole place: boxes, blocks, squares, dots and pieces of pictures.
pub(super) fn is_paint(c: char) -> bool {
    matches!(c, '\u{2500}'..='\u{25ff}' | '\u{2800}'..='\u{28ff}' | '\u{2b00}'..='\u{2bff}' | '\u{1f7e0}'..='\u{1f7eb}' | '\u{1fb00}'..='\u{1fbff}')
}

/// Without commas: `1,000,000` is a million, and `0,5` is a half, as many of us write it.
fn without_commas(word: &str) -> Option<String> {
    let word = word.trim_end_matches(','); // `tp 100, 20, 300`
    if !word.contains(',') {
        return Some(word.to_string());
    }
    let from = word.len() - word.trim_start_matches(['-', '+']).len();
    let to = word.find(['.', 'e', 'E']).unwrap_or(word.len());
    let (sign, parts, end) = (&word[..from], word.get(from..to)?.split(',').collect::<Vec<_>>(), &word[to..]);
    let digits = parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    let thousands = parts[0].len() <= 3 && !parts[0].starts_with('0') && parts[1..].iter().all(|p| p.len() == 3);
    match parts[..] {
        _ if !digits || end.contains(',') => None,
        _ if thousands => Some(format!("{sign}{}{end}", parts.concat())),
        [whole, part] if !end.starts_with('.') => Some(format!("{sign}{whole}.{part}{end}")),
        _ => None,
    }
}

fn times_a_million(word: &str) -> Option<f64> {
    Some(match word {
        "hundred" => 1e2,
        "thousand" => 1e3,
        "million" => 1e6,
        "billion" => 1e9,
        "trillion" => 1e12,
        _ => return None,
    })
}

/// The number at the start: `10`, `3 million` or `rand 1 100`, and what comes after it.
pub(super) fn number_and_rest<'a>(text: &'a str, dice: &mut Dice) -> Result<(f64, &'a str), String> {
    let (first, rest) = first_word(text);
    if first.is_empty() {
        return Err("There is a number missing.".into());
    }
    let (v, rest) = if first == "rand" {
        let (a, more) = first_word(rest);
        let (b, more) = first_word(more);
        if b.is_empty() {
            return Err("`rand` needs two numbers: rand 1 100.".into());
        }
        (dice.between(to_number(&a)?, to_number(&b)?), more)
    } else {
        (to_number(&first)?, rest)
    };
    let (next, more) = first_word(rest);
    Ok(match times_a_million(&next) {
        Some(times) => ((v * times).clamp(-1e300, 1e300), more),
        None => (v, rest),
    })
}

/// `5s`, `5`, `0.5 s`, `2m` or `2 minutes`, and what comes after it.
pub(super) fn seconds_and_rest<'a>(text: &'a str, dice: &mut Dice) -> Result<(f64, &'a str), String> {
    let (first, rest) = first_word(text);
    for (ending, times) in [("s", 1.0), ("m", 60.0)] {
        if let Some(Ok(v)) = first.strip_suffix(ending).map(to_number) {
            return Ok((v * times, rest));
        }
    }
    let (v, rest) = number_and_rest(text, dice)?;
    let (unit, more) = first_word(rest);
    Ok(match unit.as_str() {
        "s" | "sec" | "second" | "seconds" => (v, more),
        "m" | "min" | "minute" | "minutes" => (v * 60.0, more),
        _ => (v, rest),
    })
}

/// Everything after the command, in small letters. Dice are rolled, and `3 million` is one word.
pub(super) fn split(text: &str, dice: &mut Dice) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    let mut rest = text.trim();
    while !rest.is_empty() {
        let (word, more) = first_word(rest);
        if word == "rand" {
            let (v, more) = number_and_rest(rest, dice)?;
            out.push(format!("{v}"));
            rest = more;
            continue;
        }
        rest = more;
        if let Some(times) = times_a_million(&word) {
            if let Some(Ok(v)) = out.last().map(|w| to_number(w)) {
                *out.last_mut().unwrap() = format!("{}", (v * times).clamp(-1e300, 1e300));
                continue;
            }
        }
        // `set gravity = 5` is fine too.
        if word != "=" {
            out.push(word);
        }
    }
    Ok(out)
}

/// How many letters are different.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut before = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let here = row[j + 1];
            row[j + 1] = (before + usize::from(x != *y)).min(here + 1).min(row[j] + 1);
            before = here;
        }
    }
    row[b.len()]
}

/// The name that is meant, if one is close enough.
pub(super) fn closest<'a>(word: &str, all: &'a [String]) -> Option<&'a str> {
    let word: String = word.chars().take(60).collect();
    let far = 1 + word.chars().count() / 4;
    let (near, name) = all.iter().map(|n| (distance(&word, n), n)).min_by_key(|(d, n)| (*d, n.len()))?;
    if near <= far && near < word.chars().count() {
        return Some(name);
    }
    // `speed` for `walk.speed`.
    all.iter().filter(|n| word.len() > 2 && n.contains(&word)).min_by_key(|n| n.len()).map(|n| n.as_str())
}

/// Several words that are one name: `brown bear` and `brown_bears` are both brown_bear.
/// The error says what could be meant.
pub(super) fn find(words: &[String], all: &[String], what: &str) -> Result<String, String> {
    let wanted = words.join("_");
    if wanted.is_empty() {
        return Err(format!("Which {what}?"));
    }
    let one = wanted.strip_suffix('s').unwrap_or(&wanted);
    for name in [wanted.as_str(), one] {
        if all.iter().any(|n| n == name) {
            return Ok(name.to_string());
        }
    }
    let mut some: Vec<&String> = all.iter().filter(|n| n.contains(one)).collect();
    if some.len() == 1 {
        return Ok(some[0].clone());
    }
    // `glass` is glass_pane, and colored_glass is another one.
    let first: Vec<&String> = some.iter().filter(|n| n.starts_with(one)).copied().collect();
    if first.len() == 1 {
        return Ok(first[0].clone());
    }
    if !some.is_empty() {
        some.truncate(6);
        let some: Vec<&str> = some.iter().map(|s| s.as_str()).collect();
        return Err(format!("Which {what}? {}", some.join(", ")));
    }
    Err(match closest(&wanted, all) {
        Some(close) => format!("I know no {what} called `{wanted}`. Did you mean `{close}`?"),
        None => format!("I know no {what} called `{wanted}`. Press Tab after the command to see them all."),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_as_players_write_them() {
        let dice = &mut Dice::new(7);
        for (text, v) in [("5", 5.0), ("-3.5", -3.5), ("1e9", 1e9), ("9,000,000", 9e6), ("3 million frogs", 3e6), ("1 billion", 1e9)] {
            assert_eq!(number_and_rest(text, dice).unwrap().0, v, "{text}");
        }
        // A comma is a decimal point where many of us live, and it parts a million in three.
        for (text, v) in [("0,5", 0.5), ("-1,25", -1.25), ("3,1415", 3.1415), ("0,125", 0.125), ("1,500", 1500.0), ("-12,345,678.5", -12_345_678.5), ("100,", 100.0), ("2,5e3", 2500.0)] {
            assert_eq!(to_number(text), Ok(v), "{text}");
        }
        for text in ["1,2,3", "1,23,456", "1.000,5", ",5,", "1,,5"] {
            let why = to_number(text).unwrap_err();
            assert!(why.contains("0.5"), "{text} gets an example: {why}");
        }
        assert_eq!(seconds_and_rest("0,5s x", dice).unwrap(), (0.5, "x"));
        for text in ["", "frog", "nan", "-NaN", "inf", "infinity", "-inf", "1e999", "rand", "rand 1", "rand 1 nan"] {
            assert!(number_and_rest(text, dice).is_err(), "{text}");
        }
        for (text, v) in [("5s x", 5.0), ("5 x", 5.0), ("0.5 seconds x", 0.5), ("2m x", 120.0), ("2 minutes x", 120.0)] {
            assert_eq!(seconds_and_rest(text, dice).unwrap(), (v, "x"), "{text}");
        }
        assert_eq!(split("Gravity = 3 million", dice).unwrap(), ["gravity", "3000000"]);
    }

    #[test]
    fn dice_stay_between_their_two_numbers() {
        let mut dice = Dice::new(3);
        let mut seen = std::collections::HashSet::new();
        for _ in 0..2000 {
            let v = number_and_rest("rand 6 1", &mut dice).unwrap().0;
            assert!((1.0..=6.0).contains(&v) && v.fract() == 0.0, "{v}");
            seen.insert(v as i32);
            let v = number_and_rest("rand -1e300 1e300", &mut dice).unwrap().0;
            assert!(v.is_finite());
            let v = number_and_rest("rand 0.5 0.6", &mut dice).unwrap().0;
            assert!((0.5..=0.6).contains(&v), "{v}");
        }
        assert_eq!(seen.len(), 6, "every side of the dice comes up");
    }

    #[test]
    fn nearly_right_is_understood() {
        let all: Vec<String> = ["gravity", "jump", "walk.speed", "brown_bear", "oak_log", "pine_log"].map(String::from).to_vec();
        assert_eq!(closest("graviti", &all), Some("gravity"));
        assert_eq!(closest("jmp", &all), Some("jump"));
        assert_eq!(closest("speed", &all), Some("walk.speed"));
        assert_eq!(closest("xylophone", &all), None);
        let find = |text: &str| find(&split(text, &mut Dice::new(1)).unwrap(), &all, "thing");
        assert_eq!(find("brown bears").unwrap(), "brown_bear");
        assert_eq!(find("bear").unwrap(), "brown_bear");
        assert_eq!(find("oak").unwrap(), "oak_log");
        assert!(find("log").unwrap_err().contains("oak_log, pine_log"));
        assert!(find("browm bear").unwrap_err().contains("brown_bear"));
        assert!(find("").is_err());
        assert_eq!(count(9_000_000), "9,000,000");
        assert_eq!(count(12), "12");
    }
}
