use std::io;

/// Why a file or folder can't be read, written or listed. The text names it and says what the
/// system said.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum FileError {
    /// It isn't there any more: deleted, moved, renamed, or on a drive that isn't connected.
    /// Show it as missing.
    #[error("{0}")]
    Gone(String),
    /// The app may not use it (any more): the user took the access away, or the file can only
    /// be read. Ask the user to choose it again.
    #[error("{0}")]
    NoAccess(String),
    /// Anything else: a full disk, no connection to the cloud, ...
    #[error("{0}")]
    Other(String),
}

/// `ERROR_NOT_READY`, `ERROR_BAD_NETPATH`, `ERROR_BAD_NET_NAME`: a drive without its medium and
/// a computer or share that isn't there.
#[cfg(windows)]
const NOT_CONNECTED: [i32; 3] = [21, 53, 67];

impl FileError {
    /// The error `e`, met while working on `name`.
    pub(crate) fn io(name: &str, e: &io::Error) -> Self {
        let text = format!("{name}: {e}");
        #[cfg(windows)]
        if e.raw_os_error()
            .is_some_and(|code| NOT_CONNECTED.contains(&code))
        {
            return Self::Gone(text);
        }
        match e.kind() {
            // A file where the folder was, or a folder where the file was.
            io::ErrorKind::NotFound
            | io::ErrorKind::NotADirectory
            | io::ErrorKind::IsADirectory => Self::Gone(text),
            io::ErrorKind::PermissionDenied => Self::NoAccess(text),
            _ => Self::Other(text),
        }
    }
}

/// A string that isn't one a `UserFile` or a `UserFolder` was turned into.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("not a kept {expected}: {text:?}")]
pub struct BadHandle {
    pub(crate) expected: &'static str,
    pub(crate) text: String,
}
