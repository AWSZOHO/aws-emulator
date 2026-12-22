// SPDX-License-Identifier: CC0-1.0

//! `DeleteGateway` against a gateway in EVERY status a gateway can report.
//!
//! RULE: an operation on a GATEWAY ITSELF — its deletion as much as a change of its own
//! configuration — is served only from a status the gateway has SETTLED in (`READY`,
//! `FAILED`, `UPDATE_UNSUCCESSFUL`). While the clock still owes the gateway a transition —
//! `CREATING` after a create, `UPDATING` after an update — the call is refused with the
//! modelled `ValidationException` (`400`, `x-amzn-errortype: ValidationException`) naming
//! the operation that was asked for and the status it found, NOTHING is written, and the
//! same call is served once the gateway has come to rest. A delete that IS served answers
//! `202` reporting the gateway in `DELETING`, the gateway is readable in `DELETING` from
//! then on, and the clock removes the record, after which every read of it is the modelled
//! `404` `ResourceNotFoundException`.
//!
//! `GatewayStatus` is `CREATING | UPDATING | UPDATE_UNSUCCESSFUL | DELETING | READY | FAILED`
//! (`smithy_query(query="shape",shape="GatewayStatus")`, re-exported as
//! `GATEWAY_STATUS_VALUES`), and the model carries no status trait for the operation
//! (`smithy_query(query="operation",operation="DeleteGateway")`: `DELETE
//! /gateways/{gatewayIdentifier}/`, `202`, output `{gatewayId, status, statusReasons}`,
//! errors including `ValidationException` at `400`): that the gate exists at all, and its
//! wording, is the recorded service's behaviour; the status and the error shape are modelled.
//!
//! The rows differ along the status the gateway is in when the delete arrives — the whole of
//! `GatewayStatus`, which is what the rule generalises over — and
//! [`the_rows_span_every_status_a_gateway_can_report`] pins that the table covers every value
//! the enum declares. The rows that are mid-transition hold the service's own due instant an
//! hour into the future, so a row's refusal comes from the transient status itself and not
//! from the test outrunning a span. The one call the gate does not refuse is the repeat of a
//! deletion already accepted: `DeleteGateway` is `@idempotent`, so the repeat reports that
//! same gateway without re-arming its removal.
//!
//! The other thing that conflicts with the deletion is a dependent the caller has to remove
//! first — a target still attached, pinned in `tests/all/gateway_dependent_children.rs`.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use bytes::Bytes;
use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::ops::types::GATEWAY_STATUS_VALUES;
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::state;

use crate::gateway_transient_window::{
    authorization, create_gateway, gateway_body, gateway_record, get_gateway, hold_transient,
    router, send, settle_now, status_conflict, text, update_body,
};

/// This service's store, as the engine hands it out.
type Store = state::ComAmazonawsBedrockagentcorecontrolAmazonbedrockagentcorecontrolState;

/// How long a poll loop looks for a clock-owed change before giving up, and how long it pauses
/// between two looks. Generous: the loop finishes as soon as the change is due, and the
/// deadline only catches one that never comes.
const POLL_DEADLINE: Duration = Duration::from_secs(60);
const POLL_PAUSE: Duration = Duration::from_millis(5);

/// The whole sentence a read of a gateway that is not there answers with.
const GATEWAY_NOT_FOUND: &str = "Failed to retrieve gateway because it doesn't exist. Retry the \
                                 request with a different resource identifier.";

/// The `GatewayStatus` values the clock still owes a gateway a transition OUT of: a gateway
/// reporting one of these is mid-flight, and the delete of it is REFUSED.
const STATUSES_IN_FLIGHT: [&str; 2] = ["CREATING", "UPDATING"];

/// The `GatewayStatus` values a gateway has come to REST in: the delete is served from each of
/// them.
const STATUSES_AT_REST: [&str; 3] = ["READY", "FAILED", "UPDATE_UNSUCCESSFUL"];

/// The status an accepted deletion itself leaves behind, which the `@idempotent` repeat is
/// answered from.
const STATUS_WHILE_DELETING: &str = "DELETING";

/// One answer, with the header restJson1 puts the error code in.
struct Answer {
    status: u16,
    error_type: String,
    body: Value,
}

/// `DELETE /gateways/{gatewayIdentifier}/`, keeping the response headers the refusal is also
/// judged on.
async fn delete_gateway(router: &MultiServiceRouter, id: &str) -> Answer {
    let request = http::Request::builder()
        .method("DELETE")
        .uri(format!("/gateways/{id}/"))
        .header("authorization", authorization())
        .header("host", "bedrock-agentcore-control.amazonaws.com")
        .body(Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    Answer {
        status: response.status().as_u16(),
        error_type,
        body: if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        },
    }
}

/// The error code `restJson1` puts in the body's `__type`.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// Put the gateway in a status at REST that no request of this service drives it into
/// (`FAILED`, `UPDATE_UNSUCCESSFUL`), by writing the two status fields the service itself
/// stores and leaving the due instant behind, so the status under test is the settled one.
fn force_terminal_status(engine: &Arc<engine::InMemoryEngine>, id: &str, status: &str) {
    let store = engine.state::<Store>();
    let mut store = store.lock();
    let gateway = store
        .gateways
        .get_mut(id)
        .unwrap_or_else(|| panic!("the store holds the gateway {id:?} this test created"));
    gateway.transient_status = status.to_string();
    gateway.settled_status = status.to_string();
    gateway.settles_at = SystemTime::now() - Duration::from_millis(1);
}

/// Read the gateway until it reports `wanted`: the transitions are the clock's, so the wait
/// looks for that CONDITION and not for a span to pass.
async fn await_status(router: &MultiServiceRouter, id: &str, wanted: &str, case: &str) {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let (status, body) = get_gateway(router, id).await;
        if text(&body, "status") == wanted {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the gateway must report {wanted} on the clock, last read {status} \
             ({body})"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// Read the gateway until it is gone, and answer that last read.
async fn await_gone(router: &MultiServiceRouter, id: &str, case: &str) -> (u16, Value) {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let answer = get_gateway(router, id).await;
        if answer.0 == 404 {
            return answer;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the removal the delete owes must come due, last read {} ({})",
            answer.0,
            answer.1
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// How the gateway under test is brought into the status its row is about.
#[derive(Debug, Clone, Copy)]
enum Setup {
    /// The transient status the create itself leaves behind, with the service's own due
    /// instant held an hour out.
    HeldCreate,
    /// An update accepted on a settled gateway, its transient status held the same way.
    HeldUpdate,
    /// Settled on the clock, by polling for the status the create owes.
    Settled,
    /// A status at rest no operation drives, written into the stored record.
    Terminal,
    /// A deletion already accepted: the row is the `@idempotent` repeat.
    Deleted,
}

/// Create the gateway this row is about, bring it into `status` the way `setup` says, and hand
/// back its `gatewayId`.
async fn gateway_in(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    status: &str,
    setup: Setup,
    case: &str,
) -> String {
    let (code, created) = create_gateway(router, &gateway_body(name, "AWS_IAM", None)).await;
    assert_eq!(
        code, 202,
        "case {case:?}: the gateway under test must be created, got {code} ({created})"
    );
    let id = text(&created, "gatewayId");

    match setup {
        Setup::HeldCreate => hold_transient(engine, &id),
        Setup::Settled => await_status(router, &id, "READY", case).await,
        Setup::HeldUpdate => {
            await_status(router, &id, "READY", case).await;
            let (code, updated) =
                send(router, "PUT", &format!("/gateways/{id}/"), Some(&update_body(name))).await;
            assert_eq!(
                code, 202,
                "case {case:?}: the update that leaves it UPDATING must be accepted, got {code} \
                 ({updated})"
            );
            hold_transient(engine, &id);
        }
        Setup::Terminal => force_terminal_status(engine, &id, status),
        Setup::Deleted => {
            await_status(router, &id, "READY", case).await;
            let accepted = delete_gateway(router, &id).await;
            assert_eq!(
                accepted.status, 202,
                "case {case:?}: the first delete must be accepted, got {} ({})",
                accepted.status, accepted.body
            );
        }
    }

    let (code, read) = get_gateway(router, &id).await;
    assert_eq!(
        (code, text(&read, "status").as_str()),
        (200, status),
        "case {case:?}: the row needs the gateway reporting {status}, got {code} {} ({read})",
        text(&read, "status")
    );
    id
}

/// RULE: the delete of a gateway is served only from a status the gateway has SETTLED in. The
/// two statuses the clock still owes a transition out of refuse it with the modelled
/// `ValidationException` and write nothing; the three a gateway comes to rest in serve it, as
/// does the `@idempotent` repeat of a deletion already accepted.
///
/// Each row is answered through the wire. A refused row is then held to the whole refusal —
/// the status, the `x-amzn-errortype` header, the error shape and the sentence naming the
/// operation and the status it found — and to the gateway surviving it untouched, after which
/// the SAME delete is served once the gateway has come to rest. An accepted row reports the
/// gateway it named in `DELETING`, is readable in `DELETING`, and is the modelled `404` once
/// the removal the clock owes falls due.
#[tokio::test]
async fn a_delete_is_served_only_from_a_status_the_gateway_has_settled_in() {
    // (the status the gateway reports when the delete arrives, how the row gets there,
    // whether a delete issued in that status is served). The two failure statuses are ones no
    // request of this service drives a gateway into, so their rows write the stored record;
    // the two in-flight ones hold the service's own due instant an hour out, so the delete
    // meets the transient status itself.
    let rows: [(&str, Setup, bool); 6] = [
        (STATUSES_IN_FLIGHT[0], Setup::HeldCreate, false),
        (STATUSES_IN_FLIGHT[1], Setup::HeldUpdate, false),
        (STATUSES_AT_REST[0], Setup::Settled, true),
        (STATUSES_AT_REST[1], Setup::Terminal, true),
        (STATUSES_AT_REST[2], Setup::Terminal, true),
        (STATUS_WHILE_DELETING, Setup::Deleted, true),
    ];

    for (index, (status_wanted, setup, served)) in rows.into_iter().enumerate() {
        let case = format!("a delete while the gateway is {status_wanted}");
        let case = case.as_str();
        let (router, engine) = router();
        let name = format!("delgw{index}");
        let id = gateway_in(&router, &engine, &name, status_wanted, setup, case).await;

        // The instant the clock owes the gateway's removal at, before this row's delete: an
        // accepted deletion must not be re-armed by a repeat of it, and a REFUSED delete must
        // arm nothing at all.
        let removal_before = gateway_record(&engine, &id).removal_due_at;

        let answered = delete_gateway(&router, &id).await;

        if !served {
            // The refusal: the modelled 400, the error shape on the header and in the body,
            // and the one sentence this service refuses a gateway write on status in.
            assert_eq!(
                (
                    answered.status,
                    answered.error_type.as_str(),
                    error_code(&answered.body).as_str(),
                    text(&answered.body, "message"),
                ),
                (
                    400,
                    "ValidationException",
                    "ValidationException",
                    status_conflict("DeleteGateway", &prose(status_wanted)),
                ),
                "case {case:?}: expected the modelled 400 ValidationException naming the \
                 operation and the status it found, got {} ({})",
                answered.status,
                answered.body
            );
            // Nothing was written: the gateway is still there, still in the status it was in,
            // and no removal is owed for it.
            let (code, survived) = get_gateway(&router, &id).await;
            assert_eq!(
                (code, text(&survived, "status").as_str()),
                (200, status_wanted),
                "case {case:?}: the refused delete wrote nothing, got {code} {} ({survived})",
                text(&survived, "status")
            );
            assert_eq!(
                gateway_record(&engine, &id).removal_due_at,
                removal_before,
                "case {case:?}: a refused delete owes no removal"
            );

            // The same delete, once the gateway has come to rest, is SERVED: the refusal is
            // the caller's cue to wait the transition out and retry, not a permanent one.
            settle_now(&engine, &id);
            await_status(&router, &id, "READY", case).await;
            let retried = delete_gateway(&router, &id).await;
            assert_eq!(
                (
                    retried.status,
                    text(&retried.body, "gatewayId"),
                    text(&retried.body, "status")
                ),
                (202, id.clone(), STATUS_WHILE_DELETING.to_string()),
                "case {case:?}: the retry on the settled gateway must be served, got {} ({})",
                retried.status,
                retried.body
            );
        } else {
            assert_eq!(
                (
                    answered.status,
                    text(&answered.body, "gatewayId"),
                    text(&answered.body, "status"),
                    answered.error_type.as_str()
                ),
                (202, id.clone(), STATUS_WHILE_DELETING.to_string(), ""),
                "case {case:?}: expected HTTP 202 reporting this gateway in DELETING, got {} ({})",
                answered.status,
                answered.body
            );
            if let Some(before) = removal_before {
                assert_eq!(
                    gateway_record(&engine, &id).removal_due_at,
                    Some(before),
                    "case {case:?}: the repeat of a deletion already under way must not re-arm \
                     the removal armed at {before:?}"
                );
            }
        }

        let removal_after = gateway_record(&engine, &id).removal_due_at;
        assert!(
            removal_after.is_some(),
            "case {case:?}: an accepted deletion owes the gateway's removal, got none"
        );

        let (code, deleting) = get_gateway(&router, &id).await;
        assert_eq!(
            (code, text(&deleting, "status").as_str()),
            (200, STATUS_WHILE_DELETING),
            "case {case:?}: the accepted deletion is readable in DELETING, got {code} {} \
             ({deleting})",
            text(&deleting, "status")
        );

        let (code, gone) = await_gone(&router, &id, case).await;
        assert_eq!(
            (code, error_code(&gone).as_str(), text(&gone, "message")),
            (
                404,
                "ResourceNotFoundException",
                GATEWAY_NOT_FOUND.to_string()
            ),
            "case {case:?}: once the removal is due every read is the modelled 404, got {code} \
             ({gone})"
        );
    }
}

/// A status enum token as this service's PROSE spells it (`CREATING` -> `Creating`,
/// `UPDATE_UNSUCCESSFUL` -> `UpdateUnsuccessful`): a response member carries the token its
/// enum declares, while a message that talks ABOUT the status names it as a word.
fn prose(status: &str) -> String {
    status
        .split('_')
        .map(|word| {
            let mut characters = word.chars();
            match characters.next() {
                Some(first) => first.to_uppercase().collect::<String>() + &characters.as_str().to_lowercase(),
                None => String::new(),
            }
        })
        .collect()
}

/// RULE again, from the client sequence it is about: a client that creates a gateway and
/// races a delete against it is REFUSED, the gateway it created survives and finishes
/// provisioning, and the delete it is entitled to make once the gateway is `READY` is served.
///
/// The gateway's due instant is held an hour out while the race is run, so the gateway is
/// genuinely still `CREATING` when the first delete arrives and the row cannot pass by
/// outrunning a span: whether this host dispatches the intervening calls in microseconds or in
/// seconds, the delete is refused the same.
#[tokio::test]
async fn a_delete_raced_against_the_create_is_refused_and_serves_once_the_gateway_is_ready() {
    let case = "a delete raced against the create";
    let (router, engine) = router();
    let (code, created) = create_gateway(&router, &gateway_body("freshgw", "AWS_IAM", None)).await;
    assert_eq!(
        code, 202,
        "setup: CreateGateway must be accepted, got {code} ({created})"
    );
    let id = text(&created, "gatewayId");
    hold_transient(&engine, &id);

    // The little other work the client does in between, each call answered while the gateway
    // is still provisioning.
    for (step, method, uri) in [
        ("GetGateway", "GET", format!("/gateways/{id}/")),
        ("ListGateways", "GET", "/gateways/".to_string()),
    ] {
        let (code, body) = send(&router, method, &uri, None).await;
        assert_eq!(
            code, 200,
            "case {case:?}: the intervening call {step:?} must be served, got {code} ({body})"
        );
    }
    let (code, still_creating) = get_gateway(&router, &id).await;
    assert_eq!(
        (code, text(&still_creating, "status").as_str()),
        (200, STATUSES_IN_FLIGHT[0]),
        "setup: the gateway must still be provisioning when the delete arrives, got {code} {} \
         ({still_creating})",
        text(&still_creating, "status")
    );

    let refused = delete_gateway(&router, &id).await;
    assert_eq!(
        (
            refused.status,
            refused.error_type.as_str(),
            text(&refused.body, "message")
        ),
        (
            400,
            "ValidationException",
            status_conflict("DeleteGateway", "Creating")
        ),
        "case {case:?}: expected the modelled 400 ValidationException, got {} ({})",
        refused.status,
        refused.body
    );

    // The gateway the refused delete left alone finishes its own transition and reads back in
    // full — the delete destroyed nothing.
    settle_now(&engine, &id);
    await_status(&router, &id, "READY", case).await;
    let (code, ready) = get_gateway(&router, &id).await;
    assert_eq!(
        (code, text(&ready, "status").as_str(), text(&ready, "gatewayId")),
        (200, "READY", id.clone()),
        "case {case:?}: the gateway the refusal protected must read back READY, got {code} \
         ({ready})"
    );
    for member in ["gatewayArn", "name", "createdAt", "updatedAt", "authorizerType"] {
        assert!(
            ready.get(member).is_some(),
            "case {case:?}: a READY gateway reports {member}, got {ready}"
        );
    }

    // And the teardown delete the client is entitled to make is served.
    let accepted = delete_gateway(&router, &id).await;
    assert_eq!(
        (
            accepted.status,
            text(&accepted.body, "gatewayId"),
            text(&accepted.body, "status")
        ),
        (202, id.clone(), STATUS_WHILE_DELETING.to_string()),
        "case {case:?}: expected HTTP 202 and DELETING from the teardown delete, got {} ({})",
        accepted.status,
        accepted.body
    );

    let (code, gone) = await_gone(&router, &id, case).await;
    assert_eq!(
        (code, error_code(&gone).as_str(), text(&gone, "message")),
        (
            404,
            "ResourceNotFoundException",
            GATEWAY_NOT_FOUND.to_string()
        ),
        "case {case:?}: the gateway is gone once the removal is due, got {code} ({gone})"
    );
}

/// The table above covers the WHOLE of `GatewayStatus`: the statuses the clock still owes a
/// transition out of, the ones a gateway comes to rest in and the one an accepted deletion
/// leaves behind are exactly the values the enum declares, so no status of a gateway is left
/// unasked.
#[test]
fn the_rows_span_every_status_a_gateway_can_report() {
    let covered: BTreeSet<&str> = STATUSES_IN_FLIGHT
        .iter()
        .copied()
        .chain(STATUSES_AT_REST)
        .chain([STATUS_WHILE_DELETING])
        .collect();
    let declared: BTreeSet<&str> = GATEWAY_STATUS_VALUES.iter().copied().collect();
    assert_eq!(
        covered, declared,
        "case \"every GatewayStatus is asked for\": the rows cover {covered:?}, the model \
         declares {declared:?}"
    );
}
