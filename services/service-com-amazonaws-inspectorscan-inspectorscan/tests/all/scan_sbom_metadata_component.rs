// SPDX-License-Identifier: CC0-1.0

//! The BOM's own describing component — CycloneDX's `metadata.component` — is
//! read by the one rule every component object the report carries over is read
//! by.
//!
//! A `ScanSbom` report ADDS to the submitted document: the submitted `metadata`
//! is cloned into the answered document, so whatever `metadata.component`
//! carried is part of a document the response presents as a CycloneDX 1.5 BOM.
//! It is therefore an object a COMPONENT of that BOM is built from, exactly as a
//! `components[]` entry and a `metadata.tools.components[]` entry are, and one
//! rule decides all three:
//!
//! * a member carrying a JSON type CycloneDX does not allow a component's member
//!   of that name, or a value the specification's own grammar for it rejects, is
//!   REFUSED — HTTP 400 `ValidationException` naming that member, with the same
//!   sentence the same defect at every other carried-over component site is
//!   refused with, in every `outputFormat`;
//! * an object stating none of the two members CycloneDX 1.5 makes required on a
//!   component — a classification of the specification's enumeration, and a name
//!   — is refused for the member it states none of, because nothing is stamped
//!   on a component the report keeps as submitted;
//! * a well-typed object is CARRIED OVER into the report as submitted, its own
//!   assembly included.
//!
//! The rows below differ along the member, the JSON type sent for it, the
//! grammar it breaks, the DEPTH in the describing component's own assembly tree
//! and the `outputFormat` asked for, so a row is one instance of the rule and
//! not the rule itself.
//!
//! Member names and their types are the CycloneDX 1.5 component object's
//! (`type`, `name`, `version`, `publisher`, `bom-ref`, `purl`, `properties`,
//! `hashes`, `externalReferences`, `components`), the same spellings
//! `src/ops/scan_sbom.rs` reads a submitted document by.
//!
//! Shares the HTTP helpers of `scan_sbom.rs` and the refusal wording of
//! `scan_sbom_refusals.rs` through the `super` path the test crate root gives
//! them.

use super::scan_sbom::{bom, component, emulator, post_scan};
use super::scan_sbom_refusals::{invalid_value, named_format, OUTPUT_FORMATS};
use serde_json::{json, Value};

/// The deepest `components[]` LEVEL the emulator reads, as
/// `src/ops/scan_sbom.rs` states it (`MAX_COMPONENT_NESTING`), counting the top
/// of an array as level 0: an assembly whose deepest component sits exactly at
/// this level is asserted accepted, and one level past it refused.
const MAX_COMPONENT_NESTING: usize = 16;

/// How many components a chain reaching exactly the deepest level read holds —
/// one per level, the top of the array included.
const LEVELS_AT_THE_BOUND: usize = MAX_COMPONENT_NESTING + 1;

/// A valid document carrying one clean component, with `metadata.component` set
/// to `describing`.
fn document_describing(describing: Value) -> Value {
    let mut sbom = bom(vec![component(
        "ref-clean",
        "left-pad",
        "1.0.0",
        "pkg:npm/left-pad@1.0.0",
    )]);
    sbom["metadata"]["component"] = describing;
    sbom
}

/// A describing component carrying `member` set to `value`, beside the two
/// members CycloneDX 1.5 requires on a component.
fn describing_component(member: &str, value: Value) -> Value {
    let mut object = json!({ "type": "application", "name": "test-app", "version": "1.0.0" });
    object[member] = value;
    object
}

/// A chain of `levels` components, each the only child of the one above it, the
/// deepest carrying no children of its own.
fn nested_components(levels: usize) -> Value {
    let mut entry = json!({ "type": "library", "name": "leaf-module" });
    for level in (0..levels.saturating_sub(1)).rev() {
        entry = json!({
            "type": "application",
            "name": format!("assembly-{level}"),
            "components": [entry],
        });
    }
    entry
}

/// One refused row: what it submits at `metadata.component`, and the member the
/// refusal clause must name.
#[derive(Debug)]
struct MistypedCase {
    what: String,
    describing: Value,
    member: &'static str,
}

fn mistyped_cases() -> Vec<MistypedCase> {
    vec![
        // `metadata.component` is itself a single component OBJECT.
        MistypedCase {
            what: "the describing component sent as a string".to_string(),
            describing: json!("test-app"),
            member: "component",
        },
        MistypedCase {
            what: "the describing component sent as an array".to_string(),
            describing: json!([{ "type": "application", "name": "test-app" }]),
            member: "component",
        },
        MistypedCase {
            what: "the describing component sent as a number".to_string(),
            describing: json!(42),
            member: "component",
        },
        MistypedCase {
            what: "the describing component sent as a boolean".to_string(),
            describing: json!(true),
            member: "component",
        },
        // The members CycloneDX types a plain STRING on a component.
        MistypedCase {
            what: "the describing component's name sent as a number".to_string(),
            describing: describing_component("name", json!(42)),
            member: "name",
        },
        MistypedCase {
            what: "the describing component's version sent as a number".to_string(),
            describing: describing_component("version", json!(1.5)),
            member: "version",
        },
        MistypedCase {
            what: "the describing component's publisher sent as an array".to_string(),
            describing: describing_component("publisher", json!(["Example"])),
            member: "publisher",
        },
        MistypedCase {
            what: "the describing component's type sent as a number".to_string(),
            describing: describing_component("type", json!(3)),
            member: "type",
        },
        // The members the same object types an ARRAY.
        MistypedCase {
            what: "the describing component's properties sent as an object".to_string(),
            describing: describing_component("properties", json!({})),
            member: "properties",
        },
        MistypedCase {
            what: "the describing component's hashes sent as a string".to_string(),
            describing: describing_component("hashes", json!("none")),
            member: "hashes",
        },
        MistypedCase {
            what: "the describing component's externalReferences sent as a number".to_string(),
            describing: describing_component("externalReferences", json!(1)),
            member: "externalReferences",
        },
        // The identifier the document names the element by, and the coordinate
        // the purl grammar reads.
        MistypedCase {
            what: "the describing component's bom-ref sent as a number".to_string(),
            describing: describing_component("bom-ref", json!(5)),
            member: "bom-ref",
        },
        MistypedCase {
            what: "the describing component's bom-ref sent as an object".to_string(),
            describing: describing_component("bom-ref", json!({ "id": "app" })),
            member: "bom-ref",
        },
        MistypedCase {
            what: "the describing component's purl naming no package URL scheme".to_string(),
            describing: describing_component("purl", json!("not-a-purl")),
            member: "purl",
        },
        MistypedCase {
            what: "the describing component's purl sent as an array".to_string(),
            describing: describing_component("purl", json!(["pkg:npm/test-app@1.0.0"])),
            member: "purl",
        },
        MistypedCase {
            what: "the describing component's components sent as a string".to_string(),
            describing: describing_component("components", json!("none")),
            member: "components",
        },
        MistypedCase {
            what: "the describing component's components sent as an object".to_string(),
            describing: describing_component(
                "components",
                json!({ "type": "library", "name": "module" }),
            ),
            member: "components",
        },
        // The two members CycloneDX 1.5 makes REQUIRED on a component the report
        // keeps as submitted: nothing is stamped on it, so an object stating
        // none of either is refused for that member.
        MistypedCase {
            what: "the describing component naming no name".to_string(),
            describing: json!({ "type": "application", "version": "1.0.0" }),
            member: "name",
        },
        MistypedCase {
            what: "the describing component naming an empty name".to_string(),
            describing: json!({ "type": "application", "name": "" }),
            member: "name",
        },
        MistypedCase {
            what: "the describing component stating no classification".to_string(),
            describing: json!({ "name": "test-app" }),
            member: "type",
        },
        MistypedCase {
            what: "the describing component naming no classification the specification states"
                .to_string(),
            describing: json!({ "type": "widget", "name": "test-app" }),
            member: "type",
        },
        // The rule holds at every DEPTH of the describing component's own
        // assembly tree, not only on the object itself.
        MistypedCase {
            what: "a child of the describing component whose properties is a string".to_string(),
            describing: describing_component(
                "components",
                json!([{ "type": "library", "name": "module", "properties": "oops" }]),
            ),
            member: "properties",
        },
        MistypedCase {
            what: "a child of the describing component naming no name".to_string(),
            describing: describing_component(
                "components",
                json!([{ "type": "library", "version": "0.1.0" }]),
            ),
            member: "name",
        },
        MistypedCase {
            what: "a child of the describing component that is not an object".to_string(),
            describing: describing_component("components", json!(["module"])),
            member: "components",
        },
        MistypedCase {
            what: "a grandchild of the describing component whose purl is no package URL"
                .to_string(),
            describing: describing_component(
                "components",
                json!([{
                    "type": "application",
                    "name": "module-host",
                    "components": [
                        { "type": "library", "name": "module", "purl": "npm/module@1.0.0" },
                    ],
                }]),
            ),
            member: "purl",
        },
        MistypedCase {
            what: format!(
                "an assembly under the describing component reaching one level past the \
                 deepest read ({} components deep)",
                LEVELS_AT_THE_BOUND + 1
            ),
            describing: describing_component(
                "components",
                json!([nested_components(LEVELS_AT_THE_BOUND + 1)]),
            ),
            member: "components",
        },
    ]
}

#[tokio::test]
async fn a_mistyped_describing_component_is_refused_rather_than_copied_into_the_report() {
    let (_engine, router) = emulator();
    for case in mistyped_cases() {
        for format in OUTPUT_FORMATS {
            let mut request = json!({ "sbom": document_describing(case.describing.clone()) });
            if let Some(format) = format {
                request["outputFormat"] = json!(format);
            }
            let (status, response) = post_scan(&router, &request).await;
            assert_eq!(
                status,
                400,
                "case {:?} ({}): expected HTTP 400, got {status}: {response}",
                case.what,
                named_format(*format)
            );
            assert_eq!(
                response["__type"].as_str(),
                Some("ValidationException"),
                "case {:?} ({}): expected the ValidationException error code, got {response}",
                case.what,
                named_format(*format)
            );
            let expected = invalid_value(case.member);
            assert_eq!(
                response["message"].as_str(),
                Some(expected.as_str()),
                "case {:?} ({}): expected message {expected:?}, got {response}",
                case.what,
                named_format(*format)
            );
            assert!(
                response.get("sbom").is_none(),
                "case {:?} ({}): a refused call carries no report, got {response}",
                case.what,
                named_format(*format)
            );
        }
    }
}

/// The same member carrying the same value is refused with the SAME sentence
/// whichever carried-over component site submitted it: the BOM's own describing
/// component, a `metadata.tools.components[]` entry, and the document's own
/// `components[]` alike.
#[tokio::test]
async fn one_component_member_mistyped_at_any_carried_over_site_is_refused_the_same_sentence() {
    let (_engine, router) = emulator();
    // Each row: the member, and a value of a type (or of a grammar) CycloneDX
    // does not allow it there.
    let rows: &[(&str, Value)] = &[
        ("name", json!(42)),
        ("version", json!(2)),
        ("publisher", json!(7)),
        ("properties", json!({})),
        ("hashes", json!("none")),
        ("externalReferences", json!(1)),
        ("bom-ref", json!(5)),
        ("purl", json!("not-a-purl")),
        ("components", json!("none")),
    ];
    for (member, value) in rows {
        let (describing_status, describing_response) = post_scan(
            &router,
            &json!({ "sbom": document_describing(describing_component(member, value.clone())) }),
        )
        .await;

        let mut tools_entry = json!({ "type": "application", "name": "sbom-generator" });
        tools_entry[*member] = value.clone();
        let mut tools_document = document_describing(
            json!({ "type": "application", "name": "test-app", "version": "1.0.0" }),
        );
        tools_document["metadata"]["tools"] = json!({ "components": [tools_entry] });
        let (tools_status, tools_response) =
            post_scan(&router, &json!({ "sbom": tools_document })).await;

        let mut plain = component("ref-clean", "left-pad", "1.0.0", "pkg:npm/left-pad@1.0.0");
        plain[*member] = value.clone();
        let (component_status, component_response) =
            post_scan(&router, &json!({ "sbom": bom(vec![plain]) })).await;

        assert_eq!(
            component_status, 400,
            "case {member:?} as {value}: a components[] entry carrying it is refused, \
             got {component_status}: {component_response}"
        );
        assert_eq!(
            describing_status, component_status,
            "case {member:?} as {value}: the describing component is refused the status a \
             components[] entry is ({component_status}), got {describing_status}: \
             {describing_response}"
        );
        assert_eq!(
            tools_status, component_status,
            "case {member:?} as {value}: a tool component is refused the status a components[] \
             entry is ({component_status}), got {tools_status}: {tools_response}"
        );
        let expected = invalid_value(member);
        assert_eq!(
            describing_response["message"].as_str(),
            Some(expected.as_str()),
            "case {member:?} as {value}: expected message {expected:?}, got {describing_response}"
        );
        assert_eq!(
            describing_response["message"].as_str(),
            tools_response["message"].as_str(),
            "case {member:?} as {value}: the describing component and a tool component are \
             refused the same sentence, got {describing_response} and {tools_response}"
        );
        assert_eq!(
            describing_response["message"].as_str(),
            component_response["message"].as_str(),
            "case {member:?} as {value}: the describing component is refused the sentence a \
             components[] entry is ({}), got {describing_response}",
            component_response["message"]
        );
    }
}

/// One accepted row: what it submits at `metadata.component`, and what the
/// report must carry there.
#[derive(Debug)]
struct CarriedOverCase {
    what: String,
    describing: Value,
    carried: Value,
}

fn carried_over_cases() -> Vec<CarriedOverCase> {
    vec![
        CarriedOverCase {
            what: "a describing component stating both required members".to_string(),
            describing: json!({ "type": "application", "name": "test-app" }),
            carried: json!({ "type": "application", "name": "test-app" }),
        },
        CarriedOverCase {
            what: "a describing component carrying every member the component object declares"
                .to_string(),
            describing: json!({
                "type": "application",
                "bom-ref": "describes-this-bom",
                "name": "test-app",
                "version": "2.1.0",
                "publisher": "Example",
                "purl": "pkg:npm/%40acme/test-app@2.1.0",
                "hashes": [{ "alg": "SHA-256", "content": "ab" }],
                "externalReferences": [{ "type": "website", "url": "https://example.test" }],
                "properties": [{ "name": "internal:team", "value": "platform" }],
            }),
            carried: json!({
                "type": "application",
                "bom-ref": "describes-this-bom",
                "name": "test-app",
                "version": "2.1.0",
                "publisher": "Example",
                "purl": "pkg:npm/%40acme/test-app@2.1.0",
                "hashes": [{ "alg": "SHA-256", "content": "ab" }],
                "externalReferences": [{ "type": "website", "url": "https://example.test" }],
                "properties": [{ "name": "internal:team", "value": "platform" }],
            }),
        },
        CarriedOverCase {
            what: "a describing component listing children of its own".to_string(),
            describing: json!({
                "type": "firmware",
                "name": "test-app",
                "components": [{ "type": "library", "name": "module", "version": "0.1.0" }],
            }),
            carried: json!({
                "type": "firmware",
                "name": "test-app",
                "components": [{ "type": "library", "name": "module", "version": "0.1.0" }],
            }),
        },
        CarriedOverCase {
            what: "a document whose metadata names no describing component".to_string(),
            describing: Value::Null,
            carried: Value::Null,
        },
        CarriedOverCase {
            what: format!(
                "an assembly under the describing component reaching exactly the deepest level \
                 read ({LEVELS_AT_THE_BOUND} components deep)",
            ),
            describing: json!({
                "type": "application",
                "name": "test-app",
                "components": [nested_components(LEVELS_AT_THE_BOUND)],
            }),
            carried: json!({
                "type": "application",
                "name": "test-app",
                "components": [nested_components(LEVELS_AT_THE_BOUND)],
            }),
        },
    ]
}

#[tokio::test]
async fn a_well_typed_describing_component_is_carried_over_into_the_report() {
    let (_engine, router) = emulator();
    for case in carried_over_cases() {
        for format in OUTPUT_FORMATS {
            let mut request = json!({ "sbom": document_describing(case.describing.clone()) });
            if let Some(format) = format {
                request["outputFormat"] = json!(format);
            }
            let (status, response) = post_scan(&router, &request).await;
            assert_eq!(
                status,
                200,
                "case {:?} ({}): expected HTTP 200, got {status}: {response}",
                case.what,
                named_format(*format)
            );
            if *format != Some("CYCLONE_DX_1_5") {
                // The carry-over is a member of the CycloneDX form; the other
                // forms render the findings alone, and are asserted here only
                // to pin that a well-typed document is accepted in every form.
                continue;
            }
            let metadata = &response["sbom"]["metadata"];
            assert_eq!(
                metadata["component"],
                case.carried,
                "case {:?}: expected the describing component {:?}, got {metadata}",
                case.what,
                case.carried
            );
        }
    }
}
