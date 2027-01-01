# File dialogs, and the files they give

> Archived on 2026-12-31: done. What is left to try on a phone is in the open Android items
> ([../todo/android-plan.md](../todo/android-plan.md)).

Goal: **an app asks the user for a file to open, a place to save one, or a folder, on Windows and
Android, and can still use what was chosen after a restart.** First for Guitar Prompter's library of
songs. How to use it is in the README's
[Files the user chooses](../../README.md#files-the-user-chooses), what an Android app adds in
[android.md](../android.md#file-dialogs).

## What the C++ side does

The dialogs are Guitar Prompter's, not the C++ engine's. On Windows `easywin::FileDialog` shows open,
save and folder with `IFileDialog`; the call returns when the dialog is closed, and the app keeps the
last folder for each kind of file in its settings. Here Windows remembers the last folder itself. On
Android there is only the import of a library, through the activity.

## Decisions

- **A crate of its own**, `feather-files`, which knows nothing of the engine, nor the engine of it.
  The app asks `Dialogs` for answers every frame, as it calls `Audio::update`. Frames are drawn all the
  time, so nothing has to wake the event loop; while the app is suspended or minimized an answer waits.
- **Questions with ids, answers in a queue**, not callbacks: a callback would need the app's state while
  the app is borrowed. Every question gets one answer.
- **A second question** while a dialog is open fails at once (`AlreadyOpen`). Waiting for its turn, it
  would open a dialog the user no longer expects; replacing the first would throw away their choice.
- **The wrong kind** is an answer of its own, with the name but no file, so that an app can't use the
  file by mistake, and can say what was wrong with it. The same on both systems.
- **One handle type for both systems**: a path or a content URI inside, text outside (`file:path:...`,
  `file:document:<name>:<uri>`; `folder:` for folders). The name is in the text, as asking Android
  for it takes a query. On another device's text a call gives `Gone`.
- **Saving makes the file** on Windows too, as Android does: an app has one case.
- **`create_file` never replaces**: Android's providers add "(1)" to a taken name, so Windows does too.

## Windows

- `IFileDialog` on an STA thread of its own for each dialog, because `Show` runs until it is closed.
- Its owner is the app's window, so it is above it, also in borderless full screen, and the window
  takes no input. `Dialogs` finds the window by the thread it is used on, so it isn't `Send`.
- Dropping `Dialogs` closes the dialog and waits for its thread, up to 2 seconds, handling the messages
  sent to the window meanwhile: the dialog's thread needs them to close. The dialog's own prompt
  ("replace the file?") is a task dialog and ignores `WM_CLOSE`: it is answered no first
  (`TDM_CLICK_BUTTON`).
- Replacing writes a temporary file beside the file (`~feather-<pid>-<n>.tmp`), flushes it to the disk
  and renames it. A crash can leave that file behind. A file in use is tried again for half a second.
- Links to folders are left out of a list, so that going through subfolders ends.

## Android

- The Storage Access Framework through JNI: `ACTION_OPEN_DOCUMENT`, `ACTION_CREATE_DOCUMENT`,
  `ACTION_OPEN_DOCUMENT_TREE`, started on Java's main thread.
- The answer comes to the activity's `onActivityResult`. `registerForActivityResult` would need more
  Kotlin in each app. Request codes begin at a number made from the process id, so that an answer
  meant for a killed process isn't taken for one of this one's.
- A worker thread finishes the answer: asks the name, checks the extension, takes the lasting grant.
- A folder is one query for all the columns; the URIs of its files are built in Rust.
- Files are read and written through their descriptors. Writing asks for `wt`; some providers don't
  cut the file with it, so it is cut afterwards when the old end is still there.
- Every Java exception becomes an error, `FileNotFoundException` `Gone` and `SecurityException`
  `NoAccess`.

## Checked

On Windows, release builds of demo 32, its real dialogs driven by a script:

- Open, save and folder, each chosen and cancelled; a file of the wrong kind; a second question while
  a dialog was open; saving under a new name, a name without an extension and one with another.
- The dialog belongs to the window and is above it, also in full screen.
- Frames went on while a dialog was open: mostly 13.5 to 18 ms apart, in single cases 22, 36 and 39 ms,
  which is within the stalls the README's *Frame pacing* describes. Sound went on without an underrun.
- Closing the app with each dialog open, and at the prompt to replace a file: exit code 0 within a
  second, and the file as it was.
- After a restart the file, the saved file and the folder opened again, and the saved file was written,
  shorter and longer; a deleted file was shown as missing.
- Listing 1000 files in 20 folders: 1.9 ms (a debug build).

On a phone (Galaxy S25, 2027-01-01), demo 32:

- The first version forgot the question as soon as the picker opened: no answer came, and every later
  question was `AlreadyOpen`. Fixed; the question is kept in `pending.rs` now, which has a test.
- Open, save and folder, each chosen and cancelled, several in a row; a file of the wrong kind; names
  with Polish letters.
- Writing the saved file shorter and longer. Saving under a taken name, and making a file with one,
  twice: `a (1).txt`. It was `a.txt (1)` before new files got the type Android has for their extension.
- After ending the app the saved file and the folder opened again; a deleted file was `Gone`.
- The process killed while the picker was open: the app started as always, and the next dialog worked.
- Listing 1007 files in 3 folders: 0.44 s.
- OneDrive: a file opened (0.5 s), written and opened again after the app ended. What was written
  was on a computer 5 seconds later; an earlier write took minutes. It isn't offered when
  saving or choosing a folder.

Tests: 19 for the crate, one for the demo.

**Not checked**: access after restarting the phone. By ear and by eye: the sound and the movement while
a dialog is open. A power cut while writing.
