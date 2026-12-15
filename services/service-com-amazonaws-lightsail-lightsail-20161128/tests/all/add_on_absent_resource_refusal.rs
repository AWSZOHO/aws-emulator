// SPDX-License-Identifier: CC0-1.0

//! How the operations that address a Lightsail resource THROUGH its add-ons refuse a
//! `resourceName` that resolves to no such resource, driven over the wire.
//!
//! Every case here goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: Lightsail_20161128.<Operation>` and an `awsJson1_1` body, dispatched
//! by the multi-service router, so the modelled-constraint walk, the handlers and the
//! awsJson error envelope are all exercised rather than bypassed.
//!
//! The rule under test: that family refuses an unresolvable name as the modelled
//! `InvalidInputException` — HTTP 400, the exception's own name in the body's `code` —
//! whose message states only that the identifier the request carried resolves to
//! nothing, `Requested resource not found: {<resourceName>}`, closed by the envelope the
//! SDK layer in front of Lightsail puts around a failed call: the service that answered,
//! the status this answer carries, the class it is answered under and the id this answer
//! names its request by. Everything in that envelope is fixed text except the id, and
//! the id is the one the response itself reports in `x-amzn-RequestId` — one call, one
//! identifier — so a client that parses the message for the request to report finds the
//! same value the response names.
//!
//! The rows span what the rule generalises over: the four operations that resolve a name
//! this way, and every reason a name can resolve to nothing — never created, created and
//! deleted, and a name that IS a resource of this account but of a kind that carries no
//! add-on.
//!
//! `add_on_resource_resolution.rs` pins WHICH kinds the family admits; this suite pins
//! the words and the class the refusal of the others carries.

use serde_json::{json, Value};
use service_common::query_error_envelope::is_request_id;

use crate::instance_lifecycle::{error_code, Emulator};

/// The wire error (awsJson `__type`) the refusal is answered in — the class the
/// auto-snapshot family reports an unresolvable `resourceName` in, which every one of
/// these operations models
/// (`smithy_query(query="operation",operation="GetAutoSnapshots")`).
const INVALID_INPUT: &str = "InvalidInputException";

/// The zone the resources of this suite are created in.
const ZONE: &str = "us-east-1a";

/// A Linux/Unix blueprint and a small plan; neither selects anything about an add-on.
const BLUEPRINT: &str = "amazon_linux_2023";
/// See [`BLUEPRINT`].
const BUNDLE: &str = "micro_3_0";

/// The add-on type every case names: the member of the modelled `AddOnType` enum both
/// kinds of add-on-carrying resource accept.
const AUTO_SNAPSHOT: &str = "AutoSnapshot";

/// The daily hour the add-on requests name — an hourly increment, as
/// `AutoSnapshotAddOnRequest$snapshotTimeOfDay` requires.
const SNAPSHOT_HOUR: &str = "07:00";

/// The date the `DeleteAutoSnapshot` cases name: a day long past, so no schedule of this
/// account has taken a copy on it.
const DATE: &str = "2000-01-01";

/// The fixed text that closes the envelope, after the id it states.
///
/// SOURCE: the recorded refusal of `GetAutoSnapshots` for a name that resolves to
/// nothing, whose message ends `; Proxy: null)` — there being no proxy in front of the
/// call the answer is reported from.
const ENVELOPE_TAIL: &str = "; Proxy: null)";

/// The fixed text of the whole refusal up to the id it states: the family's sentence
/// naming the requested resource, then the envelope's service, status and class.
///
/// SOURCE: the same recorded refusal. The braces around the name are fixed text too, and
/// the only variable parts of the message are the `resourceName` the request carried and
/// the id of the answer.
fn envelope_head(name: &str) -> String {
    format!(
        "Requested resource not found: {{{name}}} (Service: Lightsail; Status Code: 400; \
         Error Code: InvalidInputException; Request ID: "
    )
}

/// The requests the four operations that resolve a name against this account's
/// add-on-carrying resources send for `name`.
fn add_on_calls(name: &str) -> Vec<(&'static str, Value)> {
    vec![
        (
            "EnableAddOn",
            json!({
                "resourceName": name,
                "addOnRequest": {
                    "addOnType": AUTO_SNAPSHOT,
                    "autoSnapshotAddOnRequest": {"snapshotTimeOfDay": SNAPSHOT_HOUR},
                },
            }),
        ),
        (
            "DisableAddOn",
            json!({"resourceName": name, "addOnType": AUTO_SNAPSHOT}),
        ),
        ("GetAutoSnapshots", json!({"resourceName": name})),
        (
            "DeleteAutoSnapshot",
            json!({"resourceName": name, "date": DATE}),
        ),
    ]
}

/// Assert that `status` and `body` are the refusal the add-on family answers an
/// unresolvable `resourceName` with — the modelled `InvalidInputException` at HTTP 400,
/// the exception's own name as the body's class, and the family's sentence closed by the
/// SDK envelope — and answer the request id its message states.
///
/// `pub(crate)` because the sibling suites that drive one of these operations past a name
/// that resolves to nothing assert the same refusal, and the recorded wording has ONE
/// statement in this test target: a suite about what an operation DOES states the refusal
/// through this rather than restating the sentence.
pub(crate) fn assert_unresolvable_resource(
    case: &str,
    operation: &str,
    status: u16,
    body: &Value,
    name: &str,
) -> String {
    assert_eq!(
        status, 400,
        "case {case:?} through {operation}: expected HTTP 400, got {status} {body:?}"
    );
    assert_eq!(
        error_code(body),
        INVALID_INPUT,
        "case {case:?} through {operation}: expected the wire error {INVALID_INPUT}, got \
         {body:?}"
    );
    assert_eq!(
        body["code"].as_str(),
        Some(INVALID_INPUT),
        "case {case:?} through {operation}: expected the exception's own name as the body \
         class, got {body:?}"
    );
    let message = body["message"].as_str().unwrap_or("<no message>").to_string();
    let head = envelope_head(name);
    let stated = message
        .strip_prefix(&head)
        .and_then(|rest| rest.strip_suffix(ENVELOPE_TAIL))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?} through {operation}: expected {head:?}<request id>\
                 {ENVELOPE_TAIL:?}, got {message:?}"
            )
        })
        .to_string();
    assert!(
        is_request_id(&stated),
        "case {case:?} through {operation}: expected the message to state an id of the form \
         AWS names a request in, got {stated:?}"
    );
    stated
}

/// Refuse `name` through `operation` and answer the id the message states, having
/// asserted the class, the status and every fixed part of the wording — and that the id
/// the message states is the one the response reports in its header.
async fn refused_id(
    emulator: &Emulator,
    case: &str,
    operation: &str,
    name: &str,
    body: Value,
) -> String {
    let (status, refused, reported) = emulator.call_naming_its_request(operation, body).await;
    let stated = assert_unresolvable_resource(case, operation, status, &refused, name);
    assert_eq!(
        reported.as_deref(),
        Some(stated.as_str()),
        "case {case:?} through {operation}: expected the message to state the id the response \
         reports, got {reported:?} in the header and {stated:?} in the message"
    );
    stated
}

/// Refuse `name` through every one of the four operations, answering the ids the four
/// refusals stated.
async fn refused_by_every_add_on_operation(
    emulator: &Emulator,
    case: &str,
    name: &str,
) -> Vec<String> {
    let mut ids = Vec::new();
    for (operation, body) in add_on_calls(name) {
        ids.push(refused_id(emulator, case, operation, name, body).await);
    }
    ids
}

/// RULE: whatever makes a `resourceName` resolve to no add-on-carrying resource, and
/// whichever of the four operations was asked, the refusal is the modelled
/// `InvalidInputException` carrying the family's sentence and the SDK envelope, whose
/// id is the one the answer reports.
#[tokio::test]
async fn an_unresolvable_name_is_refused_with_the_families_sentence_and_envelope() {
    let emulator = Emulator::new();

    // A resource of an add-on-carrying kind, created and then deleted, so a name that
    // DID resolve no longer does.
    let gone_instance = "envelope-gone-instance";
    emulator
        .ok(
            "CreateInstances",
            json!({
                "instanceNames": [gone_instance],
                "availabilityZone": ZONE,
                "blueprintId": BLUEPRINT,
                "bundleId": BUNDLE,
            }),
        )
        .await;
    emulator
        .ok("DeleteInstance", json!({"instanceName": gone_instance}))
        .await;
    // And a resource of this account whose kind carries no add-on at all.
    let other_kind = "envelope-static-ip";
    emulator
        .ok("AllocateStaticIp", json!({"staticIpName": other_kind}))
        .await;

    // (case, the name asked for)
    let rows = [
        ("a name nothing was ever created under", "envelope-never-created"),
        ("a one-word name nothing holds", "nothing"),
        ("a deleted virtual private server", gone_instance),
        ("a resource of a kind that carries no add-on", other_kind),
    ];
    let mut every_id: Vec<String> = Vec::new();
    for (case, name) in rows {
        every_id.extend(refused_by_every_add_on_operation(&emulator, case, name).await);
    }

    // Every refusal names its OWN call: the id belongs to the answer, so no two of them
    // state one id.
    let distinct: std::collections::BTreeSet<&String> = every_id.iter().collect();
    assert_eq!(
        distinct.len(),
        every_id.len(),
        "case \"the ids the refusals state\": expected each answer to name its own request, \
         got {every_id:?}"
    );
}

/// RULE (the other side): the refusal is about the NAME, so a name that does resolve is
/// served — the add-on family answers a resource that carries add-ons rather than
/// refusing it, and a refused request leaves the name naming nothing.
#[tokio::test]
async fn a_name_that_resolves_is_served_and_a_refused_request_writes_nothing() {
    let emulator = Emulator::new();
    let disk = "envelope-served-disk";
    emulator
        .ok(
            "CreateDisk",
            json!({"diskName": disk, "availabilityZone": ZONE, "sizeInGb": 8}),
        )
        .await;
    let reported = emulator
        .ok("GetAutoSnapshots", json!({"resourceName": disk}))
        .await;
    assert_eq!(
        (
            reported["resourceName"].as_str(),
            reported["autoSnapshots"].as_array().map(Vec::len)
        ),
        (Some(disk), Some(0)),
        "case \"a disk nothing has been copied of\": expected an empty list rather than a \
         refusal, got {reported:?}"
    );

    // The refused calls of the first test wrote nothing: a name they refused still names
    // no resource of either add-on-carrying kind, and asking again is refused the same
    // way.
    let never = "envelope-still-nothing";
    refused_by_every_add_on_operation(&emulator, "a name nothing holds", never).await;
    for (reader, member) in [("GetInstance", "instanceName"), ("GetDisk", "diskName")] {
        let mut request = serde_json::Map::new();
        request.insert(member.to_string(), json!(never));
        let (status, body) = emulator.call(reader, Value::Object(request)).await;
        assert_eq!(
            status, 400,
            "case \"a name nothing holds\" through {reader}: a refused add-on request creates \
             nothing, got {status} {body:?}"
        );
    }
    refused_by_every_add_on_operation(&emulator, "a name nothing holds, asked again", never).await;
}
