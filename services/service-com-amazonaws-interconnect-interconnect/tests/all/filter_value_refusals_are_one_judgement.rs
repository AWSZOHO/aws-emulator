// SPDX-License-Identifier: CC0-1.0

//! The ONE judgement that turns a verdict about the VALUE a union member carries into a
//! refusal, driven over the wire through the shared [`crate::emulator`] harness for the
//! members a LISTING carries as a filter.
//!
//! RULE under test: the verdict about the value a request's `Provider` or `AttachPoint`
//! member carries is mapped onto the calling operation's error channel in ONE place, so
//! every operation that reads that union refuses the same value with the same status, the
//! same class and the same sentence — the modelled `InterconnectValidationException`
//! under HTTP 400, worded by the verdict itself — and the operation decides only which
//! variant of its own modelled channel the refusal travels in. A value those same
//! modelled constraints ADMIT is not refused by that judgement at all: a filter goes on
//! to select on it.
//!
//! This is the suite for the shared MAPPING rather than for the bounds themselves, so
//! each row is driven through an operation on each side of what used to be a hand-rolled
//! copy: the `provider` filter through both listings that read that union, and the
//! `attachPoint` filter through the listing beside `CreateConnection`, a writer that
//! reaches the same verdict. The expected sentence is taken from the crate's own verdict
//! functions rather than written out here, so a refusal that stops carrying the shared
//! verdict's wording fails the suite.
//!
//! The rows differ along what the rule generalises over: the union, the member the value
//! arrived in, the WAY the value leaves that member's modelled constraints (its length
//! past each published bound, its field structure, its alphabet), the operation that
//! carried the union, and the Region the request is signed for.
//!
//! The constraints the rows are built from are the model's:
//! `smithy_query(query="shape",shape="Provider")` gives both members' targets
//! `@length(max: 32)`, and `smithy_query(query="shape",shape="AttachPoint")` gives `arn`
//! `@length(59, 150)` with a connection-ARN pattern and `directConnectGateway`
//! `@length(36, 36)` with a hyphenated-UUID pattern.

use serde_json::{json, Value};

use service_com_amazonaws_interconnect_interconnect::ops::types::{AttachPoint, Provider};
use service_com_amazonaws_interconnect_interconnect::state::{
    attach_point_violation, provider_violation,
};

use crate::emulator::{
    code, create_request, create_with_tag_member, message, placements_in, text, Emulator,
    SIGNING_NAME,
};

/// The two Regions the rows sign their requests for, so the rule is checked across the
/// Region the request addresses as well as across the value.
const REGIONS: [&str; 2] = ["us-east-1", "eu-west-1"];

/// The error every operation of this service models for a fault in its own input.
const VALIDATION_CODE: &str = "InterconnectValidationException";

/// The `@length` ceiling the model gives the target of both `Provider` members
/// (`smithy_query(query="shape",shape="Provider")` -> both targets `@length(max: 32)`).
const PROVIDER_NAME_MAX_LENGTH: usize = 32;

/// The `@length` the model gives `AttachPoint$arn`
/// (`smithy_query(query="shape",shape="AttachPoint")`: `@length(59, 150)`).
const ARN_LENGTH: (usize, usize) = (59, 150);

/// The `@length` the model gives `AttachPoint$directConnectGateway`, one value because
/// that member is modelled `@length(36, 36)`.
const GATEWAY_LENGTH: usize = 36;

/// A gateway id of the modelled length spelled the way the member's pattern spells one,
/// which the account does not hold: well-formed, and naming nothing.
const WELL_FORMED_GATEWAY: &str = "7b2c3d4e-5f60-4a7b-8c9d-0e1f2a3b4c5d";

/// The account every ARN this emulator mints carries.
const ACCOUNT_ID: &str = engine::EMULATOR_ACCOUNT_ID;

/// A multi-byte character, so a row can send a name whose BYTE count and CHARACTER count
/// differ — `@length` counts characters.
const MULTIBYTE: char = 'ß';

/// `ListConnections` and `ListEnvironments` filtered by `provider`, with the member of
/// the response each one pages: the two readers of that union, which used to map its
/// verdict to a refusal in two independent places.
const PROVIDER_READERS: [(&str, &str); 2] = [
    ("ListConnections", "connections"),
    ("ListEnvironments", "environments"),
];

/// One row: what makes the value impossible for its member, the member it arrives in,
/// and the value itself.
struct Row {
    case: &'static str,
    member: &'static str,
    value: String,
}

fn row(case: &'static str, member: &'static str, value: String) -> Row {
    Row {
        case,
        member,
        value,
    }
}

impl Row {
    /// The union as a request carries it: the member, carrying the value.
    fn wire(&self) -> Value {
        json!({ self.member: self.value })
    }

    /// The same value as the `Provider` the crate's own verdict judges.
    fn provider(&self) -> Provider {
        match self.member {
            "cloudServiceProvider" => Provider::cloudServiceProvider(self.value.clone()),
            "lastMileProvider" => Provider::lastMileProvider(self.value.clone()),
            other => panic!("case {:?}: {other:?} is not a Provider member", self.case),
        }
    }

    /// The same value as the `AttachPoint` the crate's own verdict judges.
    fn attach_point(&self) -> AttachPoint {
        match self.member {
            "arn" => AttachPoint::Arn(self.value.clone()),
            "directConnectGateway" => AttachPoint::directConnectGateway(self.value.clone()),
            other => panic!("case {:?}: {other:?} is not an AttachPoint member", self.case),
        }
    }

    /// The row's own label, naming the member the value arrived in.
    fn label(&self, region: &str) -> String {
        format!("{region} / {} / {}", self.member, self.case)
    }
}

/// A connection ARN spelled the way `AttachPoint$arn`'s pattern spells one.
fn connection_arn(region: &str, account: &str, id: &str) -> String {
    format!("arn:aws:{SIGNING_NAME}:{region}:{account}:connection/{id}")
}

/// An otherwise well-formed connection ARN of exactly `length` characters: every field
/// but the Region is fixed and the pattern lets the Region field be any run of non-colon
/// characters, so the length a row wants is reached by padding that field alone.
fn arn_of_length(length: usize, id: &str) -> String {
    let fixed = connection_arn("", ACCOUNT_ID, id).chars().count();
    connection_arn(&"r".repeat(length.saturating_sub(fixed)), ACCOUNT_ID, id)
}

/// A hyphenated gateway id of `length` characters: the modelled spelling with its last
/// group shortened or lengthened, so only the LENGTH differs from a well-formed one.
fn gateway_of_length(length: usize) -> String {
    let head = "00000000-0000-4000-8000-";
    format!("{head}{}", "0".repeat(length.saturating_sub(head.len())))
}

/// Names no `Provider` member may carry: each one is past the member's published length
/// ceiling, over both members, and they differ in how far past it they are and in the
/// alphabet they are built from.
fn impossible_provider_values() -> Vec<Row> {
    vec![
        row(
            "one character past the modelled ceiling",
            "cloudServiceProvider",
            "A".repeat(PROVIDER_NAME_MAX_LENGTH + 1),
        ),
        row(
            "many characters past the modelled ceiling",
            "lastMileProvider",
            "A".repeat(PROVIDER_NAME_MAX_LENGTH * 3),
        ),
        row(
            "past the ceiling in multi-byte characters",
            "lastMileProvider",
            MULTIBYTE
                .to_string()
                .repeat(PROVIDER_NAME_MAX_LENGTH + 1),
        ),
        row(
            "past the ceiling in a mixed alphabet",
            "cloudServiceProvider",
            format!("partner {}", "x.y_z-".repeat(PROVIDER_NAME_MAX_LENGTH / 4)),
        ),
    ]
}

/// Names every `Provider` member constraint ADMITS: at the published ceiling, below it,
/// and empty — the member has no floor and no `@pattern` — none of them naming a partner
/// anything is placed with.
fn well_formed_provider_values() -> Vec<Row> {
    vec![
        row(
            "an empty name, the member having no floor",
            "cloudServiceProvider",
            String::new(),
        ),
        row(
            "a name at the modelled ceiling",
            "lastMileProvider",
            "A".repeat(PROVIDER_NAME_MAX_LENGTH),
        ),
        row(
            "a name at the ceiling in multi-byte characters",
            "cloudServiceProvider",
            MULTIBYTE.to_string().repeat(PROVIDER_NAME_MAX_LENGTH),
        ),
    ]
}

/// Values no `AttachPoint` member may carry: each leaves its member's own `@length` or
/// `@pattern` in a different way, over both members.
fn impossible_attach_point_values() -> Vec<Row> {
    let well_formed_id = "mcc-0a1b2c3d";
    vec![
        row(
            "an arn that is not an ARN at all",
            "arn",
            "attach-point".to_string(),
        ),
        row(
            "an arn of another service's resource",
            "arn",
            connection_arn(REGIONS[0], ACCOUNT_ID, well_formed_id)
                .replace(SIGNING_NAME, "directconnect"),
        ),
        row(
            "an arn one character below the modelled length floor",
            "arn",
            arn_of_length(ARN_LENGTH.0 - 1, well_formed_id),
        ),
        row(
            "an arn one character past the modelled length ceiling",
            "arn",
            arn_of_length(ARN_LENGTH.1 + 1, well_formed_id),
        ),
        row(
            "a gateway id that is not a UUID at all",
            "directConnectGateway",
            "gateway".to_string(),
        ),
        row(
            "a gateway id with a character outside the hex alphabet",
            "directConnectGateway",
            "0000000z-0000-4000-8000-000000000000".to_string(),
        ),
        row(
            "a gateway id one character past the modelled length",
            "directConnectGateway",
            gateway_of_length(GATEWAY_LENGTH + 1),
        ),
    ]
}

/// Values every one of their `AttachPoint` member's constraints ADMITS that still name no
/// attach point of the account — one per member, at a published length bound and in the
/// member's full alphabet.
fn well_formed_attach_point_values() -> Vec<Row> {
    vec![
        row(
            "an arn at the modelled length floor",
            "arn",
            arn_of_length(ARN_LENGTH.0, "mcc-0a1b2c3d"),
        ),
        row(
            "an arn at the modelled length ceiling",
            "arn",
            arn_of_length(ARN_LENGTH.1, "lmcc-9z8y7x6w"),
        ),
        row(
            "a gateway id the account does not hold",
            "directConnectGateway",
            WELL_FORMED_GATEWAY.to_string(),
        ),
        row(
            "an upper-cased gateway id the account does not hold",
            "directConnectGateway",
            WELL_FORMED_GATEWAY.to_ascii_uppercase(),
        ),
    ]
}

/// How many records a served page carries.
fn page_len(body: &Value, member: &str) -> usize {
    body[member].as_array().map(Vec::len).unwrap_or(0)
}

/// Assert `body` is the refusal a value verdict travels in, and answer the sentence it
/// carried so the next caller can be held to the same one.
fn refusal(case: &str, status: u16, body: &Value) -> String {
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400 for a value the member cannot hold, got {status} with {body:?}"
    );
    assert!(
        code(body).contains(VALIDATION_CODE),
        "case {case:?}: expected {VALIDATION_CODE}, got {:?} with {body:?}",
        code(body)
    );
    message(body)
}

/// `CreateConnection` on `placement` carrying `attach_point` VERBATIM, as a
/// `(status, body)` pair: the shared harness's own create request with only the attach
/// point replaced, so a row differs from a create that works in nothing else.
async fn create_with_attach_point(
    emulator: &Emulator,
    region: &str,
    placement: &(String, String),
    seed: usize,
    attach_point: &Value,
) -> (u16, Value) {
    let mut request = create_request(emulator, region, placement, seed, None, None).await;
    request["attachPoint"] = attach_point.clone();
    emulator.ic_in(region, "CreateConnection", request).await
}

/// RULE: a name past its `Provider` member's modelled ceiling is refused by BOTH readers
/// of that union through one judgement, so each answers HTTP 400, the modelled validation
/// error and the sentence the crate's own verdict words — and the two answers are
/// identical, which is what no second copy of the mapping can promise.
#[tokio::test]
async fn both_listings_refuse_a_provider_value_through_one_judgement() {
    let emulator = Emulator::new();

    for region in REGIONS {
        let placement = placements_in(&emulator, region).await[0].clone();
        // One stored connection per Region, so what the rows refuse is the value and not
        // an account that holds nothing to filter at all.
        let stored = create_with_tag_member(&emulator, region, &placement, 810, None).await;

        for row in impossible_provider_values() {
            let case = row.label(region);
            let expected = provider_violation(&row.provider()).unwrap_or_else(|| {
                panic!("case {case:?}: expected the crate's provider verdict to refuse the value")
            });

            let mut answers: Vec<(&str, String)> = Vec::new();
            for (operation, paged) in PROVIDER_READERS {
                let (status, body) = emulator
                    .ic_in(
                        region,
                        operation,
                        json!({ "maxResults": 100, "provider": row.wire() }),
                    )
                    .await;
                let sentence = refusal(&format!("{case} / {operation}"), status, &body);
                assert_eq!(
                    sentence, expected,
                    "case {case:?} / {operation}: expected the shared verdict's wording, got {sentence:?}"
                );
                assert_eq!(
                    page_len(&body, paged),
                    0,
                    "case {case:?} / {operation}: expected the refusal to carry no page, got {:?}",
                    body[paged]
                );
                answers.push((operation, sentence));
            }
            assert_eq!(
                answers[0].1, answers[1].1,
                "case {case:?}: expected {} and {} to word the refusal identically, got {:?} and {:?}",
                answers[0].0, answers[1].0, answers[0].1, answers[1].1
            );
        }

        // The other side of the rule: a name the member's constraints admit reaches no
        // refusal at all, so each listing serves it and filters on it.
        for row in well_formed_provider_values() {
            let case = row.label(region);
            for (operation, paged) in PROVIDER_READERS {
                let (status, body) = emulator
                    .ic_in(
                        region,
                        operation,
                        json!({ "maxResults": 100, "provider": row.wire() }),
                    )
                    .await;
                assert_eq!(
                    status, 200,
                    "case {case:?} / {operation}: expected a value inside the member's constraints to be served, got {status} with {body:?}"
                );
                assert_eq!(
                    page_len(&body, paged),
                    0,
                    "case {case:?} / {operation}: expected no record to match a partner nothing is placed with, got {:?}",
                    body[paged]
                );
            }
        }

        // Positive control: the partner the stored connection really carries selects it,
        // so the empty pages above are about the values and not about the filter.
        let listed = emulator
            .ic_ok_in(
                region,
                "ListConnections",
                json!({ "maxResults": 100, "provider": stored["provider"].clone() }),
            )
            .await;
        let matched: Vec<String> = listed["connections"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|connection| text(connection, "id"))
            .collect();
        assert!(
            matched.contains(&text(&stored, "id")),
            "case {region:?}: expected the connection's own partner to select it, got {matched:?}"
        );
    }
}

/// RULE: the same holds for the other union a listing filters on — the `attachPoint`
/// filter reaches the one judgement the WRITERS of a connection's attach point reach, so
/// `ListConnections` and `CreateConnection` refuse a value the member cannot carry with
/// the same status, the same class and the same sentence, and the filter still only
/// filters on a value those constraints admit.
#[tokio::test]
async fn the_connection_listing_refuses_an_attach_point_value_as_a_writer_does() {
    let emulator = Emulator::new();

    for region in REGIONS {
        let placement = placements_in(&emulator, region).await[0].clone();

        for (seed, row) in impossible_attach_point_values().into_iter().enumerate() {
            let case = row.label(region);
            let expected = attach_point_violation(&row.attach_point()).unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected the crate's attach-point verdict to refuse the value"
                )
            });

            let (listed_status, listed_body) = emulator
                .ic_in(
                    region,
                    "ListConnections",
                    json!({ "maxResults": 100, "attachPoint": row.wire() }),
                )
                .await;
            let (created_status, created_body) =
                create_with_attach_point(&emulator, region, &placement, 800 + seed, &row.wire())
                    .await;

            let on_list = refusal(
                &format!("{case} / ListConnections"),
                listed_status,
                &listed_body,
            );
            let on_create = refusal(
                &format!("{case} / CreateConnection"),
                created_status,
                &created_body,
            );
            assert_eq!(
                on_list, expected,
                "case {case:?} / ListConnections: expected the shared verdict's wording, got {on_list:?}"
            );
            assert_eq!(
                on_create, on_list,
                "case {case:?}: expected the writer to word the refusal exactly as the listing does, got {on_create:?} and {on_list:?}"
            );
            assert_eq!(
                page_len(&listed_body, "connections"),
                0,
                "case {case:?} / ListConnections: expected the refusal to carry no page, got {:?}",
                listed_body["connections"]
            );
        }

        // A value the member's constraints ADMIT is not refused by that judgement: the
        // listing serves it and reports the records it selects, which is none.
        for row in well_formed_attach_point_values() {
            let case = row.label(region);
            let (status, body) = emulator
                .ic_in(
                    region,
                    "ListConnections",
                    json!({ "maxResults": 100, "attachPoint": row.wire() }),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected a value inside the member's constraints to be served, got {status} with {body:?}"
            );
            assert_eq!(
                page_len(&body, "connections"),
                0,
                "case {case:?}: expected no record to match an attach point nothing is on, got {:?}",
                body["connections"]
            );
        }

        // Positive control: the attach point a stored connection really carries selects
        // it through the very same filter.
        let gateway = emulator.attach_point().await;
        let stored = create_with_tag_member(&emulator, region, &placement, 820, None).await;
        let listed = emulator
            .ic_ok_in(
                region,
                "ListConnections",
                json!({
                    "maxResults": 100,
                    "attachPoint": { "directConnectGateway": gateway },
                }),
            )
            .await;
        let matched: Vec<String> = listed["connections"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|connection| text(connection, "id"))
            .collect();
        assert!(
            matched.contains(&text(&stored, "id")),
            "case {region:?}: expected the connection's own attach point to select it, got {matched:?}"
        );
    }
}
