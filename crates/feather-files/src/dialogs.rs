use std::collections::VecDeque;
use std::marker::PhantomData;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::filter::FileFilter;
use super::handle::{UserFile, UserFolder};
use super::name;

/// Which question an answer belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DialogId(u64);

/// What came of a dialog. Every question gets exactly one, unless the app ends first.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// The file chosen to open or save.
    File(UserFile),
    /// The folder chosen.
    Folder(UserFolder),
    /// A file to open was chosen, but none of the filters matches its name. Android's picker
    /// can't be told to show only some extensions, and on Windows any name can be typed. The
    /// app has no access to it: ask again.
    WrongKind { name: String },
    /// The user closed the dialog without choosing.
    Cancelled,
    /// The dialog couldn't be shown, or what was chosen can't be used.
    Failed(DialogError),
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DialogError {
    /// Another dialog was open.
    #[error("another file dialog is open")]
    AlreadyOpen,
    #[error("{0}")]
    Other(String),
}

/// What a dialog asks for.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Question {
    Open(Vec<FileFilter>),
    Save { name: String, filter: FileFilter },
    Folder,
}

/// The questions and answers, shared with the thread or the activity that finds the answer.
#[derive(Default)]
pub(crate) struct Shared(Mutex<State>);

#[derive(Default)]
struct State {
    open: Option<DialogId>,
    answers: VecDeque<(DialogId, Answer)>,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Numbers a question. The second value is whether to show its dialog: while another is
    /// open the question is answered at once, `AlreadyOpen`.
    pub(crate) fn ask(&self) -> (DialogId, bool) {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = DialogId(NEXT.fetch_add(1, Ordering::Relaxed));
        let mut state = self.state();
        let show = state.open.is_none();
        if show {
            state.open = Some(id);
        } else {
            let answer = Answer::Failed(DialogError::AlreadyOpen);
            state.answers.push_back((id, answer));
        }
        (id, show)
    }

    /// Answers the open question; anything but the first answer to it is dropped.
    pub(crate) fn answer(&self, id: DialogId, answer: Answer) {
        let mut state = self.state();
        if state.open == Some(id) {
            state.open = None;
            state.answers.push_back((id, answer));
        }
    }

    pub(crate) fn is_open(&self) -> bool {
        self.state().open.is_some()
    }

    pub(crate) fn take(&self) -> Option<(DialogId, Answer)> {
        self.state().answers.pop_front()
    }
}

/// The system's file dialogs. Make one, keep it in the app, and ask it for answers every frame
/// (`take_answer`).
///
/// Asking returns at once and the app goes on: on Windows the dialog runs on a thread of its
/// own, on Android it is another activity, with this app in the background meanwhile
/// (`on_suspended`); the answer then waits until frames are drawn again.
///
/// One dialog is open at a time. A question asked meanwhile is answered
/// `Failed(DialogError::AlreadyOpen)`, and the open dialog isn't disturbed.
///
/// It stays on the event loop's thread: on Windows that is how the dialog finds the window it
/// belongs to. Dropping it closes an open dialog, without an answer.
pub struct Dialogs {
    shared: Arc<Shared>,
    #[cfg(windows)]
    window: Option<super::windows::DialogThread>,
    #[cfg(target_os = "android")]
    app: android_activity::AndroidApp,
    /// Not `Send`.
    _thread: PhantomData<*const ()>,
}

impl Dialogs {
    #[cfg(not(target_os = "android"))]
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self {
            shared: Arc::default(),
            #[cfg(windows)]
            window: None,
            _thread: PhantomData,
        }
    }

    /// Android: dialogs of the activity `app` runs in. The activity must pass its results on,
    /// see `android::activity_result`.
    #[cfg(target_os = "android")]
    pub fn android(app: &android_activity::AndroidApp) -> Self {
        Self {
            shared: Arc::default(),
            app: app.clone(),
            _thread: PhantomData,
        }
    }

    /// Asks for a file to open. On Windows the user picks one of `filters` to see its files; on
    /// Android they see every file. The answer is `Answer::File` for a file any of the filters
    /// matches, `Answer::WrongKind` for another; without filters every file will do.
    pub fn open_file(&mut self, filters: &[FileFilter]) -> DialogId {
        self.ask(Question::Open(filters.to_vec()))
    }

    /// Asks where to save a file, with a name to begin with; the filter's first extension is
    /// added to it. Characters a file's name can't have are replaced.
    ///
    /// The file is there when the answer comes: a new, empty one, or one the user agreed to
    /// replace, still with its contents. Its name can be another than suggested: the user may
    /// change it, on Android also some extensions, and Android adds "(1)" to one that is taken.
    pub fn save_file(&mut self, suggested_name: &str, filter: &FileFilter) -> DialogId {
        let mut name = suggested_name.to_string();
        if let Some(extension) = filter.extensions.first() {
            name = name::with_extension(&name, extension);
        }
        self.ask(Question::Save {
            name: name::safe(&name),
            filter: filter.clone(),
        })
    }

    /// Asks for a folder. The app may use everything in it, also what is added later.
    pub fn choose_folder(&mut self) -> DialogId {
        self.ask(Question::Folder)
    }

    /// The next answer, if there is one. Call it every frame until there is none.
    pub fn take_answer(&mut self) -> Option<(DialogId, Answer)> {
        self.shared.take()
    }

    /// Whether a dialog is open, or its answer is being found.
    pub fn is_open(&self) -> bool {
        self.shared.is_open()
    }

    fn ask(&mut self, question: Question) -> DialogId {
        let (id, show) = self.shared.ask();
        if show {
            self.show(id, question);
        }
        id
    }

    #[cfg(windows)]
    fn show(&mut self, id: DialogId, question: Question) {
        self.window = super::windows::show(id, question, self.shared.clone());
    }

    #[cfg(target_os = "android")]
    fn show(&mut self, id: DialogId, question: Question) {
        super::android::show(&self.app, id, question, self.shared.clone());
    }

    #[cfg(not(any(windows, target_os = "android")))]
    fn show(&mut self, id: DialogId, _question: Question) {
        let error = DialogError::Other("no file dialogs on this system".into());
        self.shared.answer(id, Answer::Failed(error));
    }
}
