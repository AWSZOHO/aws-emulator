// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `Message` member of a cross-cluster connection's status —
//! what the service reports about the connection, beyond the code its status carries.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees. The harness comes from [`super::domain_lifecycle`] and the connection helpers
//! from [`super::cross_cluster_connections`], [`super::inbound_connections`] and
//! [`super::connection_decisions`]; this suite adds no second copy of any of them.
//!
//! RULE: `InboundConnectionStatus$Message` is "information about the connection", and the
//! destination owner's side reports information only about a connection the service has PUT
//! IN PLACE. The member is written on every answer that carries an `InboundConnection`, and
//! it carries
//!
//! * the information the service holds about a connection that is in place — the
//!   placeholder standing for "nothing in particular"
//!   (`crate::state::INBOUND_STATUS_NO_INFORMATION`) where it holds nothing else — for as
//!   long as that record lasts, including while the connection is being taken down and once
//!   it is gone, because having been in place is not something a delete undoes;
//! * and null for a record that is not a connection in place: a request waiting for this
//!   owner's decision, one it has approved but the service has not provisioned yet, one it
//!   refused, and one taken down before it was ever put in place.
//!
//! The source owner's view — `OutboundConnectionStatus$Message`, "verbose information for
//! the outbound connection" — carries the detail the record holds and is omitted where the
//! record holds none. Both members are optional in the model (each targets
//! `ConnectionStatusMessage`, neither required nor defaulted).
//!
//! The rule is asserted over a SET of inputs: every status the destination owner's view
//! visits, reached through every operation that projects one (the two reports, the accept,
//! the reject and the delete), both for a connection the service put in place and for one it
//! never did.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    CONNECTION_STATUS_ACTIVE, CONNECTION_STATUS_APPROVED, CONNECTION_STATUS_DELETED,
    CONNECTION_STATUS_DELETING, CONNECTION_STATUS_PENDING_ACCEPTANCE, CONNECTION_STATUS_REJECTED,
    CONNECTION_STATUS_REJECTING, CONNECTION_STATUS_VALIDATION_FAILED, INBOUND_STATUS_NO_INFORMATION,
};

use super::connection_decisions::{accept, by_id, delete_inbound, reject};
use super::cross_cluster_connections::{
    create_connection, created_domain, describe_connections as describe_outbound, domain_info,
    reported,
};
use super::domain_lifecycle::{poll_until, Emulator};
use super::inbound_connections::describe_inbound;

/// What the destination owner's side reports as its information about a connection it has
/// put in place and holds nothing else about, as a JSON value.
fn in_place_information() -> Value {
    json!(INBOUND_STATUS_NO_INFORMATION)
}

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
    // The create answers through the source owner's projection, which omits the member
    // where the record holds no detail: a request being validated has none.
    assert!(
        answer.body["ConnectionStatus"]["Message"].is_null(),
        "case CreateOutboundConnection({alias:?}): a request being validated holds no detail, \
         got {:?}",
        answer.body["ConnectionStatus"]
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

/// Assert the destination owner's view of `connection` reports `expected` as its
/// information about the connection — the member written whatever it holds — and answer
/// the status code it reports.
fn assert_reports(connection: &Value, case: &str, expected: &Value) -> String {
    let status = connection["ConnectionStatus"]
        .as_object()
        .unwrap_or_else(|| panic!("case {case}: expected a ConnectionStatus, got {connection:?}"));
    assert!(
        status.contains_key("Message"),
        "case {case}: the status reports its Message member whatever it holds, got {status:?}"
    );
    let reported = &status["Message"];
    assert_eq!(
        reported, expected,
        "case {case}: expected {expected:?} as the information about the connection, got \
         {reported:?}"
    );
    status["StatusCode"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: expected a StatusCode, got {status:?}"))
        .to_string()
}

/// Assert the source owner's view of `connection` carries no detail: the member is omitted
/// where the record holds none.
fn assert_no_outbound_detail(connection: &Value, case: &str) {
    assert!(
        connection["ConnectionStatus"]["Message"].is_null(),
        "case {case}: the source owner's view omits the member where the record holds no \
         detail, got {:?}",
        connection["ConnectionStatus"]["Message"]
    );
}

/// One reported connection's `ConnectionStatus.StatusCode`.
fn status_code(connection: &Value, case: &str) -> String {
    connection["ConnectionStatus"]["StatusCode"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: expected a StatusCode, got {connection:?}"))
        .to_string()
}

/// Wait until the destination owner's view of `id` reports `status`, then assert that the
/// view reports `expected` as its information about the connection. Every look on the way
/// there asserts the source owner's view carries no detail the record does not hold.
///
/// The statuses waited for are ones the clock owes nothing further from, so the read the
/// assertion is made on reports the same status the wait ended at.
async fn awaited_status(emulator: &Emulator, id: &str, status: &str, expected: &Value, case: &str) {
    poll_until(case, || async {
        assert_no_outbound_detail(&outbound_view(emulator, id).await, &format!("{case} (outbound)"));
        inbound_view(emulator, id)
            .await
            .is_some_and(|connection| status_code(&connection, case) == status)
    })
    .await;
    let connection = inbound_view(emulator, id)
        .await
        .unwrap_or_else(|| panic!("case {case}: the connection must have an inbound view"));
    assert_eq!(
        assert_reports(&connection, case, expected),
        status,
        "case {case}: expected the connection to rest at {status}, got {connection:?}"
    );
}

#[tokio::test]
async fn the_destination_owners_view_reports_information_about_a_connection_in_place() {
    let emulator = Emulator::new();
    for domain in ["msg-source", "msg-destination"] {
        created_domain(&emulator, domain).await;
    }

    // One connection the destination owner ACCEPTS, and one it REFUSES: the two halves
    // of the lifecycle a decision opens. Neither is a connection in place yet.
    let accepted = connect(&emulator, "msg-accepted", "msg-source", "msg-destination").await;
    let refused = connect(&emulator, "msg-refused", "msg-source", "msg-destination").await;

    let nothing = Value::Null;
    for (id, case) in [
        (&accepted, "the connection to be accepted"),
        (&refused, "the connection to be refused"),
    ] {
        awaited_status(
            &emulator,
            id,
            CONNECTION_STATUS_PENDING_ACCEPTANCE,
            &nothing,
            &format!("DescribeInboundConnections({case}, waiting to be decided)"),
        )
        .await;
    }

    // The calls that TAKE a decision answer with the connection as that decision left it,
    // and a decision is not yet a connection in place.
    let answer = accept(&emulator, &accepted).await;
    assert_eq!(
        answer.status, 200,
        "case AcceptInboundConnection: expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        assert_reports(&answer.body["Connection"], "AcceptInboundConnection", &nothing),
        CONNECTION_STATUS_APPROVED,
        "case AcceptInboundConnection: expected the approved request, got {:?}",
        answer.body["Connection"]
    );

    let answer = reject(&emulator, &refused).await;
    assert_eq!(
        answer.status, 200,
        "case RejectInboundConnection: expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        assert_reports(&answer.body["Connection"], "RejectInboundConnection", &nothing),
        CONNECTION_STATUS_REJECTING,
        "case RejectInboundConnection: expected the refusal in process, got {:?}",
        answer.body["Connection"]
    );

    // A refused request never becomes a connection, so the refusal at rest reports nothing
    // about one either.
    awaited_status(
        &emulator,
        &refused,
        CONNECTION_STATUS_REJECTED,
        &nothing,
        "DescribeInboundConnections(the refused connection, at rest)",
    )
    .await;

    // The accepted request becomes a connection the service has PUT IN PLACE, and from
    // there on the view reports its information about it.
    awaited_status(
        &emulator,
        &accepted,
        CONNECTION_STATUS_ACTIVE,
        &in_place_information(),
        "DescribeInboundConnections(the accepted connection, in place)",
    )
    .await;

    // Taking a connection down does not unmake the connection that was in place: the
    // delete's own answer and every later read go on reporting the information.
    let answer = delete_inbound(&emulator, &accepted).await;
    assert_eq!(
        answer.status, 200,
        "case DeleteInboundConnection: expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        assert_reports(
            &answer.body["Connection"],
            "DeleteInboundConnection",
            &in_place_information()
        ),
        CONNECTION_STATUS_DELETING,
        "case DeleteInboundConnection: expected the connection being taken down, got {:?}",
        answer.body["Connection"]
    );
    awaited_status(
        &emulator,
        &accepted,
        CONNECTION_STATUS_DELETED,
        &in_place_information(),
        "DescribeInboundConnections(the deleted connection, at rest)",
    )
    .await;
}

#[tokio::test]
async fn a_connection_taken_down_before_it_was_in_place_reports_nothing_about_one() {
    let emulator = Emulator::new();
    for domain in ["gone-source", "gone-destination"] {
        created_domain(&emulator, domain).await;
    }

    // The same statuses as the row above — the connection being taken down and the record
    // at rest — reached WITHOUT the connection ever having been put in place, so what the
    // view reports follows from the connection rather than from the status code.
    let id = connect(&emulator, "msg-gone", "gone-source", "gone-destination").await;
    let nothing = Value::Null;
    awaited_status(
        &emulator,
        &id,
        CONNECTION_STATUS_PENDING_ACCEPTANCE,
        &nothing,
        "DescribeInboundConnections(the connection taken down undecided, waiting)",
    )
    .await;

    let answer = delete_inbound(&emulator, &id).await;
    assert_eq!(
        answer.status, 200,
        "case DeleteInboundConnection(undecided): expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        assert_reports(
            &answer.body["Connection"],
            "DeleteInboundConnection(undecided)",
            &nothing
        ),
        CONNECTION_STATUS_DELETING,
        "case DeleteInboundConnection(undecided): expected the record being taken down, got {:?}",
        answer.body["Connection"]
    );
    awaited_status(
        &emulator,
        &id,
        CONNECTION_STATUS_DELETED,
        &nothing,
        "DescribeInboundConnections(the connection taken down undecided, at rest)",
    )
    .await;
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
