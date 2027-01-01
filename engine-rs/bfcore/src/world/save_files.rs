//! Getting a save onto the disk and back, whole (#358).
//!
//! A save is several files, and a crash or a full disk can stop it between any two
//! writes. So all of it first goes into one journal file. Renaming that into place is
//! the moment the save counts: before it the folder still holds the previous save,
//! after it the journal holds everything the new one needs. The files themselves are
//! then replaced one by one and the journal is removed. Loading reads the journal on
//! top of the files, so it never sees half of each.
//!
//! Files can still be damaged: 0.1.0 wrote them in place, and disks go bad. A save that
//! replaces such a file first keeps what was in it, as "map.dat.damaged-1".

use super::persistence::ByteReader;
use std::collections::HashMap;
use std::io::{Error, ErrorKind, Result, Write};

pub(super) const JOURNAL: &str = "save.journal";

/// The files of a save, by name.
pub(super) type SaveFiles = Vec<(String, Vec<u8>)>;

/// Something in the folder is not what a save wrote. ErrorKind::InvalidData is how
/// callers tell this from a disk that cannot be read or written.
pub(super) fn damaged(name: &str) -> Error {
    Error::new(ErrorKind::InvalidData, format!("{name} is damaged or missing"))
}

/// Replace `path` with `bytes`, whole or not at all, and on the disk before returning.
pub(super) fn write_whole(path: &str, bytes: &[u8]) -> Result<()> {
    #[cfg(test)]
    tests::maybe_stop()?;
    let tmp = format!("{path}.tmp");
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    #[cfg(test)]
    tests::maybe_stop()?;
    std::fs::rename(&tmp, path)
}

/// Renames and removals reach the disk with the folder, not with the file.
pub(super) fn sync_folder(dir: &str) -> Result<()> {
    std::fs::File::open(dir)?.sync_all()
}

pub(super) fn write_save(dir: &str, files: &SaveFiles, damaged: &SaveFiles) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    if !damaged.is_empty() {
        put_aside(dir, files, damaged)?;
    }
    finish_save(dir)?; // an earlier one that was cut short
    let mut buf = b"BFSJ".to_vec();
    buf.extend_from_slice(&(files.len() as u32).to_le_bytes());
    for (name, bytes) in files {
        for part in [name.as_bytes(), bytes] {
            buf.extend_from_slice(&(part.len() as u32).to_le_bytes());
            buf.extend_from_slice(part);
        }
    }
    write_whole(&format!("{dir}/{JOURNAL}"), &buf)?;
    sync_folder(dir)?;
    finish_save(dir)
}

/// Keep what the damaged files held, beside them, under names no loader looks for.
fn put_aside(dir: &str, files: &SaveFiles, damaged: &SaveFiles) -> Result<()> {
    for (name, bytes) in damaged {
        for n in 1.. {
            let copy = format!("{dir}/{name}.damaged-{n}");
            match std::fs::read(&copy) {
                Ok(b) if b == *bytes => break, // a save that failed later on put it here
                Ok(_) => {}                    // an older one, which stays
                Err(e) if e.kind() == ErrorKind::NotFound => {
                    write_whole(&copy, bytes)?;
                    break;
                }
                Err(e) => return Err(e),
            }
        }
    }
    sync_folder(dir)?;
    // One that this save does not replace would be found damaged again next time. But an
    // earlier save that failed late may have put a good one in its place.
    for (name, bytes) in damaged.iter().filter(|(name, _)| !files.iter().any(|f| f.0 == *name)) {
        let path = format!("{dir}/{name}");
        match std::fs::read(&path) {
            Ok(b) if b == *bytes => std::fs::remove_file(&path)?,
            Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

/// Put the journal's files in their places, then drop it.
fn finish_save(dir: &str) -> Result<()> {
    let Some(buf) = read_journal(dir)? else {
        return Ok(());
    };
    let files = parse_journal(&buf)?;
    for (name, bytes) in &files {
        write_whole(&format!("{dir}/{name}"), bytes)?;
    }
    sync_folder(dir)?;
    #[cfg(test)]
    tests::maybe_stop()?;
    std::fs::remove_file(format!("{dir}/{JOURNAL}"))
}

fn read_journal(dir: &str) -> Result<Option<Vec<u8>>> {
    match std::fs::read(format!("{dir}/{JOURNAL}")) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(Error::other(format!("{JOURNAL}: {e}"))),
    }
}

fn parse_journal(buf: &[u8]) -> Result<SaveFiles> {
    let mut r = ByteReader::new(buf);
    let mut files = Vec::new();
    if r.magic(b"BFSJ") {
        for _ in 0..r.u32().unwrap_or(0) {
            let name = r.u32().and_then(|n| r.take(n as usize));
            let bytes = r.u32().and_then(|n| r.take(n as usize));
            let (Some(name), Some(bytes)) = (name, bytes) else { break };
            let name = String::from_utf8(name.to_vec()).map_err(|_| damaged(JOURNAL))?;
            if name.contains('/') {
                return Err(damaged(JOURNAL));
            }
            files.push((name, bytes.to_vec()));
        }
    }
    if !r.whole() {
        return Err(damaged(JOURNAL));
    }
    Ok(files)
}

/// Read a save folder. NotFound means nothing was ever saved there, and only that. A
/// damaged journal comes back as one more file: the others are still whole without it.
pub(super) fn read_save(dir: &str) -> Result<HashMap<String, Vec<u8>>> {
    let mut files = HashMap::new();
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let ours = [".meta", ".dat", ".chunk"].iter().any(|end| name.ends_with(end));
        // Some disks keep "._" companions next to every file.
        if ours && !name.starts_with('.') {
            let bytes =
                std::fs::read(&path).map_err(|e| Error::other(format!("{name}: {e}")))?;
            files.insert(name.to_string(), bytes);
        }
    }
    if let Some(journal) = read_journal(dir)? {
        match parse_journal(&journal) {
            Ok(newer) => files.extend(newer),
            Err(_) => drop(files.insert(JOURNAL.to_string(), journal)),
        }
    }
    if files.is_empty() {
        return Err(Error::new(ErrorKind::NotFound, "nothing is saved here"));
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    thread_local! {
        /// Steps a save may still take on this thread before it is cut off.
        static STEPS: Cell<usize> = const { Cell::new(usize::MAX) };
    }

    pub(super) fn maybe_stop() -> Result<()> {
        let left = STEPS.get();
        if left == 0 {
            return Err(Error::other("cut short"));
        }
        STEPS.set(left - 1);
        Ok(())
    }

    fn files(tag: u8, n: usize) -> SaveFiles {
        (0..n).map(|i| (format!("c_{i}_0_0.chunk"), vec![tag; 40 + i])).collect()
    }

    fn sorted(files: impl IntoIterator<Item = (String, Vec<u8>)>) -> SaveFiles {
        let mut v: SaveFiles = files.into_iter().collect();
        v.sort();
        v
    }

    /// Stop a save after every possible step. What loads is the old save or the new one,
    /// never a mix, and the next save works.
    #[test]
    fn a_save_cut_short_at_any_step_leaves_the_old_one_or_the_new_one() {
        let dir = std::env::temp_dir().join(format!("bf-cut-short-{}", std::process::id()));
        let dir = dir.to_str().unwrap();
        // The new save changes three files and adds two.
        let (old, new) = (files(1, 3), files(2, 5));
        let (mut kept_old, mut got_new) = (0, 0);
        for steps in 0.. {
            let _ = std::fs::remove_dir_all(dir);
            write_save(dir, &old, &Vec::new()).unwrap();
            STEPS.set(steps);
            let done = write_save(dir, &new, &Vec::new()).is_ok();
            STEPS.set(usize::MAX);
            let got = sorted(read_save(dir).unwrap());
            if got == new {
                got_new += 1;
            } else {
                assert_eq!(got, old, "after {steps} steps the folder holds a mix");
                assert_eq!(got_new, 0, "after {steps} steps the new save was lost again");
                kept_old += 1;
            }
            let last = files(3, 5);
            write_save(dir, &last, &Vec::new()).unwrap();
            assert_eq!(sorted(read_save(dir).unwrap()), last, "the save after a crash");
            if done {
                break;
            }
        }
        let left: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).collect();
        let _ = std::fs::remove_dir_all(dir);
        assert_eq!((kept_old, got_new), (2, 12), "every step was tried");
        assert_eq!(left.len(), 5, "no journal or temp file stays behind: {left:?}");
    }

    /// Stop a save after every possible step while it puts damaged files aside. What they
    /// held is always somewhere in the folder, and trying again keeps one copy of each.
    #[test]
    fn a_save_cut_short_at_any_step_never_loses_a_damaged_file() {
        let dir = std::env::temp_dir().join(format!("bf-put-aside-{}", std::process::id()));
        let dir = dir.to_str().unwrap();
        let read = |name: &str| std::fs::read(format!("{dir}/{name}")).ok();
        // The save replaces the first and leaves out the second.
        let bad: SaveFiles = vec![("c_0_0_0.chunk".into(), b"BF".into()), ("c_9_0_0.chunk".into(), vec![])];
        for steps in 0.. {
            let _ = std::fs::remove_dir_all(dir);
            write_save(dir, &files(1, 3), &Vec::new()).unwrap();
            bad.iter().for_each(|(n, b)| std::fs::write(format!("{dir}/{n}"), b).unwrap());
            STEPS.set(steps);
            let done = write_save(dir, &files(2, 3), &bad).is_ok();
            STEPS.set(usize::MAX);
            for (name, held) in &bad {
                let there = [name.clone(), format!("{name}.damaged-1")].iter().any(|n| read(n).as_ref() == Some(held));
                assert!(there, "after {steps} steps {name} is lost");
            }
            write_save(dir, &files(3, 3), &bad).unwrap();
            assert_eq!(sorted(read_save(dir).unwrap()), files(3, 3), "after {steps} steps");
            assert_eq!(std::fs::read_dir(dir).unwrap().count(), 5, "three files and two copies");
            if done {
                break;
            }
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A world with a damaged journal is saved twice, and both saves are stopped after every
    /// possible step. The second one still has the damaged journal to put aside, but the good
    /// one of the first may be there by now, and a part of its files already in place.
    #[test]
    fn two_saves_cut_short_after_a_damaged_journal_leave_one_whole_save() {
        let dir = std::env::temp_dir().join(format!("bf-two-cut-short-{}", std::process::id()));
        let dir = dir.to_str().unwrap();
        let bad: SaveFiles = vec![(JOURNAL.into(), b"BFSJ\x01\x00\x00\x00\x05".into())];
        let saves = [files(1, 2), files(2, 2), files(3, 2)];
        // What a player finds, as one of the three saves.
        let find = |what: &str| {
            let mut got = read_save(dir).unwrap();
            got.remove(JOURNAL); // the damaged one, which only gets noted
            let got = sorted(got);
            saves.iter().position(|s| *s == got).unwrap_or_else(|| panic!("{what}: a mix of saves"))
        };
        let save = |n: usize, steps: usize| {
            STEPS.set(steps);
            let done = write_save(dir, &saves[n], &bad).is_ok();
            STEPS.set(usize::MAX);
            done
        };
        let mut good_journals = 0;
        for first in 0.. {
            let mut first_done = false;
            for second in 0.. {
                let _ = std::fs::remove_dir_all(dir);
                write_save(dir, &saves[0], &Vec::new()).unwrap();
                std::fs::write(format!("{dir}/{JOURNAL}"), &bad[0].1).unwrap();
                first_done = save(1, first);
                let after_first = find(&format!("{first} steps"));
                let journal = read_journal(dir).unwrap();
                good_journals += i32::from(journal.is_some_and(|j| j != bad[0].1));
                let second_done = save(2, second);
                let after_second = find(&format!("{first} steps, then {second}"));
                assert!(after_second >= after_first, "{first} steps, then {second}: went back");
                if second_done {
                    break;
                }
            }
            if first_done {
                break;
            }
        }
        let _ = std::fs::remove_dir_all(dir);
        assert!(good_journals > 0, "control: some first saves stopped with their journal in place");
    }

    /// A journal is only ever renamed into place whole. If one is damaged anyway, the files
    /// it was for are still there, and it does not stand in the way of the next save.
    #[test]
    fn a_damaged_journal_does_not_lock_the_world() {
        let dir = std::env::temp_dir().join(format!("bf-bad-journal-{}", std::process::id()));
        let dir = dir.to_str().unwrap();
        let _ = std::fs::remove_dir_all(dir);
        write_save(dir, &files(1, 2), &Vec::new()).unwrap();
        let bad: SaveFiles = vec![(JOURNAL.into(), b"BFSJ\x01\x00\x00\x00\x05".into())];
        std::fs::write(format!("{dir}/{JOURNAL}"), &bad[0].1).unwrap();
        let got = sorted(read_save(dir).unwrap());
        write_save(dir, &files(2, 2), &bad).unwrap();
        let after = sorted(read_save(dir).unwrap());
        let _ = std::fs::remove_dir_all(dir);
        assert_eq!(got, sorted(files(1, 2).into_iter().chain(bad)));
        assert_eq!(after, files(2, 2));
    }
}
