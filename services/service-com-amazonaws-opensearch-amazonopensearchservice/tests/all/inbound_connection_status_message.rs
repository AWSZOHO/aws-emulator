// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `InboundConnectionStatus$Message` — what the DESTINATION domain
//! owner's view of a cross-cluster connection says about the status it is in.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees. The harness comes from [`super::domain_lifecycle`] and the connection helpers
//! from [`super::cross_cluster_connections`], [`super::inbound_connections`] and
//! [`super::connection_decisions`]; this suite adds no second copy of any of them.
//!
//! RULE: while a connection WAITS on its destination owner — the request is there to be
//! decided, or the decision to take it has been made and the service has not begun
//! putting the connection in place — nothing has been said about it beyond where it is,
//! so its status carries no message. From the point the service takes the connection in
//! hand — provisioning it, carrying a refusal out, taking it down — every report of it
//! carries one: the detail where the status has any, and the text that says there is none
//! otherwise. A client reading the member unconditionally therefore finds it exactly
//! where the service has something to report.
//!
//! The rule is asserted over the WHOLE lifecycle and every operation that projects the
//! inbound view — the report, the accept, the reject and the delete — by checking each
//! answer's message against the status that same answer reports, on an accepted
//! connection and on a refused one.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    CONNECTION_STATUS_ACTIVE, CONNECTION_STATUS_APPROVED, CONNECTION_STATUS_DELETED,
    CONNECTION_STATUS_NO_DETAIL, CONNECTION_STATUS_PENDING_ACCEPTANCE, CONNECTION_STATUS_REJECTED,
};

use super::connection_decisions::{accept, by_id, delete_inbound, reject};
use super::cross_cluster_connections::{create_connection, created_domain, domain_info};
use super::domain_lifecycle::{poll_until, Emulator};
use super::inbound_connections::describe_inbound;

/// The statuses in which a connection waits on its destination owner, so the owner's
/// view of it carries no message: the request waiting to be decided, and the request
/// whose acceptance the service has not yet begun carrying out.
const AWAITING_THE_OWNER: [&str; 2] = [
    CONNECTION_STATUS_PENDING_ACCEPTANCE,
    CONNECTION_STATUS_APPROVED,
];

/// Create one connection from `source` to `destination` and answer its `ConnectionId`.
async fn connect(emulator: &Emulator, alias: &str, source: &str, destination: &str) -> String {
    let answer = create_connection(
        emulator,
        json!({
            "ConnectionAlias": alias,
            "LocalDomainInfo": domain_info(source, None, None),
            "RemoteDomainInfo": domain_info(destination, None, None),
        }),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case CreateOutboundConnection({alias:?}): expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["ConnectionId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case CreateOutboundConnection({alias:?}): expected a ConnectionId, got {:?}", answer.body)
        })
        .to_string()
}

/// The destination owner's view of the connection `id` names, or `None` while the
/// connection has no such view.
async fn inbound_view(emulator: &Emulator, id: &str) -> Option<Value> {
    let report = describe_inbound(emulator, by_id(id)).await;
    assert_eq!(
        report.status, 200,
        "case DescribeInboundConnections({id:?}): expected 200, got {} with {:?}",
        report.status, report.body
    );
    report.body["Connections"]
        .as_array()
        .and_then(|connections| connections.first())
        .cloned()
}

/// Assert `connection`'s status message is the one the RULE gives for the status that
/// same answer reports, and answer that status.
fn assert_message_matches_status(connection: &Value, case: &str) -> String {
    let status = connection["ConnectionStatus"]["StatusCode"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: expected a StatusCode, got {connection:?}"))
        .to_string();
    let message = &connection["ConnectionStatus"]["Message"];
    if AWAITING_THE_OWNER.contains(&status.as_str()) {
        assert!(
            message.is_null(),
            "case {case}: a connection at {status} waits on its owner and has nothing said \
             about it, got {message:?}"
        );
    } else {
        assert_eq!(
            message,
            &json!(CONNECTION_STATUS_NO_DETAIL),
            "case {case}: a connection at {status} is in the service's hands, so its status \
             carries a message, got {message:?}"
        );
    }
    status
}

/// Wait until the destination owner's view of `id` reports `status`, asserting the rule
/// on every look it takes on the way there.
async fn awaited_status(emulator: &Emulator, id: &str, status: &str, case: &str) {
    poll_until(case, || async {
        match inbound_view(emulator, id).await {
            None => false,
            Some(connection) => assert_message_matches_status(&connection, case) == status,
        }
    })
    .await;
}

#[tokio::test]
async fn the_destination_owners_view_reports_a_message_once_the_service_holds_the_connection() {
    let emulator = Emulator::new();
    for domain in ["msg-source", "msg-destination"] {
        created_domain(&emulator, domain).await;
    }

    // One connection the destination owner ACCEPTS, and one it REFUSES: the two halves
    // of the lifecycle a decision opens.
    let accepted = connect(&emulator, "msg-accepted", "msg-source", "msg-destination").await;
    let refused = connect(&emulator, "msg-refused", "msg-source", "msg-destination").await;

    // Validated, and waiting for the owner's decision: nothing is said about it.
    for (id, case) in [
        (&accepted, "the connection to be accepted"),
        (&refused, "the connection to be refused"),
    ] {
        awaited_status(
            &emulator,
            id,
            CONNECTION_STATUS_PENDING_ACCEPTANCE,
            &format!("DescribeInboundConnections({case}, waiting to be decided)"),
        )
        .await;
    }

    // The call that TAKES the decision answers with the connection as that decision left
    // it, and so does the call that takes the connection down afterwards.
    let answer = accept(&emulator, &accepted).await;
    assert_eq!(
        answer.status, 200,
        "case AcceptInboundConnection: expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    assert_message_matches_status(&answer.body["Connection"], "AcceptInboundConnection");

    let answer = reject(&emulator, &refused).await;
    assert_eq!(
        answer.status, 200,
        "case RejectInboundConnection: expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    let refusing = assert_message_matches_status(&answer.body["Connection"], "RejectInboundConnection");
    assert!(
        !AWAITING_THE_OWNER.contains(&refusing.as_str()),
        "case RejectInboundConnection: carrying a refusal out is the service's own work, so \
         the answer must report a status outside {AWAITING_THE_OWNER:?}, got {refusing}"
    );

    // Carrying either decision out is work the service does, and the statuses it leaves
    // the connection in all carry a message.
    awaited_status(
        &emulator,
        &refused,
        CONNECTION_STATUS_REJECTED,
        "DescribeInboundConnections(the refused connection, at rest)",
    )
    .await;

    // ... and an accepted connection the service has put in place reports one too.
    awaited_status(
        &emulator,
        &accepted,
        CONNECTION_STATUS_ACTIVE,
        "DescribeInboundConnections(the accepted connection, in place)",
    )
    .await;

    let answer = delete_inbound(&emulator, &accepted).await;
    assert_eq!(
        answer.status, 200,
        "case DeleteInboundConnection: expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    let deleting =
        assert_message_matches_status(&answer.body["Connection"], "DeleteInboundConnection");
    assert!(
        !AWAITING_THE_OWNER.contains(&deleting.as_str()),
        "case DeleteInboundConnection: taking the connection down is the service's own work, \
         so the answer must report a status outside {AWAITING_THE_OWNER:?}, got {deleting}"
    );
    awaited_status(
        &emulator,
        &accepted,
        CONNECTION_STATUS_DELETED,
        "DescribeInboundConnections(the deleted connection, at rest)",
    )
    .await;
}
