// SPDX-License-Identifier: CC0-1.0

//! Reusing one `ClientToken` for a DIFFERENT request, end to end over the wire.
//!
//! Every assertion goes through the real request path — the shared `Harness` of
//! `tests/all/benefit_application_lifecycle.rs` (`MultiServiceRouter::dispatch` with
//! `awsJson1_0` bodies, `POST /` and `X-Amz-Target:
//! PartnerCentralBenefitsService.<Operation>`) — so what it pins is the emulator's HTTP
//! behaviour, not an internal helper.
//!
//! The rule under test: a `ClientToken` identifies the whole REQUEST, so a token already
//! spent replays the first call's answer only for that same request; a request carrying
//! a spent token with any different member is a different request, and is refused with
//! the modelled `ConflictException` (HTTP 409) while nothing is created or written.
//! `tests/all/client_token_idempotency.rs` states the other half of the rule — the
//! IDENTICAL request replays — and is asserted again here, so neither half can be
//! satisfied by giving up the other.
//!
//! The tables span what the rule generalises over: WHICH `ClientToken`-carrying
//! operation is replayed (`CreateBenefitApplication`, `UpdateBenefitApplication`,
//! `AmendBenefitApplication`, `CancelBenefitApplication`, `RecallBenefitApplication`),
//! which member of the request differs, and HOW it differs — a changed scalar, a changed
//! document, a document value of a different JSON TYPE (an integer and the float that
//! equals it included), a member added, a member dropped, a list grown, a list reordered,
//! and an identifier naming a resource that does not exist.
//!
//! The last section states the same rule where the difference sits BELOW the depth a
//! stored document is held to: the identity is taken before the document guards have
//! judged a supplied document, so it has to cover every level the caller sent.

use aws_smithy_types::{Document, Number};
use serde_json::{json, Value};
use service_com_amazonaws_partnercentralbenefits_partnercentralbenefitsservice::state::{
    fingerprint_value, request_fingerprint, DETAILS_MEMBER, IDEMPOTENT_PARAMETER_MISMATCH,
    MAX_DETAILS_DEPTH,
};

use crate::benefit_application_lifecycle::{error_code, text, Harness, ACCOUNT, CATALOG, REGION};
use crate::details_document_guard::{depth_requirement, MEMBER_PATH};
use crate::resource_tagging::error_message;
use crate::service_error_rules::{assert_validation_invariants, clause, message_of, one};

/// A benefit id no catalog holds, in the form the modelled `BenefitId` pattern admits
/// (`^(arn:.+|ben-[0-9a-z]{14})$`).
const UNKNOWN_BENEFIT: &str = "ben-00000000000000";

/// Build one request body from `base` with `change` applied to it.
fn with(base: &Value, change: impl FnOnce(&mut Value)) -> Value {
    let mut body = base.clone();
    change(&mut body);
    body
}

/// Drop one member from a request body, which is one way a second request can differ
/// from the first.
fn without(base: &Value, member: &str) -> Value {
    with(base, |body| {
        body.as_object_mut()
            .expect("a request body is a JSON object")
            .remove(member);
    })
}

/// A request body with `token` as its `ClientToken`.
fn under(body: &Value, token: &str) -> Value {
    with(body, |body| body["ClientToken"] = json!(token))
}

/// Assert `out` is the refusal a reused `ClientToken` carrying a different request earns:
/// the modelled `ConflictException`, 409, in AWS's words for this error class.
fn assert_mismatch(case: &str, status: u16, out: &Value) {
    assert_eq!(
        status, 409,
        "case {case:?}: reusing a spent ClientToken for a different request must answer 409, got {status} {out:?}"
    );
    assert_eq!(
        error_code(out),
        "ConflictException",
        "case {case:?}: expected ConflictException, got {out:?}"
    );
    assert_eq!(
        error_message(out),
        IDEMPOTENT_PARAMETER_MISMATCH,
        "case {case:?}: expected the idempotency-mismatch message, got {out:?}"
    );
}

/// Every application id the catalog holds, so a refused create can be shown to have
/// created nothing.
async fn stored_ids(harness: &Harness, case: &str) -> Vec<String> {
    let listed = harness
        .ok(
            case,
            "ListBenefitApplications",
            &json!({ "Catalog": CATALOG }),
        )
        .await;
    let mut ids: Vec<String> = listed["BenefitApplicationSummaries"]
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .map(|summary| text(case, summary, "Id"))
        .collect();
    ids.sort();
    ids
}

/// A create reusing a spent `ClientToken` with any different member is refused and
/// creates nothing — while the same request under a fresh token is accepted, so what is
/// refused is the token reuse and not the member that changed.
#[tokio::test]
async fn a_create_reusing_a_spent_token_for_a_different_request_is_refused() {
    let harness = Harness::new();
    let active: Vec<String> = harness
        .benefits(CATALOG)
        .await
        .iter()
        .filter(|benefit| benefit["Status"] == json!("ACTIVE"))
        .map(|benefit| text("seed", benefit, "Id"))
        .collect();
    assert!(
        active.len() >= 2,
        "the seeded catalog must offer at least two ACTIVE benefits, got {active:?}"
    );
    let (first_benefit, other_benefit) = (&active[0], &active[1]);
    let one_resource = format!("arn:aws:s3:{REGION}:{ACCOUNT}:bucket/benefits-one");
    let another_resource = format!("arn:aws:s3:{REGION}:{ACCOUNT}:bucket/benefits-two");

    // The create every row replays the token of: a request carrying every member the
    // operation binds, so a row can differ in any one of them. The details document
    // names no field the seeded `BenefitRequestSchema`s declare, so it satisfies every
    // benefit's schema.
    let base = json!({
        "Catalog": CATALOG,
        "BenefitIdentifier": first_benefit,
        "Name": "northstar",
        "Description": "the first request",
        "FulfillmentTypes": ["CASH"],
        "BenefitApplicationDetails": { "Notes": "spring", "Round": 1 },
        "Tags": [{ "Key": "team", "Value": "alliances" }],
        "AssociatedResources": [one_resource, another_resource],
        "PartnerContacts": [{ "Email": "ada@example.com", "FirstName": "Ada" }],
        "FileDetails": [{ "FileURI": "s3://b/first.csv" }],
    });

    // (case, the second request, what that request answers under a FRESH token)
    let rows: Vec<(&str, Value, u16)> = vec![
        (
            "another benefit of the same catalog",
            with(&base, |body| body["BenefitIdentifier"] = json!(other_benefit)),
            200,
        ),
        (
            "a benefit no catalog holds",
            with(&base, |body| body["BenefitIdentifier"] = json!(UNKNOWN_BENEFIT)),
            404,
        ),
        (
            "a different Name",
            with(&base, |body| body["Name"] = json!("northstar-ii")),
            200,
        ),
        (
            "a different Description",
            with(&base, |body| body["Description"] = json!("the second request")),
            200,
        ),
        ("no Description at all", without(&base, "Description"), 200),
        (
            "another FulfillmentType",
            with(&base, |body| body["FulfillmentTypes"] = json!(["CREDITS"])),
            200,
        ),
        (
            "one more FulfillmentType",
            with(&base, |body| body["FulfillmentTypes"] = json!(["CASH", "CREDITS"])),
            200,
        ),
        (
            "a different value in BenefitApplicationDetails",
            with(&base, |body| {
                body["BenefitApplicationDetails"] = json!({ "Notes": "summer", "Round": 1 })
            }),
            200,
        ),
        (
            "a different TYPE in BenefitApplicationDetails",
            with(&base, |body| {
                body["BenefitApplicationDetails"] = json!({ "Notes": "spring", "Round": "1" })
            }),
            200,
        ),
        (
            "one more member in BenefitApplicationDetails",
            with(&base, |body| {
                body["BenefitApplicationDetails"] =
                    json!({ "Notes": "spring", "Round": 1, "Owner": "ada" })
            }),
            200,
        ),
        (
            "a different tag value",
            with(&base, |body| {
                body["Tags"] = json!([{ "Key": "team", "Value": "marketing" }])
            }),
            200,
        ),
        (
            "one more tag",
            with(&base, |body| {
                body["Tags"] = json!([
                    { "Key": "team", "Value": "alliances" },
                    { "Key": "stage", "Value": "draft" },
                ])
            }),
            200,
        ),
        ("no Tags at all", without(&base, "Tags"), 200),
        (
            "fewer associated resources",
            with(&base, |body| {
                body["AssociatedResources"] = json!([one_resource])
            }),
            200,
        ),
        (
            "the same associated resources in another order",
            with(&base, |body| {
                body["AssociatedResources"] = json!([another_resource, one_resource])
            }),
            200,
        ),
        (
            "a different partner contact",
            with(&base, |body| {
                body["PartnerContacts"] = json!([{ "Email": "grace@example.com", "FirstName": "Grace" }])
            }),
            200,
        ),
        (
            "one more member on the partner contact",
            with(&base, |body| {
                body["PartnerContacts"] = json!([{
                    "Email": "ada@example.com",
                    "FirstName": "Ada",
                    "LastName": "Lovelace",
                }])
            }),
            200,
        ),
        (
            "a different file",
            with(&base, |body| {
                body["FileDetails"] = json!([{ "FileURI": "s3://b/second.csv" }])
            }),
            200,
        ),
        ("no files at all", without(&base, "FileDetails"), 200),
    ];

    for (index, (case, second, fresh_status)) in rows.iter().enumerate() {
        let token = format!("mismatch-{index}");
        let first = harness.create(case, &under(&base, &token)).await;
        let id = text(case, &first, "Id");
        let after_first = harness.get(case, &id).await;

        // The IDENTICAL request still replays the first answer: the mismatch rule does
        // not cost the retry the token exists for.
        let replay = harness.create(case, &under(&base, &token)).await;
        assert_eq!(
            replay, first,
            "case {case:?}: the identical request must replay the first answer {first:?}, got {replay:?}"
        );

        let before_ids = stored_ids(&harness, case).await;
        let (status, out) = harness
            .call("CreateBenefitApplication", &under(second, &token))
            .await;
        assert_mismatch(case, status, &out);
        assert_eq!(
            stored_ids(&harness, case).await,
            before_ids,
            "case {case:?}: a refused create must create nothing"
        );
        let after_refusal = harness.get(case, &id).await;
        assert_eq!(
            after_refusal, after_first,
            "case {case:?}: a refused create must leave the first application alone, expected {after_first:?}, got {after_refusal:?}"
        );

        // The very same request under a FRESH token: what the token reuse refused is the
        // reuse, so a request this service accepts is accepted here, and one naming a
        // benefit that does not exist is the 404 it always was.
        let fresh = under(second, &format!("fresh-{index}"));
        let (status, out) = harness.call("CreateBenefitApplication", &fresh).await;
        assert_eq!(
            status, *fresh_status,
            "case {case:?}: under a fresh token the same request must answer {fresh_status}, got {status} {out:?}"
        );
        if *fresh_status == 200 {
            assert_ne!(
                out["Id"], first["Id"],
                "case {case:?}: a fresh token must mint a new application, got {out:?}"
            );
        } else {
            assert_eq!(
                error_code(&out),
                "ResourceNotFoundException",
                "case {case:?}: expected ResourceNotFoundException, got {out:?}"
            );
        }
    }
}

/// One `ClientToken`-carrying write request: the body is built from the application it
/// names, that application's current `Revision`, and the token under test.
type BodyOf = fn(&str, &str, &str) -> Value;

/// Every other operation that carries a `ClientToken` refuses a spent token on a
/// different request too, and writes nothing — the same rule the create applies, wherever
/// a token is spent.
#[tokio::test]
async fn every_token_carrying_write_refuses_a_spent_token_for_a_different_request() {
    // (case, operation, submit the application first, the first request, the second)
    let rows: [(&str, &str, bool, BodyOf, BodyOf); 7] = [
        (
            "an update naming a different Name",
            "UpdateBenefitApplication",
            false,
            |id, revision, token| {
                json!({
                    "Catalog": CATALOG,
                    "ClientToken": token,
                    "Identifier": id,
                    "Revision": revision,
                    "Name": "updated-once",
                })
            },
            |id, revision, token| {
                json!({
                    "Catalog": CATALOG,
                    "ClientToken": token,
                    "Identifier": id,
                    "Revision": revision,
                    "Name": "updated-twice",
                })
            },
        ),
        (
            "an update carrying a member the first did not",
            "UpdateBenefitApplication",
            false,
            |id, revision, token| {
                json!({
                    "Catalog": CATALOG,
                    "ClientToken": token,
                    "Identifier": id,
                    "Revision": revision,
                    "Name": "updated-once",
                })
            },
            |id, revision, token| {
                json!({
                    "Catalog": CATALOG,
                    "ClientToken": token,
                    "Identifier": id,
                    "Revision": revision,
                    "Name": "updated-once",
                    "Description": "and a description",
                })
            },
        ),
        (
            "an update naming a different document",
            "UpdateBenefitApplication",
            false,
            |id, revision, token| {
                json!({
                    "Catalog": CATALOG,
                    "ClientToken": token,
                    "Identifier": id,
                    "Revision": revision,
                    "BenefitApplicationDetails": { "Notes": "spring" },
                })
            },
            |id, revision, token| {
                json!({
                    "Catalog": CATALOG,
                    "ClientToken": token,
                    "Identifier": id,
                    "Revision": revision,
                    "BenefitApplicationDetails": { "Notes": "autumn" },
                })
            },
        ),
        (
            "an amendment naming a different value",
            "AmendBenefitApplication",
            false,
            |id, revision, token| {
                json!({
                    "Catalog": CATALOG,
                    "ClientToken": token,
                    "Identifier": id,
                    "Revision": revision,
                    "AmendmentReason": "a correction",
                    "Amendments": [{ "FieldPath": "Name", "NewValue": "amended-once" }],
                })
            },
            |id, revision, token| {
                json!({
                    "Catalog": CATALOG,
                    "ClientToken": token,
                    "Identifier": id,
                    "Revision": revision,
                    "AmendmentReason": "a correction",
                    "Amendments": [{ "FieldPath": "Name", "NewValue": "amended-twice" }],
                })
            },
        ),
        (
            "an amendment naming a different reason",
            "AmendBenefitApplication",
            false,
            |id, revision, token| {
                json!({
                    "Catalog": CATALOG,
                    "ClientToken": token,
                    "Identifier": id,
                    "Revision": revision,
                    "AmendmentReason": "the partner corrected the figures",
                    "Amendments": [{ "FieldPath": "Description", "NewValue": "amended" }],
                })
            },
            |id, revision, token| {
                json!({
                    "Catalog": CATALOG,
                    "ClientToken": token,
                    "Identifier": id,
                    "Revision": revision,
                    "AmendmentReason": "AWS asked for a correction",
                    "Amendments": [{ "FieldPath": "Description", "NewValue": "amended" }],
                })
            },
        ),
        (
            "a cancellation naming a different reason",
            "CancelBenefitApplication",
            false,
            |id, _revision, token| {
                json!({
                    "Catalog": CATALOG,
                    "ClientToken": token,
                    "Identifier": id,
                    "Reason": "no longer needed",
                })
            },
            |id, _revision, token| {
                json!({
                    "Catalog": CATALOG,
                    "ClientToken": token,
                    "Identifier": id,
                    "Reason": "the customer withdrew",
                })
            },
        ),
        (
            "a recall naming a different reason",
            "RecallBenefitApplication",
            true,
            |id, _revision, token| {
                json!({
                    "Catalog": CATALOG,
                    "ClientToken": token,
                    "Identifier": id,
                    "Reason": "more detail needed",
                })
            },
            |id, _revision, token| {
                json!({
                    "Catalog": CATALOG,
                    "ClientToken": token,
                    "Identifier": id,
                    "Reason": "the figures were wrong",
                })
            },
        ),
    ];

    let harness = Harness::new();
    let benefit_id = text("seed", &harness.active_benefit().await, "Id");
    for (index, (case, operation, submit_first, first_of, second_of)) in rows.iter().enumerate() {
        let created = harness
            .create(
                case,
                &json!({
                    "Catalog": CATALOG,
                    "ClientToken": format!("seed-{index}"),
                    "BenefitIdentifier": benefit_id,
                    "Name": "demo",
                    "Description": "demo app",
                }),
            )
            .await;
        let id = text(case, &created, "Id");
        if *submit_first {
            harness
                .ok(
                    case,
                    "SubmitBenefitApplication",
                    &json!({ "Catalog": CATALOG, "Identifier": id }),
                )
                .await;
        }

        let revision = text(case, &harness.get(case, &id).await, "Revision");
        let token = format!("spent-{index}");
        let first_body = first_of(&id, &revision, &token);
        let first = harness.ok(case, operation, &first_body).await;
        let after_first = harness.get(case, &id).await;

        let (status, out) = harness
            .call(operation, &second_of(&id, &revision, &token))
            .await;
        assert_mismatch(case, status, &out);
        let after_refusal = harness.get(case, &id).await;
        assert_eq!(
            after_refusal, after_first,
            "case {case:?}: a refused write must change nothing, expected {after_first:?}, got {after_refusal:?}"
        );

        // The identical request still replays what the first call reported.
        let replay = harness.ok(case, operation, &first_body).await;
        assert_eq!(
            replay, first,
            "case {case:?}: the identical request must replay the first answer {first:?}, got {replay:?}"
        );
        let after_replay = harness.get(case, &id).await;
        assert_eq!(
            after_replay, after_first,
            "case {case:?}: the replay must change nothing, expected {after_first:?}, got {after_replay:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// A document value's JSON type is part of the request
// ---------------------------------------------------------------------------

/// A JSON number parsed from the text a request carries, for a form `json!` has no
/// literal of its own for (`1e1`).
fn number(text: &str) -> Value {
    let value: Value = serde_json::from_str(text)
        .unwrap_or_else(|error| panic!("{text:?} must parse as JSON: {error}"));
    assert!(
        value.is_number(),
        "{text:?} must parse as a JSON number, got {value:?}"
    );
    value
}

/// Every number a document holds, as `f64`.
///
/// What a round-trip read is compared by: the wire carries a number's VALUE, and a JSON
/// writer is free to write one value with or without a decimal point, so the text the
/// reader reports is not what the assertion is about.
fn numbers(document: &Value) -> Vec<f64> {
    match document {
        Value::Number(value) => value.as_f64().into_iter().collect(),
        Value::Array(items) => items.iter().flat_map(numbers).collect(),
        Value::Object(members) => members.values().flat_map(numbers).collect(),
        _ => Vec::new(),
    }
}

/// One placement of the number under test: its name, and the document it builds around
/// that number.
type Placement = (&'static str, fn(&Value) -> Value);

/// Where in a `BenefitApplicationDetails` document the number under test sits, since the
/// rule is about the document's VALUES and holds wherever one of them is a number.
///
/// `RequestedAmount` is a field the seeded `BenefitRequestSchema`s declare as a JSON
/// `number` (`state::SEEDED_BENEFITS`), and every form below is a number, so both
/// requests of a row satisfy the requested benefit's schema and the only difference
/// between them is the number itself.
const PLACEMENTS: [Placement; 3] = [
    ("a top-level member", |value| {
        json!({ "RequestedAmount": value })
    }),
    ("a member of a nested object", |value| {
        json!({ "Breakdown": { "RequestedAmount": value } })
    }),
    ("an element of an array", |value| {
        json!({ "Installments": [value] })
    }),
];

/// The pairs of numbers two requests differ by, each with whether they are the SAME value:
/// `false` is a different request, which a spent token is refused for, and `true` is the
/// same request, which it replays.
///
/// A number's JSON type is part of its value here, as it is in the value the service
/// stores and compares a later write against: an integer and the float that equals it are
/// different values, while one float written two ways — including the negative zero, which
/// EQUALS zero — is one value.
fn number_pairs() -> Vec<(&'static str, Value, Value, bool)> {
    vec![
        (
            "an integer and the float that equals it",
            json!(1),
            json!(1.0),
            false,
        ),
        (
            "a negative integer and the float that equals it",
            json!(-1),
            json!(-1.0),
            false,
        ),
        ("zero and the float zero", json!(0), json!(0.0), false),
        (
            "an integer and that value written with an exponent",
            json!(10),
            number("1e1"),
            false,
        ),
        ("two different integers", json!(1), json!(2), false),
        ("two different floats", json!(1.5), json!(2.5), false),
        ("the same integer twice", json!(1), json!(1), true),
        ("the same float twice", json!(1.0), json!(1.0), true),
        (
            "the float zero and the negative zero that equals it",
            json!(0.0),
            number("-0.0"),
            true,
        ),
        (
            "one float written plainly and with an exponent",
            json!(1000.0),
            number("1e3"),
            true,
        ),
    ]
}

/// A create tells a document's number from a number of another JSON type that has the
/// same digits: the second request is a DIFFERENT request, refused and creating nothing,
/// while the same document under a fresh token is created and stored.
#[tokio::test]
async fn a_create_tells_a_number_from_another_number_of_the_same_digits() {
    let harness = Harness::new();
    let benefit_id = text("seed", &harness.active_benefit().await, "Id");

    for (placement_index, (placement, build)) in PLACEMENTS.iter().enumerate() {
        for (row, (difference, first_number, second_number, same_request)) in
            number_pairs().iter().enumerate()
        {
            let case = format!("{difference}, at {placement}");
            let token = format!("number-{placement_index}-{row}");
            let request = |details: &Value, token: &str| {
                json!({
                    "Catalog": CATALOG,
                    "ClientToken": token,
                    "BenefitIdentifier": benefit_id,
                    "Name": "numeric-identity",
                    "BenefitApplicationDetails": details,
                })
            };
            let second_details = build(second_number);

            let first = harness
                .create(&case, &request(&build(first_number), &token))
                .await;
            let before_ids = stored_ids(&harness, &case).await;
            let (status, out) = harness
                .call("CreateBenefitApplication", &request(&second_details, &token))
                .await;

            if *same_request {
                assert_eq!(
                    status, 200,
                    "case {case:?}: the same request must replay the first answer, got {status} {out:?}"
                );
                assert_eq!(
                    out, first,
                    "case {case:?}: expected the first answer {first:?}, got {out:?}"
                );
            } else {
                assert_mismatch(&case, status, &out);
            }
            assert_eq!(
                stored_ids(&harness, &case).await,
                before_ids,
                "case {case:?}: a replayed or refused create must create nothing"
            );

            if *same_request {
                continue;
            }

            // Under a FRESH token the refused request is one this service serves: it mints
            // its own application and stores the document it carried, which is what the
            // hollow replay dropped.
            let fresh = harness
                .create(
                    &case,
                    &request(
                        &second_details,
                        &format!("fresh-number-{placement_index}-{row}"),
                    ),
                )
                .await;
            assert_ne!(
                fresh["Id"], first["Id"],
                "case {case:?}: a fresh token must mint a new application, got {fresh:?}"
            );
            let stored = harness.get(&case, &text(&case, &fresh, "Id")).await;
            assert_eq!(
                numbers(&stored["BenefitApplicationDetails"]),
                numbers(&second_details),
                "case {case:?}: expected the document {second_details:?} to be stored, got {:?}",
                stored["BenefitApplicationDetails"]
            );
        }
    }
}

/// The update path tells the same two documents apart: a spent token carrying the float
/// where the first carried the integer is a different request, refused with nothing
/// written — and the same document under a fresh token is a change the update applies,
/// which is what moves the revision.
#[tokio::test]
async fn an_update_tells_a_number_from_another_number_of_the_same_digits() {
    let harness = Harness::new();
    let benefit_id = text("seed", &harness.active_benefit().await, "Id");

    for (index, (placement, build)) in PLACEMENTS.iter().enumerate() {
        let case = format!("an update whose number sits at {placement}");
        let created = harness
            .create(
                &case,
                &json!({
                    "Catalog": CATALOG,
                    "ClientToken": format!("update-seed-{index}"),
                    "BenefitIdentifier": benefit_id,
                    "Name": "numeric-identity",
                }),
            )
            .await;
        let id = text(&case, &created, "Id");
        let revision = text(&case, &harness.get(&case, &id).await, "Revision");
        let token = format!("update-spent-{index}");
        let request = |details: &Value, revision: &str, token: &str| {
            json!({
                "Catalog": CATALOG,
                "ClientToken": token,
                "Identifier": id,
                "Revision": revision,
                "BenefitApplicationDetails": details,
            })
        };

        let first_body = request(&build(&json!(1)), &revision, &token);
        let first = harness
            .ok(&case, "UpdateBenefitApplication", &first_body)
            .await;
        let after_first = harness.get(&case, &id).await;
        let applied_revision = text(&case, &after_first, "Revision");
        assert_ne!(
            applied_revision, revision,
            "case {case:?}: the first update must move the revision, got {after_first:?}"
        );

        let (status, out) = harness
            .call(
                "UpdateBenefitApplication",
                &request(&build(&json!(1.0)), &revision, &token),
            )
            .await;
        assert_mismatch(&case, status, &out);
        let after_refusal = harness.get(&case, &id).await;
        assert_eq!(
            after_refusal, after_first,
            "case {case:?}: a refused update must write nothing, expected {after_first:?}, got {after_refusal:?}"
        );

        // The identical request still replays what the first call reported.
        let replay = harness
            .ok(&case, "UpdateBenefitApplication", &first_body)
            .await;
        assert_eq!(
            replay, first,
            "case {case:?}: the identical request must replay the first answer {first:?}, got {replay:?}"
        );

        // The float document IS a change to the stored integer one, so under a fresh token
        // the update applies it and the revision moves.
        let applied = harness
            .ok(
                &case,
                "UpdateBenefitApplication",
                &request(
                    &build(&json!(1.0)),
                    &applied_revision,
                    &format!("update-fresh-{index}"),
                ),
            )
            .await;
        assert_ne!(
            applied["Revision"],
            json!(applied_revision),
            "case {case:?}: the float document must be applied and move the revision, got {applied:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// A document's depth is not the end of its identity
// ---------------------------------------------------------------------------

/// One way of reaching a depth, so the rule below is not pinned on one shape of nesting.
type Form = (&'static str, fn(usize, &Value) -> Value);

/// A document nesting exactly `levels` levels through objects, `leaf` at the bottom (the
/// leaf is itself a level).
fn objects(levels: usize, leaf: &Value) -> Value {
    (1..levels).fold(leaf.clone(), |inner, _| json!({ "n": inner }))
}

/// The same depth reached through arrays, under one object step — the top of a document
/// the seeded benefit's `BenefitRequestSchema` declares as an object.
fn arrays(levels: usize, leaf: &Value) -> Value {
    let inner = (2..levels).fold(leaf.clone(), |inner, _| json!([inner]));
    json!({ "d": inner })
}

/// The same depth reached through objects and arrays alternating, under one object step.
fn alternating(levels: usize, leaf: &Value) -> Value {
    let inner = (2..levels).fold(leaf.clone(), |inner, step| {
        if step % 2 == 0 {
            json!([inner])
        } else {
            json!({ "n": inner })
        }
    });
    json!({ "d": inner })
}

/// Every form the nesting below is driven through.
const FORMS: [Form; 3] = [
    ("objects", objects),
    ("arrays", arrays),
    ("objects and arrays alternating", alternating),
];

/// The value a chain bottoms out in unless a row says otherwise.
fn leaf() -> Value {
    json!("leaf")
}

/// One pair of documents: the one a request stores, and the DEEPER one a second request
/// carries in its place.
struct DepthPair {
    case: String,
    /// A document nesting no deeper than the bound, so the first request is served.
    stored: Value,
    /// A document nesting PAST the bound, so it is a different request and, judged on its
    /// own, a document this service refuses.
    deeper: Value,
}

/// The document pairs the two tables below run: for each form, the three places the two
/// documents can part company — at the deepest level a stored document may reach (the
/// deeper one putting a subtree where the stored one has an explicit `null`), one level
/// below it, and far below it.
fn depth_pairs() -> Vec<DepthPair> {
    let mut rows = Vec::new();
    for (form, nest) in FORMS {
        rows.push(DepthPair {
            case: format!("{form}: a subtree where the stored document has null"),
            stored: nest(MAX_DETAILS_DEPTH, &json!(null)),
            deeper: nest(MAX_DETAILS_DEPTH, &json!({ "x": "y" })),
        });
        rows.push(DepthPair {
            case: format!("{form}: one level deeper than the stored document"),
            stored: nest(MAX_DETAILS_DEPTH, &leaf()),
            deeper: nest(MAX_DETAILS_DEPTH + 1, &leaf()),
        });
        rows.push(DepthPair {
            case: format!("{form}: far deeper than the stored document"),
            stored: nest(MAX_DETAILS_DEPTH, &leaf()),
            deeper: nest(MAX_DETAILS_DEPTH * 2, &leaf()),
        });
    }
    rows
}

/// Assert `out` is the refusal the document's own depth earns: the modelled
/// `ValidationException`, 400, naming `BenefitApplicationDetails` and the depth
/// requirement through the AWS validation envelope.
fn assert_depth_refusal(case: &str, status: u16, out: &Value) {
    assert_eq!(
        status, 400,
        "case {case:?}: a document past the depth bound must answer 400, got {status} {out:?}"
    );
    assert_eq!(
        error_code(out),
        "ValidationException",
        "case {case:?}: expected ValidationException, got {out:?}"
    );
    let message = message_of(out).unwrap_or_else(|| {
        panic!("case {case:?}: the refusal carries no modelled Message member: {out:?}")
    });
    assert_eq!(
        message,
        one(&clause(MEMBER_PATH, &depth_requirement())),
        "case {case:?}: expected the envelope over the depth clause, got {message:?}"
    );
    assert_validation_invariants(case, &message);
}

/// A create whose `ClientToken` was spent on a create carrying ANOTHER document is a
/// different request even where the two documents part company below the depth a stored
/// document is held to: it is refused as the token reuse, creates nothing and leaves the
/// first application's document exactly as it was — while the identical request still
/// replays, and the deeper document under a FRESH token is answered about its own depth,
/// so it is neither stored nor dropped into somebody else's success.
#[tokio::test]
async fn a_create_tells_a_document_from_one_nesting_past_the_depth_bound() {
    let harness = Harness::new();
    let benefit_id = text("seed", &harness.active_benefit().await, "Id");
    let body = |details: &Value, token: &str| {
        json!({
            "Catalog": CATALOG,
            "ClientToken": token,
            "BenefitIdentifier": benefit_id,
            "Name": "depth-identity",
            "BenefitApplicationDetails": details,
        })
    };

    for (index, pair) in depth_pairs().iter().enumerate() {
        let case = pair.case.as_str();
        let token = format!("depth-create-{index}");
        let first_body = body(&pair.stored, &token);
        let first = harness.create(case, &first_body).await;
        let id = text(case, &first, "Id");
        let stored = harness.get(case, &id).await;
        assert_eq!(
            stored["BenefitApplicationDetails"], pair.stored,
            "case {case:?}: the first create must store the document it carried, got {:?}",
            stored["BenefitApplicationDetails"]
        );
        let before_ids = stored_ids(&harness, case).await;

        let (status, out) = harness
            .call("CreateBenefitApplication", &body(&pair.deeper, &token))
            .await;
        assert_mismatch(case, status, &out);
        assert_eq!(
            stored_ids(&harness, case).await,
            before_ids,
            "case {case:?}: a refused create must create nothing"
        );
        let after = harness.get(case, &id).await;
        assert_eq!(
            after, stored,
            "case {case:?}: a refused create must leave the first application alone, expected {stored:?}, got {after:?}"
        );

        // The request the token WAS spent on still replays what the first call reported:
        // telling the two documents apart does not cost the retry the token exists for.
        let replay = harness.create(case, &first_body).await;
        assert_eq!(
            replay, first,
            "case {case:?}: the identical request must replay {first:?}, got {replay:?}"
        );

        let (status, out) = harness
            .call(
                "CreateBenefitApplication",
                &body(&pair.deeper, &format!("depth-create-fresh-{index}")),
            )
            .await;
        assert_depth_refusal(case, status, &out);
    }
}

/// The update path tells the same two documents apart: a spent token carrying the deeper
/// document is refused with nothing written, the identical request still replays, and the
/// deeper document under a fresh token is answered about its own depth.
#[tokio::test]
async fn an_update_tells_a_document_from_one_nesting_past_the_depth_bound() {
    let harness = Harness::new();
    let benefit_id = text("seed", &harness.active_benefit().await, "Id");

    for (index, pair) in depth_pairs().iter().enumerate() {
        let case = pair.case.as_str();
        let created = harness
            .create(
                case,
                &json!({
                    "Catalog": CATALOG,
                    "ClientToken": format!("depth-update-seed-{index}"),
                    "BenefitIdentifier": benefit_id,
                    "Name": "depth-identity",
                }),
            )
            .await;
        let id = text(case, &created, "Id");
        let revision = text(case, &harness.get(case, &id).await, "Revision");
        let body = |details: &Value, revision: &str, token: &str| {
            json!({
                "Catalog": CATALOG,
                "ClientToken": token,
                "Identifier": id,
                "Revision": revision,
                "BenefitApplicationDetails": details,
            })
        };

        let token = format!("depth-update-{index}");
        let first_body = body(&pair.stored, &revision, &token);
        let first = harness
            .ok(case, "UpdateBenefitApplication", &first_body)
            .await;
        let after_first = harness.get(case, &id).await;
        assert_eq!(
            after_first["BenefitApplicationDetails"], pair.stored,
            "case {case:?}: the first update must store the document it carried, got {:?}",
            after_first["BenefitApplicationDetails"]
        );

        let (status, out) = harness
            .call(
                "UpdateBenefitApplication",
                &body(&pair.deeper, &revision, &token),
            )
            .await;
        assert_mismatch(case, status, &out);
        let after_refusal = harness.get(case, &id).await;
        assert_eq!(
            after_refusal, after_first,
            "case {case:?}: a refused update must write nothing, expected {after_first:?}, got {after_refusal:?}"
        );

        let replay = harness
            .ok(case, "UpdateBenefitApplication", &first_body)
            .await;
        assert_eq!(
            replay, first,
            "case {case:?}: the identical request must replay {first:?}, got {replay:?}"
        );

        // Under a fresh token, naming the revision the record is now at, the deeper
        // document is answered about its own depth.
        let applied_revision = text(case, &after_first, "Revision");
        let (status, out) = harness
            .call(
                "UpdateBenefitApplication",
                &body(
                    &pair.deeper,
                    &applied_revision,
                    &format!("depth-update-fresh-{index}"),
                ),
            )
            .await;
        assert_depth_refusal(case, status, &out);
    }
}

/// `value` as the `Document` an input member carries for it.
///
/// The documents fingerprinted below are structure only — what a number's own identity is
/// worth is stated by the tables above — so a number here would be a row nothing in this
/// section writes.
fn document(value: &Value) -> Document {
    match value {
        Value::Null => Document::Null,
        Value::Bool(flag) => Document::Bool(*flag),
        Value::String(text) => Document::String(text.clone()),
        Value::Number(number) => Document::Number(Number::Float(
            number
                .as_f64()
                .unwrap_or_else(|| panic!("{number} must be readable as a number")),
        )),
        Value::Array(items) => Document::Array(items.iter().map(document).collect()),
        Value::Object(members) => Document::Object(
            members
                .iter()
                .map(|(name, member)| (name.clone(), document(member)))
                .collect(),
        ),
    }
}

/// The identity a `ClientToken`-carrying request whose only member is `details` is judged
/// by.
fn fingerprint(details: &Value) -> String {
    request_fingerprint(vec![(
        DETAILS_MEMBER,
        Some(fingerprint_value(&document(details))),
    )])
}

/// Two documents this service holds as different values are two requests, and one document
/// is one request — at every depth, including below the bound a stored document is held to,
/// which a request's identity is taken before the document guards have judged.
///
/// The rows span where the two documents part company (at the deepest level a stored
/// document may reach and below it), what the difference IS there (a null against a
/// subtree, one leaf against another, a chain against a longer one), the form the nesting
/// takes, and whether the pair is one value or two.
#[test]
fn a_document_is_its_own_request_at_every_depth() {
    // (case, one document, the other, whether the two are the SAME value)
    let mut rows: Vec<(String, Value, Value, bool)> = Vec::new();
    for (form, nest) in FORMS {
        // Past the depth bound: the levels a stored document never reaches, and the ones
        // the identity must still cover, because a document is fingerprinted before its
        // own depth is judged.
        let past = MAX_DETAILS_DEPTH + 1;
        rows.push((
            format!("{form}: two documents past the bound, differing in their deepest value"),
            nest(past, &json!("a")),
            nest(past, &json!("b")),
            false,
        ));
        rows.push((
            format!("{form}: past the bound, a null where the other carries a string"),
            nest(past, &json!(null)),
            nest(past, &json!("a")),
            false,
        ));
        rows.push((
            format!("{form}: past the bound against a chain that nests further still"),
            nest(past, &leaf()),
            nest(MAX_DETAILS_DEPTH * 2, &leaf()),
            false,
        ));
        rows.push((
            format!("{form}: past the bound, the same document twice"),
            nest(past, &leaf()),
            nest(past, &leaf()),
            true,
        ));
        // At the bound: the deepest pairs a stored document can be one of.
        rows.push((
            format!("{form}: at the bound, differing in their deepest value"),
            nest(MAX_DETAILS_DEPTH, &json!("a")),
            nest(MAX_DETAILS_DEPTH, &json!("b")),
            false,
        ));
        rows.push((
            format!("{form}: at the bound, a null where the other carries a subtree"),
            nest(MAX_DETAILS_DEPTH, &json!(null)),
            nest(MAX_DETAILS_DEPTH, &json!({ "x": "y" })),
            false,
        ));
        rows.push((
            format!("{form}: at the bound, the same document twice"),
            nest(MAX_DETAILS_DEPTH, &leaf()),
            nest(MAX_DETAILS_DEPTH, &leaf()),
            true,
        ));
    }

    for (case, left, right, same_value) in rows {
        let (left_print, right_print) = (fingerprint(&left), fingerprint(&right));
        if same_value {
            assert_eq!(
                left_print, right_print,
                "case {case:?}: one document must be one request, got {left_print} and {right_print}"
            );
        } else {
            assert_ne!(
                left_print, right_print,
                "case {case:?}: two documents must be two requests, got {left_print} for both"
            );
        }
    }
}
