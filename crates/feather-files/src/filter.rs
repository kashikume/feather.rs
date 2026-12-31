/// A kind of files, by extension: `FileFilter::new("Tabs", &["gp3", "gp4"])`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileFilter {
    pub(crate) name: String,
    pub(crate) extensions: Vec<String>,
}

impl FileFilter {
    /// `name` is what the user sees (on Windows); the extensions are without a dot, in any
    /// case.
    pub fn new(name: impl Into<String>, extensions: &[&str]) -> Self {
        Self {
            name: name.into(),
            extensions: extensions
                .iter()
                .map(|e| e.trim_start_matches('.').to_lowercase())
                .collect(),
        }
    }

    /// Whether a file called `file_name` is of this kind.
    pub fn matches(&self, file_name: &str) -> bool {
        extension(file_name).is_some_and(|e| self.extensions.contains(&e.to_lowercase()))
    }
}

/// Whether one of `filters` matches; without filters every file does.
pub(crate) fn any_matches(filters: &[FileFilter], file_name: &str) -> bool {
    filters.is_empty() || filters.iter().any(|f| f.matches(file_name))
}

/// What follows the last dot, unless the name starts with it.
fn extension(file_name: &str) -> Option<&str> {
    match file_name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => Some(extension),
        _ => None,
    }
}
