//! Getting a save onto the disk and back, whole (#358).
//!
//! A save is several files, and a crash or a full disk can stop it between any two
//! writes. So all of it first goes into one journal file. Renaming that into place is
//! the moment the save counts: before it the folder still holds the previous save,
//! after it the journal holds everything the new one needs. The files themselves are
//! then replaced one by one and the journal is removed. Loading reads the journal on
//! top of the files, so it never sees half of each.

use super::persistence::ByteReader;
use std::collections::HashMap;
use std::io::{Error, ErrorKind, Result, Write};

const JOURNAL: &str = "save.journal";

/// The files of a save, by name.
pub(super) type SaveFiles = Vec<(String, Vec<u8>)>;

/// Something in the folder is not what a save wrote. ErrorKind::InvalidData is how
/// callers tell this from a disk that cannot be read or written.
pub(super) fn damaged(name: &str) -> Error {
    Error::new(ErrorKind::InvalidData, format!("{name} is damaged or missing"))
}

/// Replace `path` with `bytes`, whole or not at all, and on the disk before returning.
fn write_whole(path: &str, bytes: &[u8]) -> Result<()> {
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
fn sync_folder(dir: &str) -> Result<()> {
    std::fs::File::open(dir)?.sync_all()
}

pub(super) fn write_save(dir: &str, files: &SaveFiles) -> Result<()> {
    std::fs::create_dir_all(dir)?;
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

/// Put the journal's files in their places, then drop it.
fn finish_save(dir: &str) -> Result<()> {
    let files = read_journal(dir)?;
    if files.is_empty() {
        return Ok(());
    }
    for (name, bytes) in &files {
        write_whole(&format!("{dir}/{name}"), bytes)?;
    }
    sync_folder(dir)?;
    #[cfg(test)]
    tests::maybe_stop()?;
    std::fs::remove_file(format!("{dir}/{JOURNAL}"))
}

fn read_journal(dir: &str) -> Result<SaveFiles> {
    let buf = match std::fs::read(format!("{dir}/{JOURNAL}")) {
        Ok(b) => b,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(Error::other(format!("{JOURNAL}: {e}"))),
    };
    let mut r = ByteReader::new(&buf);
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
    r.whole(JOURNAL)?;
    Ok(files)
}

/// Read a save folder. NotFound means nothing was ever saved there, and only that.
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
    files.extend(read_journal(dir)?);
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
            write_save(dir, &old).unwrap();
            STEPS.set(steps);
            let done = write_save(dir, &new).is_ok();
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
            write_save(dir, &last).unwrap();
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

    /// A journal is only ever renamed into place whole. If one is damaged anyway, say so.
    #[test]
    fn a_damaged_journal_is_reported() {
        let dir = std::env::temp_dir().join(format!("bf-bad-journal-{}", std::process::id()));
        let dir = dir.to_str().unwrap();
        let _ = std::fs::remove_dir_all(dir);
        write_save(dir, &files(1, 2)).unwrap();
        std::fs::write(format!("{dir}/{JOURNAL}"), b"BFSJ\x01\x00\x00\x00\x05").unwrap();
        let err = read_save(dir).unwrap_err();
        let _ = std::fs::remove_dir_all(dir);
        assert_eq!(err.kind(), ErrorKind::InvalidData);
        assert!(err.to_string().contains(JOURNAL));
    }
}
