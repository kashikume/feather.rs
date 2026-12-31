//! Files with a path, through `std::fs`.

use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime};

use super::name;

/// What a file being written is called until it takes its place: `~feather-<process>-<n>.tmp`.
/// One left by a crash isn't listed.
const TMP_START: &str = "~feather-";
const TMP_END: &str = ".tmp";

/// How often and how long to wait for a program that has the file open for a moment, as
/// OneDrive and virus scanners do after every change.
const REPLACE_TRIES: u32 = 10;
const REPLACE_WAIT: Duration = Duration::from_millis(50);

pub(crate) struct Entry {
    pub path: PathBuf,
    pub is_folder: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
}

pub(crate) fn read(path: &Path) -> io::Result<Vec<u8>> {
    // Windows calls a folder "access denied".
    if fs::metadata(path)?.is_dir() {
        return Err(ErrorKind::IsADirectory.into());
    }
    fs::read(path)
}

/// Replaces the contents of the file at `path`, which must exist: written next to it, flushed
/// to disk and renamed over it, so there is always a whole old or new file.
pub(crate) fn replace(path: &Path, data: &[u8]) -> io::Result<()> {
    // Through a link, not over it.
    let target;
    let path = if fs::symlink_metadata(path)?.is_symlink() {
        target = fs::canonicalize(path)?;
        &target
    } else {
        path
    };
    let metadata = fs::metadata(path)?;
    if metadata.is_dir() {
        return Err(ErrorKind::IsADirectory.into());
    }
    if metadata.permissions().readonly() {
        return Err(ErrorKind::PermissionDenied.into());
    }
    let (tmp, mut file) = create_tmp(path.parent().unwrap_or(path))?;
    let written = file.write_all(data).and_then(|()| file.sync_all());
    drop(file);
    let replaced = written.and_then(|()| rename_over(&tmp, path));
    if replaced.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    replaced
}

fn create_tmp(folder: &Path) -> io::Result<(PathBuf, File)> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    loop {
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let process = std::process::id();
        let path = folder.join(format!("{TMP_START}{process}-{number}{TMP_END}"));
        match File::create_new(&path) {
            Ok(file) => return Ok((path, file)),
            // Left by a crash of a process with the same number.
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
}

fn rename_over(tmp: &Path, path: &Path) -> io::Result<()> {
    let mut tries = 1;
    loop {
        match fs::rename(tmp, path) {
            Err(e) if in_use(&e) && tries < REPLACE_TRIES => {
                tries += 1;
                std::thread::sleep(REPLACE_WAIT);
            }
            // Still open in another program: that isn't access taken away.
            Err(e) if in_use(&e) => return Err(io::Error::other(format!("in use: {e}"))),
            result => return result,
        }
    }
}

/// Whether another program may have the file open. Windows says "access denied" of that too;
/// that the folder can be written is known by then, as the new file was made in it.
fn in_use(e: &io::Error) -> bool {
    const ERROR_ACCESS_DENIED: i32 = 5;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    cfg!(windows)
        && matches!(
            e.raw_os_error(),
            Some(ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION)
        )
}

/// What is in the folder. Links to files are followed; links to folders are left out, as they
/// can lead back up.
pub(crate) fn list(folder: &Path) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let path = entry.path();
        let Ok(name) = entry.file_name().into_string() else {
            log::warn!("{} is left out: its name isn't Unicode", path.display());
            continue;
        };
        if name.starts_with(TMP_START) && name.ends_with(TMP_END) {
            continue;
        }
        let link = entry.file_type()?.is_symlink();
        // On Windows an entry comes with its metadata: nothing more is asked for.
        let metadata = if link {
            fs::metadata(&path)
        } else {
            entry.metadata()
        };
        let metadata = match metadata {
            Ok(metadata) if link && metadata.is_dir() => continue,
            Ok(metadata) => metadata,
            // Deleted since, or a link to nothing.
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(e) => {
                log::warn!("{} is left out: {e}", path.display());
                continue;
            }
        };
        entries.push(Entry {
            path,
            is_folder: metadata.is_dir(),
            size: metadata.len(),
            modified: metadata.modified().ok(),
        });
    }
    Ok(entries)
}

/// Makes a new, empty file, under another name if `wanted` is taken. Returns its path.
pub(crate) fn create(folder: &Path, wanted: &str) -> io::Result<PathBuf> {
    let mut path = folder.join(wanted);
    let mut number = 1;
    loop {
        match File::create_new(&path) {
            Ok(_) => return Ok(path),
            Err(e) if e.kind() == ErrorKind::AlreadyExists || path.is_dir() => {
                path = folder.join(name::numbered(wanted, number));
                number += 1;
            }
            Err(e) => return Err(e),
        }
    }
}

/// Makes an empty file at `path` unless there is one.
#[cfg(windows)]
pub(crate) fn create_missing(path: &Path) -> io::Result<()> {
    match File::create_new(path) {
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(()),
        result => result.map(drop),
    }
}
