// SPDX-License-Identifier: CC0-1.0

//! What a call of this service that is idempotent on a token does when the request states that
//! member not at all — read where a client reads it: off the `rpcv2Cbor` wire, and in the store
//! afterwards.
//!
//! The rule under test: **this service REQUIRES `ClientToken` on every call whose input declares
//! it. A request stating that member not at all is refused with the modelled
//! `InvalidInputException` ("A request parameter is missing or not valid", `@httpError(400)`),
//! whose whole `Message` is the fixed sentence `ClientToken is required` — naming the member and
//! nothing of the request — and the call performs nothing: no resource is minted, nothing is
//! rotated, and the refusal is decided from the request ALONE, ahead of every resource the
//! request names.**
//!
//! Where the rule comes from: the recorded wire. The model marks only the resource's own members
//! `@required` and documents the token as one a code-generated client fills in ("The SDK
//! generates one automatically when the field is omitted"), so only a caller writing the request
//! itself can leave it out — and the recordings show that request refused rather than served.
//! The member is held to its OWN constraints while it IS stated: a value its `@length` 1..64 and
//! `@pattern` exclude earns AWS's constraint envelope instead
//! (`crate::idempotency_token_value_boundary`).
//!
//! The rows span what the rule generalises over:
//!
//! * every call whose input declares the member — the creates of a bus, of an EventSource and of
//!   a subscriber, and the rotation of a webhook credential — so the rule is keyed to the member
//!   rather than to one operation or to creates alone;
//! * the ORDERING: a tokenless create naming a bus that does not exist is refused for the
//!   MEMBER rather than for the bus, so the decision is read from the request before anything is
//!   resolved;
//! * what the refusal left behind: nothing — the store holds no resource of a refused call;
//! * the COMPLEMENT of every row: the same request stating a token IS served, so what the rows
//!   above refuse is the member's absence and not the payload beside it;
//! * what the rule does NOT reach: a call whose input declares no such member, which is served
//!   without one.
//!
//! Nothing here waits on the wall clock: the one wait is for a bus to REPORT `ACTIVE`, polled for
//! that CONDITION under a generous deadline by the shared harness.

use engine::InMemoryEngine;
use smithy_server_runtime::Operation;

use service_com_amazonaws_eventbridgev2_awseventsv2 as eventsv2;

use eventsv2::ops::create_event_bus::CreateEventBus;
use eventsv2::ops::create_event_source::CreateEventSource;
use eventsv2::ops::create_subscriber::CreateSubscriber;
use eventsv2::ops::list_event_buses::ListEventBuses;
use eventsv2::ops::types::{ListEventBusesInput, RotateWebhookCredentialsInput};

use crate::modelled_input_refusal::{
    assert_refused, bus_names, create_bus, create_source, create_subscriber, encoded,
    fresh_client_token, rendered, source_names, subscriber_names, unminted_arn, Wire,
    INVALID_INPUT_EXCEPTION, REGION, WHOLE_PAGE,
};

/// The status a refusal of this class is served on: `InvalidInputException`'s own
/// `@httpError(400)`.
const INVALID_INPUT_STATUS: u16 = 400;

/// The whole `Message` the refusal carries. Written out here rather than read from the crate, so
/// a wrong sentence in `src/` cannot make this suite pass; fixed text naming the member, with no
/// value of the request in it.
const CLIENT_TOKEN_REQUIRED: &str = "ClientToken is required";

/// RULE: every CREATE whose input declares the member refuses a request that states none, and
/// mints nothing — while the same request stating a token is served.
#[tokio::test]
async fn every_create_that_takes_the_idempotency_token_requires_one() {
    let wire = Wire::new();
    let bus = wire.active_bus("the bus the children are created on", "token-required").await;

    // (what the row is, the operation's routing key, the tokenless body, the same body with a
    // token) — one row per call whose input declares the member.
    let rows: Vec<(&str, &str, Vec<u8>, Vec<u8>)> = vec![
        (
            "a bus create",
            CreateEventBus::<InMemoryEngine>::NAME,
            encoded::<CreateEventBus<InMemoryEngine>>(&create_bus("tokenless-bus", None)),
            encoded::<CreateEventBus<InMemoryEngine>>(&create_bus(
                "tokenless-bus",
                Some(&fresh_client_token()),
            )),
        ),
        (
            "an event-source create",
            CreateEventSource::<InMemoryEngine>::NAME,
            encoded::<CreateEventSource<InMemoryEngine>>(&create_source(
                "tokenless-source",
                &bus,
                None,
            )),
            encoded::<CreateEventSource<InMemoryEngine>>(&create_source(
                "tokenless-source",
                &bus,
                Some(&fresh_client_token()),
            )),
        ),
        (
            "a subscriber create",
            CreateSubscriber::<InMemoryEngine>::NAME,
            encoded::<CreateSubscriber<InMemoryEngine>>(&create_subscriber(
                "tokenless-subscriber",
                &bus,
                None,
            )),
            encoded::<CreateSubscriber<InMemoryEngine>>(&create_subscriber(
                "tokenless-subscriber",
                &bus,
                Some(&fresh_client_token()),
            )),
        ),
    ];

    for (case, operation, tokenless, with_token) in rows {
        let (status, body) = wire.send(operation, tokenless).await;
        assert_refused(
            case,
            status,
            &body,
            INVALID_INPUT_STATUS,
            INVALID_INPUT_EXCEPTION,
            Some(CLIENT_TOKEN_REQUIRED),
        );

        // The complement: the same request stating a token is served, so what was refused is
        // the member's absence rather than anything else the body carried.
        let (status, body) = wire.send(operation, with_token).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the same request stating a token must be served, got {status} with \
             {:?}",
            rendered(&body)
        );
    }

    // What the refused calls left behind: nothing of their own. Each served complement minted
    // its resource under the row's name, so the name appearing once is what the complement
    // created and never what the refusal did.
    let case = "what the rows left behind";
    let buses = bus_names(&wire, case).await;
    assert_eq!(
        buses.iter().filter(|name| *name == "tokenless-bus").count(),
        1,
        "case {case:?}: exactly the served create minted a bus, got {buses:?}"
    );
    let sources = source_names(&wire, case, &bus).await;
    assert_eq!(
        sources
            .iter()
            .filter(|name| *name == "tokenless-source")
            .count(),
        1,
        "case {case:?}: exactly the served create minted an event source, got {sources:?}"
    );
    let subscribers = subscriber_names(&wire, case, &bus).await;
    assert_eq!(
        subscribers
            .iter()
            .filter(|name| *name == "tokenless-subscriber")
            .count(),
        1,
        "case {case:?}: exactly the served create minted a subscriber, got {subscribers:?}"
    );
}

/// RULE, on the ORDERING: the member is read from the REQUEST, so a tokenless create naming a
/// bus that does not exist is refused for the member rather than for the bus.
#[tokio::test]
async fn a_tokenless_create_is_refused_before_the_bus_it_names_is_resolved() {
    let wire = Wire::new();
    let absent = unminted_arn(REGION, "no-such-bus", "zzzzzzzzzzzzzzzzzzzzzzzzz");

    for (case, operation, body) in [
        (
            "an event-source create on a bus that does not exist",
            CreateEventSource::<InMemoryEngine>::NAME,
            encoded::<CreateEventSource<InMemoryEngine>>(&create_source(
                "orphan-source",
                &absent,
                None,
            )),
        ),
        (
            "a subscriber create on a bus that does not exist",
            CreateSubscriber::<InMemoryEngine>::NAME,
            encoded::<CreateSubscriber<InMemoryEngine>>(&create_subscriber(
                "orphan-subscriber",
                &absent,
                None,
            )),
        ),
    ] {
        let (status, body) = wire.send(operation, body).await;
        assert_refused(
            case,
            status,
            &body,
            INVALID_INPUT_STATUS,
            INVALID_INPUT_EXCEPTION,
            Some(CLIENT_TOKEN_REQUIRED),
        );
    }
}

/// RULE, on the one call that is not a create: the ROTATION of a webhook credential takes the
/// same member and requires it the same way, and rotates nothing when it is absent.
#[tokio::test]
async fn a_rotation_that_states_no_token_is_refused() {
    let wire = Wire::new();
    // A webhook event-source ARN of the form the member's own `@pattern` admits, naming no
    // stored source: the member's constraints are judged at the request boundary, so a value
    // outside them would be refused for the ARN before this rule is reached.
    let absent_source = format!(
        "arn:aws:events:{REGION}:000000000000:event-sourcev2/webhook/no-such-source/\
         zzzzzzzzzzzzzzzzzzzzzzzzz"
    );

    let (status, body) = wire
        .call::<eventsv2::ops::rotate_webhook_credentials::RotateWebhookCredentials<InMemoryEngine>>(
            &RotateWebhookCredentialsInput {
                event_source_arn: absent_source,
                client_token: None,
                ..Default::default()
            },
        )
        .await;
    assert_refused(
        "a rotation stating the member not at all",
        status,
        &body,
        INVALID_INPUT_STATUS,
        INVALID_INPUT_EXCEPTION,
        Some(CLIENT_TOKEN_REQUIRED),
    );
}

/// What the rule does NOT reach: a call whose input declares no such member is served without
/// one, so the refusal above is about the member and not about every request of this service.
#[tokio::test]
async fn a_call_that_takes_no_such_member_is_served_without_one() {
    let wire = Wire::new();
    let (status, body) = wire
        .call::<ListEventBuses<InMemoryEngine>>(&ListEventBusesInput {
            max_results: WHOLE_PAGE,
            ..Default::default()
        })
        .await;
    assert_eq!(
        status, 200,
        "case \"a listing, whose input declares no idempotency token\": expected 200, got \
         {status} with {:?}",
        rendered(&body)
    );
}
