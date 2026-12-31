use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

#[cfg(target_os = "android")]
use super::android;
use super::document;
use super::error::{BadHandle, FileError};
use super::local;
use super::name;

type Result<T> = std::result::Result<T, FileError>;

/// Where a file or folder is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Place {
    /// On Windows, and files of the app's own anywhere. Always Unicode (`Place::path`).
    Path(PathBuf),
    /// On Android: a content URI (`document.rs`), which doesn't tell the name.
    Document { uri: String, name: String },
}

impl Place {
    pub(crate) fn path(path: &Path) -> Result<Self> {
        let error = |what: &dyn fmt::Display| {
            FileError::Other(format!("can't use {}: {what}", path.display()))
        };
        let path = std::path::absolute(path).map_err(|e| error(&e))?;
        match path.to_str() {
            Some(_) => Ok(Self::Path(path)),
            None => Err(error(&"its name isn't Unicode")),
        }
    }

    fn name(&self) -> &str {
        match self {
            // A drive has no name.
            Self::Path(path) => match path.file_name() {
                Some(name) => name.to_str().unwrap_or_default(),
                None => path.to_str().unwrap_or_default(),
            },
            Self::Document { name, .. } => name,
        }
    }

    fn write(&self, kind: &str, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Path(path) => write!(f, "{kind}:path:{}", path.display()),
            Self::Document { uri, name } => {
                write!(f, "{kind}:document:{}:{uri}", document::encode(name))
            }
        }
    }

    fn parse(kind: &'static str, text: &str) -> std::result::Result<Self, BadHandle> {
        let parse = || {
            let place = text.strip_prefix(kind)?.strip_prefix(':')?;
            if let Some(path) = place.strip_prefix("path:") {
                return (!path.is_empty()).then(|| Self::Path(path.into()));
            }
            let (name, uri) = place.strip_prefix("document:")?.split_once(':')?;
            uri.starts_with("content://").then_some(())?;
            Some(Self::Document {
                uri: uri.to_string(),
                name: document::decode(name)?,
            })
        };
        parse().ok_or_else(|| BadHandle {
            expected: kind,
            text: text.to_string(),
        })
    }

    fn give_up_access(&self) -> Result<()> {
        match self {
            #[cfg(target_os = "android")]
            Self::Document { uri, name } if !document::is_inside_tree(uri) => {
                android::release(uri, name)
            }
            _ => Ok(()),
        }
    }
}

/// A document's URI outside Android: from the settings of another device.
#[cfg(not(target_os = "android"))]
fn elsewhere<T>(name: &str) -> Result<T> {
    Err(FileError::Gone(format!("{name} is on an Android device")))
}

/// A file the user chose, or one in a folder they chose.
///
/// `to_string` (or `serde`) makes text to keep in the app's settings, and `parse` a handle
/// again: it still opens after a restart of the app or the device, for reading and writing.
/// The text is not for showing, and only good on the device it was made on.
///
/// Reading and writing wait for the disk, or for the cloud the file is in: do them on a worker
/// thread. The handle can be sent there.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct UserFile(pub(crate) Place);

impl UserFile {
    /// The file at `path`, e.g. from the command line; it needn't exist.
    pub fn from_path(path: impl AsRef<Path>) -> Result<Self> {
        Place::path(path.as_ref()).map(Self)
    }

    /// The name to show, with its extension. It is the one the file had when the handle was
    /// made.
    pub fn name(&self) -> &str {
        self.0.name()
    }

    /// The whole file.
    pub fn read(&self) -> Result<Vec<u8>> {
        match &self.0 {
            Place::Path(path) => local::read(path).map_err(|e| FileError::io(self.name(), &e)),
            #[cfg(target_os = "android")]
            Place::Document { uri, name } => android::read(uri, name),
            #[cfg(not(target_os = "android"))]
            Place::Document { name, .. } => elsewhere(name),
        }
    }

    /// Replaces the file's contents. The file must still be there: one that was deleted is
    /// `FileError::Gone`, not made again.
    ///
    /// On Windows a crash or a power cut leaves the old contents or the new ones, never a mix.
    /// **Android has no such way**: the file is emptied, then written, so a crash or an error
    /// in between leaves it empty or cut short, and the old contents are lost. Keep a copy in
    /// the app's own storage until this returns if that matters. When the file is in a cloud,
    /// it is sent there after this returns.
    pub fn write(&self, data: &[u8]) -> Result<()> {
        match &self.0 {
            Place::Path(path) => {
                local::replace(path, data).map_err(|e| FileError::io(self.name(), &e))
            }
            #[cfg(target_os = "android")]
            Place::Document { uri, name } => android::write(uri, name, data),
            #[cfg(not(target_os = "android"))]
            Place::Document { name, .. } => elsewhere(name),
        }
    }

    /// Gives up the lasting access to the file, when the app forgets it. Android keeps at most
    /// 512 of them for an app, and drops the oldest without a word. A file in a chosen folder
    /// has none of its own, nor has any on Windows: nothing happens then.
    pub fn give_up_access(&self) -> Result<()> {
        self.0.give_up_access()
    }
}

/// A folder the user chose, or one in it. Kept as text like a `UserFile`, and as slow.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct UserFolder(pub(crate) Place);

/// What is in a folder (`UserFolder::list`), each part sorted by name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FolderListing {
    pub files: Vec<ListedFile>,
    pub folders: Vec<ListedFolder>,
    /// False when an Android cloud provider was still fetching the list after 10 seconds: there
    /// may be more.
    pub complete: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ListedFile {
    pub file: UserFile,
    /// In bytes, if the provider knows.
    pub size: Option<u64>,
    /// When its contents changed last, if the provider knows.
    pub modified: Option<SystemTime>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ListedFolder {
    pub folder: UserFolder,
    pub modified: Option<SystemTime>,
}

impl UserFolder {
    /// The folder at `path`; it needn't exist.
    pub fn from_path(path: impl AsRef<Path>) -> Result<Self> {
        Place::path(path.as_ref()).map(Self)
    }

    /// The name to show.
    pub fn name(&self) -> &str {
        self.0.name()
    }

    /// The files and folders in the folder, not those deeper: list its `folders` for them. One
    /// question to the system, however many files there are.
    pub fn list(&self) -> Result<FolderListing> {
        let mut listing = match &self.0 {
            Place::Path(path) => {
                let entries = local::list(path).map_err(|e| FileError::io(self.name(), &e))?;
                let mut listing = FolderListing {
                    complete: true,
                    ..Default::default()
                };
                for entry in entries {
                    let place = Place::Path(entry.path);
                    let size = Some(entry.size);
                    listing.add(place, entry.is_folder, size, entry.modified);
                }
                listing
            }
            #[cfg(target_os = "android")]
            Place::Document { uri, name } => android::list(uri, name)?,
            #[cfg(not(target_os = "android"))]
            Place::Document { name, .. } => return elsewhere(name),
        };
        listing
            .files
            .sort_by(|a, b| a.file.name().cmp(b.file.name()));
        listing
            .folders
            .sort_by(|a, b| a.folder.name().cmp(b.folder.name()));
        Ok(listing)
    }

    /// Makes a new, empty file in the folder. It never replaces one: when `name` is taken, or
    /// has characters a file's name can't have, the new file gets another. Ask it for its
    /// `name`.
    pub fn create_file(&self, name: &str) -> Result<UserFile> {
        let wanted = name::safe(name);
        match &self.0 {
            Place::Path(path) => local::create(path, &wanted)
                .map(|path| UserFile(Place::Path(path)))
                .map_err(|e| FileError::io(&wanted, &e)),
            #[cfg(target_os = "android")]
            Place::Document { uri, .. } => android::create(uri, &wanted),
            #[cfg(not(target_os = "android"))]
            Place::Document { name, .. } => elsewhere(name),
        }
    }

    /// As `UserFile::give_up_access`. The files and folders in it can't be used any more
    /// either.
    pub fn give_up_access(&self) -> Result<()> {
        self.0.give_up_access()
    }
}

impl FolderListing {
    pub(crate) fn add(
        &mut self,
        place: Place,
        is_folder: bool,
        size: Option<u64>,
        modified: Option<SystemTime>,
    ) {
        if is_folder {
            let folder = UserFolder(place);
            self.folders.push(ListedFolder { folder, modified });
        } else {
            self.files.push(ListedFile {
                file: UserFile(place),
                size,
                modified,
            });
        }
    }
}

/// To text and back, the same for both handles.
macro_rules! text {
    ($handle:ident, $kind:literal) => {
        impl fmt::Display for $handle {
            fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
                self.0.write($kind, f)
            }
        }

        impl FromStr for $handle {
            type Err = BadHandle;

            fn from_str(text: &str) -> std::result::Result<Self, BadHandle> {
                Place::parse($kind, text).map(Self)
            }
        }

        impl TryFrom<String> for $handle {
            type Error = BadHandle;

            fn try_from(text: String) -> std::result::Result<Self, BadHandle> {
                text.parse()
            }
        }

        impl From<$handle> for String {
            fn from(handle: $handle) -> String {
                handle.to_string()
            }
        }
    };
}

text!(UserFile, "file");
text!(UserFolder, "folder");
