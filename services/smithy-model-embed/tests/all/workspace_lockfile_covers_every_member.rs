// SPDX-License-Identifier: CC0-1.0

//! The committed `Cargo.lock` against the crates this workspace is composed of: every one of
//! them is locked, under the package name its own manifest states and at the version that
//! manifest declares, as ONE package of this workspace rather than one resolved from a
//! registry.
//!
//! Why this is a test at all: a crate the lock does not carry is not a build that fails on
//! that crate — it is a build that never STARTS, because resolution under `--locked` has to
//! add the entry and may not, so every target of the workspace stops before anything
//! compiles, and the report names the lock rather than the crate. A crate is reached by the
//! resolve through the root's member list and the path edges between the manifests, not
//! through a version requirement, so a member nothing else depends on is resolved all the
//! same: the declared dependency edges a lock is otherwise read against do not name it.
//!
//! Why it lives in THIS crate: the rule is about committed files, so the suite needs no
//! service mounted and no router started, and this crate's test target links this crate
//! alone, while the router's links every service crate of the workspace at once.
//!
//! The readers below take the manifests and the lock as TEXT rather than through a TOML
//! crate, so this suite adds no dependency to the workspace. A manifest stating its name or
//! version in a form they do not recognise is REPORTED rather than skipped, and
//! [`the_reader_reports_a_member_the_lock_omits_locks_twice_or_locks_elsewhere`] is what pins
//! that they report a lock that breaks the rule.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// What the lock holds for one package name.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Locked {
    /// The version the lock pins.
    version: String,
    /// Whether the entry names a `source`: a package resolved from a registry or a remote,
    /// which a member of this workspace never is.
    sourced: bool,
}

/// One crate of this workspace, as its own manifest states it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Member {
    /// Its directory, relative to the workspace root.
    path: String,
    /// The package name the lock knows it by, which need not match the directory name.
    name: String,
    /// The version its manifest declares, with an inherited one resolved against the root's
    /// `[workspace.package]`.
    version: String,
    /// Whether that version was inherited rather than written in the member's own manifest.
    inherited: bool,
    /// Whether the root manifest's `members` list names it, as opposed to the resolve
    /// reaching it through a path edge from a crate that is listed.
    listed: bool,
}


/// The workspace root: this crate sits at `services/smithy-model-embed`.
fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .canonicalize()
        .expect("the workspace root resolves from this crate's manifest directory")
}

/// The value of `key` in the table `table` of a manifest's TEXT, where it is a plain value on
/// one line (`name = "x"`, `version.workspace = true`). `None` when the table or the key is
/// absent, or the value runs over more than the line its key is on.
fn table_value(manifest: &str, table: &str, key: &str) -> Option<String> {
    let mut current = "";
    for line in manifest.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            current = trimmed;
            continue;
        }
        if current != table || trimmed.starts_with('#') {
            continue;
        }
        let Some((found, value)) = trimmed.split_once('=') else {
            continue;
        };
        if found.trim() == key {
            return Some(value.trim().trim_matches('"').to_string());
        }
    }
    None
}

/// The paths the root manifest's `[workspace] <key>` list names (`members`, `exclude`), in
/// the order it names them.
fn listed_paths(manifest: &str, key: &str) -> Vec<String> {
    let mut paths: Vec<String> = Vec::new();
    let mut listing = false;
    for line in manifest.lines() {
        let trimmed = line.trim();
        if !listing {
            listing = trimmed.starts_with(key) && trimmed.ends_with('[');
            continue;
        }
        if trimmed.starts_with(']') {
            break;
        }
        if let Some(path) = trimmed.strip_prefix('"').and_then(|rest| rest.split('"').next()) {
            paths.push(path.to_string());
        }
    }
    paths
}

/// Whether a section header names a dependency table: `[dependencies]`, `[dev-dependencies]`,
/// `[build-dependencies]`, `[workspace.dependencies]` and the platform-specific forms all end
/// in `dependencies`, and a sub-table adds `.<name>`. A `[[bin]]` or `[lib]` table also
/// carries a `path`, which names a source file rather than a crate, so only these count.
fn is_dependency_table(header: &str) -> bool {
    let path = header.trim_start_matches('[').trim_end_matches(']');
    let mut parts: Vec<&str> = path.split('.').collect();
    let last = parts.pop().unwrap_or_default();
    last.ends_with("dependencies")
        || parts
            .pop()
            .is_some_and(|previous| previous.ends_with("dependencies"))
}

/// The quoted value of `key` on one line of an inline table (`path = "../common"`), where the
/// key stands on its own: `serde_json_path = "0.7"` ends in the letters of a key name, so that
/// is a requirement, not a path.
fn inline_value(line: &str, key: &str) -> Option<String> {
    let needle = format!("{key} = \"");
    let mut from = 0;
    while let Some(found) = line[from..].find(&needle) {
        let at = from + found;
        let part_of_a_longer_key = line[..at]
            .chars()
            .next_back()
            .is_some_and(|character| character.is_ascii_alphanumeric() || "-_".contains(character));
        if !part_of_a_longer_key {
            let (value, _) = line[at + needle.len()..].split_once('"')?;
            return Some(value.to_string());
        }
        from = at + needle.len();
    }
    None
}

/// The crate directories the dependency tables of the manifest in `from` name with a `path`,
/// as paths relative to the workspace root: `{ path = "../common" }` declared in `services/x`
/// is `services/common`. `from` is empty for the root manifest, whose
/// `[workspace.dependencies]` states the path of every crate its members inherit.
fn path_edges(from: &str, manifest: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut in_dependencies = false;
    for line in manifest.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_dependencies = is_dependency_table(trimmed);
            continue;
        }
        if !in_dependencies || trimmed.starts_with('#') {
            continue;
        }
        let Some(target) = inline_value(trimmed, "path") else {
            continue;
        };
        if let Some(reached) = joined(from, &target) {
            found.push(reached);
        }
    }
    found
}

/// `target`, which the manifest in `from` states relative to its own directory, as a path
/// relative to the workspace root, with `.` and `..` segments resolved. `None` when it leads
/// out of the workspace, which the resolve of this workspace does not reach.
fn joined(from: &str, target: &str) -> Option<String> {
    let mut segments: Vec<&str> = from.split('/').filter(|part| !part.is_empty()).collect();
    for segment in target.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                segments.pop()?;
            }
            other => segments.push(other),
        }
    }
    (!segments.is_empty()).then(|| segments.join("/"))
}

/// The crate at `path`, read from its own manifest, or what is unreadable about it.
fn member_of(
    path: &str,
    manifest: &str,
    inherited_version: &str,
    listed: bool,
) -> Result<Member, String> {
    let Some(name) = table_value(manifest, "[package]", "name") else {
        return Err(format!(
            "case {path}: expected its manifest to state a [package] name, got none"
        ));
    };
    let (version, inherited) = match table_value(manifest, "[package]", "version") {
        // The two inheritance forms, `version.workspace = true` and `version = { workspace =
        // true }`, carry the root's version; anything else in an inline table is a form this
        // reader takes no version out of, and saying so beats reading the table as a version.
        Some(stated) if stated.starts_with('{') => {
            if stated.contains("workspace") && stated.contains("true") {
                (inherited_version.to_string(), true)
            } else {
                return Err(format!(
                    "case {path}: expected its manifest to state a version or inherit the \
                     workspace's, got version = {stated:?}"
                ));
            }
        }
        Some(stated) => (stated, false),
        None => match table_value(manifest, "[package]", "version.workspace").as_deref() {
            Some("true") => (inherited_version.to_string(), true),
            other => {
                return Err(format!(
                    "case {path}: expected its manifest to state a version or inherit the \
                     workspace's, got version.workspace = {other:?}"
                ));
            }
        },
    };
    Ok(Member {
        path: path.to_string(),
        name,
        version,
        inherited,
        listed,
    })
}

/// Every crate of this workspace, read from the manifests: each member the root lists, and
/// each crate a path edge from one of those (or from the root's own `[workspace.dependencies]`)
/// reaches, transitively — which is the set the resolve itself walks, so a crate the workspace
/// excludes and nothing depends on is outside it, as it is outside the lock.
///
/// A crate is reported as `listed` when the root's `members` list names it.
fn resolved_crates(root: &Path, manifest: &str, inherited: &str) -> (Vec<Member>, Vec<String>) {
    let listed = listed_paths(manifest, "members");
    let mut frontier: Vec<String> = listed.clone();
    frontier.extend(path_edges("", manifest));
    let mut seen: BTreeSet<String> = frontier.iter().cloned().collect();
    let mut members: Vec<Member> = Vec::new();
    let mut unreadable: Vec<String> = Vec::new();
    while let Some(path) = frontier.pop() {
        match fs::read_to_string(root.join(&path).join("Cargo.toml")) {
            Ok(text) => {
                for reached in path_edges(&path, &text) {
                    if seen.insert(reached.clone()) {
                        frontier.push(reached);
                    }
                }
                match member_of(&path, &text, inherited, listed.contains(&path)) {
                    Ok(member) => members.push(member),
                    Err(report) => unreadable.push(report),
                }
            }
            Err(error) => unreadable.push(format!(
                "case {path}: expected the crate this workspace resolves to have a manifest, \
                 got {error}"
            )),
        }
    }
    members.sort_by(|one, other| one.path.cmp(&other.path));
    unreadable.sort();
    (members, unreadable)
}

/// Every package the committed lock carries, by name, with what it holds for each copy.
fn locked_packages(lock: &str) -> BTreeMap<String, Vec<Locked>> {
    let mut packages: BTreeMap<String, Vec<Locked>> = BTreeMap::new();
    let mut name: Option<String> = None;
    let mut version: Option<String> = None;
    let mut sourced = false;
    let mut close = |name: &mut Option<String>, version: &mut Option<String>, sourced: &mut bool| {
        if let (Some(package), Some(pinned)) = (name.take(), version.take()) {
            packages.entry(package).or_default().push(Locked {
                version: pinned,
                sourced: *sourced,
            });
        }
        *name = None;
        *version = None;
        *sourced = false;
    };
    for line in lock.lines() {
        let trimmed = line.trim();
        if trimmed == "[[package]]" {
            close(&mut name, &mut version, &mut sourced);
            continue;
        }
        if let Some(value) = trimmed.strip_prefix("name = ") {
            name = Some(value.trim_matches('"').to_string());
        } else if let Some(value) = trimmed.strip_prefix("version = ") {
            version = Some(value.trim_matches('"').to_string());
        } else if trimmed.starts_with("source = ") {
            sourced = true;
        }
    }
    close(&mut name, &mut version, &mut sourced);
    packages
}

/// What is wrong with the locked entries of `members`, if anything: no entry at all, a second
/// copy, a version other than the one the manifest declares, or an entry resolved from a
/// registry instead of from this workspace.
fn uncovered_reports(members: &[Member], locked: &BTreeMap<String, Vec<Locked>>) -> Vec<String> {
    let mut reports: Vec<String> = Vec::new();
    for member in members {
        let (path, name, version) = (&member.path, &member.name, &member.version);
        let Some(copies) = locked.get(name) else {
            reports.push(format!(
                "case {path}: expected the lock to carry a package named {name:?} at {version}, \
                 got no package of that name"
            ));
            continue;
        };
        if copies.len() != 1 {
            reports.push(format!(
                "case {path}: expected ONE locked copy of {name:?}, got {copies:?}"
            ));
        }
        for copy in copies {
            if copy.version != *version {
                reports.push(format!(
                    "case {path}: expected {name:?} locked at {version}, the version its \
                     manifest declares, got {:?}",
                    copy.version
                ));
            }
            if copy.sourced {
                reports.push(format!(
                    "case {path}: expected {name:?} locked as a package of this workspace, got \
                     an entry naming a source"
                ));
            }
        }
    }
    reports.sort();
    reports.dedup();
    reports
}

/// The committed files, read once: every crate of this workspace, and the whole lock.
fn committed() -> (Vec<Member>, BTreeMap<String, Vec<Locked>>, Vec<String>) {
    let root = workspace_root();
    let manifest = fs::read_to_string(root.join("Cargo.toml"))
        .expect("read the root Cargo.toml of this workspace");
    let lock = fs::read_to_string(root.join("Cargo.lock")).expect("read the workspace Cargo.lock");
    let inherited = table_value(&manifest, "[workspace.package]", "version")
        .expect("the root manifest states the version its members inherit");
    let (members, unreadable) = resolved_crates(&root, &manifest, &inherited);
    (members, locked_packages(&lock), unreadable)
}

#[test]
fn every_workspace_member_is_locked_at_the_version_its_manifest_declares() {
    let (members, locked, unreadable) = committed();
    assert!(
        unreadable.is_empty(),
        "expected every crate of this workspace to have a readable manifest, got {} that does \
         not: {unreadable:#?}",
        unreadable.len()
    );
    // Not vacuous: the crates are the rows of this table, so there have to be some, and they
    // have to span the forms the rule generalises over — where the crate sits, whether the
    // root's list names it or a path edge reaches it, whether the lock knows it by its
    // directory's name, and which of the two forms its manifest states a version in.
    assert!(
        members.len() > 100,
        "expected the workspace to be composed of crates, read {}",
        members.len()
    );
    for (form, count) in [
        (
            "a version inherited from the root",
            members.iter().filter(|member| member.inherited).count(),
        ),
        (
            "a version its own manifest states",
            members.iter().filter(|member| !member.inherited).count(),
        ),
        (
            "a crate the root's members list names",
            members.iter().filter(|member| member.listed).count(),
        ),
        (
            "a crate a path edge reaches",
            members.iter().filter(|member| !member.listed).count(),
        ),
        (
            "a crate under services/",
            members
                .iter()
                .filter(|member| member.path.starts_with("services/"))
                .count(),
        ),
        (
            "a crate outside services/",
            members
                .iter()
                .filter(|member| !member.path.starts_with("services/"))
                .count(),
        ),
        (
            "a package name other than its directory's",
            members
                .iter()
                .filter(|member| !member.path.ends_with(&member.name))
                .count(),
        ),
    ] {
        assert!(
            count > 0,
            "case {form}: expected the member table to hold a row with it, got {count} of {}",
            members.len()
        );
    }

    let reports = uncovered_reports(&members, &locked);
    assert!(
        reports.is_empty(),
        "expected the committed lock to carry every workspace member, got {} that it does \
         not: {reports:#?}",
        reports.len()
    );
}

#[test]
fn the_reader_reports_a_member_the_lock_omits_locks_twice_or_locks_elsewhere() {
    // A root manifest listing two members, excluding a third, and naming a path dependency
    // of its own.
    let root = "\
[workspace]\nmembers = [\n    \"services/kept\",\n    \"vendor/renamed\",\n]\n\
exclude = [\n    \"tools/left-out\",\n]\nresolver = \"2\"\n\n\
[workspace.package]\nversion = \"0.1.0\"\n\n\
[workspace.dependencies]\nshared = { path = \"services/common\" }\n";
    assert_eq!(
        listed_paths(root, "members"),
        vec!["services/kept".to_string(), "vendor/renamed".to_string()],
        "expected both listed members to be read, got {:?}",
        listed_paths(root, "members")
    );
    assert_eq!(
        path_edges("", root),
        vec!["services/common".to_string()],
        "expected the root's own path dependency to be reached, and the excluded crate not to \
         be, got {:?}",
        path_edges("", root)
    );
    // A path edge is read relative to the manifest that states it, and only out of a
    // dependency table: a `[[bin]]` path names a source file, not a crate, and a key that
    // merely ENDS in `path` states a requirement.
    let member = "\
[package]\nname = \"kept\"\nversion.workspace = true\n\n\
[[bin]]\npath = \"src/main.rs\"\n\n\
[dependencies]\nshared = { path = \"../common\" }\n\
serde_json_path = \"0.7\"\n\
engine = { path = \"../../vendor/engine\", package = \"renamed-crate\" }\n";
    assert_eq!(
        path_edges("services/kept", member),
        vec!["services/common".to_string(), "vendor/engine".to_string()],
        "expected both dependency paths to resolve against the workspace root, and the binary \
         path to be skipped, got {:?}",
        path_edges("services/kept", member)
    );
    assert_eq!(
        table_value(root, "[workspace.package]", "version").as_deref(),
        Some("0.1.0"),
        "expected the inherited version to be read, got {:?}",
        table_value(root, "[workspace.package]", "version")
    );

    // The version forms a member manifest states, and the name the lock knows it by.
    let inherits = "[package]\nname = \"kept\"\nversion.workspace = true\n";
    let inherits_inline = "[package]\nname = \"kept\"\nversion = { workspace = true }\n";
    let states = "[package]\nname = \"renamed-crate\"\nversion = \"0.2.0\"\n";
    let kept =
        member_of("services/kept", inherits, "0.1.0", true).expect("the inherited form is read");
    let inline = member_of("services/kept", inherits_inline, "0.1.0", true)
        .expect("the inline inherited form is read");
    let renamed =
        member_of("vendor/renamed", states, "0.1.0", false).expect("the stated form is read");
    assert_eq!(
        (kept.version.as_str(), kept.inherited, kept.listed),
        ("0.1.0", true, true),
        "expected the inherited version to resolve to the root's, got {kept:?}"
    );
    assert_eq!(
        (inline.version.as_str(), inline.inherited),
        ("0.1.0", true),
        "expected the inline inheritance form to resolve to the root's version, got {inline:?}"
    );
    assert_eq!(
        (
            renamed.name.as_str(),
            renamed.version.as_str(),
            renamed.inherited
        ),
        ("renamed-crate", "0.2.0", false),
        "expected the manifest's own name and version, got {renamed:?}"
    );
    assert!(
        member_of(
            "services/nameless",
            "[package]\nversion = \"0.1.0\"\n",
            "0.1.0",
            true
        )
        .is_err(),
        "expected a manifest without a package name to be reported, got a member"
    );
    assert!(
        member_of(
            "services/odd",
            "[package]\nname = \"odd\"\nversion = { git = \"somewhere\" }\n",
            "0.1.0",
            true
        )
        .is_err(),
        "expected a version form the reader takes no version out of to be reported, got a member"
    );

    // One member locked as this workspace's, one missing, one locked at another version, one
    // locked twice, and one carrying a registry source.
    let lock = "\
[[package]]\nname = \"kept\"\nversion = \"0.1.0\"\n\n\
[[package]]\nname = \"moved\"\nversion = \"0.9.0\"\n\n\
[[package]]\nname = \"twice\"\nversion = \"0.1.0\"\n\n\
[[package]]\nname = \"twice\"\nversion = \"0.1.1\"\n\n\
[[package]]\nname = \"vendored\"\nversion = \"0.1.0\"\nsource = \"registry+https://example.invalid\"\n";
    let locked = locked_packages(lock);
    assert_eq!(
        locked.get("kept"),
        Some(&vec![Locked {
            version: "0.1.0".to_string(),
            sourced: false,
        }]),
        "expected the workspace's own entry to be read without a source, got {:?}",
        locked.get("kept")
    );

    let member = |path: &str, name: &str, version: &str| Member {
        path: path.to_string(),
        name: name.to_string(),
        version: version.to_string(),
        inherited: false,
        listed: true,
    };
    let reports = uncovered_reports(
        &[
            member("services/kept", "kept", "0.1.0"),
            member("services/absent", "absent", "0.1.0"),
            member("services/moved", "moved", "0.1.0"),
            member("services/twice", "twice", "0.1.0"),
            member("services/vendored", "vendored", "0.1.0"),
        ],
        &locked,
    );
    for (case, expected) in [
        ("services/kept", None),
        ("services/absent", Some("no package of that name")),
        ("services/moved", Some("the version its manifest declares")),
        ("services/twice", Some("expected ONE locked copy")),
        ("services/vendored", Some("an entry naming a source")),
    ] {
        let named: Vec<&String> = reports
            .iter()
            .filter(|report| report.starts_with(&format!("case {case}:")))
            .collect();
        match expected {
            None => assert!(
                named.is_empty(),
                "case {case}: expected the covered member to be reported not at all, got {named:#?}"
            ),
            Some(wording) => assert!(
                named.iter().any(|report| report.contains(wording)),
                "case {case}: expected a report saying {wording:?}, got {named:#?}"
            ),
        }
    }
}
