//! Windows' file dialogs (`IFileDialog`), each on a thread of its own: `Show` returns only when
//! the dialog is closed, and the app's window has to go on meanwhile.

use std::os::windows::io::AsRawHandle;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::core::{BOOL, HRESULT, HSTRING, PCWSTR};
use windows::Win32::Foundation::{ERROR_CANCELLED, HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
};
use windows::Win32::System::Threading::{GetCurrentThreadId, GetThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetActiveWindow, IsWindowEnabled};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FileOpenDialog, FileSaveDialog, IFileDialog, FILEOPENDIALOGOPTIONS, FOS_FILEMUSTEXIST,
    FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS,
    FOS_STRICTFILETYPES, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumThreadWindows, GetWindow, GetWindowThreadProcessId, IsWindowVisible,
    MsgWaitForMultipleObjectsEx, PeekMessageW, PostMessageW, GW_OWNER, IDNO, MSG, MWMO_NONE,
    PEEK_MESSAGE_REMOVE_TYPE, PM_NOREMOVE, PM_QS_SENDMESSAGE, QS_SENDMESSAGE, WM_CLOSE, WM_USER,
};

use super::dialogs::{Answer, DialogError, DialogId, Question, Shared};
use super::filter::{any_matches, FileFilter};
use super::handle::{Place, UserFile, UserFolder};
use super::local;

/// Presses a button of a task dialog, which the dialog's own prompts are.
const TDM_CLICK_BUTTON: u32 = WM_USER + 102;

/// How long an open dialog may take to close when the app ends; the app ends anyway then.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);

/// The thread of a dialog. Dropping it closes the dialog.
pub(crate) struct DialogThread {
    thread: JoinHandle<()>,
    closing: Arc<AtomicBool>,
}

/// Shows the dialog for `question`, owned by the calling thread's window.
pub(crate) fn show(id: DialogId, question: Question, shared: Arc<Shared>) -> Option<DialogThread> {
    // A window's handle is good on every thread, only its Rust type isn't `Send`.
    let owner = own_window().map(|window| window.0 as isize);
    let closing = Arc::new(AtomicBool::new(false));
    let thread = std::thread::Builder::new().name("file dialog".into());
    let (dialog_closing, dialog_shared) = (closing.clone(), shared.clone());
    let thread = thread.spawn(move || {
        let owner = owner.map(|window| HWND(window as *mut _));
        let answer = catch_unwind(AssertUnwindSafe(|| {
            run(owner, &question, &dialog_closing).unwrap_or_else(|e| failed(e.message()))
        }));
        let answer = answer.unwrap_or_else(|_| failed("the file dialog panicked"));
        dialog_shared.answer(id, answer);
    });
    match thread {
        Ok(thread) => Some(DialogThread { thread, closing }),
        Err(e) => {
            shared.answer(id, failed(e));
            None
        }
    }
}

fn failed(e: impl ToString) -> Answer {
    Answer::Failed(DialogError::Other(e.to_string()))
}

/// The app's window: the calling thread's active one, or, when another program is in front, its
/// first visible one that isn't owned by another.
fn own_window() -> Option<HWND> {
    let active = unsafe { GetActiveWindow() };
    if !active.is_invalid() {
        return Some(active);
    }
    thread_windows(unsafe { GetCurrentThreadId() })
        .into_iter()
        .find(|&window| unsafe {
            IsWindowVisible(window).as_bool()
                && GetWindow(window, GW_OWNER).map_or(true, |owner| owner.is_invalid())
        })
}

/// The top level windows of a thread.
fn thread_windows(thread: u32) -> Vec<HWND> {
    unsafe extern "system" fn add(window: HWND, windows: LPARAM) -> BOOL {
        (*(windows.0 as *mut Vec<HWND>)).push(window);
        true.into()
    }
    let mut windows: Vec<HWND> = Vec::new();
    // SAFETY: `add` is only called before this returns.
    let _ = unsafe { EnumThreadWindows(thread, Some(add), LPARAM(&raw mut windows as isize)) };
    windows
}

/// COM on this thread, as long as it lives.
struct Com;

impl Com {
    fn new() -> windows::core::Result<Self> {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.ok()?;
        Ok(Self)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

/// Shows the dialog and waits for it.
fn run(
    owner: Option<HWND>,
    question: &Question,
    closing: &AtomicBool,
) -> windows::core::Result<Answer> {
    let _com = Com::new()?;
    let class = match question {
        Question::Save { .. } => &FileSaveDialog,
        _ => &FileOpenDialog,
    };
    // SAFETY: COM is initialized on this thread, and every string outlives the calls it is
    // passed to.
    let path = unsafe {
        let dialog: IFileDialog = CoCreateInstance(class, None, CLSCTX_INPROC_SERVER)?;
        let options = match question {
            Question::Open(filters) => {
                set_filters(&dialog, filters)?;
                FOS_FILEMUSTEXIST
            }
            Question::Save { name, filter } => {
                set_filters(&dialog, std::slice::from_ref(filter))?;
                if let Some(extension) = filter.extensions.first() {
                    dialog.SetDefaultExtension(&HSTRING::from(extension))?;
                }
                dialog.SetFileName(&HSTRING::from(name))?;
                FOS_OVERWRITEPROMPT | FOS_STRICTFILETYPES
            }
            Question::Folder => FOS_PICKFOLDERS,
        };
        let options: FILEOPENDIALOGOPTIONS = dialog.GetOptions()?
            | options
            | FOS_FORCEFILESYSTEM
            | FOS_PATHMUSTEXIST
            | FOS_NOCHANGEDIR;
        dialog.SetOptions(options)?;
        if closing.load(Ordering::SeqCst) {
            return Ok(Answer::Cancelled);
        }
        match dialog.Show(owner) {
            Err(e) if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => {
                return Ok(Answer::Cancelled)
            }
            result => result?,
        }
        let path = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let text = path.to_string();
        CoTaskMemFree(Some(path.0 as *const _));
        match text {
            Ok(text) => PathBuf::from(text),
            Err(_) => return Ok(failed("the chosen file's name isn't Unicode")),
        }
    };
    Ok(chosen(question, path))
}

unsafe fn set_filters(dialog: &IFileDialog, filters: &[FileFilter]) -> windows::core::Result<()> {
    let texts: Vec<(HSTRING, HSTRING)> = filters
        .iter()
        .map(|filter| {
            let patterns: Vec<String> =
                filter.extensions.iter().map(|e| format!("*.{e}")).collect();
            (
                HSTRING::from(&filter.name),
                HSTRING::from(patterns.join(";")),
            )
        })
        .collect();
    let specs: Vec<COMDLG_FILTERSPEC> = texts
        .iter()
        .map(|(name, patterns)| COMDLG_FILTERSPEC {
            pszName: PCWSTR(name.as_ptr()),
            pszSpec: PCWSTR(patterns.as_ptr()),
        })
        .collect();
    if specs.is_empty() {
        return Ok(());
    }
    dialog.SetFileTypes(&specs)
}

/// The answer for the path that was chosen.
fn chosen(question: &Question, path: PathBuf) -> Answer {
    let place = match Place::path(&path) {
        Ok(place) => place,
        Err(e) => return failed(e),
    };
    match question {
        Question::Folder => Answer::Folder(UserFolder(place)),
        Question::Open(filters) => {
            let file = UserFile(place);
            if any_matches(filters, file.name()) {
                Answer::File(file)
            } else {
                Answer::WrongKind {
                    name: file.name().to_string(),
                }
            }
        }
        Question::Save { .. } => match local::create_missing(&path) {
            Ok(()) => Answer::File(UserFile(place)),
            Err(e) => failed(format!("can't create {}: {e}", path.display())),
        },
    }
}

impl DialogThread {
    /// Whether the window belongs to one of the dialog's thread, not to the app's window.
    fn is_prompt(&self, window: HWND) -> bool {
        // SAFETY: only asks about windows; one that is gone has no owner and no thread.
        unsafe {
            GetWindow(window, GW_OWNER).is_ok_and(|owner| {
                GetWindowThreadProcessId(owner, None) == GetWindowThreadProcessId(window, None)
            })
        }
    }
}

impl Drop for DialogThread {
    fn drop(&mut self) {
        self.closing.store(true, Ordering::SeqCst);
        let handle = HANDLE(self.thread.as_raw_handle());
        let deadline = Instant::now() + CLOSE_TIMEOUT;
        while !self.thread.is_finished() {
            if Instant::now() > deadline {
                log::warn!("The open file dialog didn't close.");
                return;
            }
            // The dialog, or the question in front of it (e.g. whether to replace a file), as
            // that disables the dialog. Again every time round: the dialog may not be there yet.
            for window in thread_windows(unsafe { GetThreadId(handle) }) {
                unsafe {
                    if IsWindowVisible(window).as_bool() && IsWindowEnabled(window).as_bool() {
                        // "Replace the file?" can't be closed, only answered.
                        if self.is_prompt(window) {
                            let no = WPARAM(IDNO.0 as usize);
                            let _ = PostMessageW(Some(window), TDM_CLICK_BUTTON, no, LPARAM(0));
                        }
                        let _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                }
            }
            // Closing, the dialog enables its owner and makes it active: it sends messages to
            // the owner's thread, this one, and waits for them. So this one must take them
            // while it waits, but leave the posted ones for the event loop.
            unsafe {
                MsgWaitForMultipleObjectsEx(Some(&[handle]), 50, QS_SENDMESSAGE, MWMO_NONE);
                let mut message = MSG::default();
                let sent_only: PEEK_MESSAGE_REMOVE_TYPE = PM_NOREMOVE | PM_QS_SENDMESSAGE;
                let _ = PeekMessageW(&mut message, None, 0, 0, sent_only);
            }
        }
    }
}
