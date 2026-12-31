//! Android's document URIs, taken apart and put together as `DocumentsContract` does it, but
//! without a call into Java for every file of a folder.
//!
//! - a file from the picker: `content://<provider>/document/<id>`;
//! - a folder from the picker: `content://<provider>/tree/<id>`;
//! - anything in it, itself included: `content://<provider>/tree/<id>/document/<id>`. The
//!   folder's grant covers these.
//!
//! The ids are percent-encoded. Nothing here needs Android, so it is tested on every platform.

// Used on Android only.
#![cfg_attr(not(target_os = "android"), allow(dead_code))]

use super::error::FileError;

/// The parts of a folder's URI.
struct Tree<'a> {
    /// `content://<provider>/tree/<id>`.
    base: &'a str,
    /// The encoded id of the folder itself: the tree's, or that of a folder in it.
    id: &'a str,
}

fn tree(uri: &str) -> Option<Tree<'_>> {
    let start = "content://".len();
    let provider_end = start + uri.strip_prefix("content://")?.find('/')?;
    let rest = uri[provider_end..].strip_prefix("/tree/")?;
    let id_start = uri.len() - rest.len();
    let Some(id_len) = rest.find('/') else {
        return (!rest.is_empty()).then_some(Tree {
            base: uri,
            id: rest,
        });
    };
    let id = rest[id_len..].strip_prefix("/document/")?;
    let whole = !id.is_empty() && !id.contains('/');
    whole.then_some(Tree {
        base: &uri[..id_start + id_len],
        id,
    })
}

/// Whether the URI is of something inside a chosen folder, which needs no grant of its own.
pub(crate) fn is_inside_tree(uri: &str) -> bool {
    tree(uri).is_some_and(|tree| tree.base.len() < uri.len())
}

/// The folder as a document: what new files are created in.
pub(crate) fn folder_document(folder: &str) -> Option<String> {
    let Tree { base, id } = tree(folder)?;
    Some(format!("{base}/document/{id}"))
}

/// What to query for the folder's contents.
pub(crate) fn children(folder: &str) -> Option<String> {
    let Tree { base, id } = tree(folder)?;
    Some(format!("{base}/document/{id}/children"))
}

/// The document `id` (not encoded) in the same tree as `folder`.
pub(crate) fn in_same_tree(folder: &str, id: &str) -> Option<String> {
    Some(format!("{}/document/{}", tree(folder)?.base, encode(id)))
}

/// As `android.net.Uri.encode`.
pub(crate) fn encode(text: &str) -> String {
    let mut encoded = String::with_capacity(text.len() + 16);
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"_-!.~'()*".contains(&byte) {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

pub(crate) fn decode(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.bytes();
    while let Some(byte) = rest.next() {
        if byte == b'%' {
            let digit = |b: Option<u8>| (b? as char).to_digit(16);
            let (high, low) = (digit(rest.next())?, digit(rest.next())?);
            bytes.push((high * 16 + low) as u8);
        } else {
            bytes.push(byte);
        }
    }
    String::from_utf8(bytes).ok()
}

/// What the exception `class` with the message `message`, thrown for a document, means.
pub(crate) fn error(class: &str, message: &str, text: String) -> FileError {
    let missing = ["FileNotFoundException", "Missing file", "ENOENT"];
    let denied = ["EACCES", "EPERM", "Permission denied"];
    let says = |words: &[&str]| words.iter().any(|word| message.contains(word));
    match class.rsplit('.').next().unwrap_or(class) {
        "SecurityException" => FileError::NoAccess(text),
        // Also what a file that can't be opened is told with.
        "FileNotFoundException" if says(&denied) => FileError::NoAccess(text),
        "FileNotFoundException" => FileError::Gone(text),
        // A file missing from a chosen folder: Android fails to determine that it is in it.
        "IllegalArgumentException" if says(&missing) => FileError::Gone(text),
        _ => FileError::Other(text),
    }
}
