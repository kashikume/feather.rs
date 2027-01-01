//! File dialogs for feather apps, and lasting access to the files and folders the user chooses
//! in them, on Windows and Android.
//!
//! ```no_run
//! use feather_files::{Answer, Dialogs, FileFilter, UserFolder};
//!
//! let mut dialogs = Dialogs::new(); // on Android: Dialogs::android(&app)
//! let question = dialogs.open_file(&[
//!     FileFilter::new("Songs", &["gpd"]),
//!     FileFilter::new("Tabs", &["gp3", "gp4", "gp5", "gpx", "gp"]),
//! ]);
//!
//! // Every frame:
//! while let Some((id, answer)) = dialogs.take_answer() {
//!     match answer {
//!         Answer::File(file) if id == question => {
//!             let bytes = file.read()?; // better on a worker thread
//!             let setting = file.to_string(); // still opens after a restart
//!         }
//!         Answer::WrongKind { name } => println!("{name} is not a song"),
//!         Answer::Cancelled => {}
//!         other => println!("{other:?}"),
//!     }
//! }
//!
//! let library: UserFolder = "folder:path:C:\\Songs".parse()?;
//! for song in library.list()?.files {
//!     println!("{} {:?}", song.file.name(), song.modified);
//! }
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! The crate doesn't depend on `feather`, nor the engine on it: `Dialogs` belongs to the app,
//! which asks it for answers every frame, as it calls `Audio::update` of `feather-audio`.
//! These files are the user's; the app's own go through the engine's `StorageProvider`. How
//! it works, and why, is in `doc/archive/done-file-dialogs-plan.md`.

#[cfg(target_os = "android")]
pub mod android;
mod dialogs;
mod document;
mod error;
mod filter;
mod handle;
mod local;
mod name;
#[cfg(any(target_os = "android", test))]
mod pending;
#[cfg(test)]
mod tests;
#[cfg(windows)]
mod windows;

pub use dialogs::{Answer, DialogError, DialogId, Dialogs};
pub use error::{BadHandle, FileError};
pub use filter::FileFilter;
pub use handle::{FolderListing, ListedFile, ListedFolder, UserFile, UserFolder};
