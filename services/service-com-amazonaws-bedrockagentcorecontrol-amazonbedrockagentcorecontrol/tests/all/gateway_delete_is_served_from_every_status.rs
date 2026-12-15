// SPDX-License-Identifier: CC0-1.0

//! `DeleteGateway` against a gateway in EVERY status a gateway can report.
//!
//! RULE: the deletion of a gateway is the TERMINAL transition of its lifecycle, so it
//! supersedes any transition the clock still owes the gateway rather than waiting for one:
//! the delete is accepted (`202`, `DELETING`) from every status the gateway reports, the
//! gateway is readable in `DELETING` from then on, and the clock removes the record, after
//! which every read of it is the modelled `404` `ResourceNotFoundException`.
//! `GatewayStatus` is `CREATING | UPDATING | UPDATE_UNSUCCESSFUL | DELETING | READY | FAILED`
//! (`smithy_query(query="shape",shape="GatewayStatus")`, re-exported as
//! `GATEWAY_STATUS_VALUES`), and the model puts no status precondition on the operation
//! (`smithy_query(query="operation",operation="DeleteGateway")`: `DELETE
//! /gateways/{gatewayIdentifier}/`, `202`, output `{gatewayId, status, statusReasons}`).
//!
//! So whether a client's delete is SERVED never turns on how much of the provisioning window
//! the clock has run: the rows that are mid-transition hold the service's own due instant an
//! hour into the future, so a delete answered for them is answered from the transient status
//! itself and not because the test outran a span. The status precondition this service does
//! keep is on a change of the gateway's own CONFIGURATION (`tests/all/gateway_mutation.rs`,
//! `tests/all/gateway_transient_window.rs`), which has to be applied to a gateway that is not
//! mid-transition.
//!
//! The rows differ along the status the gateway is in when the delete arrives — the whole of
//! `GatewayStatus`, which is what the rule generalises over — and
//! [`the_rows_span_every_status_a_gateway_can_report`] pins that the table covers every value
//! the enum declares. A repeat of a deletion already accepted reports that same gateway
//! without re-arming the removal (`DeleteGateway` is `@idempotent`).
//!
//! The one thing that does conflict with the deletion is a dependent the caller has to remove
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
    router, send, text, update_body,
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
/// reporting one of these is mid-flight, and the delete of it is served all the same.
const STATUSES_IN_FLIGHT: [&str; 2] = ["CREATING", "UPDATING"];

/// The `GatewayStatus` values a gateway has come to REST in: the delete is served from each of
/// them too.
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

/// RULE: the delete is served from EVERY status a gateway reports — the two the clock still
/// owes a transition out of, the three a gateway comes to rest in, and the one an accepted
/// deletion itself left behind — and it is the removal of the record, not the status it found,
/// that the acceptance owes.
///
/// Each row is answered through the wire: the delete reports the gateway it named in
/// `DELETING`, the gateway is readable in `DELETING`, and once the removal the clock owes
/// falls due every read of it is the modelled `404`. The `@idempotent` repeat reports the same
/// gateway without re-arming that removal.
#[tokio::test]
async fn a_delete_is_served_from_every_status_a_gateway_reports() {
    // (the status the gateway reports when the delete arrives, how the row gets there). The
    // two failure statuses are ones no request of this service drives a gateway into, so their
    // rows write the stored record; the two in-flight ones hold the service's own due instant
    // an hour out, so the delete meets the transient status itself.
    let rows: [(&str, Setup); 6] = [
        (STATUSES_IN_FLIGHT[0], Setup::HeldCreate),
        (STATUSES_IN_FLIGHT[1], Setup::HeldUpdate),
        (STATUSES_AT_REST[0], Setup::Settled),
        (STATUSES_AT_REST[1], Setup::Terminal),
        (STATUSES_AT_REST[2], Setup::Terminal),
        (STATUS_WHILE_DELETING, Setup::Deleted),
    ];

    for (index, (status_wanted, setup)) in rows.into_iter().enumerate() {
        let case = format!("a delete while the gateway is {status_wanted}");
        let case = case.as_str();
        let (router, engine) = router();
        let name = format!("delgw{index}");
        let id = gateway_in(&router, &engine, &name, status_wanted, setup, case).await;

        // The instant the clock owes the gateway's removal at, before this row's delete: an
        // accepted deletion must not be re-armed by a repeat of it.
        let removal_before = gateway_record(&engine, &id).removal_due_at;

        let answered = delete_gateway(&router, &id).await;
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
        let removal_after = gateway_record(&engine, &id).removal_due_at;
        assert!(
            removal_after.is_some(),
            "case {case:?}: an accepted deletion owes the gateway's removal, got none"
        );
        if let Some(before) = removal_before {
            assert_eq!(
                removal_after,
                Some(before),
                "case {case:?}: the repeat of a deletion already under way must not re-arm the \
                 removal armed at {before:?}, got {removal_after:?}"
            );
        }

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

/// RULE again, from the client sequence it is about: a client that creates a gateway, goes off
/// to do a little other work, and comes back to delete the gateway it just made is SERVED —
/// however much of the provisioning window has run by the time the delete arrives.
///
/// The gateway's due instant is held an hour out for the whole sequence, so the gateway is
/// genuinely still `CREATING` when the delete arrives and the row cannot pass by outrunning a
/// span: whether this host dispatches the intervening calls in microseconds or in seconds, the
/// delete is answered the same.
#[tokio::test]
async fn a_delete_issued_straight_after_the_create_is_served() {
    let (router, engine) = router();
    let (code, created) = create_gateway(&router, &gateway_body("freshgw", "NONE", None)).await;
    assert_eq!(
        code, 202,
        "setup: CreateGateway must be accepted, got {code} ({created})"
    );
    let id = text(&created, "gatewayId");
    hold_transient(&engine, &id);

    // The little other work the client does in between, each call answered while the gateway
    // is still provisioning.
    for (case, method, uri) in [
        ("GetGateway", "GET", format!("/gateways/{id}/")),
        ("ListGateways", "GET", "/gateways/".to_string()),
    ] {
        let (code, body) = send(&router, method, &uri, None).await;
        assert_eq!(
            code, 200,
            "case {case:?}: the intervening call must be served, got {code} ({body})"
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

    let answered = delete_gateway(&router, &id).await;
    assert_eq!(
        (
            answered.status,
            text(&answered.body, "gatewayId"),
            text(&answered.body, "status")
        ),
        (202, id.clone(), STATUS_WHILE_DELETING.to_string()),
        "case \"a delete right after the create\": expected HTTP 202 and DELETING, got {} ({})",
        answered.status,
        answered.body
    );

    let (code, gone) = await_gone(&router, &id, "a delete right after the create").await;
    assert_eq!(
        (code, error_code(&gone).as_str(), text(&gone, "message")),
        (
            404,
            "ResourceNotFoundException",
            GATEWAY_NOT_FOUND.to_string()
        ),
        "case \"a delete right after the create\": the gateway is gone once the removal is due, \
         got {code} ({gone})"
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
