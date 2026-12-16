// SPDX-License-Identifier: CC0-1.0

//! What a call of this service that CAN be idempotent on a token does when the request states
//! that member not at all — read where a client reads it: off the `rpcv2Cbor` wire, and in the
//! store afterwards.
//!
//! The rule under test: **a call whose input declares the idempotency token is served only when
//! the request carries a value in that member. A request that reaches this service stating the
//! member not at all is refused `400` `InvalidInputException` for the member — the sentence
//! `eventsv2::state::idempotency_token_required` words, in its entirety — decided from the
//! request alone, so it is answered before any resource the request names is resolved and
//! writes nothing. The same request stating a usable token is served exactly as before, and the
//! member is held to its OWN constraints while it is stated: a value its `@length` 1..64 and
//! `@pattern` exclude earns AWS's constraint envelope
//! (`crate::idempotency_token_value_boundary`).**
//!
//! Where the rule comes from: `smithy_query(query="shape",
//! shape="CreateEventBusRequest,CreateEventSourceRequest,CreateSubscriberRequest,RotateWebhookCredentialsRequest")`
//! shows `ClientToken` on exactly those four inputs — `@idempotencyToken`, `@length` 1..64,
//! `@pattern` `^[\u0021-\u007E]+$` — and `InvalidInputException` ("A request parameter is
//! missing or not valid.", `@httpError` 400) is a common error of every operation this service
//! declares. The model marks none of those members `@required` and documents the member as "The
//! SDK generates one automatically when the field is omitted", which is what a code-generated
//! CLIENT does with it; the SERVICE requires the value to be there on the wire, so a request
//! that a client filled nothing in for is a request parameter that is missing.
//!
//! The rows span what the rule generalises over:
//!
//! * every call whose input declares the member — the creates of a bus, of an EventSource and
//!   of a subscriber, and the rotation of a webhook credential — so the rule is keyed to the
//!   member rather than to one operation or to creates alone;
//! * what the request carries BESIDE the member: nothing but the members the model requires,
//!   each optional member the shape declares (a description, tags, a storage configuration at
//!   each published bound of its retention period) and the published bounds of the resource
//!   name (the shortest the grammar admits, one of exactly the length maximum, and one
//!   carrying every punctuation character it allows) — each row refused without the member and
//!   served with it, so the refusal is about the member and not about the payload;
//! * whether the resource the request names is there: a create stating no token on a bus that
//!   does not exist is refused for the member, while the same create stating a token is
//!   answered about the bus — so the parameter is decided ahead of the store;
//! * what a refused call left behind: nothing — no resource of the name it asked for, and a
//!   rotation that was refused left the credential that was there in place;
//! * the operations the member does not appear on: a listing, a read, an update and a delete,
//!   each driven with no token anywhere in the request and each served.
//!
//! Nothing here waits on the wall clock: the one wait is for a bus to REPORT `ACTIVE`, polled
//! for that CONDITION under a generous deadline by the shared harness.

use std::collections::HashMap;

use engine::InMemoryEngine;
use smithy_server_runtime::Operation;

use service_com_amazonaws_eventbridgev2_awseventsv2 as eventsv2;

use eventsv2::ops::create_event_bus::CreateEventBus;
use eventsv2::ops::create_event_source::CreateEventSource;
use eventsv2::ops::create_subscriber::CreateSubscriber;
use eventsv2::ops::delete_event_bus::DeleteEventBus;
use eventsv2::ops::describe_event_bus::DescribeEventBus;
use eventsv2::ops::describe_event_source::DescribeEventSource;
use eventsv2::ops::describe_subscriber::DescribeSubscriber;
use eventsv2::ops::list_event_buses::ListEventBuses;
use eventsv2::ops::rotate_webhook_credentials::RotateWebhookCredentials;
use eventsv2::ops::types::{
    CreateEventBusInput, DeleteEventBusInput, DescribeEventBusInput, DescribeEventSourceInput,
    DescribeSubscriberInput, ListEventBusesInput, RotateWebhookCredentialsInput,
    StorageConfiguration, UpdateEventBusInput,
};
use eventsv2::ops::update_event_bus::UpdateEventBus;

use crate::modelled_input_refusal::{
    assert_refused, bus_names, create_bus, create_source, create_subscriber, encoded,
    fresh_client_token, refusal, rendered, source_names, subscriber_names, unminted_arn,
    with_client_token, Wire, INVALID_INPUT_EXCEPTION, REGION, RESOURCE_NOT_FOUND_EXCEPTION,
    WHOLE_PAGE,
};
use crate::webhook_event_source::{static_token, webhook, Webhooks};

/// The status a request refused for a parameter of its own carries:
/// `InvalidInputException`'s own `@httpError(400)`.
const INVALID_INPUT_STATUS: u16 = 400;

/// The status a call answered about a resource that is not there carries:
/// `ResourceNotFoundException`'s own `@httpError(404)`.
const NOT_FOUND_STATUS: u16 = 404;

/// The published `@length` maximum of `EventBusName`.
/// Source: `smithy_query(query="operation", operation="CreateEventBus")` — `Name` is
/// `@length` 1..256 with `@pattern` `^[A-Za-z0-9][\.\-_A-Za-z0-9]*$`.
const EVENT_BUS_NAME_MAX: usize = 256;

/// The published `@range` of `RetentionPeriodInDays`.
/// Source: `smithy_query(query="shape", shape="StorageConfiguration")` — 1..365.
const RETENTION_FLOOR: i32 = 1;
const RETENTION_CEILING: i32 = 365;

/// The member every call that is idempotent on a token takes it in, as the model spells it on
/// the wire.
/// Source: `smithy_query(query="shape", shape="CreateEventBusRequest")`.
const CLIENT_TOKEN_MEMBER: &str = "ClientToken";

/// The calls whose input the model declares that member on, which are the ones the rows below
/// drive: every other operation of this service never sees it
/// ([`an_operation_that_takes_no_idempotency_token_is_served_without_one`]).
/// Source: `smithy_query(query="digest")` read against each input shape, which is what
/// [`the_calls_that_take_the_member_are_the_ones_the_model_declares_it_on`] asserts.
const CALLS_TAKING_THE_MEMBER: [&str; 4] = [
    "CreateEventBus",
    "CreateEventSource",
    "CreateSubscriber",
    "RotateWebhookCredentials",
];

/// The whole `Message` a call refused for that member answers with, as AWS words that error
/// class: the member name the model declares, and no variable part at all.
const TOKEN_REQUIRED_MESSAGE: &str = "ClientToken is required";

/// [`TOKEN_REQUIRED_MESSAGE`], after holding this service's own wording to it — so the rows
/// assert the sentence rather than whatever the implementation happens to say.
fn token_required() -> String {
    let stated = eventsv2::state::idempotency_token_required();
    assert_eq!(
        stated, TOKEN_REQUIRED_MESSAGE,
        "the refusal of an unstated idempotency token must be worded {TOKEN_REQUIRED_MESSAGE:?}, \
         got {stated:?}"
    );
    stated
}

/// An `EventBusArn` of the modelled grammar that this service never minted, for the rows
/// about a request naming a bus that is not there.
fn absent_bus() -> String {
    unminted_arn(REGION, "no-such-bus", "zzzzzzzzzzzzzzzzzzzzzzzzz")
}

// ---------------------------------------------------------------------------
// Which calls the rule reaches
// ---------------------------------------------------------------------------

/// The calls the rule is about are exactly the ones whose INPUT SHAPE declares the member —
/// read off each operation's own input schema, over every operation this service's model binds,
/// so a call that gains or loses the member is not left to review.
#[tokio::test]
async fn the_calls_that_take_the_member_are_the_ones_the_model_declares_it_on() {
    macro_rules! declaring_the_member {
        ($($module:ident :: $operation:ident),+ $(,)?) => {{
            let mut declaring: Vec<&'static str> = Vec::new();
            $({
                type Op = eventsv2::ops::$module::$operation<InMemoryEngine>;
                let declares = <Op as Operation>::INPUT_SCHEMA
                    .members()
                    .iter()
                    .any(|member| member.member_name() == Some(CLIENT_TOKEN_MEMBER));
                if declares {
                    declaring.push(<Op as Operation>::NAME);
                }
            })+
            declaring
        }};
    }

    // Every operation the model binds.
    // Source: `smithy_query(query="digest")` — the 26 operations bound to `AWSEventsV2`.
    let declaring = declaring_the_member!(
        create_event_bus::CreateEventBus,
        create_event_source::CreateEventSource,
        create_subscriber::CreateSubscriber,
        delete_event_bus::DeleteEventBus,
        delete_event_source::DeleteEventSource,
        delete_resource_policy::DeleteResourcePolicy,
        delete_subscriber::DeleteSubscriber,
        describe_event_bus::DescribeEventBus,
        describe_event_source::DescribeEventSource,
        describe_subscriber::DescribeSubscriber,
        get_resource_policy::GetResourcePolicy,
        list_event_buses::ListEventBuses,
        list_event_sources::ListEventSources,
        list_resource_policies::ListResourcePolicies,
        list_subscribers::ListSubscribers,
        list_tags_for_resource::ListTagsForResource,
        put_events::PutEvents,
        put_raw_events::PutRawEvents,
        put_resource_policy::PutResourcePolicy,
        revoke_resource::RevokeResource,
        rotate_webhook_credentials::RotateWebhookCredentials,
        tag_resource::TagResource,
        untag_resource::UntagResource,
        update_event_bus::UpdateEventBus,
        update_event_source::UpdateEventSource,
        update_subscriber::UpdateSubscriber,
    );

    let case = "the calls whose input declares the idempotency token";
    assert_eq!(
        declaring,
        CALLS_TAKING_THE_MEMBER.to_vec(),
        "case {case:?}: the rule must reach exactly the calls the model declares the member on, \
         got {declaring:?}"
    );
}

// ---------------------------------------------------------------------------
// The rule, over every create that takes the member
// ---------------------------------------------------------------------------

/// Every create whose input declares the member is REFUSED when the request states it not at
/// all — the same status, the same error class and the same whole sentence on each — and mints
/// nothing; the same create stating a usable token is served, mints its resource and reads back
/// through that resource's own Describe.
#[tokio::test]
async fn every_create_that_takes_the_idempotency_token_is_refused_without_one() {
    let wire = Wire::new();
    let host = wire
        .active_bus("the bus the creates address", "token-rule-host-bus")
        .await;

    // (case, operation, the request body) — each one a create of this service stating no token.
    let tokenless: Vec<(&str, &str, Vec<u8>)> = vec![
        (
            "a bus create stating the member not at all",
            CreateEventBus::<InMemoryEngine>::NAME,
            encoded::<CreateEventBus<InMemoryEngine>>(&create_bus("tokenless-bus", None)),
        ),
        (
            "an event-source create stating the member not at all",
            CreateEventSource::<InMemoryEngine>::NAME,
            encoded::<CreateEventSource<InMemoryEngine>>(&create_source(
                "tokenless-source",
                &host,
                None,
            )),
        ),
        (
            "a subscriber create stating the member not at all",
            CreateSubscriber::<InMemoryEngine>::NAME,
            encoded::<CreateSubscriber<InMemoryEngine>>(&create_subscriber(
                "tokenless-subscriber",
                &host,
                None,
            )),
        ),
    ];

    for (case, operation, body) in tokenless {
        let (status, body) = wire.send(operation, body).await;
        assert_refused(
            case,
            status,
            &body,
            INVALID_INPUT_STATUS,
            INVALID_INPUT_EXCEPTION,
            Some(&token_required()),
        );
    }

    // The complement: the same three creates stating a usable token are served, and each reads
    // back through its own Describe — so the member decides whether the call is answered and
    // nothing else about these requests does.
    let case = "a bus create stating a usable token";
    let minted = wire
        .ok::<CreateEventBus<InMemoryEngine>>(
            case,
            &with_client_token(create_bus("tokened-bus", None)),
        )
        .await
        .event_bus_arn
        .unwrap_or_else(|| panic!("case {case:?}: a served create must mint an EventBusArn"));
    let read = wire
        .ok::<DescribeEventBus<InMemoryEngine>>(
            case,
            &DescribeEventBusInput {
                event_bus_arn: minted,
            },
        )
        .await;
    assert_eq!(
        read.name.as_deref(),
        Some("tokened-bus"),
        "case {case:?}: the stored bus must carry the name the create asked for, got {:?}",
        read.name
    );

    let case = "an event-source create stating a usable token";
    let source_arn = wire
        .ok::<CreateEventSource<InMemoryEngine>>(
            case,
            &with_client_token(create_source("tokened-source", &host, None)),
        )
        .await
        .event_source_arn
        .unwrap_or_else(|| panic!("case {case:?}: a served create must mint an EventSourceArn"));
    let read = wire
        .ok::<DescribeEventSource<InMemoryEngine>>(
            case,
            &DescribeEventSourceInput {
                event_source_arn: source_arn,
            },
        )
        .await;
    assert_eq!(
        read.event_bus_arn.as_deref(),
        Some(host.as_str()),
        "case {case:?}: the stored source must sit on the bus the create named, got {:?}",
        read.event_bus_arn
    );

    let case = "a subscriber create stating a usable token";
    let subscriber_arn = wire
        .ok::<CreateSubscriber<InMemoryEngine>>(
            case,
            &with_client_token(create_subscriber("tokened-subscriber", &host, None)),
        )
        .await
        .subscriber_arn
        .unwrap_or_else(|| panic!("case {case:?}: a served create must mint a SubscriberArn"));
    let read = wire
        .ok::<DescribeSubscriber<InMemoryEngine>>(case, &DescribeSubscriberInput { subscriber_arn })
        .await;
    assert_eq!(
        read.event_bus_arn.as_deref(),
        Some(host.as_str()),
        "case {case:?}: the stored subscriber must sit on the bus the create named, got {:?}",
        read.event_bus_arn
    );

    // What the calls left behind: the served ones hold their resource, and the refused ones
    // hold nothing at all — not even under the names they asked for.
    let case = "what the creates left behind";
    let buses = bus_names(&wire, case).await;
    assert!(
        buses.contains(&"tokened-bus".to_string()),
        "case {case:?}: the served create of \"tokened-bus\" must mint its bus, got {buses:?}"
    );
    assert!(
        !buses.contains(&"tokenless-bus".to_string()),
        "case {case:?}: the refused create of \"tokenless-bus\" must mint no bus, got {buses:?}"
    );
    let sources = source_names(&wire, case, &host).await;
    assert_eq!(
        sources,
        vec!["tokened-source".to_string()],
        "case {case:?}: only the create that stated a token may hold a source"
    );
    let subscribers = subscriber_names(&wire, case, &host).await;
    assert_eq!(
        subscribers,
        vec!["tokened-subscriber".to_string()],
        "case {case:?}: only the create that stated a token may hold a subscriber"
    );
}

/// One row: a bus create described by what it carries beside the token member.
struct BusRow {
    carries: &'static str,
    name: String,
    description: Option<String>,
    tags: Option<HashMap<String, String>>,
    retention: Option<i32>,
}

impl BusRow {
    /// The request this row sends: everything it carries, and the token member exactly as the
    /// case states it.
    fn request(&self, client_token: Option<String>) -> CreateEventBusInput {
        CreateEventBusInput {
            name: self.name.clone(),
            description: self.description.clone(),
            tags: self.tags.clone(),
            storage_configuration: self.retention.map(|days| StorageConfiguration {
                retention_period_in_days: Some(days),
            }),
            client_token,
            ..Default::default()
        }
    }
}

/// The rows, spanning the payload a bus create can carry and the published bounds of the name
/// grammar and of the retention period.
fn bus_rows() -> Vec<BusRow> {
    vec![
        BusRow {
            carries: "nothing but the name the model requires",
            name: "plain-create".to_string(),
            description: None,
            tags: None,
            retention: None,
        },
        BusRow {
            carries: "a description",
            name: "described-create".to_string(),
            description: Some("a bus the create described".to_string()),
            tags: None,
            retention: None,
        },
        BusRow {
            carries: "tags",
            name: "tagged-create".to_string(),
            description: None,
            tags: Some(HashMap::from([("owner".to_string(), "orders".to_string())])),
            retention: None,
        },
        BusRow {
            carries: "a storage configuration at the published retention floor",
            name: "floor-retention-create".to_string(),
            description: None,
            tags: None,
            retention: Some(RETENTION_FLOOR),
        },
        BusRow {
            carries: "a storage configuration at the published retention ceiling",
            name: "ceiling-retention-create".to_string(),
            description: None,
            tags: None,
            retention: Some(RETENTION_CEILING),
        },
        BusRow {
            carries: "the shortest name the grammar admits",
            name: "a".to_string(),
            description: None,
            tags: None,
            retention: None,
        },
        BusRow {
            carries: "a name of exactly the published length maximum",
            name: "n".repeat(EVENT_BUS_NAME_MAX),
            description: None,
            tags: None,
            retention: None,
        },
        BusRow {
            carries: "a name carrying every punctuation character the grammar allows",
            name: "a.b-c_d".to_string(),
            description: None,
            tags: None,
            retention: None,
        },
    ]
}

/// The rule over the PAYLOAD: a bus create stating no token is refused whatever else it
/// carries, and the same row stating one is served — so the answer is keyed to the member
/// rather than to anything else the request holds.
#[tokio::test]
async fn a_bus_create_is_refused_without_the_member_whatever_else_it_carries() {
    let wire = Wire::new();

    for row in bus_rows() {
        let case = format!("a bus create carrying {} and no token", row.carries);
        let (status, body) = wire
            .call::<CreateEventBus<InMemoryEngine>>(&row.request(None))
            .await;
        assert_refused(
            &case,
            status,
            &body,
            INVALID_INPUT_STATUS,
            INVALID_INPUT_EXCEPTION,
            Some(&token_required()),
        );
    }

    // No row's bus was minted: the refusal is decided before the store is written to.
    let case = "what the tokenless creates left behind";
    let held = bus_names(&wire, case).await;
    for row in bus_rows() {
        assert!(
            !held.contains(&row.name),
            "case {case:?}: the refused create carrying {} must mint no bus",
            row.carries
        );
    }

    // The same rows, each stating a usable token: every one of them is served and held.
    for row in bus_rows() {
        let case = format!("a bus create carrying {} and a usable token", row.carries);
        let served = wire
            .ok::<CreateEventBus<InMemoryEngine>>(&case, &row.request(Some(fresh_client_token())))
            .await;
        assert_eq!(
            served.name.as_ref(),
            Some(&row.name),
            "case {case:?}: the served create must report the name it asked for, got {:?}",
            served.name
        );
    }
    let case = "what the creates stating a token left behind";
    let held = bus_names(&wire, case).await;
    for row in bus_rows() {
        assert!(
            held.contains(&row.name),
            "case {case:?}: the create carrying {} must mint its bus",
            row.carries
        );
    }
}

// ---------------------------------------------------------------------------
// The parameter is decided before the resource the request names
// ---------------------------------------------------------------------------

/// A create that states no token is refused for the MEMBER even when the bus it names does not
/// exist, while the same create stating a token is answered about that bus: the member is read
/// from the request alone, so it is decided ahead of the store.
#[tokio::test]
async fn the_member_is_decided_before_the_bus_the_request_names_is_resolved() {
    let wire = Wire::new();
    let absent = absent_bus();

    for (case, operation, body) in [
        (
            "an event-source create stating no token, on a bus that does not exist",
            CreateEventSource::<InMemoryEngine>::NAME,
            encoded::<CreateEventSource<InMemoryEngine>>(&create_source(
                "orphan-source",
                &absent,
                None,
            )),
        ),
        (
            "a subscriber create stating no token, on a bus that does not exist",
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
            Some(&token_required()),
        );
    }

    // The complement: with the member stated, the same requests are answered about the bus they
    // name — so reading the parameter first takes nothing away from the not-found path.
    for (case, operation, body) in [
        (
            "an event-source create stating a token, on a bus that does not exist",
            CreateEventSource::<InMemoryEngine>::NAME,
            encoded::<CreateEventSource<InMemoryEngine>>(&with_client_token(create_source(
                "orphan-source",
                &absent,
                None,
            ))),
        ),
        (
            "a subscriber create stating a token, on a bus that does not exist",
            CreateSubscriber::<InMemoryEngine>::NAME,
            encoded::<CreateSubscriber<InMemoryEngine>>(&with_client_token(create_subscriber(
                "orphan-subscriber",
                &absent,
                None,
            ))),
        ),
    ] {
        let (status, body) = wire.send(operation, body).await;
        assert_eq!(
            status, NOT_FOUND_STATUS,
            "case {case:?}: expected the bus the request names to decide it, got {status} \
             with {:?}",
            rendered(&body)
        );
        let (code, message) = refusal(case, &body);
        assert_eq!(
            code, RESOURCE_NOT_FOUND_EXCEPTION,
            "case {case:?}: expected {RESOURCE_NOT_FOUND_EXCEPTION}, got {code:?} with {message:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// The operations the member does not appear on
// ---------------------------------------------------------------------------

/// An operation whose input declares no `ClientToken` is served without one, so the member is
/// read on exactly the calls that take it: a listing, a read, an update and a delete, each
/// driven with no token anywhere in the request.
#[tokio::test]
async fn an_operation_that_takes_no_idempotency_token_is_served_without_one() {
    let wire = Wire::new();
    let case = "the bus the read, the listing, the update and the delete address";
    let bus = wire.active_bus(case, "token-scope-bus").await;

    let case = "ListEventBuses";
    let listed = wire
        .ok::<ListEventBuses<InMemoryEngine>>(
            case,
            &ListEventBusesInput {
                max_results: WHOLE_PAGE,
                ..Default::default()
            },
        )
        .await;
    assert!(
        listed.event_buses.as_ref().is_some_and(|buses| buses
            .iter()
            .any(|held| held.event_bus_arn.as_deref() == Some(bus.as_str()))),
        "case {case:?}: expected the listing to hold the live bus, got {listed:?}"
    );

    let case = "DescribeEventBus";
    let read = wire
        .ok::<DescribeEventBus<InMemoryEngine>>(
            case,
            &DescribeEventBusInput {
                event_bus_arn: bus.clone(),
            },
        )
        .await;
    assert_eq!(
        read.event_bus_arn.as_deref(),
        Some(bus.as_str()),
        "case {case:?}: expected the bus the read addressed, got {:?}",
        read.event_bus_arn
    );

    let case = "UpdateEventBus";
    let updated = wire
        .ok::<UpdateEventBus<InMemoryEngine>>(
            case,
            &UpdateEventBusInput {
                event_bus_arn: bus.clone(),
                description: Some("updated without an idempotency token".to_string()),
                ..Default::default()
            },
        )
        .await;
    assert_eq!(
        updated.description.as_deref(),
        Some("updated without an idempotency token"),
        "case {case:?}: expected the update to apply what it carried, got {:?}",
        updated.description
    );

    let case = "DeleteEventBus";
    let (status, body) = wire
        .call::<DeleteEventBus<InMemoryEngine>>(&DeleteEventBusInput {
            event_bus_arn: bus.clone(),
        })
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the delete to be served without a token, got {status} with {:?}",
        rendered(&body)
    );
}

// ---------------------------------------------------------------------------
// The call that takes the member and mints no resource
// ---------------------------------------------------------------------------

/// The one call that takes the member and mints no resource — the rotation of a webhook
/// credential — is held to the same rule: a request stating the member not at all is refused
/// for it and rotates nothing, while the same request stating a token rotates.
#[tokio::test]
async fn a_rotation_that_states_no_token_is_refused() {
    let wire = Webhooks::new();
    let case = "the webhook EventSource the rotations address";
    let (source_arn, secret_arn) = wire
        .webhook_source(
            case,
            "token-rule-webhook",
            webhook(static_token(Some("the-first-token"))),
        )
        .await;

    let case = "a rotation stating the member not at all";
    let before = wire.credential(case, &secret_arn).await;
    let (status, body) = wire
        .call::<RotateWebhookCredentials<InMemoryEngine>>(&RotateWebhookCredentialsInput {
            event_source_arn: source_arn.clone(),
            credential: None,
            client_token: None,
        })
        .await;
    assert_refused(
        case,
        status,
        &body,
        INVALID_INPUT_STATUS,
        INVALID_INPUT_EXCEPTION,
        Some(&token_required()),
    );
    assert_eq!(
        wire.credential(case, &secret_arn).await,
        before,
        "case {case:?}: a refused rotation must leave the credential that was there in place"
    );

    let case = "the same rotation stating a usable token";
    let rotated = wire
        .ok::<RotateWebhookCredentials<InMemoryEngine>>(
            case,
            &RotateWebhookCredentialsInput {
                event_source_arn: source_arn,
                credential: None,
                client_token: Some(fresh_client_token()),
            },
        )
        .await;
    assert_eq!(
        rotated.secret_arn, secret_arn,
        "case {case:?}: a rotation leaves the SecretArn unchanged, got {:?}",
        rotated.secret_arn
    );
    assert_ne!(
        wire.credential(case, &secret_arn).await,
        before,
        "case {case:?}: a served rotation must replace the credential that was there"
    );
}

/// The member is decided before the EventSource a rotation names is resolved: a rotation of an
/// EventSource that does not exist is refused for the member when it states none, and answered
/// about that EventSource when it states one.
#[tokio::test]
async fn the_member_is_decided_before_the_event_source_a_rotation_names_is_resolved() {
    let wire = Webhooks::new();

    // A well-formed `WebhookEventSourceArn` this service never minted: the modelled pattern
    // pins the identifier segment at 25 characters.
    // Source: `smithy_query(query="shape", shape="WebhookEventSourceArn")`.
    let absent = format!(
        "arn:aws:events:{REGION}:000000000000:event-sourcev2/webhook/no-such-source/\
         zzzzzzzzzzzzzzzzzzzzzzzzz"
    );

    let case = "a rotation stating no token, of an EventSource that does not exist";
    let (status, body) = wire
        .call::<RotateWebhookCredentials<InMemoryEngine>>(&RotateWebhookCredentialsInput {
            event_source_arn: absent.clone(),
            credential: None,
            client_token: None,
        })
        .await;
    assert_refused(
        case,
        status,
        &body,
        INVALID_INPUT_STATUS,
        INVALID_INPUT_EXCEPTION,
        Some(&token_required()),
    );

    let case = "a rotation stating a token, of an EventSource that does not exist";
    let (status, body) = wire
        .call::<RotateWebhookCredentials<InMemoryEngine>>(&RotateWebhookCredentialsInput {
            event_source_arn: absent,
            credential: None,
            client_token: Some(fresh_client_token()),
        })
        .await;
    assert_eq!(
        status, NOT_FOUND_STATUS,
        "case {case:?}: expected the EventSource the request names to decide it, got \
         {status} with {:?}",
        rendered(&body)
    );
    let (code, message) = refusal(case, &body);
    assert_eq!(
        code, RESOURCE_NOT_FOUND_EXCEPTION,
        "case {case:?}: expected {RESOURCE_NOT_FOUND_EXCEPTION}, got {code:?} with {message:?}"
    );
}
