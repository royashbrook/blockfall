//! A save on a full disk keeps the last good save (#358). Its own binary, because it
//! lowers this process's file-size limit so writes fail the way they do on a full disk.

use bfcore::content::{ContentExtra, ContentRegistry};
use bfcore::world::{self, World};
use bfcore::worldgen::TerrainGen;

#[repr(C)]
struct RLimit {
    cur: u64,
    max: u64,
}
extern "C" {
    fn getrlimit(r: i32, l: *mut RLimit) -> i32;
    fn setrlimit(r: i32, l: *const RLimit) -> i32;
    fn signal(sig: i32, handler: usize) -> usize;
}
const RLIMIT_FSIZE: i32 = 1;
const SIGXFSZ: i32 = 25;
const SIG_IGN: usize = 1;

#[test]
#[ignore = "#358 item 3"]
fn a_save_that_fails_on_a_full_disk_keeps_the_last_good_save() {
    let mut c = ContentRegistry::new();
    assert!(c.load(concat!(env!("CARGO_MANIFEST_DIR"), "/../../content")));
    let x = ContentExtra::new();
    let d = std::env::temp_dir().join(format!("bf-full-disk-{}", std::process::id()));
    let d = d.to_str().unwrap().to_string();
    let _ = std::fs::remove_dir_all(&d);
    let mk = || {
        let mut w = World::new(Some(TerrainGen::new()));
        w.set_content(&c);
        w.set_extra(&x);
        w.set_render_distance(4);
        w
    };
    let mut w = mk();
    w.init_world(4242);
    let (px, py, pz, _) = w.get_player();
    w.debug_edit(px as i32 + 2, py as i32, pz as i32 + 2, world::BRICK);
    assert!(w.save(&d));
    assert!(mk().load(&d), "control: the good save loads");

    let mut old = RLimit { cur: 0, max: 0 };
    let ok = unsafe {
        signal(SIGXFSZ, SIG_IGN);
        getrlimit(RLIMIT_FSIZE, &mut old);
        setrlimit(RLIMIT_FSIZE, &RLimit { cur: 0, max: old.max });
        let ok = w.save(&d);
        setrlimit(RLIMIT_FSIZE, &old);
        ok
    };
    let meta = std::fs::metadata(format!("{d}/world.meta")).unwrap().len();
    let loads = mk().load(&d);
    let _ = std::fs::remove_dir_all(&d);
    assert!(!ok, "save() should report the failure");
    assert!(loads, "last good save destroyed: world.meta is now {meta} bytes and will not load");
}
