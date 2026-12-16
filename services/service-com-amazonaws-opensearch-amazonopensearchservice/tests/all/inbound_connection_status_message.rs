// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `Message` member of a cross-cluster connection's status —
//! what the service has to say about the status a connection is in, beyond its code.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees. The harness comes from [`super::domain_lifecycle`] and the connection helpers
//! from [`super::cross_cluster_connections`], [`super::inbound_connections`] and
//! [`super::connection_decisions`]; this suite adds no second copy of any of them.
//!
//! RULE: a connection status's `Message` is the information the service HAS about that
//! status beyond its code ("Information about the connection"); where the service has
//! none it adds nothing, and never a rendering of its own absence. The destination owner's
//! view — `InboundConnectionStatus` — REPORTS the member whatever the status holds, as an
//! explicit null where there is nothing to add, so a client reading it to decide whether a
//! status carries detail always finds it; the source owner's view omits it where it adds
//! nothing. The member is optional in the model (`InboundConnectionStatus$Message` and
//! `OutboundConnectionStatus$Message` target `ConnectionStatusMessage`, neither
//! required nor defaulted), and both
//! views of one connection report the one record's information.
//!
//! The rule is asserted in both directions and over a SET of inputs:
//!
//! * over every status a connection's lifecycle visits once the owners decide about it
//!   — waiting to be decided, the decision being carried out, the connection in place,
//!   the refusal at rest, the connection taken down — and over every operation that
//!   projects a status (the two reports, the accept, the reject and the delete), a
//!   connection the service has nothing to say about carries no `Message` at all;
//! * a connection the service DOES have something to say about — one whose validation
//!   failed — reports that information verbatim;
//! * and over every operation of the destination owner's side — the report, the accept, the
//!   reject and the delete — the `Message` member is PRESENT in the answer whatever the
//!   status holds, carrying null where there is nothing to add.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    CONNECTION_STATUS_ACTIVE, CONNECTION_STATUS_DELETED, CONNECTION_STATUS_PENDING_ACCEPTANCE,
    CONNECTION_STATUS_REJECTED, CONNECTION_STATUS_VALIDATION_FAILED,
};

use super::connection_decisions::{accept, by_id, delete_inbound, reject};
use super::cross_cluster_connections::{
    create_connection, created_domain, describe_connections as describe_outbound, domain_info,
    reported,
};
use super::domain_lifecycle::{poll_until, Emulator};
use super::inbound_connections::describe_inbound;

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
    // The create answers through the same projection the source owner's report uses,
    // so the rule holds on it too: a request being validated has nothing said about it.
    assert_no_message(&answer.body, &format!("CreateOutboundConnection({alias:?})"));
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
    let case = format!("DescribeInboundConnections({id:?})");
    let report = describe_inbound(emulator, by_id(id)).await;
    assert_eq!(
        report.status, 200,
        "case {case}: expected 200, got {} with {:?}",
        report.status, report.body
    );
    reported(&report, &case, id)
}

/// The source owner's view of the connection `id` names.
async fn outbound_view(emulator: &Emulator, id: &str) -> Value {
    let case = format!("DescribeOutboundConnections({id:?})");
    let report = describe_outbound(emulator, by_id(id)).await;
    assert_eq!(
        report.status, 200,
        "case {case}: expected 200, got {} with {:?}",
        report.status, report.body
    );
    reported(&report, &case, id)
        .unwrap_or_else(|| panic!("case {case}: the connection must be reported, got {:?}", report.body))
}

/// Assert `connection`'s status carries no `Message` member, and answer the status code
/// it reports.
fn assert_no_message(connection: &Value, case: &str) -> String {
    let status = connection["ConnectionStatus"]["StatusCode"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: expected a StatusCode, got {connection:?}"))
        .to_string();
    let message = &connection["ConnectionStatus"]["Message"];
    assert!(
        message.is_null(),
        "case {case}: the service has nothing to add to the status {status}, so the answer \
         carries no Message, got {message:?}"
    );
    status
}

/// Wait until the destination owner's view of `id` reports `status`, asserting on every
/// look it takes on the way there that neither view carries a `Message`.
async fn awaited_status(emulator: &Emulator, id: &str, status: &str, case: &str) {
    poll_until(case, || async {
        assert_no_message(&outbound_view(emulator, id).await, &format!("{case} (outbound)"));
        match inbound_view(emulator, id).await {
            None => false,
            Some(connection) => assert_no_message(&connection, case) == status,
        }
    })
    .await;
}

#[tokio::test]
async fn a_status_the_service_has_nothing_to_say_about_carries_no_message() {
    let emulator = Emulator::new();
    for domain in ["msg-source", "msg-destination"] {
        created_domain(&emulator, domain).await;
    }

    // One connection the destination owner ACCEPTS, and one it REFUSES: the two halves
    // of the lifecycle a decision opens.
    let accepted = connect(&emulator, "msg-accepted", "msg-source", "msg-destination").await;
    let refused = connect(&emulator, "msg-refused", "msg-source", "msg-destination").await;

    // Validated, and waiting for the owner's decision.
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

    // The calls that TAKE a decision answer with the connection as that decision left
    // it, and so does the call that takes the connection down afterwards.
    let answer = accept(&emulator, &accepted).await;
    assert_eq!(
        answer.status, 200,
        "case AcceptInboundConnection: expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    assert_no_message(&answer.body["Connection"], "AcceptInboundConnection");

    let answer = reject(&emulator, &refused).await;
    assert_eq!(
        answer.status, 200,
        "case RejectInboundConnection: expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    assert_no_message(&answer.body["Connection"], "RejectInboundConnection");

    // Carrying either decision out is work the service does, and the statuses it leaves
    // the connection in say nothing beyond their codes either.
    awaited_status(
        &emulator,
        &refused,
        CONNECTION_STATUS_REJECTED,
        "DescribeInboundConnections(the refused connection, at rest)",
    )
    .await;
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
    assert_no_message(&answer.body["Connection"], "DeleteInboundConnection");
    awaited_status(
        &emulator,
        &accepted,
        CONNECTION_STATUS_DELETED,
        "DescribeInboundConnections(the deleted connection, at rest)",
    )
    .await;
}

#[tokio::test]
async fn an_inbound_status_reports_its_message_member_whatever_the_status_holds() {
    let emulator = Emulator::new();
    for domain in ["present-source", "present-destination"] {
        created_domain(&emulator, domain).await;
    }

    // Two connections, so every operation of the destination owner's side is driven: the
    // report of a connection waiting to be decided, the accept and the delete of one, and the
    // reject of the other.
    let accepted = connect(
        &emulator,
        "msg-present-accepted",
        "present-source",
        "present-destination",
    )
    .await;
    let refused = connect(
        &emulator,
        "msg-present-refused",
        "present-source",
        "present-destination",
    )
    .await;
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
        let connection = inbound_view(&emulator, id)
            .await
            .unwrap_or_else(|| panic!("case {case}: the connection must have an inbound view"));
        assert_reports_the_member(&connection, case);
    }

    // The three calls that answer with ONE connection, each read the same way.
    let decided: [(&str, Value); 3] = [
        (
            "AcceptInboundConnection",
            accept(&emulator, &accepted).await.body,
        ),
        (
            "RejectInboundConnection",
            reject(&emulator, &refused).await.body,
        ),
        (
            "DeleteInboundConnection",
            delete_inbound(&emulator, &accepted).await.body,
        ),
    ];
    for (case, body) in decided {
        assert_reports_the_member(&body["Connection"], case);
    }
}

/// Assert `connection`'s status carries the `Message` member at all — present in the answer,
/// whatever it holds — and that a status the service has nothing to add to carries it as an
/// explicit null rather than as a value.
fn assert_reports_the_member(connection: &Value, case: &str) {
    let status = connection["ConnectionStatus"]
        .as_object()
        .unwrap_or_else(|| panic!("case {case}: expected a ConnectionStatus, got {connection:?}"));
    assert!(
        status.contains_key("Message"),
        "case {case}: the status must report its Message member whatever it holds, got {status:?}"
    );
    let message = &status["Message"];
    assert!(
        message.is_null(),
        "case {case}: the service has nothing to add to this status, so the member carries \
         null, got {message:?}"
    );
}

#[tokio::test]
async fn a_status_the_service_has_information_about_reports_it() {
    let emulator = Emulator::new();
    created_domain(&emulator, "detail-source").await;

    // Rows differing in WHICH reference does not resolve: what the service has to say
    // about the failed validation is the reference itself, so each row's message is a
    // different one and none of them is a rendering of an unset member.
    let rows: [(&str, &str, &str); 3] = [
        ("the destination resolves to nothing", "detail-source", "detail-absent"),
        ("the source resolves to nothing", "detail-nowhere", "detail-source"),
        ("neither resolves", "detail-no-source", "detail-no-destination"),
    ];

    for (index, (case, source, destination)) in rows.into_iter().enumerate() {
        let id = connect(
            &emulator,
            &format!("msg-detail-{index}"),
            source,
            destination,
        )
        .await;

        // The outcome of the validation is the status the clock owes the record; the
        // information the service has about it arrives with it.
        poll_until(case, || async {
            let connection = outbound_view(&emulator, &id).await;
            connection["ConnectionStatus"]["StatusCode"] == json!(CONNECTION_STATUS_VALIDATION_FAILED)
        })
        .await;

        let connection = outbound_view(&emulator, &id).await;
        let message = connection["ConnectionStatus"]["Message"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case}: a failed validation is information the service has, so it is \
                     reported, got {:?}",
                    connection["ConnectionStatus"]
                )
            })
            .to_string();
        for unresolved in [source, destination]
            .into_iter()
            .filter(|named| *named != "detail-source")
        {
            assert!(
                message.contains(unresolved),
                "case {case}: the reported information must name what did not resolve \
                 ({unresolved}), got {message:?}"
            );
        }
    }
}
