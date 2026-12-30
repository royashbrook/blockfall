//! Times the engine's mesher, the flattening step, the Rust twin and the Blood mesher in
//! alternating rounds. One round is a few milliseconds of each, so a busy machine hits them alike.
//!
//!   bench [seconds per case] [label]

use bfcore::chunk::PaletteChunk;
use bfcore::mesher::{ChunkStore, GreedyMesher};
use bfcore::types::ChunkCoord;
use bfmesh_harness::cases::{self, Case};
use bfmesh_harness::flat::Flat;
use bfmesh_harness::{blood, rust_flat, Buffers};
use std::collections::HashMap;
use std::hint::black_box;
use std::time::{Duration, Instant};

/// A chunk and its six neighbours, copied out like the engine's own mesh snapshot.
struct Snap(HashMap<ChunkCoord, PaletteChunk>);
impl ChunkStore for Snap {
    type Chunk = PaletteChunk;
    fn get(&self, c: ChunkCoord) -> Option<&PaletteChunk> {
        self.0.get(&c)
    }
}

struct Job {
    at: ChunkCoord,
    snap: Snap,
    flat: Flat,
}

fn jobs(case: &Case, out: &mut Vec<Job>, want: impl Fn(&PaletteChunk) -> bool) {
    for &c in &case.at {
        if !case.store.chunks.get(c).is_some_and(&want) {
            continue;
        }
        let mut near = HashMap::new();
        for (x, y, z) in [(0, 0, 0), (1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)] {
            let n = ChunkCoord { x: c.x + x, y: c.y + y, z: c.z + z };
            if let Some(ch) = case.store.chunks.get(n) {
                near.insert(n, ch.clone());
            }
        }
        let snap = Snap(near);
        let mut flat = Flat::default();
        let (res, _, _) = GreedyMesher::new().mesh(c, &snap, false);
        if !res.empty && flat.fill(c, &snap) {
            out.push(Job { at: c, snap, flat });
        }
    }
}

const NAMES: [&str; 6] = ["engine rust", "flatten", "twin rust", "blood", "rows rust", "rows blood"];

fn run(label: &str, name: &str, jobs: &mut [Job], budget: Duration) {
    let mut buf = Buffers::default();
    let mut scratch = Flat::default();
    // Both flat meshers must agree with the engine before their times mean anything.
    let mut verts = 0u64;
    for j in jobs.iter() {
        let (r, _, _) = GreedyMesher::new().mesh(j.at, &j.snap, false);
        let t = rust_flat::mesh(&j.flat.input, &j.flat.doors, &mut buf.vtx, &mut buf.idx);
        let b = blood::mesh(&j.flat.input, &j.flat.doors, &mut buf.vtx, &mut buf.idx);
        assert!(t == b && t.indices == r.index_count);
        assert!(t == rust_flat::mesh_rows(&j.flat.input, &j.flat.doors, &mut buf.vtx, &mut buf.idx));
        assert!(t == blood::mesh_rows(&j.flat.input, &j.flat.doors, &mut buf.vtx, &mut buf.idx));
        verts += t.vertices as u64;
    }

    let mut pass = |which: usize, jobs: &mut [Job]| -> f64 {
        let t0 = Instant::now();
        for j in jobs.iter() {
            match which {
                0 => {
                    black_box(GreedyMesher::new().mesh(j.at, &j.snap, false));
                }
                1 => {
                    black_box(scratch.fill(j.at, &j.snap));
                }
                2 => {
                    black_box(rust_flat::mesh(&j.flat.input, &j.flat.doors, &mut buf.vtx, &mut buf.idx));
                }
                4 => {
                    black_box(rust_flat::mesh_rows(&j.flat.input, &j.flat.doors, &mut buf.vtx, &mut buf.idx));
                }
                5 => {
                    black_box(blood::mesh_rows(&j.flat.input, &j.flat.doors, &mut buf.vtx, &mut buf.idx));
                }
                _ => {
                    black_box(blood::mesh(&j.flat.input, &j.flat.doors, &mut buf.vtx, &mut buf.idx));
                }
            }
        }
        t0.elapsed().as_secs_f64()
    };

    // Repeat short passes so that one sample lasts about 2 ms.
    let reps: Vec<usize> = (0..6)
        .map(|w| {
            pass(w, jobs);
            ((0.002 / pass(w, jobs)).ceil() as usize).clamp(1, 1000)
        })
        .collect();
    let mut times: [Vec<f64>; 6] = Default::default();
    let start = Instant::now();
    while times[0].len() < 5 || start.elapsed() < budget {
        // Every other round runs backwards, so neither side always goes second.
        let backwards = times[0].len() % 2 == 1;
        for k in 0..6 {
            let w = if backwards { 5 - k } else { k };
            let total: f64 = (0..reps[w]).map(|_| pass(w, jobs)).sum();
            times[w].push(total / (reps[w] * jobs.len()) as f64 * 1e6);
        }
    }

    let median = |v: &[f64]| {
        let mut v = v.to_vec();
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    let ratio = |a: usize, b: usize| {
        median(&times[a].iter().zip(&times[b]).map(|(a, b)| a / b).collect::<Vec<_>>())
    };
    for (w, t) in times.iter().enumerate() {
        println!(
            "BENCH {label} | {name} | {} | min {:.2} us | median {:.2} us | rounds {}",
            NAMES[w],
            t.iter().copied().fold(f64::MAX, f64::min),
            median(t),
            t.len()
        );
    }
    println!(
        "BENCH {label} | {name} | blood / rust, median of rounds: twin {:.3}, rows {:.3} | chunks {} | {} vertices",
        ratio(3, 2),
        ratio(5, 4),
        jobs.len(),
        verts
    );
}

fn main() {
    let mut args = std::env::args().skip(1);
    let budget = Duration::from_secs_f64(args.next().map_or(5.0, |s| s.parse().expect("seconds")));
    let label = args.next().unwrap_or_else(|| "default".into());

    let mut flat = Vec::new();
    jobs(&cases::flat(), &mut flat, |_| true);
    let mut checker = Vec::new();
    jobs(&cases::checker(), &mut checker, |_| true);
    let (mut wild, mut town) = (Vec::new(), Vec::new());
    for seed in [1u64, 42, 777] {
        let mut spots = vec![(0, 0), (90, -60)];
        spots.extend([2, 4].iter().filter_map(|&b| cases::biome_spot(seed, b)));
        for (x, z) in spots {
            jobs(&cases::terrain(seed, x, z, 1).case, &mut wild, |_| true);
        }
        // Chunks that hold built things: doors, beds, beams, work benches, torches.
        if let Some((x, z)) = cases::settlement(seed) {
            jobs(&cases::terrain(seed, x, z, 2).case, &mut town, |ch| {
                ch.palette().iter().any(|&b| matches!(b, 31..=33 | 50..=53 | 56..=63))
            });
        }
    }
    run(&label, "flat", &mut flat, budget);
    run(&label, "checker", &mut checker, budget);
    run(&label, "terrain", &mut wild, budget);
    run(&label, "town", &mut town, budget);
}
