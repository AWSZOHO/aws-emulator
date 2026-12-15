// SPDX-License-Identifier: CC0-1.0

//! What a CycloneDX `components[]` entry must STATE to be a component of the
//! report is one rule, and it decides an entry the same way wherever in the
//! document the entry was submitted.
//!
//! An entry is read as a component by being an object, by carrying only what
//! CycloneDX allows at each member it names, and by stating both members
//! CycloneDX 1.5 makes required on a component — a classification of the
//! specification's enumeration and a name. The handler reaches that rule from
//! two walks: the document's own component tree, which the scan re-identifies,
//! and a `components[]` subtree the report keeps verbatim (today, the children
//! of a deprecated 1.4 `metadata.tools[]` entry). This suite drives the rule
//! through an operation from BOTH walks, so the two answer one entry alike:
//! the same HTTP status, the same `ValidationException` and the same sentence
//! naming the same member, including which member is named when an entry
//! breaks the rule at more than one of them.
//!
//! The rows differ along which requirement the entry breaks (a member absent,
//! stated as `null`, stated empty, carrying another JSON type, naming a value
//! outside the specification's enumeration, the entry not an object at all),
//! along how deep in the tree the entry sits, and — on the accepted side —
//! along the classification stated and the children carried, so a row is one
//! instance of the rule rather than the rule itself.
//!
//! The classifications named below are CycloneDX 1.5's `classification`
//! enumeration, the same values `src/ops/scan_sbom.rs` reads a submitted `type`
//! against.
//!
//! Shares the HTTP helpers of `scan_sbom.rs`, the refusal wording of
//! `scan_sbom_refusals.rs` and the deprecated tool-array document of
//! `scan_sbom_tool_entry_members.rs` through the `super` path the test crate
//! root gives them.

use super::scan_sbom::{bom, emulator, post_scan};
use super::scan_sbom_refusals::invalid_value;
use super::scan_sbom_tool_entry_members::document_with_tool_entries;
use serde_json::{json, Value};

/// The name of the walk a document submits `entry` to, for the assertion
/// messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Site {
    /// The document's own component tree, which the scan re-identifies.
    ComponentTree,
    /// The same tree, one assembly level down.
    NestedComponentTree,
    /// A subtree the report carries over verbatim: the children of a
    /// deprecated 1.4 `metadata.tools[]` entry.
    CarriedOverSubtree,
    /// That same carried-over subtree, one assembly level down.
    NestedCarriedOverSubtree,
}

/// Every site a plain `components[]` entry is read at.
const SITES: &[Site] = &[
    Site::ComponentTree,
    Site::NestedComponentTree,
    Site::CarriedOverSubtree,
    Site::NestedCarriedOverSubtree,
];

/// A well-formed assembly component carrying `children`.
fn assembly(children: Vec<Value>) -> Value {
    json!({ "type": "application", "name": "plugin-host", "components": children })
}

/// A valid CycloneDX 1.5 document that submits `entry` as a `components[]`
/// entry at `site`.
fn document_submitting(site: Site, entry: Value) -> Value {
    match site {
        Site::ComponentTree => bom(vec![entry]),
        Site::NestedComponentTree => bom(vec![assembly(vec![entry])]),
        Site::CarriedOverSubtree => document_with_tool_entries(vec![json!({
            "name": "legacy-generator",
            "components": [entry],
        })]),
        Site::NestedCarriedOverSubtree => document_with_tool_entries(vec![json!({
            "name": "legacy-generator",
            "components": [assembly(vec![entry])],
        })]),
    }
}

/// One refused row: the entry submitted as a component, and the member the
/// refusal clause must name.
#[derive(Debug)]
struct RefusedCase {
    what: &'static str,
    entry: Value,
    member: &'static str,
}

fn refused_cases() -> Vec<RefusedCase> {
    vec![
        // A classification must be STATED: the scan has none to state on an
        // ordinary component's behalf.
        RefusedCase {
            what: "an entry naming no classification",
            entry: json!({ "name": "left-pad", "version": "1.0.0" }),
            member: "type",
        },
        RefusedCase {
            what: "an entry whose classification states no value",
            entry: json!({ "type": Value::Null, "name": "left-pad" }),
            member: "type",
        },
        RefusedCase {
            what: "an entry whose classification is empty",
            entry: json!({ "type": "", "name": "left-pad" }),
            member: "type",
        },
        RefusedCase {
            what: "an entry naming a classification the specification does not state",
            entry: json!({ "type": "plugin", "name": "left-pad" }),
            member: "type",
        },
        RefusedCase {
            what: "an entry whose classification is a number",
            entry: json!({ "type": 3, "name": "left-pad" }),
            member: "type",
        },
        RefusedCase {
            what: "an entry whose classification is an array",
            entry: json!({ "type": ["library"], "name": "left-pad" }),
            member: "type",
        },
        // A name must be STATED too, and an empty one states none.
        RefusedCase {
            what: "an entry naming no name",
            entry: json!({ "type": "library", "version": "1.0.0" }),
            member: "name",
        },
        RefusedCase {
            what: "an entry whose name states no value",
            entry: json!({ "type": "library", "name": Value::Null }),
            member: "name",
        },
        RefusedCase {
            what: "an entry whose name is empty",
            entry: json!({ "type": "library", "name": "" }),
            member: "name",
        },
        RefusedCase {
            what: "an entry whose name is a number",
            entry: json!({ "type": "library", "name": 7 }),
            member: "name",
        },
        RefusedCase {
            what: "an entry whose name is an object",
            entry: json!({ "type": "library", "name": { "value": "left-pad" } }),
            member: "name",
        },
        // The members the component form types, read before the requiredness
        // pair at every site.
        RefusedCase {
            what: "an entry whose publisher is a number",
            entry: json!({ "type": "library", "name": "left-pad", "publisher": 7 }),
            member: "publisher",
        },
        RefusedCase {
            what: "an entry whose hashes is a string",
            entry: json!({ "type": "library", "name": "left-pad", "hashes": "none" }),
            member: "hashes",
        },
        RefusedCase {
            what: "an entry whose purl breaks the package-URL grammar",
            entry: json!({ "type": "library", "name": "left-pad", "purl": "npm/left-pad@1.0.0" }),
            member: "purl",
        },
        // An entry that is not an object is no component at all, and is refused
        // for the member it was listed under.
        RefusedCase {
            what: "an entry sent as a string",
            entry: json!("left-pad"),
            member: "components",
        },
        RefusedCase {
            what: "an entry sent as a number",
            entry: json!(7),
            member: "components",
        },
        RefusedCase {
            what: "an entry sent as an array",
            entry: json!([{ "type": "library", "name": "left-pad" }]),
            member: "components",
        },
        RefusedCase {
            what: "an entry stating no value at all",
            entry: Value::Null,
            member: "components",
        },
        // An entry breaking BOTH requirements is refused for the one the rule
        // reads first, so the order the per-entry checks fire in is the same at
        // every site rather than per walk.
        RefusedCase {
            what: "an entry naming neither a classification nor a name",
            entry: json!({ "version": "1.0.0" }),
            member: "type",
        },
        RefusedCase {
            what: "an empty entry",
            entry: json!({}),
            member: "type",
        },
    ]
}

/// Every site reads an entry by the one rule: the same status, the same error
/// code and the same sentence naming the same member.
#[tokio::test]
async fn an_entry_breaking_the_component_rule_is_refused_the_same_way_at_every_site() {
    let (_engine, router) = emulator();
    for case in refused_cases() {
        for site in SITES {
            let request = json!({
                "sbom": document_submitting(*site, case.entry.clone()),
                "outputFormat": "CYCLONE_DX_1_5",
            });
            let (status, response) = post_scan(&router, &request).await;
            assert_eq!(
                status, 400,
                "case {:?} at {site:?}: expected HTTP 400, got {status}: {response}",
                case.what
            );
            assert_eq!(
                response["__type"].as_str(),
                Some("ValidationException"),
                "case {:?} at {site:?}: expected the ValidationException error code, \
                 got {response}",
                case.what
            );
            let expected = invalid_value(case.member);
            assert_eq!(
                response["message"].as_str(),
                Some(expected.as_str()),
                "case {:?} at {site:?}: expected message {expected:?}, got {response}",
                case.what
            );
            assert!(
                response.get("sbom").is_none(),
                "case {:?} at {site:?}: a refused call carries no report, got {response}",
                case.what
            );
        }
    }
}

/// One accepted row: an entry that states everything a component must.
#[derive(Debug)]
struct AcceptedCase {
    what: &'static str,
    entry: Value,
}

fn accepted_cases() -> Vec<AcceptedCase> {
    vec![
        AcceptedCase {
            what: "an entry stating the classification and name alone",
            entry: json!({ "type": "library", "name": "left-pad" }),
        },
        AcceptedCase {
            // A classification the suites' other rows do not use, read off the
            // same enumeration.
            what: "an entry classified as a machine-learning model",
            entry: json!({ "type": "machine-learning-model", "name": "ranker", "version": "3.2" }),
        },
        AcceptedCase {
            what: "an entry classified as an operating system",
            entry: json!({ "type": "operating-system", "name": "alpine", "version": "3.19" }),
        },
        AcceptedCase {
            what: "an entry carrying a coordinate and a publisher",
            entry: json!({
                "type": "framework",
                "name": "django",
                "version": "4.2.1",
                "publisher": "Django Software Foundation",
                "purl": "pkg:pypi/django@4.2.1",
            }),
        },
        AcceptedCase {
            what: "an entry carrying children of its own",
            entry: json!({
                "type": "container",
                "name": "api-image",
                "components": [
                    { "type": "file", "name": "entrypoint.sh" },
                    {
                        "type": "application",
                        "name": "api",
                        "components": [ { "type": "library", "name": "left-pad" } ],
                    },
                ],
            }),
        },
    ]
}

/// An entry that states what a component must is ACCEPTED at every site, and
/// reaches the report there: the shared rule refuses nothing it should not.
#[tokio::test]
async fn an_entry_stating_what_a_component_must_is_accepted_at_every_site() {
    let (_engine, router) = emulator();
    for case in accepted_cases() {
        for site in SITES {
            let request = json!({
                "sbom": document_submitting(*site, case.entry.clone()),
                "outputFormat": "CYCLONE_DX_1_5",
            });
            let (status, response) = post_scan(&router, &request).await;
            assert_eq!(
                status, 200,
                "case {:?} at {site:?}: expected HTTP 200, got {status}: {response}",
                case.what
            );
            let name = case.entry["name"].as_str().unwrap_or_default();
            let reported = match site {
                Site::ComponentTree | Site::NestedComponentTree => &response["sbom"]["components"],
                Site::CarriedOverSubtree | Site::NestedCarriedOverSubtree => {
                    &response["sbom"]["metadata"]["tools"]["components"]
                }
            };
            assert!(
                reported.to_string().contains(name),
                "case {:?} at {site:?}: expected the report to carry the component {name:?}, \
                 got {reported}",
                case.what
            );
        }
    }
}

/// The report keeps a carried-over subtree EXACTLY as submitted, while the
/// scanned tree is re-identified: one rule reads both, and reading them by it
/// changes neither walk's output.
#[tokio::test]
async fn the_shared_rule_leaves_each_walk_answering_as_it_did() {
    let (_engine, router) = emulator();
    let child = json!({ "type": "library", "name": "plugin", "version": "0.1.0" });

    let (status, response) = post_scan(
        &router,
        &json!({
            "sbom": document_submitting(Site::CarriedOverSubtree, child.clone()),
            "outputFormat": "CYCLONE_DX_1_5",
        }),
    )
    .await;
    assert_eq!(status, 200, "expected HTTP 200, got {status}: {response}");
    let tools = &response["sbom"]["metadata"]["tools"];
    assert_eq!(
        tools["components"],
        json!([{
            "type": "application",
            "name": "legacy-generator",
            "components": [child.clone()],
        }]),
        "a carried-over subtree is kept verbatim, got {tools}"
    );

    let (status, response) = post_scan(
        &router,
        &json!({
            "sbom": document_submitting(Site::ComponentTree, child.clone()),
            "outputFormat": "CYCLONE_DX_1_5",
        }),
    )
    .await;
    assert_eq!(status, 200, "expected HTTP 200, got {status}: {response}");
    let reported = &response["sbom"]["components"][0];
    assert_eq!(
        reported["name"].as_str(),
        Some("plugin"),
        "the scanned tree reports the submitted component, got {reported}"
    );
    assert!(
        reported["bom-ref"].as_str().is_some_and(|r| !r.is_empty()),
        "the scanned tree re-identifies its component, got {reported}"
    );
}
