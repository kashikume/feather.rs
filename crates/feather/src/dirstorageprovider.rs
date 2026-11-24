use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use super::storageprovider::{
    check_storage_dir, check_storage_name, StorageProvider, TMP_EXTENSION,
};

/// `StorageProvider` keeping files in a directory: the same on both platforms, only the
/// directory differs (`local_app_data` on Windows, `android` on Android, `from_path` for any).
///
/// A write goes to `<name>.tmp` next to the file, flushed to disk, then renamed over `<name>`:
/// the rename replaces the file in one step (`MoveFileExW` with `MOVEFILE_REPLACE_EXISTING` on
/// Windows, `rename(2)` on Android), so there is always a whole old or new file. A `.tmp` left
/// by a crash is ignored, and overwritten by the next write of that name.
pub struct DirStorageProvider {
    base_dir: PathBuf,
}

impl DirStorageProvider {
    /// Storage in `base_dir` as given; it is created on the first `write`.
    pub fn from_path(base_dir: impl Into<PathBuf>) -> Self {
        Self {
            base_dir: base_dir.into(),
        }
    }

    /// Windows: storage in `%LOCALAPPDATA%\<app_dir>` (e.g.
    /// `C:\Users\<user>\AppData\Local\FeatherTestApp`), created now. `app_dir` is a single
    /// directory name.
    #[cfg(windows)]
    pub fn local_app_data(app_dir: &str) -> Result<Self> {
        if check_storage_name(app_dir).is_err() || app_dir.contains('/') {
            anyhow::bail!("bad storage directory name {app_dir:?}: one directory name expected");
        }
        let dir = local_app_data_dir()?.join(app_dir);
        fs::create_dir_all(&dir)
            .with_context(|| format!("failed to create the storage directory {}", dir.display()))?;
        Ok(Self::from_path(dir))
    }

    /// Android: storage in the app's internal data path (`/data/data/<package>/files`), created
    /// now.
    #[cfg(target_os = "android")]
    pub fn android(app: &super::AndroidApp) -> Result<Self> {
        let dir = app
            .internal_data_path()
            .context("the activity has no internal data path")?;
        fs::create_dir_all(&dir)
            .with_context(|| format!("failed to create the storage directory {}", dir.display()))?;
        Ok(Self::from_path(dir))
    }

    fn path(&self, name: &str) -> PathBuf {
        let mut path = self.base_dir.clone();
        path.extend(name.split('/'));
        path
    }
}

impl StorageProvider for DirStorageProvider {
    fn read(&self, name: &str) -> Result<Option<Vec<u8>>> {
        check_storage_name(name)?;
        let path = self.path(name);
        match fs::read(&path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e).with_context(|| format!("failed to read {}", path.display())),
        }
    }

    fn write(&self, name: &str, data: &[u8]) -> Result<()> {
        check_storage_name(name)?;
        let path = self.path(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("failed to create {}", parent.display()))?;
        }
        let mut tmp = path.clone().into_os_string();
        tmp.push(TMP_EXTENSION);
        let tmp = PathBuf::from(tmp);
        let written = (|| {
            let mut file = fs::File::create(&tmp)?;
            file.write_all(data)?;
            file.sync_all()
        })();
        if let Err(e) = written {
            let _ = fs::remove_file(&tmp);
            return Err(e).with_context(|| format!("failed to write {}", tmp.display()));
        }
        fs::rename(&tmp, &path).with_context(|| {
            format!(
                "failed to replace {} with {}",
                path.display(),
                tmp.display()
            )
        })
    }

    fn remove(&self, name: &str) -> Result<()> {
        check_storage_name(name)?;
        let path = self.path(name);
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e).with_context(|| format!("failed to remove {}", path.display())),
        }
    }

    fn exists(&self, name: &str) -> Result<bool> {
        check_storage_name(name)?;
        let path = self.path(name);
        path.try_exists()
            .map(|exists| exists && path.is_file())
            .with_context(|| format!("failed to check {}", path.display()))
    }

    fn list(&self, dir: &str) -> Result<Vec<String>> {
        check_storage_dir(dir)?;
        let path = if dir.is_empty() {
            self.base_dir.clone()
        } else {
            self.path(dir)
        };
        let entries = match fs::read_dir(&path) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e).with_context(|| format!("failed to list {}", path.display())),
        };
        let mut names = Vec::new();
        for entry in entries {
            let entry = entry.with_context(|| format!("failed to list {}", path.display()))?;
            if !entry.file_type()?.is_file() {
                continue;
            }
            // Names that aren't UTF-8 weren't written through the storage.
            if let Ok(name) = entry.file_name().into_string() {
                if !name.ends_with(TMP_EXTENSION) {
                    names.push(name);
                }
            }
        }
        names.sort();
        Ok(names)
    }

    fn get_base_dir(&self) -> Option<&Path> {
        Some(&self.base_dir)
    }
}

/// `FOLDERID_LocalAppData`, from the shell (not the `LOCALAPPDATA` environment variable, which
/// a parent process may have left out or changed).
#[cfg(windows)]
fn local_app_data_dir() -> Result<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{
        FOLDERID_LocalAppData, SHGetKnownFolderPath, KF_FLAG_CREATE,
    };

    let mut path: windows_sys::core::PWSTR = std::ptr::null_mut();
    // SAFETY: `path` receives a string the shell allocates, freed below in every case.
    let hr = unsafe {
        SHGetKnownFolderPath(
            &FOLDERID_LocalAppData,
            KF_FLAG_CREATE as u32,
            std::ptr::null_mut(),
            &mut path,
        )
    };
    let result = if hr >= 0 && !path.is_null() {
        // SAFETY: on success `path` is a NUL-terminated wide string.
        let wide = unsafe {
            let len = (0..).take_while(|&i| *path.add(i) != 0).count();
            std::slice::from_raw_parts(path, len)
        };
        Ok(PathBuf::from(std::ffi::OsString::from_wide(wide)))
    } else {
        Err(anyhow::anyhow!(
            "failed to find the local application data folder (HRESULT {hr:#010x})"
        ))
    };
    // SAFETY: allocated by `SHGetKnownFolderPath` (null is fine).
    unsafe { CoTaskMemFree(path as *const _) };
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storageprovider::{read_json, write_json};

    /// A fresh, empty directory for one test, under the system's temporary directory.
    fn temp_dir(test: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("feather-storage-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn write_read_overwrite_remove() {
        let dir = temp_dir("basic");
        let storage = DirStorageProvider::from_path(&dir);
        assert_eq!(storage.read("a.bin").unwrap(), None);
        assert!(!storage.exists("a.bin").unwrap());
        assert_eq!(storage.list("").unwrap(), Vec::<String>::new());

        storage.write("a.bin", &[1, 2]).unwrap();
        assert_eq!(storage.read("a.bin").unwrap(), Some(vec![1, 2]));
        storage.write("a.bin", &[3]).unwrap();
        assert_eq!(storage.read("a.bin").unwrap(), Some(vec![3]));
        assert_eq!(fs::read(dir.join("a.bin")).unwrap(), [3]);
        assert!(!dir.join("a.bin.tmp").exists());

        storage.remove("a.bin").unwrap();
        storage.remove("a.bin").unwrap();
        assert!(!storage.exists("a.bin").unwrap());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn subdirectories_and_list() {
        let dir = temp_dir("list");
        let storage = DirStorageProvider::from_path(&dir);
        storage.write("b.bin", &[]).unwrap();
        storage.write("a.bin", &[]).unwrap();
        storage.write("scores/level1.bin", &[7]).unwrap();
        assert_eq!(
            fs::read(dir.join("scores").join("level1.bin")).unwrap(),
            [7]
        );
        // A write cut short by a crash.
        fs::write(dir.join("c.bin.tmp"), [9]).unwrap();
        assert_eq!(storage.list("").unwrap(), ["a.bin", "b.bin"]);
        assert_eq!(storage.list("scores").unwrap(), ["level1.bin"]);
        assert_eq!(storage.list("none").unwrap(), Vec::<String>::new());
        assert!(!storage.exists("scores").unwrap());
        // The leftover is replaced by the next write.
        storage.write("c.bin", &[1]).unwrap();
        assert_eq!(storage.read("c.bin").unwrap(), Some(vec![1]));
        assert!(!dir.join("c.bin.tmp").exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn bad_names_are_refused() {
        let dir = temp_dir("names");
        let storage = DirStorageProvider::from_path(&dir);
        assert!(storage.write("../escape.bin", &[]).is_err());
        assert!(storage.read("a\\b").is_err());
        assert!(storage.list("..").is_err());
        assert!(!dir.exists());
    }

    #[test]
    fn json() {
        let dir = temp_dir("json");
        let storage = DirStorageProvider::from_path(&dir);
        write_json(&storage, "state.json", &vec![1, 2, 3]).unwrap();
        assert_eq!(
            read_json::<Vec<i32>>(&storage, "state.json").unwrap(),
            Some(vec![1, 2, 3])
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn local_app_data_is_in_the_shells_folder() {
        let name = format!("FeatherStorageTest{}", std::process::id());
        let storage = DirStorageProvider::local_app_data(&name).unwrap();
        let dir = storage.get_base_dir().unwrap().to_path_buf();
        assert_eq!(dir, local_app_data_dir().unwrap().join(&name));
        assert!(dir.is_dir());
        // The user's own folder, e.g. C:\Users\<user>\AppData\Local.
        assert!(dir.ends_with(Path::new("AppData").join("Local").join(&name)));
        fs::remove_dir_all(&dir).unwrap();
        assert!(DirStorageProvider::local_app_data("a/b").is_err());
        assert!(DirStorageProvider::local_app_data("..").is_err());
        assert!(DirStorageProvider::local_app_data("").is_err());
    }
}
