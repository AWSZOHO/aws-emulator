// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the sentence a Resolver endpoint states while its
//! PROVISIONING is in flight.
//!
//! `ResolverEndpoint$StatusMessage` is "a detailed description of the status of
//! the Resolver endpoint"
//! (`smithy_query(query="doc",shape="ResolverEndpoint",member="StatusMessage")`)
//! and the model states no text for any step, so each step's sentence is
//! recorded behaviour. A step whose provisioning work is in flight states that
//! step under the trace clause of the request that started the work — the
//! bracketed clause this service opens such a sentence with, carrying the `Root`
//! of the caller's `X-Amzn-Trace-Id` when the caller named a trace and a minted
//! trace id when it did not — so the asynchronous work and the request that
//! asked for it are tied together. The settled step, which no request is still
//! working on, states fixed text alone.
//!
//! Every case goes over the wire the service actually speaks (awsJson1_1,
//! `POST /` with `X-Amz-Target: Route53Resolver.<OperationName>`), through the
//! same router the emulator mounts, so what is asserted is the HTTP behaviour
//! and not a handler called directly. The transport helpers are the shared ones
//! in [`super::harness`].

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_route53resolver_route53resolver::state::{
    ENDPOINT_STATUS_MESSAGE_CREATING, ENDPOINT_STATUS_MESSAGE_DELETING,
    ENDPOINT_STATUS_MESSAGE_OPERATIONAL,
};

use super::harness::{call_tracing, emulator, ok, string_member, tracing_chain, Emulator};

/// How long a case keeps LOOKING for the settled step before it gives up:
/// generous, so how fast the host runs never decides the outcome.
const SETTLE_DEADLINE: Duration = Duration::from_secs(30);

/// How long it waits before it looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(10);

/// The trace id a step's sentence opens with and the step it states, or `None`
/// when it opens with no such clause.
fn trace_clause(message: &str) -> Option<(&str, &str)> {
    message
        .strip_prefix("[Trace id: ")
        .and_then(|rest| rest.split_once("] "))
}

/// The `ResolverEndpoint` of a response.
fn endpoint(body: &Value) -> &Value {
    body.get("ResolverEndpoint")
        .unwrap_or_else(|| panic!("the response carries a ResolverEndpoint, got {body}"))
}

/// Create an OUTBOUND endpoint carrying the tracing header `tracing`, and answer
/// the response's `ResolverEndpoint`.
async fn create(router: &Emulator, creator: &str, tracing: Option<&str>) -> Value {
    let subnets = [
        format!("subnet-{creator}-a"),
        format!("subnet-{creator}-b"),
    ];
    router.hold_subnets(subnets.iter().map(String::as_str));
    let (status, body) = call_tracing(
        router,
        "CreateResolverEndpoint",
        json!({
            "CreatorRequestId": creator,
            "Direction": "OUTBOUND",
            "SecurityGroupIds": ["sg-00000000000000001"],
            "IpAddresses": [
                { "SubnetId": subnets[0] },
                { "SubnetId": subnets[1] },
            ],
        }),
        tracing,
    )
    .await;
    assert_eq!(status, 200, "the create must succeed, got {body}");
    endpoint(&body).clone()
}

/// Read the endpoint until it reports the settled step, and answer the settled
/// projection.
async fn settled(router: &Emulator, id: &str, case: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let read = ok(
            router,
            "GetResolverEndpoint",
            json!({ "ResolverEndpointId": id }),
        )
        .await;
        if string_member(endpoint(&read), "Status") == "OPERATIONAL" {
            return endpoint(&read).clone();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the endpoint must settle, it still reports {read}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Each provisioning step states its own sentence under the trace clause of the
/// request that started it, and the settled step states its sentence alone.
///
/// The table spans what the rule generalises over — where the trace comes from:
/// a caller that names its own chain (two different chains, so no single id can
/// satisfy a row by accident) and a caller that names none, which the service
/// mints a trace for. For each row the endpoint is created, settled and deleted,
/// so the create's step, the settled step and the delete's step are all asserted
/// against the same request's trace.
#[tokio::test]
async fn every_provisioning_step_states_its_sentence_under_the_requests_trace() {
    let router = emulator();

    // Each row: the case, the tracing header the caller sends, and the `Root` the
    // sentence must then carry; `None` for the caller that names no chain, whose
    // sentence carries a minted trace id instead.
    let (first_header, first_root) = tracing_chain(0x5101);
    let (second_header, second_root) = tracing_chain(0x5102);
    let rows: Vec<(&str, Option<(String, String)>)> = vec![
        (
            "a caller that names its own chain",
            Some((first_header, first_root)),
        ),
        (
            "a caller that names a second chain",
            Some((second_header, second_root)),
        ),
        ("a caller that names no chain", None),
    ];

    for (index, (case, chain)) in rows.iter().enumerate() {
        let creator = format!("step-trace-{index}");
        let created = create(
            &router,
            &creator,
            chain.as_ref().map(|(header, _)| header.as_str()),
        )
        .await;
        let id = string_member(&created, "Id");

        let created_message = string_member(&created, "StatusMessage");
        let (created_trace, created_step) = trace_clause(&created_message).unwrap_or_else(|| {
            panic!("case {case:?}: the create's step states its trace, got {created_message:?}")
        });
        assert_eq!(
            created_step, ENDPOINT_STATUS_MESSAGE_CREATING,
            "case {case:?}: expected the creating step's sentence, got {created_message:?}"
        );
        assert_trace_is(case, "the create", created_trace, chain.as_ref());

        let read = settled(&router, &id, case).await;
        let settled_message = string_member(&read, "StatusMessage");
        assert_eq!(
            settled_message, ENDPOINT_STATUS_MESSAGE_OPERATIONAL,
            "case {case:?}: the settled step states its sentence alone, got {settled_message:?}"
        );

        // The delete is a request of its own: the step it reports is stated
        // under ITS trace, whoever created the endpoint.
        let (status, body) = call_tracing(
            &router,
            "DeleteResolverEndpoint",
            json!({ "ResolverEndpointId": id }),
            chain.as_ref().map(|(header, _)| header.as_str()),
        )
        .await;
        assert_eq!(status, 200, "case {case:?}: the delete must succeed, got {body}");
        let deleted = endpoint(&body);
        assert_eq!(
            string_member(deleted, "Status"),
            "DELETING",
            "case {case:?}: the delete answers with the endpoint on its way out, got {body}"
        );
        let deleted_message = string_member(deleted, "StatusMessage");
        let (deleted_trace, deleted_step) = trace_clause(&deleted_message).unwrap_or_else(|| {
            panic!("case {case:?}: the delete's step states its trace, got {deleted_message:?}")
        });
        assert_eq!(
            deleted_step, ENDPOINT_STATUS_MESSAGE_DELETING,
            "case {case:?}: expected the deleting step's sentence, got {deleted_message:?}"
        );
        assert_trace_is(case, "the delete", deleted_trace, chain.as_ref());
        assert!(
            deleted_message.len() <= 255,
            "case {case:?}: StatusMessage must satisfy its modelled length 0..255, \
             got {deleted_message:?}"
        );
    }
}

/// What Route 53 Resolver STATES for each step an endpoint of this fixture
/// reaches: the sentence itself, as the service words it for that one step.
///
/// The model words none of them, so this is the wording the service's own
/// responses carry, and it is written out here rather than taken from the
/// crate's constants: the wording per step is what these rows pin, and Resolver
/// does not word a step by rewriting the verb of the step beside it — the delete
/// step names the resource as the API names it and closes with a period, while
/// the create step names it in words and closes with none.
const CREATING_SENTENCE: &str = "Creating the Resolver Endpoint";
const OPERATIONAL_SENTENCE: &str = "This Resolver Endpoint is operational.";
const DELETING_SENTENCE: &str = "Deleting ResolverEndpoint.";

/// Each step of one endpoint's lifecycle states, over the wire, the whole
/// sentence Resolver words for THAT step: the provisioning steps under the
/// request's trace clause, the settled step alone.
///
/// The rows span the steps an endpoint goes through — the step a create leaves
/// it in, the step the clock settles it into, and the step the delete reports —
/// and each is asserted against the sentence written above rather than against
/// the constant the implementation projects, so a step reworded to look like
/// its neighbours fails here.
#[tokio::test]
async fn each_step_states_the_whole_sentence_resolver_words_for_it() {
    let router = emulator();
    let (header, root) = tracing_chain(0x5103);

    let created = create(&router, "step-sentence", Some(&header)).await;
    let id = string_member(&created, "Id");
    assert_eq!(
        string_member(&created, "StatusMessage"),
        format!("[Trace id: {root}] {CREATING_SENTENCE}"),
        "case \"the create's step\": got {created}"
    );

    let read = settled(&router, &id, "the settled step").await;
    assert_eq!(
        string_member(&read, "StatusMessage"),
        OPERATIONAL_SENTENCE,
        "case \"the settled step\": got {read}"
    );

    let (status, body) = call_tracing(
        &router,
        "DeleteResolverEndpoint",
        json!({ "ResolverEndpointId": id }),
        Some(&header),
    )
    .await;
    assert_eq!(status, 200, "case \"the delete's step\": the delete must succeed, got {body}");
    assert_eq!(
        string_member(endpoint(&body), "StatusMessage"),
        format!("[Trace id: {root}] {DELETING_SENTENCE}"),
        "case \"the delete's step\": got {body}"
    );
}

/// Assert the clause of `from`'s sentence carries the trace the request named,
/// or a trace id of X-Ray's own form when the request named none.
fn assert_trace_is(case: &str, from: &str, trace: &str, chain: Option<&(String, String)>) {
    match chain {
        Some((_, root)) => assert_eq!(
            trace, root,
            "case {case:?}: {from} must state the Root the request named, got {trace:?}"
        ),
        None => assert!(
            service_common::xray_trace::is_trace_id(trace),
            "case {case:?}: {from} must state a minted trace id, got {trace:?}"
        ),
    }
}
