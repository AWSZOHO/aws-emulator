// SPDX-License-Identifier: CC0-1.0

//! What a refusal of one FILE a write carries says: an entry that states its content
//! twice, and a file name the repository already holds a directory under.
//!
//! Both refusals belong to the file rather than to the operation: `PutFile` writes one
//! file and `CreateCommit` writes a list of them, and CodeCommit answers the same
//! sentence for the same defect either way. Each message is worded here once, so the two
//! operations cannot word one code differently.
//!
//! Each sentence states the REMEDY and then names the value at fault, which is what a
//! caller acts on: which of the two content forms to keep, or which name collided.
//! Nothing but that value comes from the request.

/// The file NAME a path ends in — the last of its slash-separated components, which is
/// what a refusal about the file's name names.
///
/// A path with no slash in it is already a file name, and a trailing slash leaves the
/// name empty, which is a path the write refuses on its own terms before reaching here.
#[must_use]
pub fn file_name_of(file_path: &str) -> &str {
    file_path.rsplit('/').next().unwrap_or(file_path)
}

/// `FileContentAndSourceFileSpecifiedException`'s message: the failure, then the two
/// forms the content of a file may be given in and the instruction to provide ONE of
/// them, and then the path of the entry that gave both.
///
/// A caller that is told only the symptom cannot tell which member to drop, so the
/// sentence that states the remedy is the message.
#[must_use]
pub fn file_content_and_source_file_message(file_path: &str) -> String {
    format!(
        "The file cannot be added because two different values were specified as the content of \
         the file. Either provide a string for the file content, or provide one file name and \
         path to the file that contains the content you want to add. Path: {file_path}"
    )
}

/// `FileNameConflictsWithDirectoryNameException`'s message: the failure, then the two
/// ways out of it — a different name for the file, or a directory that does not match
/// the file name — and then the file name that collided ([`file_name_of`]).
///
/// A git tree cannot hold a blob and a subtree of the same name, so the write is refused
/// rather than replacing a whole directory; which of the two the caller changes is the
/// caller's choice, which is why both are stated.
#[must_use]
pub fn file_name_conflicts_with_directory_message(file_path: &str) -> String {
    format!(
        "Cannot add the file. The file name has the same name as a directory in this repository. \
         Either provide a different name for the file, or save the file in a directory that does \
         not match the file name. Conflicting file name: {}",
        file_name_of(file_path)
    )
}

/// The component of `file_path` that names an existing FILE — the folder the path would
/// have to run THROUGH, which a git tree cannot hold as both — or `None` when every
/// component of the path is free.
///
/// `names_a_file` answers whether a path prefix is a file of the tree being written, so
/// the one reading of this conflict serves the operation that writes one file and the
/// one that writes a list of them. The component returned is the last segment of the
/// colliding prefix, which is the folder NAME the refusal states.
#[must_use]
pub fn conflicting_folder_in_path(
    file_path: &str,
    names_a_file: impl Fn(&str) -> bool,
) -> Option<&str> {
    file_path
        .match_indices('/')
        .map(|(index, _)| &file_path[..index])
        .find(|prefix| names_a_file(prefix))
        .map(file_name_of)
}

/// `DirectoryNameConflictsWithFileNameException`'s message: the failure, then the two
/// ways out of it — a different name for the path, or the name of a path that already
/// exists — and then the folder name that collided
/// ([`conflicting_folder_in_path`]).
///
/// The counterpart of [`file_name_conflicts_with_directory_message`]: the same git tree
/// rule read from the other side, so the two sentences are shaped alike and each names
/// the component at fault rather than the whole path the request carried.
#[must_use]
pub fn directory_name_conflicts_with_file_message(folder_name: &str) -> String {
    format!(
        "Cannot add the file. The provided path name has the same name as a file in this \
         repository. Either provide a different name for the path, or provide the name of an \
         existing path. Conflicting folder name: {folder_name}"
    )
}
