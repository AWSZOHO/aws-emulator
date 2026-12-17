// SPDX-License-Identifier: CC0-1.0

//! What a call of this service that CAN be idempotent on a token does when the request states
//! that member not at all — read where a client reads it: off the `rpcv2Cbor` wire, and in the
//! store afterwards.
//!
//! The rule under test: **a member the operation's input shape leaves OPTIONAL is one a request
//! may state or omit, so a call whose input declares the idempotency token (`ClientToken`,
//! `@idempotencyToken`) is SERVED when the request states that member not at all: it mints its
//! resource once, exactly as a call under a token never seen before does, and reports that
//! resource's whole body. There is simply no earlier call such a request can be a replay of, so
//! the only thing it loses is replay — the name it took is taken, and a repeat of it collides
//! rather than replaying. The member is still held to its OWN constraints while it IS stated: a
//! value its `@length` 1..64 and `@pattern` exclude earns AWS's constraint envelope
//! (`crate::idempotency_token_value_boundary`).**
//!
//! Where the rule comes from: `smithy_query(query="shape",
//! shape="CreateEventBusRequest,CreateEventSourceRequest,CreateSubscriberRequest,RotateWebhookCredentialsRequest")`
//! shows `ClientToken` on exactly those four inputs — `@idempotencyToken`, `@length` 1..64,
//! `@pattern` `^[\u0021-\u007E]+$` — and marks NONE of them `@required`; the member's own
//! documentation is "Unique, case-sensitive identifier that ensures the idempotency of the
//! request. The SDK generates one automatically when the field is omitted."
//!
//! The rows span what the rule generalises over:
//!
//! * every call whose input declares the member — the creates of a bus, of an EventSource and
//!   of a subscriber, and the rotation of a webhook credential — so the rule is keyed to the
//!   member rather than to one operation or to creates alone;
//! * what the request carries BESIDE the member: nothing but the members the model requires,
//!   each optional member the shape declares (a description, tags, a storage configuration at
//!   each published bound of its retention period) and the published bounds of the resource
//!   name (the shortest the grammar admits, one of exactly the length maximum, and one carrying
//!   every punctuation character it allows) — each row served;
//! * what a served call left behind: its resource, readable through the resource's own read;
//! * what a tokenless call does NOT get: replay. A repeat under the same name collides, where a
//!   repeat under a stated token replays;
//! * what the omission does NOT outrank: the resource the request names. A tokenless create on
//!   a bus that does not exist is answered for the bus, because the request breaks no rule of
//!   its own;
//! * what is still refused: a value the member cannot carry, which its own constraints exclude.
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
use eventsv2::ops::list_event_buses::ListEventBuses;
use eventsv2::ops::rotate_webhook_credentials::RotateWebhookCredentials;
use eventsv2::ops::types::{
    CreateEventBusInput, DescribeEventBusInput, ListEventBusesInput, RotateWebhookCredentialsInput,
    StorageConfiguration,
};

use crate::modelled_input_refusal::{
    assert_refused, bus_names, create_bus, create_source, create_subscriber, rendered,
    source_names, subscriber_names, unminted_arn, Wire, INVALID_INPUT_EXCEPTION,
    RESOURCE_NOT_FOUND_EXCEPTION, REGION, WHOLE_PAGE,
};
use crate::webhook_event_source::{static_token, webhook, Webhooks};

/// The status this service's input refusal is served on: `InvalidInputException`'s own
/// `@httpError(400)`.
const INVALID_INPUT_STATUS: u16 = 400;

/// The error a create answers when the name it asks for is taken, and its modelled status.
/// Source: `smithy_query(query="operation", operation="CreateEventBus")` —
/// `ResourceAlreadyExistsException`, `httpError` 409.
const RESOURCE_ALREADY_EXISTS_EXCEPTION: &str = "ResourceAlreadyExistsException";
const RESOURCE_ALREADY_EXISTS_STATUS: u16 = 409;

/// The status a read of a resource this service never minted answers on.
/// Source: `smithy_query(query="operation", operation="CreateSubscriber")` —
/// `ResourceNotFoundException`, `httpError` 404.
const RESOURCE_NOT_FOUND_STATUS: u16 = 404;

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
/// Source: each operation's own input schema, which is what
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
/// — and each one mints the resource it asked for, which the resource's own listing reports.
#[tokio::test]
async fn every_create_that_takes_the_idempotency_token_is_served_without_one() {
    let wire = Wire::new();
    let host = wire
        .active_bus("the bus the creates address", "token-rule-host-bus")
        .await;

    let bus = wire
        .ok::<CreateEventBus<InMemoryEngine>>(
            "a bus create stating the member not at all",
            &create_bus("tokenless-bus", None),
        )
        .await;
    assert_eq!(
        bus.name.as_deref(),
        Some("tokenless-bus"),
        "case {:?}: a served create must report the name it asked for, got {:?}",
        "a bus create stating the member not at all",
        bus.name
    );
    wire.ok::<CreateEventSource<InMemoryEngine>>(
        "an event-source create stating the member not at all",
        &create_source("tokenless-source", &host, None),
    )
    .await;
    wire.ok::<CreateSubscriber<InMemoryEngine>>(
        "a subscriber create stating the member not at all",
        &create_subscriber("tokenless-subscriber", &host, None),
    )
    .await;

    // Everything the served creates asked for is in the store.
    let case = "what the tokenless creates left behind";
    let buses = bus_names(&wire, case).await;
    assert!(
        buses.contains(&"tokenless-bus".to_string()),
        "case {case:?}: a served create must mint its bus, got {buses:?}"
    );
    let sources = source_names(&wire, case, &host).await;
    assert!(
        sources.contains(&"tokenless-source".to_string()),
        "case {case:?}: a served create must mint its event source, got {sources:?}"
    );
    let subscribers = subscriber_names(&wire, case, &host).await;
    assert!(
        subscribers.contains(&"tokenless-subscriber".to_string()),
        "case {case:?}: a served create must mint its subscriber, got {subscribers:?}"
    );

    // And the bus it minted is a real resource with a lifecycle: it goes on to report ACTIVE.
    let arn = bus
        .event_bus_arn
        .unwrap_or_else(|| panic!("case {case:?}: a served create must mint an EventBusArn"));
    wire.await_active(case, &arn).await;
    let read = wire
        .ok::<DescribeEventBus<InMemoryEngine>>(
            case,
            &DescribeEventBusInput {
                event_bus_arn: arn,
            },
        )
        .await;
    assert_eq!(
        read.name.as_deref(),
        Some("tokenless-bus"),
        "case {case:?}: the stored bus must carry the name the create asked for, got {:?}",
        read.name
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
/// and reports the bus it minted — so the member is no part of what decides the answer.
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
        if let Some(asked) = row.retention {
            let storage = served.storage_configuration.unwrap_or_else(|| {
                panic!("case {case:?}: a served create must report a StorageConfiguration")
            });
            assert_eq!(
                storage.retention_period_in_days,
                Some(asked),
                "case {case:?}: expected the retention period the request named, got {:?}",
                storage.retention_period_in_days
            );
        }
    }

    // Every row's bus is in the store: each tokenless create minted exactly the bus it named.
    let case = "what the tokenless creates left behind";
    let held = bus_names(&wire, case).await;
    for row in bus_rows() {
        assert!(
            held.contains(&row.name),
            "case {case:?}: the create carrying {} must mint its bus, got {held:?}",
            row.carries
        );
    }
}

// ---------------------------------------------------------------------------
// What a tokenless call does NOT get: replay
// ---------------------------------------------------------------------------

/// A tokenless create is idempotent on NOTHING: a repeat of it collides on the name it took,
/// where a repeat stating the same token replays the resource that token minted.
#[tokio::test]
async fn a_tokenless_create_replays_nothing_while_a_stated_token_still_replays() {
    let wire = Wire::new();

    let case = "the first tokenless create of a name";
    let first = wire
        .ok::<CreateEventBus<InMemoryEngine>>(case, &create_bus("once-only-bus", None))
        .await;
    let minted = first
        .event_bus_arn
        .clone()
        .unwrap_or_else(|| panic!("case {case:?}: a served create must mint an EventBusArn"));

    let case = "a repeat of a tokenless create";
    let (status, body) = wire
        .call::<CreateEventBus<InMemoryEngine>>(&create_bus("once-only-bus", None))
        .await;
    assert_refused(
        case,
        status,
        &body,
        RESOURCE_ALREADY_EXISTS_STATUS,
        RESOURCE_ALREADY_EXISTS_EXCEPTION,
        None,
    );

    let case = "a repeat stating the token the first create stated";
    let tokened = wire
        .ok::<CreateEventBus<InMemoryEngine>>(case, &create_bus("replayed-bus", Some("a-token")))
        .await;
    let replayed = wire
        .ok::<CreateEventBus<InMemoryEngine>>(case, &create_bus("replayed-bus", Some("a-token")))
        .await;
    assert_eq!(
        replayed.event_bus_arn, tokened.event_bus_arn,
        "case {case:?}: a retry under the same token must replay the bus that token minted, got \
         {:?} against {:?}",
        replayed.event_bus_arn, tokened.event_bus_arn
    );
    assert_ne!(
        replayed.event_bus_arn.as_deref(),
        Some(minted.as_str()),
        "case {case:?}: the replay must be of the bus the token minted, not of another create's"
    );
}

// ---------------------------------------------------------------------------
// What the omission does NOT outrank: the resource the request names
// ---------------------------------------------------------------------------

/// A create stating no token on a bus that does not exist is answered for the BUS: the omitted
/// member breaks no rule, so there is no parameter refusal to outrank the resource.
#[tokio::test]
async fn a_tokenless_create_is_answered_for_the_bus_it_names() {
    let wire = Wire::new();
    let absent = absent_bus();

    let case = "an event-source create stating no token, on a bus that does not exist";
    let (status, body) = wire
        .call::<CreateEventSource<InMemoryEngine>>(&create_source("orphan-source", &absent, None))
        .await;
    assert_refused(
        case,
        status,
        &body,
        RESOURCE_NOT_FOUND_STATUS,
        RESOURCE_NOT_FOUND_EXCEPTION,
        None,
    );

    let case = "a subscriber create stating no token, on a bus that does not exist";
    let (status, body) = wire
        .call::<CreateSubscriber<InMemoryEngine>>(&create_subscriber(
            "orphan-subscriber",
            &absent,
            None,
        ))
        .await;
    assert_refused(
        case,
        status,
        &body,
        RESOURCE_NOT_FOUND_STATUS,
        RESOURCE_NOT_FOUND_EXCEPTION,
        None,
    );
}

// ---------------------------------------------------------------------------
// The call that takes the member and mints no resource
// ---------------------------------------------------------------------------

/// The one call that takes the member and mints no resource — the rotation of a webhook
/// credential — is held to the same rule: a request stating the member not at all is served, and
/// the credential it rotates really is replaced.
#[tokio::test]
async fn a_rotation_that_states_no_token_is_served() {
    let wire = Webhooks::new();
    let case = "the webhook EventSource the rotation addresses";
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

// ---------------------------------------------------------------------------
// What is still refused: a value the member cannot carry
// ---------------------------------------------------------------------------

/// The member's OWN constraints still bound a value the request DOES state: a token of zero
/// length is refused `400` `InvalidInputException` and mints nothing, so the name it asked for
/// is still free for the same create stating no token at all. The wording of that envelope is
/// `crate::idempotency_token_value_boundary`'s rule.
#[tokio::test]
async fn a_stated_value_the_member_cannot_carry_is_still_refused() {
    let wire = Wire::new();

    let case = "a bus create stating a token of zero length";
    let (status, body) = wire
        .call::<CreateEventBus<InMemoryEngine>>(&create_bus("bounded-token-bus", Some("")))
        .await;
    assert_refused(
        case,
        status,
        &body,
        INVALID_INPUT_STATUS,
        INVALID_INPUT_EXCEPTION,
        None,
    );

    let held = bus_names(&wire, case).await;
    assert!(
        !held.contains(&"bounded-token-bus".to_string()),
        "case {case:?}: a create refused for the value it stated must mint no bus, got {held:?}"
    );

    let case = "the same create, stating the member not at all";
    let served = wire
        .ok::<CreateEventBus<InMemoryEngine>>(case, &create_bus("bounded-token-bus", None))
        .await;
    assert_eq!(
        served.name.as_deref(),
        Some("bounded-token-bus"),
        "case {case:?}: the refused create must have minted nothing, leaving the name free, got \
         {served:?}"
    );
}

// ---------------------------------------------------------------------------
// What the rule does NOT reach
// ---------------------------------------------------------------------------

/// A call whose input declares no such member states no token and is served too: the member is
/// optional wherever it appears, and absent everywhere else.
#[tokio::test]
async fn a_call_that_takes_no_token_is_served_without_one() {
    let wire = Wire::new();
    let case = "a listing, whose input declares no idempotency token";
    let (status, body) = wire
        .call::<ListEventBuses<InMemoryEngine>>(&ListEventBusesInput {
            max_results: WHOLE_PAGE,
            ..Default::default()
        })
        .await;
    assert_eq!(
        status,
        200,
        "case {case:?}: a call that takes no token must be served without one, got {status} \
         with {:?}",
        rendered(&body)
    );
}
