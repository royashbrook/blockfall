//! How long a player who only follows what is on the screen takes to wake the first village.
//! BF_WORLDS=100 plays that many worlds, and prints every one.
mod kid;
mod party;
use kid::*;

#[test]
fn a_new_player_wakes_the_village_within_five_minutes() {
    minutes(false);
}

/// The same with a child who forgets the marker again and again, runs off, clicks too early
/// and aims at the sparks in the air.
#[test]
fn a_child_who_dawdles_and_misses_gets_there_too() {
    minutes(true);
}

fn minutes(dawdles: bool) {
    let worlds: u64 = std::env::var("BF_WORLDS").ok().and_then(|n| n.parse().ok()).unwrap_or(12);
    let next = std::sync::atomic::AtomicU64::new(1);
    let all = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if i > worlds {
                    break;
                }
                let seed = if i % 2 == 0 { i } else { i.wrapping_mul(0x9E37_79B9_7F4A_7C15) };
                let mut kid = Kid::new_world(&format!("kid-{dawdles}-{i}"), seed);
                kid.dawdles = dawdles;
                let (first, mut torches) = (kid.quest().0, Vec::new());
                while kid.quest().0 == first && kid.seconds < 900.0 {
                    let had = kid.torches();
                    kid.play();
                    if kid.torches() < had {
                        torches.push(kid.seconds as i32);
                    }
                }
                let minutes = if kid.quest().0 == first { f64::INFINITY } else { kid.seconds / 60.0 };
                all.lock().unwrap().push((minutes, seed, torches));
                kid.close();
            });
        }
    });
    let mut all = all.into_inner().unwrap();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (minutes, seed, torches) in &all {
        println!("world {seed}: {minutes:.1} minutes, torches at {torches:?} s");
    }
    println!("{}{} worlds: fastest {:.1}, middle {:.1}, slowest {:.1} minutes", if dawdles { "dawdling, " } else { "" }, all.len(), all[0].0, all[all.len() / 2].0, all[all.len() - 1].0);
    assert!(all[all.len() - 1].0 < 5.0, "the slowest one needs {:.1} minutes", all[all.len() - 1].0);
}
