// SPDX-License-Identifier: CC0-1.0

//! How this workspace's integration-test suites are DECLARED, and which crates are assembled
//! into it at all — read over the committed files, from a crate whose own test target links
//! that crate alone.
//!
//! Four rules, all of them about files rather than about what any emulator answers:
//!
//! * every crate that holds suites carries one of the two roots that compile them — a
//!   `tests/all.rs` list or a `tests/all/main.rs` `automod` root;
//! * a crate that keeps a LIST declares each suite exactly once, through a `#[path]`
//!   attribute naming a file that exists (a repeated `mod` is the one mistake that cannot
//!   report itself: it makes that crate's own `all` target fail to compile, so no suite in it
//!   ever runs);
//! * every suite file beside such a list is named by it, because a file no root declares is
//!   compiled nowhere and nothing else reports that its tests never ran;
//! * the router's own target keeps its `automod` root and no list beside it, and every service
//!   crate rooted on disk is a member of the workspace — a directory the root manifest does
//!   not list is built by nothing, so that service answers no request and no test of it runs.
//!
//! These were read in `core/router/tests/all/` — the one target that links every service crate
//! — because the rules are about every crate at once. They need no service mounted and no
//! router started, so they are read here instead: the same committed files, out of a test
//! binary that links one crate, keeping that target's compiled code inside the link budget.
//!
//! It reads files only; it starts no router and reaches no network.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// The workspace root: this crate's manifest directory (`services/smithy-model-embed`) sits
/// two levels below it.
fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("this crate lives two levels below the workspace root")
        .to_path_buf()
}

/// The router crate's `tests` directory, which holds the `all/` suites of the one target that
/// links every service crate.
fn router_tests_dir() -> PathBuf {
    workspace_root().join("core").join("router").join("tests")
}

/// Every crate in the workspace whose `tests/all/` directory holds suites, whether it declares
/// them with a `tests/all.rs` list or with an `automod` root: every crate under `services/`
/// and the router.
fn test_directories() -> Vec<PathBuf> {
    let services = workspace_root().join("services");
    let entries = fs::read_dir(&services)
        .unwrap_or_else(|error| panic!("read {}: {error}", services.display()));
    let mut directories = Vec::new();
    let router = router_tests_dir();
    if router.join("all").is_dir() {
        directories.push(router);
    }
    for entry in entries {
        let entry =
            entry.unwrap_or_else(|error| panic!("read an entry of {}: {error}", services.display()));
        let candidate = entry.path().join("tests");
        if candidate.join("all").is_dir() {
            directories.push(candidate);
        }
    }
    directories.sort();
    directories
}

/// Every integration-test declaration LIST in the workspace: one `tests/all.rs` per crate that
/// has one.
///
/// A crate whose target declares its suites with `automod` keeps no hand-maintained root, so a
/// rule about a root's contents has nothing to read there.
fn declaration_roots() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = test_directories()
        .into_iter()
        .map(|tests| tests.join("all.rs"))
        .filter(|root| root.is_file())
        .collect();
    roots.sort();
    roots
}

/// One `#[path = "..."]` / `mod <name>;` pair as a `tests/all.rs` spells it, with the line the
/// `mod` sits on so a report can point at it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Declaration {
    name: String,
    path: Option<String>,
    line: usize,
}

/// The module name `line` declares, read the way the compiler reads it: a `mod <name>;` item in
/// column one, whatever visibility precedes it and whatever line comment trails it. Every one
/// of those spellings introduces `<name>` into the root's single namespace, so a reader blind
/// to one of them misses the collision that spelling makes.
///
/// A `mod` that does not start in column one is nested inside an item and belongs to another
/// namespace; a line whose code is empty — a commented-out declaration — declares nothing.
fn declaration_name(line: &str) -> Option<&str> {
    if line.starts_with(char::is_whitespace) {
        return None;
    }
    let code = line.split("//").next().unwrap_or(line).trim_end();
    let item = match code.strip_prefix("pub") {
        None => code,
        // `pub` is a token, so only a space or a `(scope)` may follow it: a run-together
        // `pubmod x;`, which the compiler rejects, declares nothing here either.
        Some(rest) => match rest.strip_prefix('(') {
            None => rest.strip_prefix(' ')?.trim_start(),
            Some(scoped) => scoped.split_once(')')?.1.trim_start(),
        },
    };
    let name = item.strip_prefix("mod ")?.trim().strip_suffix(';')?.trim();
    (!name.is_empty() && !name.contains(char::is_whitespace)).then_some(name)
}

/// Every module `source` declares at its top level, in file order, each carrying the `#[path]`
/// attribute that precedes it.
fn declarations(source: &str) -> Vec<Declaration> {
    let mut declared = Vec::new();
    let mut pending: Option<String> = None;
    for (index, line) in source.lines().enumerate() {
        if let Some(attribute) = line.strip_prefix("#[path = \"") {
            pending = attribute.strip_suffix("\"]").map(str::to_string);
            continue;
        }
        let Some(name) = declaration_name(line) else {
            if !line.trim_start().starts_with("//") {
                pending = None;
            }
            continue;
        };
        declared.push(Declaration {
            name: name.to_string(),
            path: pending.take(),
            line: index + 1,
        });
    }
    declared
}

/// One report per module name, and per `#[path]` target, that `declared` carries more than
/// once: either is a suite declared twice, and the first of them does not compile.
fn repeated_declarations(declared: &[Declaration]) -> Vec<String> {
    let mut by_name: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    let mut by_path: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for declaration in declared {
        by_name
            .entry(&declaration.name)
            .or_default()
            .push(declaration.line);
        if let Some(path) = &declaration.path {
            by_path.entry(path).or_default().push(declaration.line);
        }
    }
    let mut reports = Vec::new();
    for (name, lines) in by_name {
        if lines.len() > 1 {
            reports.push(format!(
                "case module {name:?}: expected exactly 1 declaration, got {} on lines {lines:?}",
                lines.len()
            ));
        }
    }
    for (path, lines) in by_path {
        if lines.len() > 1 {
            reports.push(format!(
                "case path {path:?}: expected exactly 1 declaration, got {} on lines {lines:?}",
                lines.len()
            ));
        }
    }
    reports
}

/// One report per declaration that does not carry a `#[path]` naming `all/<name>.rs`, or whose
/// named file is absent from `tests`.
fn unreachable_declarations(tests: &Path, declared: &[Declaration]) -> Vec<String> {
    let mut reports = Vec::new();
    for declaration in declared {
        let name = &declaration.name;
        let line = declaration.line;
        let expected = format!("all/{name}.rs");
        match &declaration.path {
            None => reports.push(format!(
                "case module {name:?} (line {line}): expected a `#[path = {expected:?}]` \
                 attribute above it, got none"
            )),
            Some(path) if *path != expected => reports.push(format!(
                "case module {name:?} (line {line}): expected the path {expected:?}, got {path:?}"
            )),
            Some(path) if !tests.join(path).is_file() => reports.push(format!(
                "case module {name:?} (line {line}): expected the suite file {path:?} to exist \
                 under tests/, got no such file"
            )),
            Some(_) => {}
        }
    }
    reports
}

/// Every suite file the declaration root `declaration_root` points a module at, as a path under
/// that crate's `tests/` directory.
///
/// A declaration whose file is absent is skipped here instead of panicking: that case is what
/// [`every_crate_in_the_workspace_declares_each_suite_once`] reports.
fn declared_suite_files(declaration_root: &Path) -> Vec<PathBuf> {
    let source = fs::read_to_string(declaration_root)
        .unwrap_or_else(|error| panic!("read {}: {error}", declaration_root.display()));
    let tests = declaration_root
        .parent()
        .expect("a tests/all.rs has a tests/ parent");
    declarations(&source)
        .into_iter()
        .filter_map(|declaration| declaration.path)
        .map(|path| tests.join(path))
        .filter(|path| path.is_file())
        .collect()
}

/// Every `.rs` file directly under the `all/` directory beside the declaration root `root`,
/// which are the files that root has to declare.
///
/// A file in a SUBDIRECTORY of `all/` is declared by the suite that owns it (the layout's own
/// escape hatch for a suite's child modules), not by the root, so only the top level is read.
fn suite_files_beside(root: &Path) -> Vec<PathBuf> {
    let directory = root
        .parent()
        .expect("a tests/all.rs has a tests/ parent")
        .join("all");
    let Ok(entries) = fs::read_dir(&directory) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && path.extension().is_some_and(|kind| kind == "rs"))
        .collect();
    files.sort();
    files
}

#[test]
fn every_crate_holding_suites_has_one_of_the_two_roots_that_compile_them() {
    // A suite under `tests/all/` is compiled only by a root that declares it: a `tests/all.rs`
    // holding a `#[path]`/`mod` list, or a `tests/all/main.rs` whose `automod` declares one
    // module per file beside it. A crate with neither compiles none of its suites, so none of
    // them ever runs.
    let root = workspace_root();
    let directories = test_directories();
    assert!(
        directories.len() > 100,
        "expected one tests/ directory holding suites per service crate under {}, read {} of them",
        root.display(),
        directories.len()
    );

    let mut reports = Vec::new();
    for tests in &directories {
        let case = tests
            .strip_prefix(&root)
            .unwrap_or(tests)
            .display()
            .to_string();
        let list = tests.join("all.rs");
        let automod = tests.join("all").join("main.rs");
        if !list.is_file() && !automod.is_file() {
            reports.push(format!(
                "case {case}: expected either an all.rs declaration list or an all/main.rs \
                 automod root, got neither"
            ));
        }
    }
    assert!(
        reports.is_empty(),
        "expected each of the {} crates holding suites to carry a root that compiles them, got {} \
         that carry none: {reports:#?}",
        directories.len(),
        reports.len()
    );
}

#[test]
fn every_crate_in_the_workspace_declares_each_suite_once() {
    let root = workspace_root();
    let roots = declaration_roots();
    assert!(
        roots.len() > 100,
        "expected one tests/all.rs per service crate under {}, read {} of them",
        root.display(),
        roots.len()
    );

    let mut reports = Vec::new();
    for declaration_root in &roots {
        let crate_root = declaration_root
            .strip_prefix(&root)
            .unwrap_or(declaration_root)
            .display()
            .to_string();
        let source = fs::read_to_string(declaration_root)
            .unwrap_or_else(|error| panic!("read {}: {error}", declaration_root.display()));
        let declared = declarations(&source);
        let tests = declaration_root
            .parent()
            .expect("a tests/all.rs has a tests/ parent");
        if declared.is_empty() {
            reports.push(format!(
                "case {crate_root}: expected at least one declared suite, got none"
            ));
            continue;
        }
        for report in repeated_declarations(&declared)
            .into_iter()
            .chain(unreachable_declarations(tests, &declared))
        {
            reports.push(format!("case {crate_root}: {report}"));
        }
    }

    assert!(
        reports.is_empty(),
        "expected each of the {} declaration roots to declare every suite once and to name a file \
         that exists, got {} report(s): {reports:#?}",
        roots.len(),
        reports.len()
    );
}

#[test]
fn every_suite_file_beside_a_declaration_root_is_declared_by_it() {
    let root = workspace_root();
    let roots = declaration_roots();
    assert!(
        roots.len() > 100,
        "expected one declaration root per service crate under {}, read {} of them",
        root.display(),
        roots.len()
    );

    let mut reports = Vec::new();
    for declaration_root in &roots {
        let declared: BTreeSet<PathBuf> = declared_suite_files(declaration_root)
            .into_iter()
            .collect();
        for file in suite_files_beside(declaration_root) {
            if declared.contains(&file) {
                continue;
            }
            let case = file
                .strip_prefix(&root)
                .unwrap_or(&file)
                .display()
                .to_string();
            reports.push(format!(
                "case {case}: expected the declaration root {} to declare this suite file, got no \
                 declaration naming it, so its tests are compiled nowhere",
                declaration_root
                    .strip_prefix(&root)
                    .unwrap_or(declaration_root)
                    .display()
            ));
        }
    }

    assert!(
        reports.is_empty(),
        "expected every suite file beside the {} declaration roots to be declared, got {} that are \
         not: {reports:#?}",
        roots.len(),
        reports.len()
    );
}

/// What the router's root has to invoke for the directory beside it to be declared.
const AUTOMOD_INVOCATION: &str = "automod::dir!(\"tests/all\")";

#[test]
fn the_router_test_target_is_rooted_at_its_automod_root() {
    // `tests/all/main.rs` holds `automod::dir!("tests/all")`, which declares one module per
    // `.rs` file in that directory: a suite is a new file and needs no declaration. A
    // `tests/all.rs` beside it would be a SECOND target named `all`, which cargo rejects, and
    // the suites it listed would be compiled twice or not at all.
    let tests = router_tests_dir();
    let root = tests.join("all").join("main.rs");
    let source = fs::read_to_string(&root)
        .unwrap_or_else(|error| panic!("read {}: {error}", root.display()));
    assert!(
        source.contains(AUTOMOD_INVOCATION),
        "expected {} to declare that target's suites with {AUTOMOD_INVOCATION}, got:\n{source}",
        root.display()
    );
    let list = tests.join("all.rs");
    assert!(
        !list.is_file(),
        "expected no {}: a second root named `all` is a second target, and the suites it listed \
         would not be the ones automod compiles",
        list.display()
    );
}

/// The member paths the root manifest lists, as they are written in it.
///
/// The list is read line by line rather than parsed: a member line is a quoted path, and the
/// `[workspace]` table's `members` array is the only array of quoted `services/...` paths the
/// manifest holds.
fn declared_members(manifest: &str) -> BTreeSet<String> {
    manifest
        .lines()
        .map(str::trim)
        .filter_map(|line| line.strip_prefix('"'))
        .filter_map(|line| line.split('"').next())
        .filter(|path| path.starts_with("services/"))
        .map(str::to_string)
        .collect()
}

/// Every directory under `services/` that holds a SERVICE crate: one named `service-<name>`,
/// which is the layout every generated service follows.
///
/// The shared crates that live beside them (this one, `common` and the guest substrates) are
/// reached as PATH DEPENDENCIES of the members that use them rather than as members of their
/// own, so a rule about the members list has nothing to say about those.
fn crates_on_disk() -> BTreeSet<String> {
    let services = workspace_root().join("services");
    let entries = fs::read_dir(&services)
        .unwrap_or_else(|error| panic!("read {}: {error}", services.display()));
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.join("Cargo.toml").is_file())
        .filter_map(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .filter(|name| name.starts_with("service-"))
                .map(|name| format!("services/{name}"))
        })
        .collect()
}

#[test]
fn every_service_crate_under_services_is_a_workspace_member() {
    let root = workspace_root();
    let manifest_path = root.join("Cargo.toml");
    let manifest = fs::read_to_string(&manifest_path)
        .unwrap_or_else(|error| panic!("read {}: {error}", manifest_path.display()));
    let declared = declared_members(&manifest);
    let on_disk = crates_on_disk();
    assert!(
        on_disk.len() > 100,
        "expected one crate directory per service under {}, read {} of them",
        root.join("services").display(),
        on_disk.len()
    );

    let unassembled: Vec<&String> = on_disk.difference(&declared).collect();
    assert!(
        unassembled.is_empty(),
        "expected every service crate under services/ to be a member of the workspace, got {} that \
         the root manifest does not list — nothing builds them, so nothing they serve is reachable \
         and no test of them runs: {unassembled:#?}",
        unassembled.len()
    );

    let absent: Vec<&String> = declared
        .difference(&on_disk)
        .filter(|member| member.starts_with("services/service-"))
        .collect();
    assert!(
        absent.is_empty(),
        "expected every service member the root manifest lists to be a crate on disk, got {} that \
         are not: {absent:#?}",
        absent.len()
    );
}
