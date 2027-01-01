//! Android's file pickers (the Storage Access Framework) and the documents they give, through
//! JNI. Files are read and written through their descriptors, without copying them into Java.
//!
//! Every function that talks to a provider can take seconds, and can be called on any thread:
//! it is attached to the JVM as needed.

use std::ffi::c_void;
use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::mem::ManuallyDrop;
use std::os::fd::{FromRawFd, RawFd};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use android_activity::AndroidApp;
use jni::errors::Error as JniError;
use jni::objects::{JObject, JObjectArray, JString, JValue};
use jni::refs::Global;
use jni::{jni_sig, jni_str, Env, EnvUnowned, JavaVM, Outcome};

use super::dialogs::{Answer, DialogError, DialogId, Question, Shared};
use super::document;
use super::error::FileError;
use super::filter::any_matches;
use super::handle::{FolderListing, Place, UserFile, UserFolder};
use super::pending::{Pending, PendingQuestion};

type Result<T> = std::result::Result<T, FileError>;

// `Intent.FLAG_GRANT_*`.
const READ: i32 = 1;
const WRITE: i32 = 2;
const PERSISTABLE: i32 = 64;
const PREFIX: i32 = 128;
/// `Activity.RESULT_OK`.
const RESULT_OK: i32 = -1;

// Columns of `DocumentsContract.Document`.
const ID: &str = "document_id";
const NAME: &str = "_display_name";
const TYPE: &str = "mime_type";
const SIZE: &str = "_size";
const MODIFIED: &str = "last_modified";
const FOLDER_TYPE: &str = "vnd.android.document/directory";
/// The type of a file whose extension Android doesn't know.
const ANY_BINARY: &str = "application/octet-stream";

/// A cloud provider may give what it knows of a folder at once and fetch the rest
/// (`DocumentsContract.EXTRA_LOADING`): how often to ask again, and for how long.
const LOADING_RETRY: Duration = Duration::from_millis(500);
const LOADING_TIMEOUT: Duration = Duration::from_secs(10);

// ---------------------------------------------------------------------------------------------
// The dialogs.

/// The question a picker is open for.
static PENDING: PendingQuestion = PendingQuestion::new();

fn failed(e: impl ToString) -> Answer {
    Answer::Failed(DialogError::Other(e.to_string()))
}

/// A request code for the next picker: 16 bits, which every activity takes. They start at the
/// process's own number, so that an answer to a picker of a process Android has ended doesn't
/// pass for this one's.
fn next_request() -> i32 {
    static COUNT: AtomicU16 = AtomicU16::new(0);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    let start = (std::process::id() as u16).wrapping_mul(251);
    i32::from(start.wrapping_add(count))
}

/// Starts the picker for `question`, on Android's main thread.
pub(crate) fn show(app: &AndroidApp, id: DialogId, question: Question, shared: Arc<Shared>) {
    let request = next_request();
    PENDING.set(Pending {
        request,
        id,
        question: question.clone(),
        shared,
    });
    let activity_app = app.clone();
    app.run_on_java_main_thread(Box::new(move || {
        let started = with_env(|env| {
            // SAFETY: a global reference, good as long as `activity_app`, which outlives this.
            let activity = unsafe {
                JObject::from_raw(env, activity_app.activity_as_ptr() as jni::sys::jobject)
            };
            start_picker(env, &activity, request, &question)
        });
        PENDING.started(request, started.map_err(|e| describe(&e)));
    }));
}

fn start_picker(
    env: &mut Env,
    activity: &JObject,
    request: i32,
    question: &Question,
) -> jni::errors::Result<()> {
    let (action, flags) = match question {
        Question::Open(_) => ("android.intent.action.OPEN_DOCUMENT", 0),
        Question::Save { .. } => ("android.intent.action.CREATE_DOCUMENT", 0),
        Question::Folder => ("android.intent.action.OPEN_DOCUMENT_TREE", PREFIX),
    };
    let action = env.new_string(action)?;
    let class = env.find_class(jni_str!("android/content/Intent"))?;
    let intent = env.new_object(
        class,
        jni_sig!("(Ljava/lang/String;)V"),
        &[JValue::Object(&action)],
    )?;
    env.call_method(
        &intent,
        jni_str!("addFlags"),
        jni_sig!("(I)Landroid/content/Intent;"),
        &[JValue::Int(READ | WRITE | PERSISTABLE | flags)],
    )?;
    if !matches!(question, Question::Folder) {
        let openable = env.new_string("android.intent.category.OPENABLE")?;
        env.call_method(
            &intent,
            jni_str!("addCategory"),
            jni_sig!("(Ljava/lang/String;)Landroid/content/Intent;"),
            &[JValue::Object(&openable)],
        )?;
        // Every file: there is no MIME type for most extensions, and a filter would grey the
        // files out.
        let kind = match question {
            Question::Save { name, .. } => mime_type(env, name)?,
            _ => "*/*".into(),
        };
        let kind = env.new_string(kind)?;
        env.call_method(
            &intent,
            jni_str!("setType"),
            jni_sig!("(Ljava/lang/String;)Landroid/content/Intent;"),
            &[JValue::Object(&kind)],
        )?;
    }
    if let Question::Save { name, .. } = question {
        let title = env.new_string("android.intent.extra.TITLE")?;
        let name = env.new_string(name)?;
        env.call_method(
            &intent,
            jni_str!("putExtra"),
            jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;"),
            &[JValue::Object(&title), JValue::Object(&name)],
        )?;
    }
    env.call_method(
        activity,
        jni_str!("startActivityForResult"),
        jni_sig!("(Landroid/content/Intent;I)V"),
        &[JValue::Object(&intent), JValue::Int(request)],
    )?;
    Ok(())
}

/// What the activity's `onActivityResult` was called with, for the open dialog. The app's
/// activity passes it on through a native method (see `doc/android.md`, *File dialogs*).
///
/// Results of anything else are left alone, as is one for a picker opened by an earlier process
/// of the app: the question is gone with it.
///
/// # Safety
///
/// `env` and `data` (an `Intent` or null) must be what the native method was called with.
pub unsafe fn activity_result(
    env: *mut c_void,
    request_code: i32,
    result_code: i32,
    data: *mut c_void,
) {
    let Some(Pending {
        id,
        question,
        shared,
        ..
    }) = PENDING.take(request_code)
    else {
        return;
    };
    if result_code != RESULT_OK {
        shared.answer(id, Answer::Cancelled);
        return;
    }
    let mut env = EnvUnowned::from_raw(env as *mut jni::sys::JNIEnv);
    let outcome = env.with_env(|env| -> std::result::Result<_, JniError> {
        let data = JObject::from_raw(env, data as jni::sys::jobject);
        let result = read_result(env, &data);
        // Nothing may be thrown into the activity.
        catch(env, result)
    });
    let (uri, flags) = match outcome.into_outcome() {
        Outcome::Ok(Some(chosen)) => chosen,
        Outcome::Ok(None) => return shared.answer(id, failed("the file picker gave no file")),
        Outcome::Err(e) => return shared.answer(id, failed(describe(&e))),
        Outcome::Panic(_) => return shared.answer(id, failed("reading the answer panicked")),
    };
    // Asking a cloud provider for the name can take a while: not on Android's main thread.
    let thread = std::thread::Builder::new().name("file dialog".into());
    let answering = shared.clone();
    let spawned = thread.spawn(move || {
        let answer = catch_unwind(AssertUnwindSafe(|| {
            chosen(&question, &uri, flags).unwrap_or_else(failed)
        }));
        let answer = answer.unwrap_or_else(|_| failed("reading the chosen file's name panicked"));
        answering.answer(id, answer);
    });
    if let Err(e) = spawned {
        shared.answer(id, failed(e));
    }
}

/// The URI in a picker's result, and the access given to it.
fn read_result(env: &mut Env, data: &JObject) -> jni::errors::Result<Option<(String, i32)>> {
    if data.is_null() {
        return Ok(None);
    }
    let uri = env
        .call_method(
            data,
            jni_str!("getDataString"),
            jni_sig!("()Ljava/lang/String;"),
            &[],
        )?
        .l()?;
    let flags = env
        .call_method(data, jni_str!("getFlags"), jni_sig!("()I"), &[])?
        .i()?;
    Ok(to_string(env, uri)?.map(|uri| (uri, flags)))
}

/// The answer for the URI that was chosen: with its name, and access that lasts.
fn chosen(question: &Question, uri: &str, flags: i32) -> Result<Answer> {
    let document = match question {
        Question::Folder => document::folder_document(uri)
            .ok_or_else(|| FileError::Other(format!("not a folder: {uri}")))?,
        _ => uri.to_string(),
    };
    let name = display_name(&document)?;
    if let Question::Open(filters) = question {
        if !any_matches(filters, &name) {
            return Ok(Answer::WrongKind { name });
        }
    }
    // Reading alone when that is all the provider gives: writing is `NoAccess` then.
    keep(uri, &name, flags & (READ | WRITE))?;
    let place = Place::Document {
        uri: uri.to_string(),
        name,
    };
    Ok(match question {
        Question::Folder => Answer::Folder(UserFolder(place)),
        _ => Answer::File(UserFile(place)),
    })
}

// ---------------------------------------------------------------------------------------------
// The documents.

/// Makes the access to `uri` last over restarts.
fn keep(uri: &str, name: &str, access: i32) -> Result<()> {
    with_resolver(name, |env, resolver| {
        let uri = parse_uri(env, uri)?;
        env.call_method(
            resolver,
            jni_str!("takePersistableUriPermission"),
            jni_sig!("(Landroid/net/Uri;I)V"),
            &[JValue::Object(&uri), JValue::Int(access)],
        )?;
        Ok(())
    })
}

/// Gives the lasting access to `uri` up. No error if there is none.
pub(crate) fn release(uri: &str, name: &str) -> Result<()> {
    let released = with_resolver(name, |env, resolver| {
        let uri = parse_uri(env, uri)?;
        env.call_method(
            resolver,
            jni_str!("releasePersistableUriPermission"),
            jni_sig!("(Landroid/net/Uri;I)V"),
            &[JValue::Object(&uri), JValue::Int(READ | WRITE)],
        )?;
        Ok(())
    });
    match released {
        Err(FileError::NoAccess(_)) => Ok(()),
        released => released,
    }
}

pub(crate) fn read(uri: &str, name: &str) -> Result<Vec<u8>> {
    let descriptor = Descriptor::open(uri, name, "r")?;
    let mut data = Vec::new();
    descriptor
        .file()
        .read_to_end(&mut data)
        .map_err(|e| FileError::io(name, &e))?;
    // The end of a pipe may be a provider that gave up.
    descriptor.finish()?;
    Ok(data)
}

pub(crate) fn write(uri: &str, name: &str, data: &[u8]) -> Result<()> {
    // "t": without it the end of a longer old file stays.
    let descriptor = Descriptor::open(uri, name, "wt")?;
    let mut file = descriptor.file();
    file.write_all(data).map_err(|e| FileError::io(name, &e))?;
    // In case the provider didn't care for the "t". Only then: a cloud provider's file may
    // refuse it, as pipes do.
    let length = data.len() as u64;
    if file
        .metadata()
        .is_ok_and(|m| m.is_file() && m.len() > length)
    {
        file.set_len(length).map_err(|e| FileError::io(name, &e))?;
    }
    match file.sync_all() {
        // Nothing to flush, or no way to.
        Err(e) if matches!(e.kind(), ErrorKind::InvalidInput | ErrorKind::Unsupported) => {}
        synced => synced.map_err(|e| FileError::io(name, &e))?,
    }
    descriptor.finish()
}

/// Makes a new file in `folder`; returns it with the name the provider gave it.
pub(crate) fn create(folder: &str, wanted: &str) -> Result<UserFile> {
    let not_a_folder = || FileError::Other(format!("not a folder: {folder}"));
    let parent = document::folder_document(folder).ok_or_else(not_a_folder)?;
    let uri = with_resolver(wanted, |env, resolver| {
        let parent = parse_uri(env, &parent)?;
        let kind = mime_type(env, wanted)?;
        let kind = env.new_string(kind)?;
        let name = env.new_string(wanted)?;
        let class = env.find_class(jni_str!("android/provider/DocumentsContract"))?;
        let uri = env
            .call_static_method(
                class,
                jni_str!("createDocument"),
                jni_sig!("(Landroid/content/ContentResolver;Landroid/net/Uri;Ljava/lang/String;Ljava/lang/String;)Landroid/net/Uri;"),
                &[
                    JValue::Object(resolver),
                    JValue::Object(&parent),
                    JValue::Object(&kind),
                    JValue::Object(&name),
                ],
            )?
            .l()?;
        if uri.is_null() {
            return Ok(None);
        }
        let uri = env
            .call_method(
                &uri,
                jni_str!("toString"),
                jni_sig!("()Ljava/lang/String;"),
                &[],
            )?
            .l()?;
        to_string(env, uri)
    })?;
    let uri = uri.ok_or_else(|| FileError::Other(format!("{wanted}: the file wasn't made")))?;
    let name = display_name(&uri)?;
    Ok(UserFile(Place::Document { uri, name }))
}

/// Everything in `folder`, with one query (more only while a cloud provider is loading).
pub(crate) fn list(folder: &str, name: &str) -> Result<FolderListing> {
    let children = document::children(folder)
        .ok_or_else(|| FileError::Other(format!("not a folder: {folder}")))?;
    let deadline = Instant::now() + LOADING_TIMEOUT;
    loop {
        let mut listing = FolderListing::default();
        let columns = [ID, NAME, TYPE, SIZE, MODIFIED];
        let loading = query(&children, name, &columns, |row| {
            let Some(id) = row.text(0)? else {
                return Ok(());
            };
            let Some(uri) = document::in_same_tree(folder, &id) else {
                return Ok(());
            };
            let name = row.text(1)?.unwrap_or(id);
            let is_folder = row.text(2)?.as_deref() == Some(FOLDER_TYPE);
            let size = row.number(3)?.and_then(|size| u64::try_from(size).ok());
            let modified = row
                .number(4)?
                .and_then(|ms| u64::try_from(ms).ok())
                .filter(|&ms| ms > 0)
                .map(|ms| SystemTime::UNIX_EPOCH + Duration::from_millis(ms));
            listing.add(Place::Document { uri, name }, is_folder, size, modified);
            Ok(())
        })?;
        if !loading || Instant::now() >= deadline {
            listing.complete = !loading;
            return Ok(listing);
        }
        std::thread::sleep(LOADING_RETRY);
    }
}

/// The name of the document `uri`.
fn display_name(uri: &str) -> Result<String> {
    let mut name = None;
    query(uri, uri, &[NAME], |row| {
        name = row.text(0)?;
        Ok(())
    })?;
    name.ok_or_else(|| FileError::Gone(format!("{uri} has no name")))
}

/// A row of a query's result.
struct Row<'a, 'env, 'cursor> {
    env: &'a mut Env<'env>,
    cursor: &'a JObject<'cursor>,
    /// Where the columns asked for are; -1 for one the provider doesn't have.
    columns: &'a [i32],
}

impl Row<'_, '_, '_> {
    /// The column's place, unless it is missing or empty in this row.
    fn column(&mut self, index: usize) -> jni::errors::Result<Option<i32>> {
        let column = self.columns[index];
        if column < 0 {
            return Ok(None);
        }
        let null = self
            .env
            .call_method(
                self.cursor,
                jni_str!("isNull"),
                jni_sig!("(I)Z"),
                &[JValue::Int(column)],
            )?
            .z()?;
        Ok((!null).then_some(column))
    }

    fn text(&mut self, index: usize) -> jni::errors::Result<Option<String>> {
        let Some(column) = self.column(index)? else {
            return Ok(None);
        };
        let text = self
            .env
            .call_method(
                self.cursor,
                jni_str!("getString"),
                jni_sig!("(I)Ljava/lang/String;"),
                &[JValue::Int(column)],
            )?
            .l()?;
        to_string(self.env, text)
    }

    fn number(&mut self, index: usize) -> jni::errors::Result<Option<i64>> {
        let Some(column) = self.column(index)? else {
            return Ok(None);
        };
        let number = self
            .env
            .call_method(
                self.cursor,
                jni_str!("getLong"),
                jni_sig!("(I)J"),
                &[JValue::Int(column)],
            )?
            .j()?;
        Ok(Some(number))
    }
}

/// Calls `on_row` for every row of `columns` at `uri`. Returns whether the provider is still
/// loading more.
fn query(
    uri: &str,
    name: &str,
    columns: &[&str],
    mut on_row: impl FnMut(&mut Row) -> jni::errors::Result<()>,
) -> Result<bool> {
    let loading = with_resolver(name, |env, resolver| {
        let uri = parse_uri(env, uri)?;
        let projection = JObjectArray::<JString>::new(env, columns.len(), JString::null())?;
        for (i, column) in columns.iter().enumerate() {
            let column = env.new_string(column)?;
            projection.set_element(env, i, &column)?;
        }
        let null = JObject::null();
        let cursor = env
            .call_method(
                resolver,
                jni_str!("query"),
                jni_sig!("(Landroid/net/Uri;[Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;Ljava/lang/String;)Landroid/database/Cursor;"),
                &[
                    JValue::Object(&uri),
                    JValue::Object(&projection),
                    JValue::Object(&null),
                    JValue::Object(&null),
                    JValue::Object(&null),
                ],
            )?
            .l()?;
        if cursor.is_null() {
            return Ok(None);
        }
        let result = read_rows(env, &cursor, columns, &mut on_row);
        // Closed also after an error, which has to be caught first: nothing can be called
        // while an exception is pending.
        let result = catch(env, result);
        let closed = env.call_method(&cursor, jni_str!("close"), jni_sig!("()V"), &[]);
        let loading = result?;
        closed?;
        Ok(Some(loading))
    })?;
    // What `DocumentsProvider` answers for a document it doesn't find, and Android for a
    // provider it doesn't have.
    loading.ok_or_else(|| FileError::Gone(format!("{name} isn't there")))
}

fn read_rows(
    env: &mut Env,
    cursor: &JObject,
    columns: &[&str],
    on_row: &mut impl FnMut(&mut Row) -> jni::errors::Result<()>,
) -> jni::errors::Result<bool> {
    let mut places = Vec::new();
    for column in columns {
        let column = env.new_string(column)?;
        let place = env.call_method(
            cursor,
            jni_str!("getColumnIndex"),
            jni_sig!("(Ljava/lang/String;)I"),
            &[JValue::Object(&column)],
        )?;
        places.push(place.i()?);
    }
    // A frame for every row, or a big folder would fill the table of local references.
    while env.with_local_frame(16, |env| -> jni::errors::Result<bool> {
        let more = env
            .call_method(cursor, jni_str!("moveToNext"), jni_sig!("()Z"), &[])?
            .z()?;
        if more {
            on_row(&mut Row {
                env,
                cursor,
                columns: &places,
            })?;
        }
        Ok(more)
    })? {}
    let extras = env
        .call_method(
            cursor,
            jni_str!("getExtras"),
            jni_sig!("()Landroid/os/Bundle;"),
            &[],
        )?
        .l()?;
    if extras.is_null() {
        return Ok(false);
    }
    let loading = env.new_string("loading")?;
    env.call_method(
        &extras,
        jni_str!("getBoolean"),
        jni_sig!("(Ljava/lang/String;)Z"),
        &[JValue::Object(&loading)],
    )?
    .z()
}

/// An open `ParcelFileDescriptor`, closed when dropped.
struct Descriptor<'a> {
    name: &'a str,
    object: Option<Global<JObject<'static>>>,
    fd: RawFd,
}

impl<'a> Descriptor<'a> {
    fn open(uri: &str, name: &'a str, mode: &str) -> Result<Self> {
        let opened = with_resolver(name, |env, resolver| {
            let uri = parse_uri(env, uri)?;
            let mode = env.new_string(mode)?;
            let object = env
                .call_method(
                    resolver,
                    jni_str!("openFileDescriptor"),
                    jni_sig!(
                        "(Landroid/net/Uri;Ljava/lang/String;)Landroid/os/ParcelFileDescriptor;"
                    ),
                    &[JValue::Object(&uri), JValue::Object(&mode)],
                )?
                .l()?;
            if object.is_null() {
                return Ok(None);
            }
            let fd = env
                .call_method(&object, jni_str!("getFd"), jni_sig!("()I"), &[])?
                .i()?;
            Ok(Some((env.new_global_ref(&object)?, fd)))
        })?;
        let (object, fd) =
            opened.ok_or_else(|| FileError::Other(format!("{name}: the provider gave no file")))?;
        Ok(Self {
            name,
            object: Some(object),
            fd,
        })
    }

    /// The file, which the descriptor goes on owning.
    fn file(&self) -> ManuallyDrop<File> {
        // SAFETY: open until `self` is dropped, and never closed by the `File`.
        ManuallyDrop::new(unsafe { File::from_raw_fd(self.fd) })
    }

    /// Closes it, with the error the provider ended with, if any.
    fn finish(mut self) -> Result<()> {
        match self.object.take() {
            Some(object) => close(self.name, &object, true),
            None => Ok(()),
        }
    }
}

impl Drop for Descriptor<'_> {
    fn drop(&mut self) {
        if let Some(object) = self.object.take() {
            // Dropped because of another error, which is the one to tell.
            let _ = close(self.name, &object, false);
        }
    }
}

fn close(name: &str, descriptor: &JObject, check: bool) -> Result<()> {
    with_env(|env| {
        let mut result = Ok(());
        if check {
            result = check_descriptor(env, descriptor);
            result = catch(env, result);
        }
        let closed = env.call_method(descriptor, jni_str!("close"), jni_sig!("()V"), &[]);
        result?;
        closed.map(drop)
    })
    .map_err(|e| file_error(name, &e))
}

/// Whether the provider ended with an error, for descriptors that can tell.
fn check_descriptor(env: &mut Env, descriptor: &JObject) -> jni::errors::Result<()> {
    let can_tell = env
        .call_method(
            descriptor,
            jni_str!("canDetectErrors"),
            jni_sig!("()Z"),
            &[],
        )?
        .z()?;
    if can_tell {
        env.call_method(descriptor, jni_str!("checkError"), jni_sig!("()V"), &[])?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// JNI.

/// Calls `f` with this thread attached to the JVM. A Java exception becomes an error.
fn with_env<T>(f: impl FnOnce(&mut Env) -> jni::errors::Result<T>) -> jni::errors::Result<T> {
    // SAFETY: set by `android-activity` before `android_main`, for the whole process.
    let vm = unsafe { JavaVM::from_raw(ndk_context::android_context().vm().cast()) };
    vm.attach_current_thread(|env| {
        let result = f(env);
        catch(env, result)
    })
}

/// As `with_env`, with the app's `ContentResolver`; errors are about `name`.
fn with_resolver<T>(
    name: &str,
    f: impl FnOnce(&mut Env, &JObject) -> jni::errors::Result<T>,
) -> Result<T> {
    with_env(|env| {
        let context = ndk_context::android_context().context() as jni::sys::jobject;
        // SAFETY: a global reference to the `Application`, never released.
        let context = unsafe { JObject::from_raw(env, context) };
        let resolver = env
            .call_method(
                &context,
                jni_str!("getContentResolver"),
                jni_sig!("()Landroid/content/ContentResolver;"),
                &[],
            )?
            .l()?;
        f(env, &resolver)
    })
    .map_err(|e| file_error(name, &e))
}

/// Takes the pending exception, if `result` says there is one, into the error.
fn catch<T>(env: &mut Env, result: jni::errors::Result<T>) -> jni::errors::Result<T> {
    match result {
        Err(JniError::JavaException) => {
            env.exception_catch()?;
            Err(JniError::JavaException)
        }
        result => result,
    }
}

fn parse_uri<'local>(env: &mut Env<'local>, uri: &str) -> jni::errors::Result<JObject<'local>> {
    let uri = env.new_string(uri)?;
    let class = env.find_class(jni_str!("android/net/Uri"))?;
    env.call_static_method(
        class,
        jni_str!("parse"),
        jni_sig!("(Ljava/lang/String;)Landroid/net/Uri;"),
        &[JValue::Object(&uri)],
    )?
    .l()
}

/// The text of a Java `String`; `None` for null.
/// The type Android has for a new file's extension. With another type the provider takes the
/// extension for a part of the name: a taken `a.txt` would become `a.txt (1)`.
fn mime_type(env: &mut Env, name: &str) -> jni::errors::Result<String> {
    let extension = name.rsplit_once('.').map_or("", |(_, extension)| extension);
    let extension = env.new_string(extension.to_lowercase())?;
    let class = env.find_class(jni_str!("android/webkit/MimeTypeMap"))?;
    let map = env
        .call_static_method(
            class,
            jni_str!("getSingleton"),
            jni_sig!("()Landroid/webkit/MimeTypeMap;"),
            &[],
        )?
        .l()?;
    let kind = env
        .call_method(
            &map,
            jni_str!("getMimeTypeFromExtension"),
            jni_sig!("(Ljava/lang/String;)Ljava/lang/String;"),
            &[JValue::Object(&extension)],
        )?
        .l()?;
    Ok(to_string(env, kind)?.unwrap_or_else(|| ANY_BINARY.into()))
}

fn to_string(env: &mut Env, text: JObject) -> jni::errors::Result<Option<String>> {
    if text.is_null() {
        return Ok(None);
    }
    env.cast_local::<JString>(text)?
        .try_to_string(env)
        .map(Some)
}

/// An error's text, without the stack trace of an exception.
fn describe(e: &JniError) -> String {
    match e {
        JniError::CaughtJavaException { name, msg, .. } => format!("{name}: {msg}"),
        e => e.to_string(),
    }
}

fn file_error(name: &str, e: &JniError) -> FileError {
    let text = format!("{name}: {}", describe(e));
    match e {
        JniError::CaughtJavaException {
            name: class, msg, ..
        } => document::error(class, msg, text),
        _ => FileError::Other(text),
    }
}
