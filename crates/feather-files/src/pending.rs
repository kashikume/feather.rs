//! The question Android's file picker is open for. Apart from `android.rs` so that it is tested
//! on every system.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::dialogs::{Answer, DialogError, DialogId, Question, Shared};

pub(crate) struct Pending {
    /// The code the picker was started with, which its result comes back with.
    pub request: i32,
    pub id: DialogId,
    pub question: Question,
    pub shared: Arc<Shared>,
}

pub(crate) struct PendingQuestion(Mutex<Option<Pending>>);

impl PendingQuestion {
    pub(crate) const fn new() -> Self {
        Self(Mutex::new(None))
    }

    fn lock(&self) -> MutexGuard<'_, Option<Pending>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn set(&self, pending: Pending) {
        *self.lock() = Some(pending);
    }

    /// The question of the picker started with `request`, if that one is open.
    pub(crate) fn take(&self, request: i32) -> Option<Pending> {
        self.lock().take_if(|p| p.request == request)
    }

    /// Starting the picker succeeded or not. Only if not, the question is over: otherwise it
    /// stays until the picker's result.
    pub(crate) fn started(&self, request: i32, result: Result<(), String>) {
        let Err(e) = result else {
            return;
        };
        if let Some(pending) = self.take(request) {
            let error = DialogError::Other(format!("can't open the file picker: {e}"));
            pending.shared.answer(pending.id, Answer::Failed(error));
        }
    }
}
