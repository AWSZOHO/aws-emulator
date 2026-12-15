// SPDX-License-Identifier: CC0-1.0

//! The WIRE SHAPE a refused `ScanSbom` answers with, pinned against the model this crate
//! is generated from.
//!
//! RULE: this service answers a request it cannot scan through a message-only error
//! channel — the body carries the sentence under the protocol's `__type` discriminator and
//! no other member — so the two further members the modelled `ValidationException`
//! declares, the classifying `reason` (which the model marks `@required`) and the
//! per-member `fields` list, are kept OUT of the shape's schema rather than filled with a
//! classification the response does not carry. The rule holds for every class of defect,
//! because the member set is a property of the shape and not of the condition that failed.
//!
//! WHY THIS SUITE EXISTS BESIDE THE OTHERS. `scan_sbom_refusal_body.rs`,
//! `scan_sbom_refusal_member_set.rs` and `scan_sbom_refusal_classification.rs` pin what a
//! refusal SAYS; this one pins the DECLARATION the saying comes out of. The rendered
//! `src/ops/types/scan_sbom_types.rs` carries `@generated` and is re-rendered from the
//! model by every model update, so a member decision made in it is dropped by the next
//! refresh — which is what put `reason` and `fields` back on this shape once already. The
//! declaration the handler answers through therefore lives in
//! `src/ops/types_local/validation_exception_wire.rs`, a module no update rewrites, and
//! the first test here compares it member for member with the model snapshot: a refresh
//! that adds a member to the shape fails here, rather than silently widening the body a
//! client parses.
//!
//! Shares the HTTP helpers of `scan_sbom.rs` through the `super` path the test crate root
//! gives it.

use super::scan_sbom::{bom, component, emulator, post_scan};
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// The published model snapshot this crate is generated from, embedded at compile time so
/// the local declaration is checked against the model rather than against a copy of it.
const SNAPSHOT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-inspectorscan-inspectorscan.json"
));

/// The refusal shape, as the model names it.
const VALIDATION_EXCEPTION_SHAPE: &str = "com.amazonaws.inspectorscan#ValidationException";

/// The error code the model gives that shape, as the protocol's discriminator carries it.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The members `src/ops/types_local/validation_exception_wire.rs` DECLARES: the sentence
/// alone.
const DECLARED: &[&str] = &["message"];

/// The members that declaration keeps out of the schema — the ones the service does not put
/// on the wire.
const OMITTED: &[&str] = &["reason", "fields"];

/// The fixed text every input-SBOM refusal's `message` opens with.
const PREFIX: &str = "Input SBOM failed validation: ";

/// The shape map of the embedded model snapshot.
fn snapshot_shapes() -> serde_json::Map<String, Value> {
    let model: Value = serde_json::from_str(SNAPSHOT).expect("parse the embedded model snapshot");
    model["shapes"]
        .as_object()
        .cloned()
        .expect("the model snapshot carries a shape map")
}

/// Every member the model declares on the refusal shape is accounted for by the local
/// declaration: either declared on it or deliberately kept out of its schema. A refreshed
/// model that adds a member fails here instead of putting it on the wire unnoticed.
#[test]
fn the_declared_refusal_shape_accounts_for_every_modelled_member() {
    let shapes = snapshot_shapes();
    let shape = shapes
        .get(VALIDATION_EXCEPTION_SHAPE)
        .unwrap_or_else(|| panic!("the model declares {VALIDATION_EXCEPTION_SHAPE}"));

    let modelled: BTreeSet<String> = shape["members"]
        .as_object()
        .expect("the refusal shape declares members")
        .keys()
        .cloned()
        .collect();
    let accounted: BTreeSet<String> = DECLARED
        .iter()
        .chain(OMITTED.iter())
        .map(|member| (*member).to_string())
        .collect();
    assert_eq!(
        modelled, accounted,
        "case {VALIDATION_EXCEPTION_SHAPE:?}: the local declaration accounts for \
         {accounted:?}, the model declares {modelled:?}"
    );

    // The status and the error class the refusals below are answered with come from the
    // model too, not from the declaration: they are read off the same shape.
    assert_eq!(
        shape["traits"]["smithy.api#httpError"].as_u64(),
        Some(400),
        "case {VALIDATION_EXCEPTION_SHAPE:?}: expected @httpError 400, got {}",
        shape["traits"]
    );
    assert_eq!(
        shape["traits"]["smithy.api#error"].as_str(),
        Some("client"),
        "case {VALIDATION_EXCEPTION_SHAPE:?}: expected a client error, got {}",
        shape["traits"]
    );
}

/// One request the service cannot scan, and the clause its sentence states.
struct Case {
    what: &'static str,
    sbom: Value,
    condition: String,
}

/// The clause a member stating something no scan reads — or holding a value it cannot hold
/// — is refused with.
fn invalid_value(member: &str) -> String {
    format!("Invalid value for \"{member}\"")
}

/// A component whose every member is readable, so a row's defect is the only one in its
/// document.
fn clean_component() -> Value {
    component("ref-clean", "left-pad", "1.0.0", "pkg:npm/left-pad@1.0.0")
}

/// The rows differ along what the rule generalises over — the class of defect, the JSON type
/// sent, the member the defect sits at and the level it sits at — because the member set is
/// a property of the shape and not of the condition that failed.
fn cases() -> Vec<Case> {
    vec![
        Case {
            what: "a document nothing a BOM is read out of",
            sbom: json!("not-a-cyclonedx-sbom"),
            condition: "Invalid json".to_string(),
        },
        Case {
            what: "a document stating a BOM standard no scan reads",
            sbom: json!({ "bomFormat": "SPDX", "specVersion": "1.5", "components": [] }),
            condition: invalid_value("bomFormat"),
        },
        Case {
            what: "a document stating no specVersion at all",
            sbom: json!({ "bomFormat": "CycloneDX", "components": [] }),
            condition: invalid_value("specVersion"),
        },
        Case {
            what: "a document member carrying a value it cannot hold",
            sbom: {
                let mut sbom = bom(vec![clean_component()]);
                sbom["metadata"] = json!("generated by acme");
                sbom
            },
            condition: invalid_value("metadata"),
        },
        Case {
            what: "a component entry that is not an object",
            sbom: bom(vec![json!("left-pad@1.0.0")]),
            condition: invalid_value("components"),
        },
        Case {
            what: "two components naming themselves by one ref",
            sbom: bom(vec![
                component("same", "left-pad", "1.0.0", "pkg:npm/left-pad@1.0.0"),
                component("same", "minimist", "1.2.5", "pkg:npm/minimist@1.2.5"),
            ]),
            condition: invalid_value("bom-ref"),
        },
    ]
}

/// Whatever the class of defect, the body is the discriminator and the sentence: neither the
/// classifying member nor the field list the model also declares reaches the wire.
#[tokio::test]
async fn no_refusal_carries_the_members_kept_out_of_the_schema() {
    let (_engine, router) = emulator();
    let expected_members: BTreeSet<String> =
        DECLARED.iter().map(|member| (*member).to_string()).collect();
    for case in cases() {
        let (status, response) = post_scan(&router, &json!({ "sbom": case.sbom })).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected HTTP 400, got {status}: {response}",
            case.what
        );
        assert_eq!(
            response["__type"].as_str(),
            Some(VALIDATION_EXCEPTION),
            "case {:?}: expected the {VALIDATION_EXCEPTION} error code, got {response}",
            case.what
        );
        let expected_message = format!("{PREFIX}{}", case.condition);
        assert_eq!(
            response["message"].as_str(),
            Some(expected_message.as_str()),
            "case {:?}: expected message {expected_message:?}, got {response}",
            case.what
        );
        let members: BTreeSet<String> = response
            .as_object()
            .map(|body| {
                body.keys()
                    .filter(|key| *key != "__type")
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            members, expected_members,
            "case {:?}: expected the members {expected_members:?}, got {members:?} in \
             {response}",
            case.what
        );
        for omitted in OMITTED {
            assert!(
                response.get(*omitted).is_none(),
                "case {:?}: {omitted:?} is kept out of the schema, got {response}",
                case.what
            );
        }
    }
}

/// The control: a document that IS a CycloneDX 1.5 BOM is scanned, so none of the members
/// above — the sentence included — is what a readable document is answered with.
#[tokio::test]
async fn a_scanned_document_carries_none_of_the_refusal_members() {
    let (_engine, router) = emulator();
    let (status, response) =
        post_scan(&router, &json!({ "sbom": bom(vec![clean_component()]) })).await;
    assert_eq!(
        status, 200,
        "a readable CycloneDX 1.5 document is scanned, got {status}: {response}"
    );
    for member in DECLARED.iter().chain(OMITTED.iter()).chain(["__type"].iter()) {
        assert!(
            response.get(*member).is_none(),
            "case {member:?}: a scanned document carries no refusal member, got {response}"
        );
    }
}
