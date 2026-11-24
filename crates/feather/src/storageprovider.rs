use anyhow::{bail, Context, Result};
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::path::Path;

/// Platform-independent storage of the app's own data: files it writes and reads back, kept
/// between runs. The writable counterpart of `AssetsProvider`.
///
/// - Windows: a directory in the user's local application data, `%LOCALAPPDATA%\<app_dir>`
///   (`create_storage_provider`).
/// - Android: the app's internal storage, `/data/data/<package>/files`
///   (`DirStorageProvider::android`), private to the app, removed when it is uninstalled.
///
/// Names are paths relative to the storage root with `/` as separator, like asset names, e.g.
/// `"state.json"` or `"scores/level1.bin"`. `..`, absolute paths, empty names and names ending
/// in `.tmp` are refused (see `check_storage_name`).
///
/// Calls are synchronous and meant for small files (state, settings).
pub trait StorageProvider {
    /// The contents of `name`, or `None` when there is no such file.
    fn read(&self, name: &str) -> Result<Option<Vec<u8>>>;
    /// Replaces `name` with `data`, as a whole: after a crash or a power cut it holds either the
    /// old contents or the new ones, never a mix. Creates the directories it needs.
    fn write(&self, name: &str, data: &[u8]) -> Result<()>;
    /// Removes `name`; no error when it doesn't exist.
    fn remove(&self, name: &str) -> Result<()>;
    /// Whether `name` exists.
    fn exists(&self, name: &str) -> Result<bool>;
    /// The names of the files directly in directory `dir` (`""` for the root), sorted. Names
    /// only, without `dir`; an empty list when `dir` doesn't exist.
    fn list(&self, dir: &str) -> Result<Vec<String>>;
    /// The directory on disk, for logs and for files the app opens itself; `None` for storage
    /// that isn't on disk (tests).
    fn get_base_dir(&self) -> Option<&Path>;
}

/// Creates the storage for the current platform: `%LOCALAPPDATA%\<app_dir>` on Windows
/// (`DirStorageProvider::local_app_data`). On Android, use `DirStorageProvider::android` with the
/// `AndroidApp` that `android_main` receives.
#[cfg(windows)]
pub fn create_storage_provider(app_dir: &str) -> Result<Box<dyn StorageProvider>> {
    Ok(Box::new(
        super::dirstorageprovider::DirStorageProvider::local_app_data(app_dir)?,
    ))
}

/// The extension of the file a write goes to before it replaces the real one.
pub(crate) const TMP_EXTENSION: &str = ".tmp";

/// Checks a storage file name: `/`-separated parts, each non-empty, not `.` or `..`, without
/// `\` or `:` (so that it can't leave the storage directory on either platform), and not ending
/// in `.tmp` (the writes' own files).
pub fn check_storage_name(name: &str) -> Result<()> {
    check_parts(name, "file name")?;
    if name.ends_with(TMP_EXTENSION) {
        bail!("bad storage file name {name:?}: names ending in {TMP_EXTENSION} are reserved");
    }
    Ok(())
}

/// Checks a directory name for `StorageProvider::list`: like a file name, or `""` for the root.
pub fn check_storage_dir(dir: &str) -> Result<()> {
    if dir.is_empty() {
        return Ok(());
    }
    check_parts(dir, "directory name")
}

fn check_parts(name: &str, what: &str) -> Result<()> {
    if name.is_empty() {
        bail!("bad storage {what}: empty");
    }
    for part in name.split('/') {
        if part.is_empty() || part == "." || part == ".." || part.contains(['\\', ':']) {
            bail!(
                "bad storage {what} {name:?}: parts must be non-empty, not . or .., \
                 without \\ or :"
            );
        }
    }
    Ok(())
}

/// `read` of a JSON file, parsed into `T`; `None` when there is no file. A file that can't be
/// parsed is an error.
pub fn read_json<T: DeserializeOwned>(
    storage: &dyn StorageProvider,
    name: &str,
) -> Result<Option<T>> {
    match storage.read(name)? {
        None => Ok(None),
        Some(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .with_context(|| format!("failed to parse stored {name}")),
    }
}

/// `write` of `value` as pretty JSON.
pub fn write_json<T: Serialize + ?Sized>(
    storage: &dyn StorageProvider,
    name: &str,
    value: &T,
) -> Result<()> {
    let json =
        serde_json::to_vec_pretty(value).with_context(|| format!("failed to serialize {name}"))?;
    storage.write(name, &json)
}

/// Storage kept in memory: nothing survives the process. For tests of apps, and apps that run
/// without storage.
#[derive(Default)]
pub struct MemoryStorageProvider {
    files: std::cell::RefCell<std::collections::BTreeMap<String, Vec<u8>>>,
}

impl StorageProvider for MemoryStorageProvider {
    fn read(&self, name: &str) -> Result<Option<Vec<u8>>> {
        check_storage_name(name)?;
        Ok(self.files.borrow().get(name).cloned())
    }

    fn write(&self, name: &str, data: &[u8]) -> Result<()> {
        check_storage_name(name)?;
        self.files
            .borrow_mut()
            .insert(name.to_string(), data.to_vec());
        Ok(())
    }

    fn remove(&self, name: &str) -> Result<()> {
        check_storage_name(name)?;
        self.files.borrow_mut().remove(name);
        Ok(())
    }

    fn exists(&self, name: &str) -> Result<bool> {
        check_storage_name(name)?;
        Ok(self.files.borrow().contains_key(name))
    }

    fn list(&self, dir: &str) -> Result<Vec<String>> {
        check_storage_dir(dir)?;
        let prefix = if dir.is_empty() {
            String::new()
        } else {
            format!("{dir}/")
        };
        // The map is sorted, so the names are too.
        Ok(self
            .files
            .borrow()
            .keys()
            .filter_map(|k| k.strip_prefix(&prefix))
            .filter(|rest| !rest.contains('/'))
            .map(str::to_string)
            .collect())
    }

    fn get_base_dir(&self) -> Option<&Path> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[test]
    fn names_are_checked() {
        for good in [
            "state.json",
            "a/b.bin",
            "scores/level 1.bin",
            ".hidden",
            "a.tmp.json",
        ] {
            assert!(check_storage_name(good).is_ok(), "{good}");
        }
        for bad in [
            "", "/a", "a/", "a//b", ".", "..", "a/../b", "./a", "a\\b", "c:x", "x.tmp", "d/x.tmp",
        ] {
            assert!(check_storage_name(bad).is_err(), "{bad:?}");
        }
        assert!(check_storage_dir("").is_ok());
        assert!(check_storage_dir("a/b").is_ok());
        assert!(check_storage_dir("..").is_err());
    }

    #[derive(Serialize, Deserialize, PartialEq, Debug)]
    struct State {
        demo: usize,
        name: String,
    }

    #[test]
    fn json_round_trip() {
        let storage = MemoryStorageProvider::default();
        assert_eq!(read_json::<State>(&storage, "state.json").unwrap(), None);
        let state = State {
            demo: 7,
            name: "x".into(),
        };
        write_json(&storage, "state.json", &state).unwrap();
        assert_eq!(
            read_json::<State>(&storage, "state.json").unwrap(),
            Some(state)
        );
    }

    #[test]
    fn broken_json_is_an_error() {
        let storage = MemoryStorageProvider::default();
        storage.write("state.json", b"{ nope").unwrap();
        let err = read_json::<State>(&storage, "state.json").unwrap_err();
        assert!(format!("{err:#}").contains("state.json"));
    }

    #[test]
    fn memory_storage() {
        let storage = MemoryStorageProvider::default();
        assert_eq!(storage.read("a.bin").unwrap(), None);
        storage.write("b.bin", &[2]).unwrap();
        storage.write("a.bin", &[1]).unwrap();
        storage.write("d/c.bin", &[3]).unwrap();
        assert_eq!(storage.read("a.bin").unwrap(), Some(vec![1]));
        assert!(storage.exists("d/c.bin").unwrap());
        assert_eq!(storage.list("").unwrap(), ["a.bin", "b.bin"]);
        assert_eq!(storage.list("d").unwrap(), ["c.bin"]);
        storage.remove("a.bin").unwrap();
        storage.remove("a.bin").unwrap();
        assert!(!storage.exists("a.bin").unwrap());
        assert!(storage.write("../x", &[]).is_err());
        assert!(storage.get_base_dir().is_none());
    }
}
