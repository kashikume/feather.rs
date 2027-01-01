use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use super::dialogs::{Question, Shared};
use super::filter::any_matches;
use super::*;

/// A fresh, empty folder for one test, removed when dropped.
struct TempFolder(PathBuf);

impl TempFolder {
    fn new(test: &str) -> Self {
        let name = format!("feather-files-{test}-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn folder(&self) -> UserFolder {
        UserFolder::from_path(&self.0).unwrap()
    }

    fn file(&self, name: &str) -> UserFile {
        UserFile::from_path(self.0.join(name)).unwrap()
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn names(listing: &FolderListing) -> (Vec<&str>, Vec<&str>) {
    (
        listing.files.iter().map(|f| f.file.name()).collect(),
        listing.folders.iter().map(|f| f.folder.name()).collect(),
    )
}

fn is_send<T: Send + Sync + 'static>() {}

#[test]
fn handles_go_to_other_threads() {
    is_send::<UserFile>();
    is_send::<UserFolder>();
    is_send::<FileError>();
    is_send::<FolderListing>();
}

#[test]
fn path_handles_to_text_and_back() {
    let temp = TempFolder::new("text");
    let file = temp.file("Zażółć: gęślą #1 %20.gpd".replace(':', "").as_str());
    fs::write(temp.0.join(file.name()), b"song").unwrap();
    let text = file.to_string();
    let again: UserFile = text.parse().unwrap();
    assert_eq!(again, file);
    assert_eq!(again.name(), "Zażółć gęślą #1 %20.gpd");
    assert_eq!(again.read().unwrap(), b"song");
    again.write(b"new").unwrap();
    assert_eq!(file.read().unwrap(), b"new");

    let folder = temp.folder();
    let again: UserFolder = folder.to_string().parse().unwrap();
    assert_eq!(again, folder);
    assert_eq!(again.list().unwrap().files.len(), 1);
}

#[test]
fn document_handles_to_text_and_back() {
    // The name has what the text uses itself.
    let text = "file:document:a%3Ab%25%20%C5%BC.gpd:content://com.x/document/primary%3Aa";
    let file: UserFile = text.parse().unwrap();
    assert_eq!(file.name(), "a:b% ż.gpd");
    assert_eq!(file.to_string(), text);
    let text = "folder:document:Songs:content://com.x/tree/primary%3ASongs";
    let folder: UserFolder = text.parse().unwrap();
    assert_eq!(folder.name(), "Songs");
    assert_eq!(folder.to_string(), text);
}

#[cfg(not(target_os = "android"))]
#[test]
fn android_documents_are_gone_elsewhere() {
    let file: UserFile = "file:document:a.gpd:content://x/document/1"
        .parse()
        .unwrap();
    assert!(matches!(file.read(), Err(FileError::Gone(_))));
    assert!(matches!(file.write(b""), Err(FileError::Gone(_))));
    let folder: UserFolder = "folder:document:a:content://x/tree/1".parse().unwrap();
    assert!(matches!(folder.list(), Err(FileError::Gone(_))));
    assert!(matches!(folder.create_file("a"), Err(FileError::Gone(_))));
    folder.give_up_access().unwrap();
}

#[test]
fn other_text_is_refused() {
    for text in [
        "",
        "file",
        "file:",
        "file:path:",
        "C:\\a.gpd",
        "folder:path:C:\\a",
        "file:document:a.gpd",
        "file:document:a.gpd:http://x",
        "file:document:%zz:content://x",
        "file:document:%C5:content://x",
    ] {
        assert!(text.parse::<UserFile>().is_err(), "{text}");
    }
    assert!("file:path:C:\\a".parse::<UserFolder>().is_err());
}

#[test]
fn handles_in_json() {
    let file = TempFolder::new("json").file("a.gpd");
    let json = serde_json::to_string(&file).unwrap();
    assert_eq!(serde_json::from_str::<UserFile>(&json).unwrap(), file);
    assert!(serde_json::from_str::<UserFolder>(&json).is_err());
}

#[test]
fn replacing_with_shorter_contents() {
    let temp = TempFolder::new("replace");
    let file = temp.folder().create_file("a.gpd").unwrap();
    assert_eq!(file.read().unwrap(), b"");
    file.write(&[7; 100_000]).unwrap();
    file.write(b"short").unwrap();
    assert_eq!(file.read().unwrap(), b"short");
    file.write(b"").unwrap();
    assert_eq!(file.read().unwrap(), b"");
    // Nothing else is left in the folder.
    assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 1);
}

#[test]
fn a_read_only_file_isnt_replaced() {
    let temp = TempFolder::new("read-only");
    let path = temp.0.join("a.gpd");
    fs::write(&path, b"old").unwrap();
    let writable = fs::metadata(&path).unwrap().permissions();
    let mut read_only = writable.clone();
    read_only.set_readonly(true);
    fs::set_permissions(&path, read_only).unwrap();
    let file = temp.file("a.gpd");
    assert!(matches!(file.write(b"new"), Err(FileError::NoAccess(_))));
    assert_eq!(file.read().unwrap(), b"old");
    assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 1);
    fs::set_permissions(&path, writable).unwrap();
}

#[cfg(windows)]
#[test]
fn replacing_waits_for_a_program_that_has_the_file_open() {
    use std::os::windows::fs::OpenOptionsExt;
    let temp = TempFolder::new("in-use");
    let path = temp.0.join("a.gpd");
    fs::write(&path, b"old").unwrap();
    // Shared with nobody, for a moment.
    let open = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    let closing = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(120));
        drop(open);
    });
    let file = temp.file("a.gpd");
    file.write(b"new").unwrap();
    closing.join().unwrap();
    assert_eq!(file.read().unwrap(), b"new");

    // For good: the old contents stay, and it isn't "no access".
    let open = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&path)
        .unwrap();
    assert!(matches!(file.write(b"newer"), Err(FileError::Other(_))));
    assert_eq!(file.read().unwrap(), b"new");
    drop(open);
    assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 1);
}

#[test]
fn missing_files_and_folders_are_gone() {
    let temp = TempFolder::new("missing");
    let file = temp.file("a.gpd");
    assert!(matches!(file.read(), Err(FileError::Gone(_))));
    assert!(matches!(file.write(b"x"), Err(FileError::Gone(_))));
    assert!(!temp.0.join("a.gpd").exists());
    // In a folder that is gone too, and where a file is now.
    let inside = temp.file("none/a.gpd");
    assert!(matches!(inside.read(), Err(FileError::Gone(_))));
    let folder = UserFolder::from_path(temp.0.join("none")).unwrap();
    assert!(matches!(folder.list(), Err(FileError::Gone(_))));
    assert!(matches!(folder.create_file("a"), Err(FileError::Gone(_))));
    fs::write(temp.0.join("none"), b"").unwrap();
    assert!(matches!(folder.list(), Err(FileError::Gone(_))));
    // And a folder where the file was.
    fs::create_dir(temp.0.join("a.gpd")).unwrap();
    assert!(matches!(file.read(), Err(FileError::Gone(_))));
    assert!(matches!(file.write(b"x"), Err(FileError::Gone(_))));
}

#[test]
fn listing() {
    let temp = TempFolder::new("listing");
    fs::write(temp.0.join("b.gpd"), b"12345").unwrap();
    fs::write(temp.0.join("a.gp5"), b"").unwrap();
    fs::create_dir(temp.0.join("Rock")).unwrap();
    fs::write(temp.0.join("Rock").join("c.gpd"), b"1").unwrap();
    // Left by a crash while writing.
    fs::write(temp.0.join("~feather-1-2.tmp"), b"1").unwrap();
    let listing = temp.folder().list().unwrap();
    assert_eq!(names(&listing), (vec!["a.gp5", "b.gpd"], vec!["Rock"]));
    assert!(listing.complete);
    assert_eq!(listing.files[1].size, Some(5));
    let age = SystemTime::now()
        .duration_since(listing.files[1].modified.unwrap())
        .unwrap_or_default();
    assert!(age < Duration::from_secs(60), "{age:?}");
    assert_eq!(listing.files[1].file.read().unwrap(), b"12345");

    let rock = listing.folders[0].folder.list().unwrap();
    assert_eq!(names(&rock), (vec!["c.gpd"], vec![]));
}

#[test]
fn a_library_is_listed_fast() {
    let temp = TempFolder::new("library");
    for folder in 0..20 {
        let folder = temp.0.join(format!("artist {folder}"));
        fs::create_dir(&folder).unwrap();
        for song in 0..50 {
            fs::write(folder.join(format!("song {song}.gpd")), b"x").unwrap();
        }
    }
    let start = Instant::now();
    let mut songs = 0;
    for artist in temp.folder().list().unwrap().folders {
        songs += artist.folder.list().unwrap().files.len();
    }
    let time = start.elapsed();
    println!("{songs} songs in 20 folders: {time:?}");
    assert_eq!(songs, 1000);
    assert!(time < Duration::from_secs(2), "{time:?}");
}

#[test]
fn a_new_file_never_replaces_one() {
    let temp = TempFolder::new("create");
    let folder = temp.folder();
    let first = folder.create_file("a.gpd").unwrap();
    first.write(b"first").unwrap();
    let second = folder.create_file("a.gpd").unwrap();
    assert_eq!(second.name(), "a (1).gpd");
    assert_eq!(folder.create_file("a.gpd").unwrap().name(), "a (2).gpd");
    assert_eq!(first.read().unwrap(), b"first");
    // Nor does it leave the folder.
    let outside = folder.create_file("..\\../b.gpd").unwrap();
    assert_eq!(outside.name(), ".._.._b.gpd");
    assert_eq!(folder.list().unwrap().files.len(), 4);
}

#[test]
fn names_for_new_files() {
    assert_eq!(name::safe("AC/DC: T.N.T.?"), "AC_DC_ T.N.T._");
    assert_eq!(name::safe(" Zażółć . "), "Zażółć");
    assert_eq!(name::safe("..."), "_");
    assert_eq!(name::safe(""), "_");
    assert_eq!(name::safe("nul.gpd"), "_nul.gpd");
    assert_eq!(name::safe("COM1.gpd"), "_COM1.gpd");
    assert_eq!(name::safe("Common.gpd"), "Common.gpd");
    assert_eq!(name::safe("Contra.gpd"), "Contra.gpd");
    assert_eq!(name::safe("żółw.gpd"), "żółw.gpd");
    assert_eq!(name::with_extension("T.N.T", "gpd"), "T.N.T.gpd");
    assert_eq!(name::with_extension("a.GPD", "gpd"), "a.GPD");
    assert_eq!(name::numbered("T.N.T", 1), "T.N (1).T");
    assert_eq!(name::numbered("song", 2), "song (2)");
}

#[test]
fn extensions() {
    let songs = FileFilter::new("Songs", &["gpd"]);
    let tabs = FileFilter::new("Tabs", &["GP5", ".gpx"]);
    assert!(songs.matches("a.gpd"));
    assert!(songs.matches("a.b.GPD"));
    assert!(tabs.matches("a.gp5") && tabs.matches("a.Gpx"));
    for name in ["a.gp", "a.gpd.txt", "gpd", ".gpd", "a.", ""] {
        assert!(!songs.matches(name), "{name}");
    }
    let both = [songs, tabs];
    assert!(any_matches(&both, "a.gpx"));
    assert!(!any_matches(&both, "a.pdf"));
    assert!(any_matches(&[], "a"));
}

#[test]
fn answers_come_once_and_in_order() {
    let shared = Shared::default();
    let (first, show) = shared.ask();
    assert!(show && shared.is_open());
    assert_eq!(shared.take(), None);

    // Another question meanwhile: answered at once, the first goes on.
    let (second, show) = shared.ask();
    assert!(!show && shared.is_open());
    assert_ne!(first, second);
    let already_open = Answer::Failed(DialogError::AlreadyOpen);
    assert_eq!(shared.take(), Some((second, already_open)));

    // Answered on another thread; nobody else's answers and no second one.
    std::thread::scope(|scope| {
        scope.spawn(|| {
            shared.answer(second, Answer::Cancelled);
            shared.answer(first, Answer::Cancelled);
            shared.answer(first, Answer::Cancelled);
        });
    });
    assert!(!shared.is_open());
    // It waits until it is asked for, also while the next question is open.
    let (third, show) = shared.ask();
    assert!(show);
    let kind = Answer::WrongKind { name: "a".into() };
    shared.answer(third, kind.clone());
    assert_eq!(shared.take(), Some((first, Answer::Cancelled)));
    assert_eq!(shared.take(), Some((third, kind)));
    assert_eq!(shared.take(), None);
}

#[test]
fn document_uris() {
    let root = "content://com.android.externalstorage.documents/tree/primary%3ASongs";
    let children = format!("{root}/document/primary%3ASongs/children");
    assert_eq!(document::children(root), Some(children));
    assert!(!document::is_inside_tree(root));

    let rock = document::in_same_tree(root, "primary:Songs/Rock & żółw").unwrap();
    let id = "primary%3ASongs%2FRock%20%26%20%C5%BC%C3%B3%C5%82w";
    assert_eq!(rock, format!("{root}/document/{id}"));
    assert!(document::is_inside_tree(&rock));
    assert_eq!(document::folder_document(&rock), Some(rock.clone()));
    assert_eq!(document::children(&rock), Some(format!("{rock}/children")));
    let song = document::in_same_tree(&rock, "primary:Songs/Rock/a.gpd").unwrap();
    assert_eq!(
        song,
        format!("{root}/document/primary%3ASongs%2FRock%2Fa.gpd")
    );

    for uri in [
        "content://x/document/1",
        "content://x/tree/",
        "content://x/tree/1/",
        "content://x/tree/1/document/",
        "content://x/tree/1/document/2/children",
        "content://x",
        "file:///tree/1",
    ] {
        assert_eq!(document::children(uri), None, "{uri}");
        assert!(!document::is_inside_tree(uri), "{uri}");
    }
    let text = "ż %/:~(a)";
    assert_eq!(document::decode(&document::encode(text)).unwrap(), text);
}

#[test]
fn java_exceptions() {
    let error = |class: &str, message: &str| document::error(class, message, String::new());
    let gone = FileError::Gone(String::new());
    let no_access = FileError::NoAccess(String::new());
    let other = FileError::Other(String::new());
    let not_found = "java.io.FileNotFoundException";
    assert_eq!(error("java.lang.SecurityException", "Denial"), no_access);
    assert_eq!(error(not_found, "Missing file for primary:a"), gone);
    assert_eq!(
        error(not_found, "open failed: EACCES (Permission denied)"),
        no_access
    );
    let illegal = "java.lang.IllegalArgumentException";
    let inside = "Failed to determine if primary:a/b is child of primary:a: \
                  java.io.FileNotFoundException: Missing file for primary:a/b";
    assert_eq!(error(illegal, inside), gone);
    assert_eq!(error(illegal, "bad mode"), other);
    assert_eq!(error("java.io.IOException", "no connection"), other);
}

/// A picker that has opened is still waiting for its result; one that hasn't is answered.
#[test]
fn an_open_picker_waits_for_its_result() {
    use super::pending::{Pending, PendingQuestion};
    let shared = Arc::new(Shared::default());
    let pickers = PendingQuestion::new();
    let ask = |request| {
        let (id, show) = shared.ask();
        assert!(show);
        pickers.set(Pending {
            request,
            id,
            question: Question::Folder,
            shared: shared.clone(),
        });
        id
    };

    // Twice: the first one must not be in the second one's way.
    for request in [7, 8] {
        let id = ask(request);
        pickers.started(request, Ok(()));
        assert!(shared.is_open());
        assert!(pickers.take(request + 100).is_none());
        let pending = pickers.take(request).expect("the question is kept");
        assert_eq!(pending.question, Question::Folder);
        pending.shared.answer(pending.id, Answer::Cancelled);
        assert_eq!(shared.take(), Some((id, Answer::Cancelled)));
        assert!(!shared.is_open());
    }

    let id = ask(9);
    pickers.started(9, Err("no picker".into()));
    assert!(matches!(shared.take(), Some((i, Answer::Failed(_))) if i == id));
    assert!(pickers.take(9).is_none() && !shared.is_open());
}
