// SPDX-License-Identifier: CC0-1.0

//! ONE locked copy of every component this workspace PINS, each inside the release bound its
//! pin states, and every manifest requirement on it agreeing with that copy.
//!
//! RULE: **for every component this workspace pins a release of — the SQL engine its data
//! planes run caller SQL on, the Edwards25519 curve and signature crates its services compute
//! over, the JSON reader every service parses a caller's document with, and the Python guest's
//! arithmetic and parser — the committed `Cargo.lock` carries exactly ONE copy of each crate
//! that component is built out of, at a release inside the bound the pin states (a FLOOR where
//! the pin exists to take a fix, a CEILING where a later release cannot be built here); and
//! every committed manifest that declares one of those crates itself requires the release the
//! lock carries and refuses the release the pin exists to keep out. A pin only the lock states
//! is a pin a re-resolve can undo, so the two committed files are read as a pair.**
//!
//! The rows of the table below are the components, each bringing the crates it is built out of,
//! the bound each of their locked releases is held to, the release a requirement may not admit,
//! and the manifests that must be found declaring it — so no row can pass by reading no
//! requirement at all. The reports themselves come from the ONE reader of each rule in this
//! target (`crate::workspace_lockfile_covers_every_manifest`), whose behaviour the last two
//! checks here pin over synthetic locks and manifests, so the checks above are known to REPORT
//! the states they are there to catch rather than only to pass on the tree as it stands.
//!
//! This suite states for the whole set what five suites stated one component at a time —
//! `sql_engine_single_locked_copy`, `edwards25519_single_locked_copy`,
//! `json_reader_single_locked_copy`, `python_guest_arithmetic_single_locked_copy` and
//! `python_guest_parser_single_locked_copy` — each of which also re-tested the SHARED readers
//! with a synthetic table of its own. One table-driven suite keeps every component's bound and
//! every rule they held, pins the shared readers once, and leaves this target's compiled code
//! inside the link budget, which the suites of this crate share.
//!
//! It reads files only; it resolves nothing, starts no router and reaches no network.

use std::collections::{BTreeMap, BTreeSet};

use crate::workspace_lockfile_covers_every_manifest::{
    lock_and_resolved_manifests, locked_copy_reports, locked_packages, locked_release,
    pinned_requirement_reports, workspace_dependency_table, Declared, ReleaseBound,
};

/// One crate a pinned component is built out of: the name the lock knows it by, the label its
/// reports carry, and the bound its locked release is held to.
#[derive(Debug)]
struct PinnedCrate {
    case: &'static str,
    name: &'static str,
    bound: ReleaseBound,
}

/// Which manifests a component's requirements are read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    /// Every crate under `services/`: a component only the service crates declare.
    Services,
    /// Every manifest the workspace resolves from — the members the root manifest lists and
    /// every crate directory under `services/`, listed or not.
    Resolved,
}

/// What a component's requirement check must FIND, so it cannot pass vacuously.
#[derive(Debug, Clone, Copy)]
enum Declaring {
    /// At least this many manifests declare one of the component's crates.
    AtLeast(usize),
    /// Each of these manifests declares one of them.
    Manifests(&'static [&'static str]),
    /// No manifest declares the component at all — every crate here defers to the root
    /// `[workspace.dependencies]` table, which a fix may not edit, so the lock entry is the
    /// only place the release is pinned and there is no requirement to read.
    Nothing,
}

/// One component this workspace pins a release of.
#[derive(Debug)]
struct Component {
    case: &'static str,
    /// The crates the lock must carry one copy of, each with its own bound.
    crates: &'static [PinnedCrate],
    /// Where its requirements are read from.
    scope: Scope,
    /// The release a requirement may not admit: the one the pin exists to keep out of the
    /// build.
    refused: &'static str,
    /// What the requirement check must find.
    declaring: Declaring,
}

/// The SQL engine the data planes run caller SQL on. Floors: the binding release that first
/// carries SQLite 3.54.0, whose page cache cannot answer a query with bytes the database never
/// wrote, and the native library release it links; the refused release is the binding line the
/// advisory was reported against.
const SQL_ENGINE_CRATES: [PinnedCrate; 2] = [
    PinnedCrate {
        case: "the SQL engine binding",
        name: "rusqlite",
        bound: ReleaseBound::AtOrPast("0.41.0"),
    },
    PinnedCrate {
        case: "the native SQLite library it links",
        name: "libsqlite3-sys",
        bound: ReleaseBound::AtOrPast("0.39.0"),
    },
];

/// The Edwards25519 crates the services computing over that curve are built out of. Floors: the
/// curve release that fixes the incorrect scalar multiplication, and the lowest signature
/// release that resolves it; the refused release is the newest signature release of the line
/// that cannot.
const CURVE_CRATES: [PinnedCrate; 2] = [
    PinnedCrate {
        case: "the Edwards25519 curve implementation",
        name: "curve25519-dalek",
        bound: ReleaseBound::AtOrPast("5.1.0"),
    },
    PinnedCrate {
        case: "the signature crate above it",
        name: "ed25519-dalek",
        bound: ReleaseBound::AtOrPast("3.0.0"),
    },
];

/// The JSON reader every service parses a caller's document with. Floor: the first release
/// carrying both fixes to its borrowed-window handover.
const JSON_READER_CRATES: [PinnedCrate; 1] = [PinnedCrate {
    case: "the JSON reader every service parses a caller's document with",
    name: "serde_json",
    bound: ReleaseBound::AtOrPast("1.0.157"),
}];

/// The first release of the Python guest's arbitrary-precision arithmetic this project's
/// toolchain cannot compile: from here on its crates declare a `rust-version` ahead of the
/// rustc the platform builds with, which cargo refuses the whole workspace over.
const FIRST_UNSUPPORTED_ARITHMETIC: &str = "0.15.0";

/// The crates that arithmetic is made of, as the lock names them. Only the first is declared by
/// a manifest here — the others are pulled in by it and by the interpreter.
const ARITHMETIC_CRATES: [PinnedCrate; 4] = [
    PinnedCrate {
        case: "the guest's arbitrary-precision integers",
        name: "malachite-bigint",
        bound: ReleaseBound::Below(FIRST_UNSUPPORTED_ARITHMETIC),
    },
    PinnedCrate {
        case: "the arithmetic base it is built out of",
        name: "malachite-base",
        bound: ReleaseBound::Below(FIRST_UNSUPPORTED_ARITHMETIC),
    },
    PinnedCrate {
        case: "the natural-number crate beside it",
        name: "malachite-nz",
        bound: ReleaseBound::Below(FIRST_UNSUPPORTED_ARITHMETIC),
    },
    PinnedCrate {
        case: "the rationals crate the interpreter takes",
        name: "malachite-q",
        bound: ReleaseBound::Below(FIRST_UNSUPPORTED_ARITHMETIC),
    },
];

/// The first release of the parser the interpreter taken here cannot be compiled against: from
/// it on, the AST crates carry the renamed fields the bytecode compiler of that line uses by
/// their former names, which is a compile error in a crate no code here owns.
const FIRST_UNCOMPILABLE_PARSER: &str = "0.16.10";

/// The crates the Python guest's parser is made of, as the lock names them: RustPython's forks
/// of the AST, the parser over it, and the three support crates both are built out of.
const PARSER_CRATES: [PinnedCrate; 5] = [
    PinnedCrate {
        case: "the guest's Python AST",
        name: "rustpython-ruff_python_ast",
        bound: ReleaseBound::Below(FIRST_UNCOMPILABLE_PARSER),
    },
    PinnedCrate {
        case: "the parser over that AST",
        name: "rustpython-ruff_python_parser",
        bound: ReleaseBound::Below(FIRST_UNCOMPILABLE_PARSER),
    },
    PinnedCrate {
        case: "the trivia crate both are built out of",
        name: "rustpython-ruff_python_trivia",
        bound: ReleaseBound::Below(FIRST_UNCOMPILABLE_PARSER),
    },
    PinnedCrate {
        case: "the source-file crate both are built out of",
        name: "rustpython-ruff_source_file",
        bound: ReleaseBound::Below(FIRST_UNCOMPILABLE_PARSER),
    },
    PinnedCrate {
        case: "the text-size crate both are built out of",
        name: "rustpython-ruff_text_size",
        bound: ReleaseBound::Below(FIRST_UNCOMPILABLE_PARSER),
    },
];

/// The manifest that states which release of the guest's arithmetic this workspace takes: the
/// crate the execution substrate is contained in, which the services embedding it inherit from.
const SUBSTRATE_MANIFEST: &str = "services/python-guest-substrate/Cargo.toml";

/// Every manifest that states the release of the guest's parser this workspace takes: the
/// substrate, and the two services that embed an interpreter of their own.
const PARSER_MANIFESTS: [&str; 3] = [
    SUBSTRATE_MANIFEST,
    "services/service-com-amazonaws-lambda-awsgirapiservice/Cargo.toml",
    "services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/Cargo.toml",
];

/// The components, each with the crates it is built out of and the bound each is held to.
const COMPONENTS: [Component; 5] = [
    Component {
        case: "the SQL engine the data planes run caller SQL on",
        crates: &SQL_ENGINE_CRATES,
        scope: Scope::Services,
        refused: "0.37.0",
        // Athena, Amazon RDS, the RDS Data API and Redshift Data each run caller SQL on it.
        declaring: Declaring::AtLeast(4),
    },
    Component {
        case: "the Edwards25519 crates the services computing over that curve link",
        crates: &CURVE_CRATES,
        scope: Scope::Services,
        refused: "2.2.0",
        // Amazon EC2 reads an imported public key as a point, and AWS KMS produces and checks
        // the prehashed scheme.
        declaring: Declaring::AtLeast(2),
    },
    Component {
        case: "the JSON reader every service parses a caller's document with",
        crates: &JSON_READER_CRATES,
        scope: Scope::Resolved,
        refused: "1.0.156",
        declaring: Declaring::Nothing,
    },
    Component {
        case: "the Python guest's arbitrary-precision arithmetic",
        crates: &ARITHMETIC_CRATES,
        scope: Scope::Resolved,
        refused: FIRST_UNSUPPORTED_ARITHMETIC,
        declaring: Declaring::Manifests(&[SUBSTRATE_MANIFEST]),
    },
    Component {
        case: "the Python guest's parser",
        crates: &PARSER_CRATES,
        scope: Scope::Resolved,
        refused: FIRST_UNCOMPILABLE_PARSER,
        declaring: Declaring::Manifests(&PARSER_MANIFESTS),
    },
];

#[test]
fn the_lock_carries_one_copy_of_every_pinned_component_inside_its_bound() {
    let (locked, _, _) = lock_and_resolved_manifests();
    for component in &COMPONENTS {
        for pinned in component.crates {
            let reports = locked_copy_reports(&locked, pinned.case, pinned.name, pinned.bound);
            assert!(
                reports.is_empty(),
                "case {:?} / {:?}: expected exactly one locked copy of {:?} inside {:?}, got {} \
                 report(s): {reports:#?}",
                component.case,
                pinned.case,
                pinned.name,
                pinned.bound,
                reports.len()
            );
            // Not vacuous: the crate IS locked, and its locked release is what the bound is
            // read against.
            assert!(
                locked_release(&locked, pinned.name).is_some(),
                "case {:?} / {:?}: expected Cargo.lock to carry {:?}",
                component.case,
                pinned.case,
                pinned.name
            );
        }
    }
}

#[test]
fn every_manifest_declaring_a_pinned_component_requires_its_locked_release() {
    let (locked, root_manifest, resolved) = lock_and_resolved_manifests();
    let workspace_deps = workspace_dependency_table(&root_manifest);

    for component in &COMPONENTS {
        if matches!(component.declaring, Declaring::Nothing) {
            continue;
        }
        let mut declaring: BTreeSet<&str> = BTreeSet::new();
        let mut reports = Vec::new();
        for (manifest_path, text) in &resolved {
            if component.scope == Scope::Services && !manifest_path.starts_with("services/") {
                continue;
            }
            for pinned in component.crates {
                // Each crate paired with ITS OWN locked release, so a manifest requiring one of
                // the siblings is read against the release that sibling is locked at rather than
                // against another crate's. A crate the lock carries no copy of is reported by
                // the copy check above, which is the one reading of that state.
                let Some(version) = locked_release(&locked, pinned.name) else {
                    continue;
                };
                let (declared, manifest_reports) = pinned_requirement_reports(
                    manifest_path,
                    text,
                    &workspace_deps,
                    &[pinned.name],
                    &version,
                    component.refused,
                );
                if declared > 0 {
                    declaring.insert(manifest_path.as_str());
                }
                reports.extend(manifest_reports);
            }
        }
        assert!(
            reports.is_empty(),
            "case {:?}: expected every manifest declaring it to require the locked release and \
             refuse {}, got {} report(s): {reports:#?}",
            component.case,
            component.refused,
            reports.len()
        );
        match component.declaring {
            Declaring::AtLeast(least) => assert!(
                declaring.len() >= least,
                "case {:?}: expected at least {least} manifest(s) to declare it, got {} \
                 ({declaring:?})",
                component.case,
                declaring.len()
            ),
            Declaring::Manifests(expected) => {
                for manifest in expected {
                    assert!(
                        declaring.contains(manifest),
                        "case {:?}: expected {manifest} to state the release this workspace \
                         takes, got the declaring manifests {declaring:?}",
                        component.case
                    );
                }
            }
            Declaring::Nothing => {}
        }
    }
}

/// RULE: the same bounds, stated as the release comparison every check above makes, over
/// releases spanning each KIND of bound in both directions.
///
/// The rows are this tree's own bounds — a floor written in two components and one written in
/// three, and a ceiling — each met at the bound itself, one step past it in each of the three
/// components a release is written in, and one step short of it.
#[test]
fn the_release_comparison_spans_both_kinds_of_bound() {
    // (case, the bound, the release, whether a build here may link it)
    let cases: [(&str, ReleaseBound, &str, bool); 16] = [
        ("the floor itself", ReleaseBound::AtOrPast("0.41.0"), "0.41.0", true),
        ("one patch past a floor", ReleaseBound::AtOrPast("0.41.0"), "0.41.1", true),
        ("one minor past a floor", ReleaseBound::AtOrPast("0.41.0"), "0.42.0", true),
        ("one major past a floor", ReleaseBound::AtOrPast("0.41.0"), "1.0.0", true),
        ("one patch below a floor", ReleaseBound::AtOrPast("0.41.0"), "0.40.9", false),
        ("the line a floor replaced", ReleaseBound::AtOrPast("0.41.0"), "0.37.0", false),
        ("a floor in three components, met exactly", ReleaseBound::AtOrPast("1.0.157"), "1.0.157", true),
        ("one minor past that floor", ReleaseBound::AtOrPast("1.0.157"), "1.1.0", true),
        ("one patch below that floor", ReleaseBound::AtOrPast("1.0.157"), "1.0.156", false),
        ("a release older than that floor's line", ReleaseBound::AtOrPast("1.0.157"), "0.9.9", false),
        ("well below a ceiling", ReleaseBound::Below("0.15.0"), "0.12.0", true),
        ("the last release below a ceiling", ReleaseBound::Below("0.15.0"), "0.14.9", true),
        ("the ceiling itself", ReleaseBound::Below("0.15.0"), "0.15.0", false),
        ("one patch past a ceiling", ReleaseBound::Below("0.15.0"), "0.15.1", false),
        ("one minor past a ceiling", ReleaseBound::Below("0.15.0"), "0.16.0", false),
        ("one major past a ceiling", ReleaseBound::Below("0.15.0"), "1.0.0", false),
    ];
    for case in cases {
        let (name, bound, release, allowed) = case;
        assert_eq!(
            bound.admits(release),
            Some(allowed),
            "case {name:?}: expected release {release:?} against {bound:?} to be allowed = \
             {allowed}, got {:?}",
            bound.admits(release)
        );
    }
    // A release that is not written as numbers is reported unreadable rather than admitted, so
    // no check above can pass on one — for either kind of bound.
    for bound in [ReleaseBound::AtOrPast("0.41.0"), ReleaseBound::Below("0.15.0")] {
        assert_eq!(
            bound.admits("0.12.0-rc.1"),
            None,
            "case \"an unreadable release\": expected no comparison at all against {bound:?}, \
             got {:?}",
            bound.admits("0.12.0-rc.1")
        );
    }
}

/// RULE: the same copy rule, stated as the reader, over synthetic locks that each break it one
/// way, so the first check above is known to fail on a second copy and on a copy outside the
/// bound rather than only to pass on the tree as it stands.
///
/// The rows differ in how many copies the lock holds and on which side of the bound each one
/// sits, under both kinds of bound.
#[test]
fn a_second_or_out_of_bound_locked_copy_is_reported() {
    let floor = ReleaseBound::AtOrPast("0.41.0");
    let ceiling = ReleaseBound::Below("0.15.0");
    // (case, the bound, the crate, the `[[package]]` entries of a synthetic lock, how many
    // reports it owes)
    let cases: [(&str, ReleaseBound, &str, &str, usize); 9] = [
        (
            "one copy at the floor",
            floor,
            "rusqlite",
            "[[package]]\nname = \"rusqlite\"\nversion = \"0.41.1\"\n",
            0,
        ),
        (
            "two copies, both at or past the floor",
            floor,
            "rusqlite",
            "[[package]]\nname = \"rusqlite\"\nversion = \"0.41.1\"\n\
             [[package]]\nname = \"rusqlite\"\nversion = \"0.42.0\"\n",
            1,
        ),
        (
            // The state the rule exists to catch: another crate's requirement pulling the line
            // the pin replaced back in beside the pinned one.
            "two copies, one of them below the floor",
            floor,
            "rusqlite",
            "[[package]]\nname = \"rusqlite\"\nversion = \"0.41.1\"\n\
             [[package]]\nname = \"rusqlite\"\nversion = \"0.37.0\"\n",
            2,
        ),
        (
            "one copy below the floor",
            floor,
            "rusqlite",
            "[[package]]\nname = \"rusqlite\"\nversion = \"0.37.0\"\n",
            1,
        ),
        (
            "no copy at all",
            floor,
            "rusqlite",
            "[[package]]\nname = \"serde\"\nversion = \"1.0.0\"\n",
            1,
        ),
        (
            "one copy below the ceiling",
            ceiling,
            "malachite-bigint",
            "[[package]]\nname = \"malachite-bigint\"\nversion = \"0.12.0\"\n",
            0,
        ),
        (
            "one copy at the ceiling",
            ceiling,
            "malachite-bigint",
            "[[package]]\nname = \"malachite-bigint\"\nversion = \"0.15.0\"\n",
            1,
        ),
        (
            "two copies, one of them at the ceiling",
            ceiling,
            "malachite-bigint",
            "[[package]]\nname = \"malachite-bigint\"\nversion = \"0.12.0\"\n\
             [[package]]\nname = \"malachite-bigint\"\nversion = \"0.15.0\"\n",
            2,
        ),
        (
            "one copy written in a form no release comparison can read",
            ceiling,
            "malachite-bigint",
            "[[package]]\nname = \"malachite-bigint\"\nversion = \"0.12.0-rc.1\"\n",
            1,
        ),
    ];
    for case in cases {
        let (name, bound, crate_name, lock, expected) = case;
        let reports = locked_copy_reports(&locked_packages(lock), name, crate_name, bound);
        assert_eq!(
            reports.len(),
            expected,
            "case {name:?}: expected {expected} report(s), got {reports:#?}"
        );
    }
}

/// RULE: the same requirement rule, stated as the reader, over synthetic manifests, so the
/// second check above is known to fail on a requirement that admits the release a pin keeps out.
///
/// The rows span the declaration forms this tree uses: a bare requirement, an inline table with
/// features, one spread over several lines, the same crate in two tables, an exact pin, the
/// refused line in a dependency and in a dev-dependency, the crate under another key, a wide
/// range, a crate that is not the pinned one, and a declaration deferred to a root table that
/// does not declare it — which resolves to nothing to read here.
#[test]
fn a_manifest_requirement_admitting_the_refused_release_is_reported() {
    const PINNED: &str = "rusqlite";
    const LOCKED: &str = "0.41.1";
    const REFUSED: &str = "0.37.0";
    // (case, the manifest, how many requirements it declares, how many reports it owes)
    let cases: [(&str, &str, usize, usize); 11] = [
        ("a bare requirement at the pin", "[dependencies]\nrusqlite = \"0.41\"\n", 1, 0),
        (
            "an inline table with features",
            "[dependencies]\nrusqlite = { version = \"0.41\", features = [\"bundled\"] }\n",
            1,
            0,
        ),
        (
            "a requirement spread over several lines",
            "[dependencies]\nrusqlite = { version = \"0.41\", features = [\n  \"bundled\",\n] }\n",
            1,
            0,
        ),
        (
            "the same crate in two tables",
            "[dependencies]\nrusqlite = \"0.41\"\n\n[dev-dependencies]\nrusqlite = \"0.41\"\n",
            2,
            0,
        ),
        ("an exact pin on the locked release", "[dependencies]\nrusqlite = \"=0.41.1\"\n", 1, 0),
        ("the line the pin replaced", "[dependencies]\nrusqlite = \"0.37\"\n", 1, 2),
        (
            "a dev-dependency on the line the pin replaced",
            "[dev-dependencies]\nrusqlite = { version = \"0.37\", features = [\"bundled\"] }\n",
            1,
            2,
        ),
        (
            "the crate under another key",
            "[dependencies]\nsql = { version = \"0.37\", package = \"rusqlite\" }\n",
            1,
            2,
        ),
        (
            "a wide range that admits the refused line",
            "[dependencies]\nrusqlite = { version = \">=0.37, <0.42\" }\n",
            1,
            1,
        ),
        ("a crate that is not the pinned one", "[dependencies]\nsqlparser = \"0.59\"\n", 0, 0),
        (
            // A declaration deferred to a root `[workspace.dependencies]` table that does not
            // declare it resolves to nothing to read here, so it is counted as no requirement
            // rather than reported as one without a version: the unresolvable state is
            // `every_dependency_a_workspace_manifest_declares_is_locked`'s to report.
            "deferred to a root table that does not declare it",
            "[dependencies]\nrusqlite = { workspace = true }\n",
            0,
            0,
        ),
    ];
    let empty: BTreeMap<String, Declared> = BTreeMap::new();
    for case in cases {
        let (name, manifest, declared, expected) = case;
        let (counted, reports) =
            pinned_requirement_reports(name, manifest, &empty, &[PINNED], LOCKED, REFUSED);
        assert_eq!(
            counted, declared,
            "case {name:?}: expected {declared} requirement(s) on the pinned crate, got {counted}"
        );
        assert_eq!(
            reports.len(),
            expected,
            "case {name:?}: expected {expected} report(s), got {reports:#?}"
        );
    }
}
