// SPDX-License-Identifier: CC0-1.0

//! The AWS CLI's `aws s3 sync`, as a program a caller-supplied command line can ask for: what
//! one `sync` command line asks of the CLI, and the calls that carry the files it names.
//!
//! # The rule this module implements
//!
//! `aws s3 sync` "syncs directories and S3 prefixes" — it "recursively copies new and updated
//! files from the source directory to the destination" (the `aws s3 sync` command reference) —
//! so one command line carries a whole TREE between a local directory and a bucket's prefix
//! rather than one file, and nothing is carried for a file the destination already holds
//! unchanged. That is the command every program that publishes a built directory into a bucket
//! is written round, so a session that runs a caller-supplied command line has to perform it.
//!
//! It lives beside the single-file transfers ([`crate::aws_s3_cli`]) rather than inside them
//! because it is a different reading: `cp`, `mv` and `rm` each name two ENDS and carry one
//! file, while `sync` names two TREES and decides per file whether to carry it at all. What
//! the two share — how an `s3://` address is read, the statuses a command exits with, and the
//! calls that carry one file — is that module's and is used from here, so two services running
//! the same command line cannot carry a different file or answer a different status.
//!
//! # What one command line asks for
//!
//! [`requested_sync`] reads the command and the options this program performs
//! ([`PERFORMED_OPTIONS`]) and answers `None` for every other invocation — another command of
//! the group, an option this program does not perform, the wrong number of operands, or a
//! transfer with no end in the object store — which the caller's session reports as a command
//! it could not run rather than as a transfer it made.
//!
//! # Which files one command carries
//!
//! [`SyncPlan::of`] is that decision, made over the two sides a caller reads for it: the files
//! the source holds and the objects the destination holds, each with its own size. A file the
//! destination holds at the same relative path and the same size is "new and updated" for
//! neither side, so it is not carried — the CLI's own comparison, which "compares the size of
//! the file with the size of the object" — and a destination entry the source does not hold is
//! carried away only where the line asked for that (`--delete`, "files that exist in the
//! destination but not in the source are deleted during sync").
//!
//! Nothing here opens a socket, resolves a name, starts a process or reads a file of the host:
//! the files are the caller's own tree and the objects are the caller's own listing.

use crate::aws_s3_cli::{parameter_of, ObjectAddress, REGION_OPTION, S3_COMMAND_GROUP};

/// The command of [`S3_COMMAND_GROUP`] this module performs, as the CLI spells it.
pub const SYNC_COMMAND: &str = "sync";

/// How a command line addresses a prefix in Amazon S3: `s3://<bucket>[/<prefix>]`, the form the
/// CLI's S3 commands take.
const S3_SCHEME_PREFIX: &str = "s3://";

/// The options of `aws s3 sync` this program performs, as the CLI spells them.
///
/// SOURCE: the `aws s3 sync` command reference. `--delete` "files that exist in the destination
/// but not in the source are deleted during sync", `--exclude` and `--include` are the filters
/// that decide which files the command considers at all ("exclude all files or objects from the
/// command that matches the specified pattern"), and `--region` is the option every command of
/// the CLI takes, which names where the calls go and nothing about the transfer itself. Every
/// OTHER option changes what the command does — a different comparison, a different set of
/// object properties, a transfer that is only reported — so a line carrying one is not an
/// invocation this program performs.
pub const PERFORMED_OPTIONS: [&str; 4] = ["--delete", "--exclude", "--include", REGION_OPTION];

/// One end of a sync: a directory of the session's own tree, or a prefix of the object store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncEnd {
    /// A directory the command line named, whose files are keys of the session's own tree.
    Local(String),
    /// An `s3://<bucket>[/<prefix>]` address.
    Prefix {
        /// The bucket the address names.
        bucket: String,
        /// The prefix under it, as the CLI reads it: empty for an address naming the bucket
        /// alone, and otherwise the key prefix every object of this end lies under, with no
        /// trailing separator.
        prefix: String,
    },
}

impl SyncEnd {
    /// `written` as the CLI reads it: an `s3://` address is a prefix of the store and
    /// everything else is a local directory. `None` for an empty operand, which addresses
    /// nothing.
    #[must_use]
    pub fn of(written: &str) -> Option<Self> {
        if let Some(rest) = written.strip_prefix(S3_SCHEME_PREFIX) {
            let (bucket, prefix) = match rest.split_once('/') {
                Some((bucket, prefix)) => (bucket, prefix),
                None => (rest, ""),
            };
            if bucket.is_empty() {
                return None;
            }
            return Some(Self::Prefix {
                bucket: bucket.to_string(),
                prefix: prefix.trim_end_matches('/').to_string(),
            });
        }
        (!written.is_empty()).then(|| Self::Local(written.trim_end_matches('/').to_string()))
    }

    /// This end as the command line wrote it, which is how the CLI names it in its own report.
    #[must_use]
    pub fn shown(&self) -> String {
        match self {
            Self::Local(path) => path.clone(),
            Self::Prefix { bucket, prefix } if prefix.is_empty() => {
                format!("{S3_SCHEME_PREFIX}{bucket}/")
            }
            Self::Prefix { bucket, prefix } => format!("{S3_SCHEME_PREFIX}{bucket}/{prefix}/"),
        }
    }

    /// The object one relative path of this end addresses, for an end in the object store.
    ///
    /// `None` for a relative path that is not one ([`contained`]), exactly as
    /// [`Self::path_at`] answers for one: a path that walks out of its own side names no entry
    /// of this sync at either end.
    #[must_use]
    pub fn object_at(&self, relative: &str) -> Option<ObjectAddress> {
        if !contained(relative) {
            return None;
        }
        match self {
            Self::Local(_) => None,
            Self::Prefix { bucket, prefix } => Some(ObjectAddress {
                bucket: bucket.clone(),
                key: if prefix.is_empty() {
                    relative.to_string()
                } else {
                    format!("{prefix}/{relative}")
                },
            }),
        }
    }

    /// The path one relative path of this end names, for an end that is a local directory.
    ///
    /// `None` for a relative path that would not land UNDER that directory ([`contained`]) —
    /// which is what an object key carrying a walking segment or a leading separator would name
    /// — so the one place a local path of a sync is built cannot hand a caller a path outside
    /// the directory the command line named.
    #[must_use]
    pub fn path_at(&self, relative: &str) -> Option<String> {
        if !contained(relative) {
            return None;
        }
        match self {
            Self::Local(directory) if directory.is_empty() => Some(relative.to_string()),
            Self::Local(directory) => Some(format!("{directory}/{relative}")),
            Self::Prefix { .. } => None,
        }
    }
}

/// Whether `relative` is a path UNDER the side it belongs to, which is what both ends of a sync
/// are addressed by.
///
/// An object key is an arbitrary string, so a listing can name one carrying `..`, an empty
/// segment or a leading separator; joined to a directory, such a key would name a path outside
/// it. One that is not a contained relative path therefore names no entry of this sync at all:
/// it is left out of the listing ([`listed_entries`]) and refused by the two addressing helpers
/// above, so no caller is handed an escaping path to write through.
#[must_use]
pub fn contained(relative: &str) -> bool {
    if relative.is_empty() || relative.starts_with('/') || relative.starts_with('\\') {
        return false;
    }
    // A drive or UNC prefix is no relative path either, whichever separator it is written with.
    if relative.chars().nth(1) == Some(':') {
        return false;
    }
    relative
        .split(['/', '\\'])
        .all(|segment| !segment.is_empty() && segment != "." && segment != "..")
}

/// One `--exclude` or `--include` filter of a command line, in the order the line wrote them.
///
/// The pattern is COMPILED when the command line is READ and held here, so a command deciding
/// many entries matches each of them against an already-built matcher rather than building one
/// per entry ([`Self::matches`]).
#[derive(Clone)]
pub struct SyncFilter {
    /// Whether a file this pattern matches is EXCLUDED (`--exclude`) or brought back in
    /// (`--include`).
    pub excluding: bool,
    /// The pattern itself, as the line wrote it.
    pub pattern: String,
    /// That pattern as the maintained glob implementation reads it, built ONCE — `None` for a
    /// pattern it cannot read, which then matches nothing.
    matcher: Option<::globset::GlobMatcher>,
}

impl SyncFilter {
    /// The filter the command line wrote: `pattern`, compiled once here
    /// ([`compiled_pattern`]).
    #[must_use]
    pub fn read(excluding: bool, pattern: &str) -> Self {
        Self {
            excluding,
            pattern: pattern.to_string(),
            matcher: compiled_pattern(pattern),
        }
    }

    /// Whether this filter's pattern matches `path`, against the matcher built when the line
    /// was read. A pattern the glob implementation could not read matches nothing, which is a
    /// filter that excludes nothing and includes nothing.
    #[must_use]
    pub fn matches(&self, path: &str) -> bool {
        self.matcher
            .as_ref()
            .is_some_and(|matcher| matcher.is_match(path))
    }
}

/// Compared by what the LINE wrote — which side the filter is and its pattern — because the
/// matcher beside them is that pattern already read.
impl PartialEq for SyncFilter {
    fn eq(&self, other: &Self) -> bool {
        self.excluding == other.excluding && self.pattern == other.pattern
    }
}

impl Eq for SyncFilter {}

/// Prints what the line wrote, for the same reason.
impl ::std::fmt::Debug for SyncFilter {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("SyncFilter")
            .field("excluding", &self.excluding)
            .field("pattern", &self.pattern)
            .finish()
    }
}

/// What ONE `aws s3 sync` command line asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncRequest {
    /// The end the files are carried FROM.
    pub from: SyncEnd,
    /// The end they are carried TO.
    pub to: SyncEnd,
    /// `--delete`: whether an entry the destination holds and the source does not is taken
    /// away.
    pub deleting_extras: bool,
    /// The `--exclude` and `--include` filters, in the order the line wrote them, at most
    /// [`MAX_SYNC_FILTERS`] of them.
    pub filters: Vec<SyncFilter>,
    /// `--region`, the Region the calls are addressed to, and `None` for a line naming none —
    /// which is addressed to the Region its environment is in.
    pub region: Option<String>,
}

impl SyncRequest {
    /// The two ends as the command line wrote them, which is how the CLI names the transfer in
    /// its own report.
    #[must_use]
    pub fn shown(&self) -> String {
        format!("{} to {}", self.from.shown(), self.to.shown())
    }

    /// Whether the relative path `relative` is one this command considers at all, as the CLI
    /// reads its filters: "the filters that appear later in the command take precedence over
    /// filters that appear earlier", so the LAST pattern that matches decides and a path no
    /// pattern matches is included.
    ///
    /// What deciding ONE entry costs is bounded by the two halves above: one already-built
    /// matcher per filter ([`SyncFilter::matches`]), and at most [`MAX_SYNC_FILTERS`] filters
    /// on a line this program performs at all.
    #[must_use]
    pub fn includes(&self, relative: &str) -> bool {
        self.filters
            .iter()
            .rfind(|filter| filter.matches(relative))
            .is_none_or(|filter| !filter.excluding)
    }
}

/// How many `--exclude`/`--include` filters ONE command line may carry.
///
/// NOT an AWS limit — the CLI publishes none — but every entry of both sides is decided against
/// every filter ([`SyncRequest::includes`]), so the work one command does is the PRODUCT of the
/// two: this caps the second factor as [`SyncEntry`]'s own ceiling caps the first (the caller
/// passes it to [`listed_entries`]). A line carrying more is one this program performs nothing
/// of, which the caller reports as a command it could not run rather than as a transfer. Far
/// above the handful of filters a published tree is selected with.
pub const MAX_SYNC_FILTERS: usize = 64;

/// The UNIX-style wildcard `pattern`, compiled — `None` for a pattern the glob implementation
/// cannot read, which then matches nothing.
///
/// The CLI's own filter grammar: "`*` matches everything, `?` matches any single character,
/// `[sequence]` matches any character in sequence, `[!sequence]` matches any character not in
/// sequence" (the `aws s3` use-of-exclude-and-include-filters reference) — and `*` matches a
/// path separator too, which is what makes `--exclude "*"` exclude a whole tree.
///
/// The matching itself is the maintained glob implementation's (`globset`), asked for exactly
/// that grammar. It is built HERE, as the command line is read, and never inside the walk over
/// the entries ([`SyncFilter`]).
fn compiled_pattern(pattern: &str) -> Option<::globset::GlobMatcher> {
    ::globset::GlobBuilder::new(pattern)
        // A path SEPARATOR is an ordinary character for these filters, so one pattern spans a
        // whole tree.
        .literal_separator(false)
        .backslash_escape(true)
        .build()
        .ok()
        .map(|glob| glob.compile_matcher())
}

/// What the command line `arguments` — the words AFTER the program name — asks of this command,
/// or `None` for every invocation this program performs nothing of.
///
/// It performs `aws s3 sync` over its two operands and the options of [`PERFORMED_OPTIONS`],
/// each in both spellings the CLI takes a parameter's value in
/// ([`crate::aws_s3_cli::parameter_of`]). Every other command, every other option, a line with
/// the wrong number of operands, and a sync between two local directories — which reaches no
/// object store, so it is not a transfer this program performs — is answered nothing for.
#[must_use]
pub fn requested_sync(arguments: &[String]) -> Option<SyncRequest> {
    let mut words = arguments.iter().map(String::as_str);
    if words.next()? != S3_COMMAND_GROUP {
        return None;
    }
    if words.next()? != SYNC_COMMAND {
        return None;
    }
    let mut operands: Vec<String> = Vec::new();
    let mut filters: Vec<SyncFilter> = Vec::new();
    let mut deleting_extras = false;
    let mut region: Option<String> = None;
    while let Some(word) = words.next() {
        if !word.starts_with('-') {
            operands.push(word.to_string());
            continue;
        }
        // The one switch of this command, which takes no value at all.
        if word == "--delete" {
            if deleting_extras {
                return None;
            }
            deleting_extras = true;
            continue;
        }
        let (parameter, value) = parameter_of(word, &mut words)?;
        match parameter {
            "exclude" | "include" => {
                // Every entry of both sides is decided against every filter, so a line
                // carrying more than this program performs over is one it performs nothing of
                // ([`MAX_SYNC_FILTERS`]) rather than a command whose cost is the product of two
                // caller-chosen counts.
                if filters.len() >= MAX_SYNC_FILTERS {
                    return None;
                }
                filters.push(SyncFilter::read(parameter == "exclude", &value));
            }
            "region" => {
                // The option given twice, or with no Region in it at all, is not an invocation
                // of this command either.
                if region.is_some() || value.is_empty() {
                    return None;
                }
                region = Some(value);
            }
            // Every other option changes what the command does, so a line carrying one is not
            // an invocation this program performs.
            _ => return None,
        }
    }
    let [from, to] = &operands[..] else {
        return None;
    };
    let from = SyncEnd::of(from)?;
    let to = SyncEnd::of(to)?;
    // A sync between two local directories reaches no object store at all, so it is not one
    // this program performs.
    if matches!(from, SyncEnd::Local(_)) && matches!(to, SyncEnd::Local(_)) {
        return None;
    }
    Some(SyncRequest {
        from,
        to,
        deleting_extras,
        filters,
        region,
    })
}

/// ONE entry of a side of the sync: the path it has UNDER that side's own root, and how many
/// bytes it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncEntry {
    /// The path relative to the end's own root — the key under the prefix, or the path under
    /// the directory — which is what the two sides are compared by.
    pub relative: String,
    /// How many bytes that entry holds, which is what the comparison reads.
    pub size: usize,
}

/// WHAT one `sync` carries: the entries to copy and the ones to take away.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncPlan {
    /// The relative paths carried from the source to the destination, in path order.
    pub carried: Vec<String>,
    /// The relative paths removed from the destination, in path order — empty for a line that
    /// did not ask for `--delete`.
    pub removed: Vec<String>,
}

impl SyncPlan {
    /// What `request` carries, given the entries each side holds.
    ///
    /// The CLI's own comparison: a file the destination does not hold is carried, a file whose
    /// size differs from the object's is carried, and one the destination holds at the same
    /// size is not — "the sync command … only copies new and updated files". A destination
    /// entry the source does not hold is removed only where the line asked for it
    /// ([`SyncRequest::deleting_extras`]). The filters the line wrote decide which SOURCE
    /// entries are considered at all, and which destination entries a `--delete` may remove, so
    /// a file a filter excluded is neither carried nor deleted.
    #[must_use]
    pub fn of(request: &SyncRequest, source: &[SyncEntry], destination: &[SyncEntry]) -> Self {
        let mut carried: Vec<String> = Vec::new();
        let mut removed: Vec<String> = Vec::new();
        for entry in source {
            if !request.includes(&entry.relative) {
                continue;
            }
            let held = destination
                .iter()
                .find(|other| other.relative == entry.relative);
            if held.is_none_or(|other| other.size != entry.size) {
                carried.push(entry.relative.clone());
            }
        }
        if request.deleting_extras {
            for entry in destination {
                if !request.includes(&entry.relative) {
                    continue;
                }
                if !source.iter().any(|other| other.relative == entry.relative) {
                    removed.push(entry.relative.clone());
                }
            }
        }
        carried.sort();
        removed.sort();
        Self { carried, removed }
    }
}

/// The objects under `prefix` of `bucket`, each with the key it has UNDER that prefix and its
/// own size: the listing the destination side of a sync is compared against, read through the
/// object store's own paginated listing.
///
/// `max_entries` is the caller's bound on how many entries one command compares, so a prefix
/// holding more is reported as the command's own failure rather than filling this process.
pub async fn listed_entries(
    client: &::aws_sdk_s3::Client,
    bucket: &str,
    prefix: &str,
    max_entries: usize,
) -> Result<Vec<SyncEntry>, String> {
    let mut entries: Vec<SyncEntry> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let listed = client
            .list_objects_v2()
            .bucket(bucket)
            .set_prefix((!prefix.is_empty()).then(|| format!("{prefix}/")))
            .set_continuation_token(token.clone())
            .send()
            .await
            .map_err(|error| crate::aws_s3_cli::store_answered("ListObjectsV2", &error))?;
        for object in listed.contents() {
            let Some(key) = object.key() else {
                continue;
            };
            // A key that ends in the separator is the directory MARKER a client wrote, not a
            // file of the tree, so nothing is carried for it.
            if key.ends_with('/') {
                continue;
            }
            let relative = match prefix.is_empty() {
                true => key.to_string(),
                false => match key.strip_prefix(&format!("{prefix}/")) {
                    Some(relative) => relative.to_string(),
                    None => continue,
                },
            };
            // A key whose relative path is not a path UNDER this prefix names no entry of the
            // other side at all ([`contained`]): nothing is compared for it and nothing is
            // carried, which is what keeps a key carrying a walking segment from naming a path
            // outside the directory a download was pointed at.
            if !contained(&relative) {
                continue;
            }
            entries.push(SyncEntry {
                relative,
                size: usize::try_from(object.size().unwrap_or_default()).unwrap_or(usize::MAX),
            });
            if entries.len() > max_entries {
                return Err(format!(
                    "The prefix holds more than the {max_entries} entries one command compares."
                ));
            }
        }
        token = listed
            .next_continuation_token()
            .map(ToString::to_string)
            .filter(|_| listed.is_truncated().unwrap_or_default());
        if token.is_none() {
            break;
        }
    }
    entries.sort_by(|left, right| left.relative.cmp(&right.relative));
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::{
        contained, requested_sync, SyncEnd, SyncEntry, SyncFilter, SyncPlan, SyncRequest,
        MAX_SYNC_FILTERS,
    };

    /// The words of a command line after the program name, as a session hands them to a
    /// program.
    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(ToString::to_string).collect()
    }

    /// RULE: `aws s3 sync` over the two operands and the options it takes is what this program
    /// performs, and every other invocation of it is one it performs nothing of.
    #[test]
    fn one_command_line_is_read_as_the_sync_it_asks_for() {
        let cases: [(&str, &str, Option<SyncRequest>); 8] = [
            (
                "a tree uploaded under a prefix",
                "s3 sync /tmp/contents s3://assets/site",
                Some(SyncRequest {
                    from: SyncEnd::Local("/tmp/contents".to_string()),
                    to: SyncEnd::Prefix {
                        bucket: "assets".to_string(),
                        prefix: "site".to_string(),
                    },
                    deleting_extras: false,
                    filters: Vec::new(),
                    region: None,
                }),
            ),
            (
                "the bucket's own root, with the extras pruned",
                "s3 sync --delete /tmp/contents s3://assets",
                Some(SyncRequest {
                    from: SyncEnd::Local("/tmp/contents".to_string()),
                    to: SyncEnd::Prefix {
                        bucket: "assets".to_string(),
                        prefix: String::new(),
                    },
                    deleting_extras: true,
                    filters: Vec::new(),
                    region: None,
                }),
            ),
            (
                "a tree downloaded out of a prefix, in a named Region",
                "s3 sync s3://assets/site/ /tmp/contents --region=eu-west-1",
                Some(SyncRequest {
                    from: SyncEnd::Prefix {
                        bucket: "assets".to_string(),
                        prefix: "site".to_string(),
                    },
                    to: SyncEnd::Local("/tmp/contents".to_string()),
                    deleting_extras: false,
                    filters: Vec::new(),
                    region: Some("eu-west-1".to_string()),
                }),
            ),
            (
                "the filters, in the order the line wrote them",
                "s3 sync --exclude * --include *.html /tmp/c s3://assets",
                Some(SyncRequest {
                    from: SyncEnd::Local("/tmp/c".to_string()),
                    to: SyncEnd::Prefix {
                        bucket: "assets".to_string(),
                        prefix: String::new(),
                    },
                    deleting_extras: false,
                    filters: vec![
                        SyncFilter::read(true, "*"),
                        SyncFilter::read(false, "*.html"),
                    ],
                    region: None,
                }),
            ),
            (
                "an option this program does not perform",
                "s3 sync --size-only /tmp/c s3://assets",
                None,
            ),
            ("one operand alone", "s3 sync /tmp/c", None),
            (
                "two local directories, which reach no object store",
                "s3 sync /tmp/c /tmp/d",
                None,
            ),
            ("another command of the group", "s3 cp /tmp/c s3://assets/k", None),
        ];
        for (case, line, expected) in cases {
            let actual = requested_sync(&words(line));
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?} for {line:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a sync carries the files the destination does not hold at the same size, and takes
    /// away the extras only where the line asked for it.
    #[test]
    fn a_plan_carries_the_new_and_the_changed_alone() {
        let source = [
            SyncEntry {
                relative: "index.html".to_string(),
                size: 10,
            },
            SyncEntry {
                relative: "css/site.css".to_string(),
                size: 20,
            },
            SyncEntry {
                relative: "unchanged.txt".to_string(),
                size: 5,
            },
        ];
        let destination = [
            SyncEntry {
                relative: "index.html".to_string(),
                size: 11,
            },
            SyncEntry {
                relative: "unchanged.txt".to_string(),
                size: 5,
            },
            SyncEntry {
                relative: "stale.txt".to_string(),
                size: 7,
            },
        ];
        let cases: [(&str, &str, SyncPlan); 3] = [
            (
                "without --delete",
                "s3 sync /tmp/c s3://assets",
                SyncPlan {
                    carried: vec!["css/site.css".to_string(), "index.html".to_string()],
                    removed: Vec::new(),
                },
            ),
            (
                "with --delete",
                "s3 sync --delete /tmp/c s3://assets",
                SyncPlan {
                    carried: vec!["css/site.css".to_string(), "index.html".to_string()],
                    removed: vec!["stale.txt".to_string()],
                },
            ),
            (
                "with a filter that leaves one suffix in",
                "s3 sync --delete --exclude * --include *.html /tmp/c s3://assets",
                SyncPlan {
                    carried: vec!["index.html".to_string()],
                    removed: Vec::new(),
                },
            ),
        ];
        for (case, line, expected) in cases {
            let request = requested_sync(&words(line)).expect("the line is a sync");
            let actual = SyncPlan::of(&request, &source, &destination);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the filter patterns are the CLI's own wildcards, and `*` spans a path separator.
    #[test]
    fn a_filter_pattern_matches_the_clis_own_wildcards() {
        let cases: [(&str, &str, &str, bool); 6] = [
            ("everything", "*", "css/site.css", true),
            ("a suffix", "*.html", "index.html", true),
            ("a suffix that does not match", "*.html", "index.css", false),
            ("a single character", "page?.html", "page1.html", true),
            ("a character set", "page[12].html", "page2.html", true),
            ("a character set that does not match", "page[12].html", "page3.html", false),
        ];
        for (case, pattern, path, expected) in cases {
            let actual = SyncFilter::read(true, pattern).matches(path);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {pattern:?} against {path:?} to be {expected}, got \
                 {actual}"
            );
        }
    }

    /// RULE: every entry of both sides is decided against every filter, so a line carrying more
    /// filters than this program performs over is one it performs nothing of — and one at the
    /// bound is performed with every filter it wrote, each compiled once.
    ///
    /// The rows are the bound's own edges: one filter, the last line that is performed, and the
    /// first that is not.
    #[test]
    fn a_line_past_the_filter_bound_is_performed_at_all() {
        let cases: [(&str, usize, bool); 4] = [
            ("one filter", 1, true),
            ("one below the bound", MAX_SYNC_FILTERS - 1, true),
            ("at the bound", MAX_SYNC_FILTERS, true),
            ("one past the bound", MAX_SYNC_FILTERS + 1, false),
        ];
        for (case, count, performed) in cases {
            let mut line = vec!["s3".to_string(), "sync".to_string()];
            for index in 0..count {
                line.push("--exclude".to_string());
                line.push(format!("*.{index}"));
            }
            line.push("/tmp/c".to_string());
            line.push("s3://assets".to_string());
            let actual = requested_sync(&line);
            assert_eq!(
                actual.is_some(),
                performed,
                "case {case:?}: expected a line of {count} filters to be performed={performed}, \
                 got {actual:?}"
            );
            if let Some(request) = actual {
                assert_eq!(
                    request.filters.len(),
                    count,
                    "case {case:?}: expected every filter the line wrote, got {:?}",
                    request.filters
                );
                // Each one decides an entry out of the matcher built when the line was read.
                assert!(
                    !request.includes("index.0"),
                    "case {case:?}: expected the first filter to exclude what it matches"
                );
                assert!(
                    request.includes("index.html"),
                    "case {case:?}: expected a path no filter matches to be included"
                );
            }
        }
    }

    /// RULE: an entry of a sync is addressed by a path UNDER its own side, so a relative path
    /// that would land anywhere else addresses neither end.
    ///
    /// The rows span the forms an object key can take one in: a walking segment at the front, in
    /// the middle and on its own, an empty segment, a leading separator in both spellings, a
    /// drive prefix, and the ordinary contained paths beside them.
    #[test]
    fn a_relative_path_that_leaves_its_own_side_addresses_neither_end() {
        let local = SyncEnd::Local("/tmp/contents".to_string());
        let prefix = SyncEnd::Prefix {
            bucket: "assets".to_string(),
            prefix: "site".to_string(),
        };
        let cases: [(&str, &str, bool); 11] = [
            ("a file at the root", "index.html", true),
            ("a file under a directory", "css/site.css", true),
            ("a name carrying dots", "report..json", true),
            ("a walking segment at the front", "../escaped.txt", false),
            ("a walking segment in the middle", "css/../../escaped.txt", false),
            ("a walking segment alone", "..", false),
            ("a current-directory segment", "./index.html", false),
            ("an empty segment", "css//site.css", false),
            ("a leading separator", "/etc/passwd", false),
            ("a leading backslash", "\\windows\\system32", false),
            ("a drive prefix", "c:/windows", false),
        ];
        for (case, relative, expected) in cases {
            assert_eq!(
                contained(relative),
                expected,
                "case {case:?}: expected {relative:?} to be contained={expected}"
            );
            assert_eq!(
                local.path_at(relative).is_some(),
                expected,
                "case {case:?}: expected the local end to address {relative:?}={expected}, got \
                 {:?}",
                local.path_at(relative)
            );
            assert_eq!(
                prefix.object_at(relative).is_some(),
                expected,
                "case {case:?}: expected the prefix end to address {relative:?}={expected}, got \
                 {:?}",
                prefix.object_at(relative)
            );
        }
        // ... and a path that IS contained is addressed under its own side and nowhere else.
        assert_eq!(
            local.path_at("css/site.css"),
            Some("/tmp/contents/css/site.css".to_string()),
            "case the contained path: expected it under the directory the line named"
        );
        assert_eq!(
            prefix.object_at("css/site.css").map(|object| object.key),
            Some("site/css/site.css".to_string()),
            "case the contained path: expected it under the prefix the line named"
        );
    }
}
