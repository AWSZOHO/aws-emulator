// SPDX-License-Identifier: CC0-1.0

//! The `components[]` of the 1.5 object form of `metadata.tools` is read by the
//! one rule every `components[]` array the report carries over is read by.
//!
//! A `ScanSbom` report ADDS to the submitted document, and the 1.5 object form
//! of `metadata.tools` is kept verbatim in the answered document — the very
//! member the deprecated 1.4 array form is carried over into. So each entry of
//! `metadata.tools.components[]`, and everything nested under it at any depth,
//! is an object a COMPONENT of the answered CycloneDX 1.5 BOM is built from, and
//! one rule decides it:
//!
//! * a member carrying a JSON type CycloneDX does not allow a component's member
//!   of that name, or a value the specification's own grammar for it rejects, is
//!   REFUSED — HTTP 400 `ValidationException` naming that member, with the same
//!   sentence the same defect at every other carried-over component site is
//!   refused with, in every `outputFormat`;
//! * an entry stating none of the two members CycloneDX 1.5 makes required on a
//!   component — a classification of the specification's enumeration, and a name
//!   — is refused for the member it states none of, because nothing is stamped
//!   on a component the report keeps as submitted;
//! * a well-typed entry is CARRIED OVER into the report as submitted, children
//!   included.
//!
//! The rows below differ along the member, the JSON type sent for it, the
//! grammar it breaks, the DEPTH in the tools' own assembly tree, the entry's
//! position in the array and the `outputFormat` asked for, so a row is one
//! instance of the rule and not the rule itself.
//!
//! Member names and their types are the CycloneDX 1.5 component object's
//! (`type`, `name`, `version`, `publisher`, `bom-ref`, `purl`, `properties`,
//! `hashes`, `externalReferences`, `components`), the same spellings
//! `src/ops/scan_sbom.rs` reads a submitted document by.
//!
//! Shares the HTTP helpers of `scan_sbom.rs`, the refusal wording of
//! `scan_sbom_refusals.rs` and the deprecated-form document of
//! `scan_sbom_tool_entry_members.rs` through the `super` path the test crate
//! root gives them.

use super::scan_sbom::{bom, component, emulator, post_scan};
use super::scan_sbom_refusals::{invalid_value, named_format, OUTPUT_FORMATS};
use super::scan_sbom_tool_entry_members::document_with_tool_entries;
use serde_json::{json, Value};

/// The deepest `components[]` LEVEL the emulator reads, as
/// `src/ops/scan_sbom.rs` states it (`MAX_COMPONENT_NESTING`), counting the top
/// of an array as level 0: a tree whose deepest component sits exactly at this
/// level is asserted accepted, and one level past it refused.
const MAX_COMPONENT_NESTING: usize = 16;

/// How many components a chain reaching exactly the deepest level read holds —
/// one per level, the top of the array included.
const LEVELS_AT_THE_BOUND: usize = MAX_COMPONENT_NESTING + 1;

/// A valid document carrying one clean component, with `metadata.tools` set to
/// the 1.5 object form `tools`.
fn document_with_tool_object(tools: Value) -> Value {
    let mut sbom = bom(vec![component(
        "ref-clean",
        "left-pad",
        "1.0.0",
        "pkg:npm/left-pad@1.0.0",
    )]);
    sbom["metadata"]["tools"] = tools;
    sbom
}

/// A tool component carrying `member` set to `value`, beside the two members
/// CycloneDX 1.5 requires on a component.
fn tool_component(member: &str, value: Value) -> Value {
    let mut entry = json!({ "type": "application", "name": "sbom-generator", "version": "1.0.0" });
    entry[member] = value;
    entry
}

/// A chain of `levels` components, each the only child of the one above it, the
/// deepest carrying no children of its own.
fn nested_tool_components(levels: usize) -> Value {
    let mut entry = json!({ "type": "library", "name": "leaf-plugin" });
    for level in (0..levels.saturating_sub(1)).rev() {
        entry = json!({
            "type": "application",
            "name": format!("assembly-{level}"),
            "components": [entry],
        });
    }
    entry
}

/// One refused row: what it submits at `metadata.tools`, and the member the
/// refusal clause must name.
#[derive(Debug)]
struct MistypedCase {
    what: String,
    tools: Value,
    member: &'static str,
}

fn mistyped_cases() -> Vec<MistypedCase> {
    vec![
        // `components` is itself an ARRAY of component objects — the sibling of
        // the `services` array in the very same object.
        MistypedCase {
            what: "the tools object's components sent as a string".to_string(),
            tools: json!({ "components": "none" }),
            member: "components",
        },
        MistypedCase {
            what: "the tools object's components sent as an object".to_string(),
            tools: json!({ "components": { "type": "application", "name": "gen" } }),
            member: "components",
        },
        MistypedCase {
            what: "the tools object's components sent as a number".to_string(),
            tools: json!({ "components": 7 }),
            member: "components",
        },
        MistypedCase {
            what: "the tools object's components sent as a boolean".to_string(),
            tools: json!({ "components": true }),
            member: "components",
        },
        MistypedCase {
            what: "a tool component that is not an object".to_string(),
            tools: json!({ "components": ["sbom-generator"] }),
            member: "components",
        },
        // The members CycloneDX types a plain STRING on a component.
        MistypedCase {
            what: "a tool component's name sent as a number".to_string(),
            tools: json!({ "components": [tool_component("name", json!(42))] }),
            member: "name",
        },
        MistypedCase {
            what: "a tool component's version sent as a number".to_string(),
            tools: json!({ "components": [tool_component("version", json!(1.5))] }),
            member: "version",
        },
        MistypedCase {
            what: "a tool component's publisher sent as an array".to_string(),
            tools: json!({ "components": [tool_component("publisher", json!(["Example"]))] }),
            member: "publisher",
        },
        MistypedCase {
            what: "a tool component's type sent as a number".to_string(),
            tools: json!({ "components": [tool_component("type", json!(3))] }),
            member: "type",
        },
        // The members the same object types an ARRAY.
        MistypedCase {
            what: "a tool component's properties sent as a string".to_string(),
            tools: json!({
                "components": [tool_component("properties", json!("internal:team=platform"))]
            }),
            member: "properties",
        },
        MistypedCase {
            what: "a tool component's hashes sent as a string".to_string(),
            tools: json!({ "components": [tool_component("hashes", json!("none"))] }),
            member: "hashes",
        },
        MistypedCase {
            what: "a tool component's externalReferences sent as a number".to_string(),
            tools: json!({ "components": [tool_component("externalReferences", json!(1))] }),
            member: "externalReferences",
        },
        // The identifier the document names the element by, and the coordinate
        // the purl grammar reads.
        MistypedCase {
            what: "a tool component's bom-ref sent as a number".to_string(),
            tools: json!({ "components": [tool_component("bom-ref", json!(5))] }),
            member: "bom-ref",
        },
        MistypedCase {
            what: "a tool component's bom-ref sent as an object".to_string(),
            tools: json!({ "components": [tool_component("bom-ref", json!({ "id": "t" }))] }),
            member: "bom-ref",
        },
        MistypedCase {
            what: "a tool component's purl naming no package URL scheme".to_string(),
            tools: json!({
                "components": [tool_component("purl", json!("npm/sbom-generator@1.0.0"))]
            }),
            member: "purl",
        },
        MistypedCase {
            what: "a tool component's purl sent as an array".to_string(),
            tools: json!({
                "components": [tool_component("purl", json!(["pkg:npm/gen@1.0.0"]))]
            }),
            member: "purl",
        },
        // The two members CycloneDX 1.5 makes REQUIRED on a component the report
        // keeps as submitted: nothing is stamped on it, so an entry stating
        // none of either is refused for that member.
        MistypedCase {
            what: "a tool component naming no name".to_string(),
            tools: json!({ "components": [{ "type": "application", "version": "1.0.0" }] }),
            member: "name",
        },
        MistypedCase {
            what: "a tool component naming an empty name".to_string(),
            tools: json!({ "components": [{ "type": "application", "name": "" }] }),
            member: "name",
        },
        MistypedCase {
            what: "a tool component stating no classification".to_string(),
            tools: json!({ "components": [{ "name": "sbom-generator" }] }),
            member: "type",
        },
        MistypedCase {
            what: "a tool component naming no classification the specification states".to_string(),
            tools: json!({ "components": [{ "type": "generator", "name": "gen" }] }),
            member: "type",
        },
        // The rule holds at every DEPTH of the tools' own assembly tree, not
        // only at the top of the array.
        MistypedCase {
            what: "a tool component's child whose properties is a string".to_string(),
            tools: json!({
                "components": [tool_component(
                    "components",
                    json!([{ "type": "library", "name": "plugin", "properties": "oops" }]),
                )]
            }),
            member: "properties",
        },
        MistypedCase {
            what: "a tool component's child components sent as an object".to_string(),
            tools: json!({
                "components": [tool_component(
                    "components",
                    json!({ "type": "library", "name": "plugin" }),
                )]
            }),
            member: "components",
        },
        MistypedCase {
            what: "a tool component's child naming no name".to_string(),
            tools: json!({
                "components": [tool_component(
                    "components",
                    json!([{ "type": "library", "version": "0.1.0" }]),
                )]
            }),
            member: "name",
        },
        MistypedCase {
            what: "a tool component's grandchild whose purl is no package URL".to_string(),
            tools: json!({
                "components": [tool_component(
                    "components",
                    json!([{
                        "type": "application",
                        "name": "plugin-host",
                        "components": [
                            { "type": "library", "name": "plugin", "purl": "npm/plugin@1.0.0" },
                        ],
                    }]),
                )]
            }),
            member: "purl",
        },
        MistypedCase {
            what: format!(
                "a tool component assembly reaching one level past the deepest read \
                 ({} components deep)",
                LEVELS_AT_THE_BOUND + 1
            ),
            tools: json!({ "components": [nested_tool_components(LEVELS_AT_THE_BOUND + 1)] }),
            member: "components",
        },
        // The POSITION of the defective entry does not decide the refusal, and
        // neither does a well-typed sibling member of the same tools object.
        MistypedCase {
            what: "a second tool component's bom-ref sent as a number, beside a well-typed first"
                .to_string(),
            tools: json!({
                "components": [
                    { "type": "application", "name": "first-generator" },
                    tool_component("bom-ref", json!(5)),
                ],
            }),
            member: "bom-ref",
        },
        MistypedCase {
            what: "a mistyped tool component beside a well-typed services array".to_string(),
            tools: json!({
                "components": [tool_component("name", json!(42))],
                "services": [{ "name": "another-scanner" }],
            }),
            member: "name",
        },
    ]
}

#[tokio::test]
async fn a_mistyped_member_of_a_tool_object_component_is_refused_rather_than_copied_into_the_report()
{
    let (_engine, router) = emulator();
    for case in mistyped_cases() {
        for format in OUTPUT_FORMATS {
            let mut request = json!({ "sbom": document_with_tool_object(case.tools.clone()) });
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
/// whichever form of `metadata.tools` submitted it: the 1.5 object form's
/// `components[]`, the deprecated 1.4 array that is carried over into it, and
/// the document's own `components[]` alike.
#[tokio::test]
async fn one_component_member_mistyped_at_either_tools_form_is_refused_with_the_same_sentence() {
    let (_engine, router) = emulator();
    // Each row: the member, and a value of a type (or of a grammar) CycloneDX
    // does not allow it there.
    let rows: &[(&str, Value)] = &[
        ("name", json!(42)),
        ("version", json!(2)),
        ("publisher", json!(7)),
        ("properties", json!("internal:team=platform")),
        ("hashes", json!("none")),
        ("externalReferences", json!(1)),
        ("bom-ref", json!(5)),
        ("purl", json!("npm/left-pad@1.0.0")),
        ("components", json!("none")),
    ];
    for (member, value) in rows {
        let (object_status, object_response) = post_scan(
            &router,
            &json!({
                "sbom": document_with_tool_object(
                    json!({ "components": [tool_component(member, value.clone())] }),
                )
            }),
        )
        .await;

        let mut entry = json!({ "name": "sbom-generator", "version": "1.0.0" });
        entry[*member] = value.clone();
        let (entries_status, entries_response) = post_scan(
            &router,
            &json!({ "sbom": document_with_tool_entries(vec![entry]) }),
        )
        .await;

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
            object_status, component_status,
            "case {member:?} as {value}: a 1.5 tool component is refused the status a \
             components[] entry is ({component_status}), got {object_status}: {object_response}"
        );
        assert_eq!(
            entries_status, component_status,
            "case {member:?} as {value}: a 1.4 tool entry is refused the status a components[] \
             entry is ({component_status}), got {entries_status}: {entries_response}"
        );
        let expected = invalid_value(member);
        assert_eq!(
            object_response["message"].as_str(),
            Some(expected.as_str()),
            "case {member:?} as {value}: expected message {expected:?}, got {object_response}"
        );
        assert_eq!(
            object_response["message"].as_str(),
            entries_response["message"].as_str(),
            "case {member:?} as {value}: the two tools forms are refused the same sentence, \
             got {object_response} and {entries_response}"
        );
        assert_eq!(
            object_response["message"].as_str(),
            component_response["message"].as_str(),
            "case {member:?} as {value}: a 1.5 tool component is refused the sentence a \
             components[] entry is ({}), got {object_response}",
            component_response["message"]
        );
    }
}

/// One accepted row: what it submits at `metadata.tools`, and the tool
/// components the report must carry for it.
#[derive(Debug)]
struct CarriedOverCase {
    what: String,
    tools: Value,
    components: Value,
}

fn carried_over_cases() -> Vec<CarriedOverCase> {
    vec![
        CarriedOverCase {
            what: "a tool component stating both required members".to_string(),
            tools: json!({ "components": [{ "type": "application", "name": "sbom-generator" }] }),
            components: json!([{ "type": "application", "name": "sbom-generator" }]),
        },
        CarriedOverCase {
            what: "a tool component carrying every member the component object declares"
                .to_string(),
            tools: json!({
                "components": [{
                    "type": "application",
                    "bom-ref": "tool-generator",
                    "name": "sbom-generator",
                    "version": "2.1.0",
                    "publisher": "Example",
                    "purl": "pkg:npm/%40acme/sbom-generator@2.1.0",
                    "hashes": [{ "alg": "SHA-256", "content": "ab" }],
                    "externalReferences": [{ "type": "website", "url": "https://example.test" }],
                    "properties": [{ "name": "internal:team", "value": "platform" }],
                }],
            }),
            components: json!([{
                "type": "application",
                "bom-ref": "tool-generator",
                "name": "sbom-generator",
                "version": "2.1.0",
                "publisher": "Example",
                "purl": "pkg:npm/%40acme/sbom-generator@2.1.0",
                "hashes": [{ "alg": "SHA-256", "content": "ab" }],
                "externalReferences": [{ "type": "website", "url": "https://example.test" }],
                "properties": [{ "name": "internal:team", "value": "platform" }],
            }]),
        },
        CarriedOverCase {
            what: "a tool component listing children of its own".to_string(),
            tools: json!({
                "components": [{
                    "type": "application",
                    "name": "sbom-generator",
                    "components": [{ "type": "library", "name": "plugin", "version": "0.1.0" }],
                }],
            }),
            components: json!([{
                "type": "application",
                "name": "sbom-generator",
                "components": [{ "type": "library", "name": "plugin", "version": "0.1.0" }],
            }]),
        },
        CarriedOverCase {
            what: "an empty tool component array".to_string(),
            tools: json!({ "components": [] }),
            components: json!([]),
        },
        CarriedOverCase {
            what: "a tools object stating no components at all".to_string(),
            tools: json!({ "components": Value::Null }),
            components: Value::Null,
        },
        CarriedOverCase {
            what: format!(
                "a tool component assembly reaching exactly the deepest level read \
                 ({LEVELS_AT_THE_BOUND} components deep)",
            ),
            tools: json!({ "components": [nested_tool_components(LEVELS_AT_THE_BOUND)] }),
            components: json!([nested_tool_components(LEVELS_AT_THE_BOUND)]),
        },
    ]
}

#[tokio::test]
async fn a_well_typed_tool_object_component_is_carried_over_into_the_report() {
    let (_engine, router) = emulator();
    for case in carried_over_cases() {
        for format in OUTPUT_FORMATS {
            let mut request = json!({ "sbom": document_with_tool_object(case.tools.clone()) });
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
            let tools = &response["sbom"]["metadata"]["tools"];
            assert_eq!(
                tools["components"],
                case.components,
                "case {:?}: expected tool components {:?}, got {tools}",
                case.what,
                case.components
            );
        }
    }
}
