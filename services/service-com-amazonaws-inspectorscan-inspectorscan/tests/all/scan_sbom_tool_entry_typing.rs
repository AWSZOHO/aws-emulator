// SPDX-License-Identifier: CC0-1.0

//! One rule decides what an entry of the deprecated 1.4-style `metadata.tools`
//! array may be, at both sites the report reads that array.
//!
//! An entry of the array form is a CycloneDX tool OBJECT: an entry of any other
//! JSON type names no tool, so the document is refused — HTTP 400
//! `ValidationException` naming `tools` — rather than reported as a tool
//! component carrying nothing the caller sent. The same accessor decides it for
//! the request that is only validated (every `outputFormat`, because the
//! validity of a document is a property of the document rather than of the form
//! the answer is rendered in) and for the request whose CycloneDX report is
//! built from the entries, so the two cannot answer differently.
//!
//! The rows below differ along the JSON type of the offending entry, its
//! position in the array, the number of entries beside it and the
//! `outputFormat` asked for, so a row is one instance of the rule and not the
//! rule itself. The member-level rows pin the boundary of the rule: an entry
//! that IS an object is read one level down, where the refusal names the member
//! rather than `tools`.
//!
//! Shares the HTTP helpers of `scan_sbom.rs`, the refusal wording of
//! `scan_sbom_refusals.rs` and the tool-entry document of
//! `scan_sbom_tool_entry_members.rs` through the `super` path the test crate
//! root gives them.

use super::scan_sbom::{emulator, post_scan};
use super::scan_sbom_refusals::{invalid_value, named_format, OUTPUT_FORMATS};
use super::scan_sbom_tool_entry_members::document_with_tool_entries;
use serde_json::{json, Value};

/// One row: the entries submitted at `metadata.tools`, and the member the
/// refusal clause must name.
#[derive(Debug)]
struct EntryCase {
    what: &'static str,
    entries: Vec<Value>,
    member: &'static str,
}

/// A well-typed tool entry — the one every row below sits beside, so a row
/// differs from an accepted document only at the entry it is about.
fn well_typed_entry() -> Value {
    json!({ "vendor": "Example", "name": "legacy-generator", "version": "1.0.0" })
}

fn entry_cases() -> Vec<EntryCase> {
    vec![
        // Every JSON type an entry can be that is not an object names no tool,
        // so the member it sits in is the one the refusal names.
        EntryCase {
            what: "a lone entry sent as a string",
            entries: vec![json!("acme-generator 1.0")],
            member: "tools",
        },
        EntryCase {
            what: "a lone entry sent as a number",
            entries: vec![json!(7)],
            member: "tools",
        },
        EntryCase {
            what: "a lone entry sent as a floating-point number",
            entries: vec![json!(1.5)],
            member: "tools",
        },
        EntryCase {
            what: "a lone entry sent as a boolean",
            entries: vec![json!(true)],
            member: "tools",
        },
        EntryCase {
            what: "a lone entry sent as an array",
            entries: vec![json!(["Example", "legacy-generator"])],
            member: "tools",
        },
        EntryCase {
            what: "a lone entry sent as null",
            entries: vec![Value::Null],
            member: "tools",
        },
        // The POSITION of the offending entry does not decide the refusal.
        EntryCase {
            what: "a string entry after a well-typed one",
            entries: vec![well_typed_entry(), json!("acme-generator 1.0")],
            member: "tools",
        },
        EntryCase {
            what: "a null entry before a well-typed one",
            entries: vec![Value::Null, well_typed_entry()],
            member: "tools",
        },
        EntryCase {
            what: "a number entry between two well-typed ones",
            entries: vec![well_typed_entry(), json!(0), well_typed_entry()],
            member: "tools",
        },
        EntryCase {
            what: "a boolean entry last of four",
            entries: vec![
                well_typed_entry(),
                well_typed_entry(),
                well_typed_entry(),
                json!(false),
            ],
            member: "tools",
        },
        EntryCase {
            what: "two entries of other types at once",
            entries: vec![json!("acme"), json!(3)],
            member: "tools",
        },
        // The boundary of the rule: an entry that IS an object is read one
        // level down, by the accessors of the component it is reported as, so
        // the refusal names that MEMBER and not `tools`.
        EntryCase {
            what: "an object entry whose name is a number",
            entries: vec![json!({ "name": 7 })],
            member: "name",
        },
        EntryCase {
            what: "an object entry whose version is an array, after a well-typed one",
            entries: vec![
                well_typed_entry(),
                json!({ "name": "gen", "version": [1, 2] }),
            ],
            member: "version",
        },
    ]
}

#[tokio::test]
async fn an_entry_of_the_deprecated_tools_array_that_is_no_tool_object_is_refused() {
    let (_engine, router) = emulator();
    for case in entry_cases() {
        for format in OUTPUT_FORMATS {
            let mut request = json!({ "sbom": document_with_tool_entries(case.entries.clone()) });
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

/// The other site the same accessor answers at: the one that BUILDS the report
/// from the entries. An array every entry of which is a tool object is carried
/// over into the 1.5 object form's `components[]`, one component per entry, in
/// the order submitted — whatever the number of entries.
#[tokio::test]
async fn an_array_of_tool_objects_is_carried_over_at_the_site_that_builds_the_report() {
    let (_engine, router) = emulator();
    // Each row: how many well-typed entries the array holds.
    for count in [0_usize, 1, 2, 5] {
        let entries: Vec<Value> = (0..count)
            .map(|index| json!({ "vendor": "Example", "name": format!("generator-{index}") }))
            .collect();
        let request = json!({
            "sbom": document_with_tool_entries(entries),
            "outputFormat": "CYCLONE_DX_1_5",
        });
        let (status, response) = post_scan(&router, &request).await;
        assert_eq!(
            status, 200,
            "case {count} well-typed entries: expected HTTP 200, got {status}: {response}"
        );
        let expected: Vec<Value> = (0..count)
            .map(|index| {
                json!({
                    "type": "application",
                    "publisher": "Example",
                    "name": format!("generator-{index}"),
                })
            })
            .collect();
        let tools = &response["sbom"]["metadata"]["tools"];
        assert_eq!(
            tools["components"],
            Value::Array(expected.clone()),
            "case {count} well-typed entries: expected tool components {:?}, got {tools}",
            Value::Array(expected)
        );
        assert!(
            tools["services"]
                .as_array()
                .is_some_and(|services| !services.is_empty()),
            "case {count} well-typed entries: the scan still reports itself under services, \
             got {tools}"
        );
    }
}
