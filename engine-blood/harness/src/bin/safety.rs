//! Is the Blood mesher safe to call from the engine? Memory over a long run, worker threads,
//! and traps. Every mesh is compared with the engine's Rust one, byte for byte.
//!
//!   safety [meshes in the long run]

use bfcore::jobs::{recommended_workers, WorkerPool};
use bfcore::mesher::GreedyMesher;
use bfmesh_harness::flat::Flat;
use bfmesh_harness::{as_bytes, blood, cases, Buffers};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};

#[repr(C)]
struct Mstats {
    bytes_total: usize,
    chunks_used: usize,
    bytes_used: usize,
    chunks_free: usize,
    bytes_free: usize,
}
extern "C" {
    fn mstats() -> Mstats;
}

/// Heap bytes in use, and the resident size of the process in KB.
fn memory() -> (usize, usize) {
    let pid = std::process::id().to_string();
    let ps = std::process::Command::new("ps").args(["-o", "rss=", "-p", &pid]).output().expect("ps");
    let rss = String::from_utf8_lossy(&ps.stdout).trim().parse().unwrap_or(0);
    (unsafe { mstats() }.bytes_used, rss)
}

fn show(what: &str) {
    let (heap, rss) = memory();
    println!("SAFETY {what}: heap {heap} bytes, resident {rss} KB");
}

struct Job {
    flat: Flat,
    vtx: Vec<u8>,
    idx: Vec<u8>,
}

fn matches(job: &Job, buf: &mut Buffers) -> bool {
    let Some(done) = blood::try_mesh_rows(&job.flat.input, &job.flat.doors, &mut buf.vtx, &mut buf.idx) else {
        return false;
    };
    done.vertices as usize * 16 == job.vtx.len()
        && done.indices as usize * 4 == job.idx.len()
        && as_bytes(&buf.vtx[..job.vtx.len() / 4]) == &job.vtx[..]
        && as_bytes(&buf.idx[..job.idx.len() / 4]) == &job.idx[..]
}

fn main() {
    let total: usize = std::env::args().nth(1).map_or(300_000, |s| s.parse().expect("a count"));
    let mut jobs = Vec::new();
    let (x, z) = cases::settlement(42).expect("a settlement");
    let mut door = None;
    for (seed, x, z) in [(42, x, z), (1, 0, 0), (777, 90, -60)] {
        let t = cases::terrain(seed, x, z, 2);
        for &c in &t.case.at {
            let mut flat = Flat::default();
            if flat.fill(c, &t.case.store) {
                let (_, vtx, idx) = GreedyMesher::new().mesh(c, &t.case.store, false);
                jobs.push(Job { flat, vtx, idx });
            }
        }
    }
    // A door with no door slab makes a real bounds trap deep inside the mesher.
    let random = cases::random(5, &[3, 33, 50], 97, true, false);
    let mut broken = Flat::default();
    if broken.fill(cases::HOME, &random.store) && !broken.doors.is_empty() {
        broken.doors.clear();
        door = Some(broken);
    }
    let broken = Arc::new(door.expect("a chunk with doors"));
    let jobs = Arc::new(jobs);
    let mut buf = Buffers::default();

    // 1. One thread, many meshes.
    for j in jobs.iter() {
        assert!(matches(j, &mut buf));
    }
    show("before the long run");
    let step = (total / 5).max(1);
    for n in 1..=total {
        assert!(matches(&jobs[n % jobs.len()], &mut buf), "mesh {n} differs");
        if n % step == 0 {
            show(&format!("after {n} meshes on one thread"));
        }
    }

    // 2. The engine's own worker pool, all workers at once, and traps mixed in.
    for (what, trap_every) in [("clean", usize::MAX), ("one call in 10 traps", 10)] {
        let workers = recommended_workers();
        let pool = WorkerPool::new(workers);
        let (good, bad, trapped) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let (tx, rx) = mpsc::channel();
        let count = 2_000;
        for k in 0..count {
            let (jobs, broken, tx) = (jobs.clone(), broken.clone(), tx.clone());
            let (good, bad, trapped) = (good.clone(), bad.clone(), trapped.clone());
            pool.submit(move || {
                let mut buf = Buffers::default();
                for n in 0..50 {
                    if (k * 50 + n) % trap_every == trap_every - 1 {
                        let r = blood::try_mesh_rows(&broken.input, &broken.doors, &mut buf.vtx, &mut buf.idx);
                        trapped.fetch_add(r.is_none() as usize, Ordering::Relaxed);
                    }
                    let ok = matches(&jobs[(k * 7 + n) % jobs.len()], &mut buf);
                    if ok { &good } else { &bad }.fetch_add(1, Ordering::Relaxed);
                }
                let _ = tx.send(());
            });
        }
        drop(tx);
        assert_eq!(rx.iter().count(), count);
        drop(pool);
        println!(
            "SAFETY pool of {workers}, {what}: {} equal, {} different, {} traps caught",
            good.load(Ordering::Relaxed),
            bad.load(Ordering::Relaxed),
            trapped.load(Ordering::Relaxed)
        );
        assert_eq!(bad.load(Ordering::Relaxed), 0);
        show("after the pool closed");
    }

    // 3. Threads that come and go, with and without telling Blood.
    for leave in [false, true] {
        for round in 0..3 {
            for k in 0..2_000usize {
                let jobs = jobs.clone();
                std::thread::spawn(move || {
                    let mut buf = Buffers::default();
                    assert!(matches(&jobs[k % jobs.len()], &mut buf));
                    if leave {
                        blood::thread_leave();
                    }
                })
                .join()
                .expect("thread");
            }
            show(&format!("{} short threads, thread_leave {leave}", (round + 1) * 2_000));
        }
    }

    // 4. What a trap looks like to the caller, and that the next mesh is right.
    let r = blood::try_mesh_rows(&broken.input, &broken.doors, &mut buf.vtx, &mut buf.idx);
    println!("SAFETY bounds trap: returned {r:?}, last trap {:?}", blood::last_trap());
    assert!(r.is_none() && matches(&jobs[0], &mut buf));
    println!("SAFETY null input: returned {}, last trap {:?}", blood::null_input(), blood::last_trap());
    assert!(matches(&jobs[1], &mut buf));
    println!("SAFETY after a good call, last trap {:?}", blood::last_trap());
    show("before many traps");
    let t0 = std::time::Instant::now();
    for _ in 0..100_000 {
        assert!(blood::try_mesh_rows(&broken.input, &broken.doors, &mut buf.vtx, &mut buf.idx).is_none());
    }
    println!("SAFETY 100000 traps, {:.2} us each", t0.elapsed().as_secs_f64() * 10.0);
    show("after many traps");
    for j in jobs.iter() {
        assert!(matches(j, &mut buf));
    }
    println!("SAFETY all {} chunks still equal", jobs.len());
}
