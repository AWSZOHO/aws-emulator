// SPDX-License-Identifier: CC0-1.0

//! What a call of this service that CAN be idempotent on a token does when the request states
//! that member not at all — read where a client reads it: off the `rpcv2Cbor` wire, and in the
//! store afterwards.
//!
//! The rule under test: **this service refuses a request only for the rules its MODEL states.
//! A member the input shape does not mark `@required` is one a request may leave out, so a
//! request that carries the members the model requires, each value inside its declared
//! constraints, is SERVED whatever else it omits — the idempotency token (`ClientToken`,
//! `@idempotencyToken`) included. A call that states no token is idempotent on nothing: it
//! mints its resource once, like a call under a token never seen before, and a later call is
//! matched to it by nothing. The member is still held to its OWN constraints while it IS
//! stated: a value its `@length` 1..64 and `@pattern` exclude earns AWS's constraint envelope
//! (`crate::idempotency_token_value_boundary`).**
//!
//! Where the rule comes from: `smithy_query(query="shape",
//! shape="CreateEventBusRequest,CreateEventSourceRequest,CreateSubscriberRequest,RotateWebhookCredentialsRequest")`
//! shows `ClientToken` on exactly those four inputs — `@idempotencyToken`, `@length` 1..64,
//! `@pattern` `^[\u0021-\u007E]+$` — and marks none of them `@required`, documenting the member
//! as "The SDK generates one automatically when the field is omitted". `InvalidInputException`
//! ("A request parameter is missing or not valid.", `@httpError` 400) is a common error of
//! every operation this service declares, and a member the model leaves optional is not a
//! missing request parameter.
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
//!   carrying every punctuation character it allows) — each row served without the member;
//! * what a served tokenless call left behind: the resource it minted, read back through that
//!   resource's own Describe and listed under the name the request asked for;
//! * what a tokenless call is NOT: a retry. Two tokenless creates of the same name are a name
//!   collision rather than a replay, and two of different names mint two resources;
//! * what still decides a tokenless call: the resource it names. A create on a bus that does
//!   not exist is refused for that bus, not for the member.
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
use eventsv2::ops::describe_event_bus::DescribeEventBus;
use eventsv2::ops::describe_event_source::DescribeEventSource;
use eventsv2::ops::describe_subscriber::DescribeSubscriber;
use eventsv2::ops::rotate_webhook_credentials::RotateWebhookCredentials;
use eventsv2::ops::types::{
    CreateEventBusInput, DescribeEventBusInput, DescribeEventSourceInput, DescribeSubscriberInput,
    RotateWebhookCredentialsInput, StorageConfiguration,
};

use crate::modelled_input_refusal::{
    assert_refused, bus_names, create_bus, create_source, create_subscriber, encoded, refusal,
    rendered, source_names, subscriber_names, unminted_arn, Wire, REGION,
    RESOURCE_NOT_FOUND_EXCEPTION,
};
use crate::webhook_event_source::{static_token, webhook, Webhooks};

/// The status a call answered about a resource that is not there carries:
/// `ResourceNotFoundException`'s own `@httpError(404)`.
const NOT_FOUND_STATUS: u16 = 404;

/// The status a create of a name already taken carries, and the shape it carries:
/// `ResourceAlreadyExistsException`'s own `@httpError(409)`.
/// Source: `smithy_query(query="operation", operation="CreateEventBus")`.
const CONFLICT_STATUS: u16 = 409;
const RESOURCE_ALREADY_EXISTS_EXCEPTION: &str = "ResourceAlreadyExistsException";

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
/// drive.
/// Source: `smithy_query(query="digest")` read against each input shape, which is what
/// [`the_calls_that_take_the_member_are_the_ones_the_model_declares_it_on`] asserts.
const CALLS_TAKING_THE_MEMBER: [&str; 4] = [
    "CreateEventBus",
    "CreateEventSource",
    "CreateSubscriber",
    "RotateWebhookCredentials",
];

/// An `EventBusArn` of the modelled grammar that this service never minted, for the rows
/// about a request naming a bus that is not there.
fn absent_bus() -> String {
    unminted_arn(REGION, "no-such-bus", "zzzzzzzzzzzzzzzzzzzzzzzzz")
}

// ---------------------------------------------------------------------------
// Which calls the member appears on at all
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

/// Every create whose input declares the member is SERVED when the request states it not at all
/// — each one minting its resource, which reads back through that resource's own Describe and
/// is listed under the name the request asked for.
#[tokio::test]
async fn every_create_that_takes_the_idempotency_token_is_served_without_one() {
    let wire = Wire::new();
    let host = wire
        .active_bus("the bus the creates address", "token-rule-host-bus")
        .await;

    let case = "a bus create stating the member not at all";
    let (status, body) = wire
        .send(
            CreateEventBus::<InMemoryEngine>::NAME,
            encoded::<CreateEventBus<InMemoryEngine>>(&create_bus("tokenless-bus", None)),
        )
        .await;
    assert_eq!(
        status,
        200,
        "case {case:?}: a create the model accepts must be served, got {status} with {:?}",
        rendered(&body)
    );
    let bus_arn = wire
        .ok::<CreateEventBus<InMemoryEngine>>(case, &create_bus("tokenless-bus-two", None))
        .await
        .event_bus_arn
        .unwrap_or_else(|| panic!("case {case:?}: a served create must mint an EventBusArn"));
    let read = wire
        .ok::<DescribeEventBus<InMemoryEngine>>(
            case,
            &DescribeEventBusInput {
                event_bus_arn: bus_arn,
            },
        )
        .await;
    assert_eq!(
        read.name.as_deref(),
        Some("tokenless-bus-two"),
        "case {case:?}: the stored bus must carry the name the create asked for, got {:?}",
        read.name
    );

    let case = "an event-source create stating the member not at all";
    let source_arn = wire
        .ok::<CreateEventSource<InMemoryEngine>>(
            case,
            &create_source("tokenless-source", &host, None),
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

    let case = "a subscriber create stating the member not at all";
    let subscriber_arn = wire
        .ok::<CreateSubscriber<InMemoryEngine>>(
            case,
            &create_subscriber("tokenless-subscriber", &host, None),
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

    // What the tokenless calls left behind: each resource they minted, under the name asked
    // for.
    let case = "what the tokenless creates left behind";
    let buses = bus_names(&wire, case).await;
    for minted in ["tokenless-bus", "tokenless-bus-two"] {
        assert!(
            buses.contains(&minted.to_string()),
            "case {case:?}: the served create of {minted:?} must mint its bus, got {buses:?}"
        );
    }
    let sources = source_names(&wire, case, &host).await;
    assert_eq!(
        sources,
        vec!["tokenless-source".to_string()],
        "case {case:?}: the tokenless create must hold its source, got {sources:?}"
    );
    let subscribers = subscriber_names(&wire, case, &host).await;
    assert_eq!(
        subscribers,
        vec!["tokenless-subscriber".to_string()],
        "case {case:?}: the tokenless create must hold its subscriber, got {subscribers:?}"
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

/// The rule over the PAYLOAD: a bus create stating no token is served whatever else it carries,
/// reports the name it asked for and mints the bus — so the member decides nothing about
/// whether the call is answered.
#[tokio::test]
async fn a_bus_create_is_served_without_the_member_whatever_else_it_carries() {
    let wire = Wire::new();

    for row in bus_rows() {
        let case = format!("a bus create carrying {} and no token", row.carries);
        let served = wire
            .ok::<CreateEventBus<InMemoryEngine>>(&case, &row.request(None))
            .await;
        assert_eq!(
            served.name.as_ref(),
            Some(&row.name),
            "case {case:?}: the served create must report the name it asked for, got {:?}",
            served.name
        );
        let storage = served.storage_configuration.unwrap_or_else(|| {
            panic!("case {case:?}: a served create must report a StorageConfiguration")
        });
        if let Some(asked) = row.retention {
            assert_eq!(
                storage.retention_period_in_days,
                Some(asked),
                "case {case:?}: expected the retention period the request named, got {:?}",
                storage.retention_period_in_days
            );
        }
    }

    // Every row's bus is in the store: the member decided nothing about the write either.
    let case = "what the tokenless creates left behind";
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
// A call stating no token is a call idempotent on nothing
// ---------------------------------------------------------------------------

/// A create stating no token is matched to no earlier call: two tokenless creates of DIFFERENT
/// names mint two buses, and a second tokenless create of a name already taken is the name
/// collision the model declares rather than a replay of the first.
#[tokio::test]
async fn a_tokenless_create_replays_nothing() {
    let wire = Wire::new();

    let case = "two tokenless creates of different names";
    let first = wire
        .ok::<CreateEventBus<InMemoryEngine>>(case, &create_bus("replayless-one", None))
        .await
        .event_bus_arn
        .unwrap_or_else(|| panic!("case {case:?}: the first create must mint an EventBusArn"));
    let second = wire
        .ok::<CreateEventBus<InMemoryEngine>>(case, &create_bus("replayless-two", None))
        .await
        .event_bus_arn
        .unwrap_or_else(|| panic!("case {case:?}: the second create must mint an EventBusArn"));
    assert_ne!(
        first, second,
        "case {case:?}: each tokenless create must mint a bus of its own, got {first:?} twice"
    );

    let case = "a second tokenless create of a name already taken";
    let (status, body) = wire
        .call::<CreateEventBus<InMemoryEngine>>(&create_bus("replayless-one", None))
        .await;
    assert_refused(
        case,
        status,
        &body,
        CONFLICT_STATUS,
        RESOURCE_ALREADY_EXISTS_EXCEPTION,
        None,
    );

    // Both names are still held exactly once each: the collision wrote nothing.
    let case = "what the tokenless creates hold";
    let held = bus_names(&wire, case).await;
    for name in ["replayless-one", "replayless-two"] {
        assert_eq!(
            held.iter().filter(|held| *held == name).count(),
            1,
            "case {case:?}: {name:?} must be held exactly once, got {held:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// What a tokenless call IS still answered about: the resource it names
// ---------------------------------------------------------------------------

/// A create stating no token on a bus that does not exist is refused for THAT bus: with no rule
/// of the model broken by the request, the resource it names is what decides it.
#[tokio::test]
async fn a_tokenless_create_is_answered_about_the_bus_it_names() {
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
// The call that takes the member and mints no resource
// ---------------------------------------------------------------------------

/// The one call that takes the member and mints no resource — the rotation of a webhook
/// credential — is held to the same rule: a request stating the member not at all is served and
/// rotates, because a rotation matched to no earlier one is a rotation to perform.
#[tokio::test]
async fn a_rotation_that_states_no_token_is_served() {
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
    let rotated = wire
        .ok::<RotateWebhookCredentials<InMemoryEngine>>(
            case,
            &RotateWebhookCredentialsInput {
                event_source_arn: source_arn,
                credential: None,
                client_token: None,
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

/// A rotation stating no token is answered about the EventSource it names: one addressing an
/// EventSource that does not exist is refused for that resource, not for the member.
#[tokio::test]
async fn a_tokenless_rotation_is_answered_about_the_event_source_it_names() {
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
            event_source_arn: absent,
            credential: None,
            client_token: None,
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
