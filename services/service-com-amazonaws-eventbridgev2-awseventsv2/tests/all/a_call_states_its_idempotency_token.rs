// SPDX-License-Identifier: CC0-1.0

//! What a call of this service that is idempotent on a token does when the request states that
//! member not at all — read where a client reads it: off the `rpcv2Cbor` wire, and in the store
//! afterwards.
//!
//! The rule under test: **every call of this service whose input declares the idempotency token
//! (`ClientToken`, `@idempotencyToken`) is served only WITH it: a request that states the member
//! not at all is refused `400` `InvalidInputException` / "ClientToken is required", and mints,
//! rotates and changes nothing. The refusal is read from the REQUEST alone, so it is answered
//! before the resource the request names is resolved — a create on a bus that does not exist,
//! stating no token, is that parameter refusal and not the not-found.**
//!
//! Where the rule comes from: recorded behaviour of this service. Each of these calls either
//! provisions a resource under a name it then owns (the creates of a bus, of an EventSource and of
//! a subscriber) or replaces a credential (the rotation of a webhook credential), so a caller whose
//! request timed out has to be able to repeat it without minting a second resource or rotating
//! twice — which is what the token is for, and what a code-generated client sends on every such
//! call ("The SDK generates one automatically when the field is omitted",
//! `smithy_query(query="shape", shape="CreateEventBusRequest")`). The member is still held to its
//! OWN constraints while it IS stated: a value its `@length` 1..64 and `@pattern` exclude earns
//! AWS's constraint envelope (`crate::idempotency_token_value_boundary`).
//!
//! The rows span what the rule generalises over:
//!
//! * every call whose input declares the member — the creates of a bus, of an EventSource and of
//!   a subscriber, and the rotation of a webhook credential — so the rule is keyed to the member
//!   rather than to one operation or to creates alone;
//! * what the request carries BESIDE the member: nothing but the members the model requires, each
//!   optional member the shape declares (a description, tags, a storage configuration at each
//!   published bound of its retention period) and the published bounds of the resource name — each
//!   row refused, because the payload is no part of the decision;
//! * what a refused call left behind: nothing, which the resource's own listing reports;
//! * what the refusal OUTRANKS: the resource the request names. A tokenless create on a bus that
//!   does not exist is the parameter refusal, not the not-found;
//! * what the rule does NOT reach: a call whose input declares no such member, which is served
//!   without one.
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
use eventsv2::ops::list_event_buses::ListEventBuses;
use eventsv2::ops::rotate_webhook_credentials::RotateWebhookCredentials;
use eventsv2::ops::types::{CreateEventBusInput, ListEventBusesInput,
    RotateWebhookCredentialsInput, StorageConfiguration};

use crate::modelled_input_refusal::{
    assert_refused, bus_names, create_bus, create_source, create_subscriber, rendered,
    source_names, subscriber_names, unminted_arn, Wire, INVALID_INPUT_EXCEPTION, REGION,
    WHOLE_PAGE,
};
use crate::webhook_event_source::{static_token, webhook, Webhooks};

/// The status this service's input refusal is served on: `InvalidInputException`'s own
/// `@httpError(400)`.
const INVALID_INPUT_STATUS: u16 = 400;

/// The whole `Message` such a refusal carries, as a LITERAL: the wire text is what is under test,
/// so re-wording the constant in `src/state` cannot keep this suite green.
const CLIENT_TOKEN_REQUIRED: &str = "ClientToken is required";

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

/// Every create whose input declares the member is REFUSED when the request states it not at all
/// — and each one mints nothing, which the resource's own listing reports.
#[tokio::test]
async fn every_create_that_takes_the_idempotency_token_is_refused_without_one() {
    let wire = Wire::new();
    let host = wire
        .active_bus("the bus the creates address", "token-rule-host-bus")
        .await;

    let case = "a bus create stating the member not at all";
    let (status, body) = wire
        .call::<CreateEventBus<InMemoryEngine>>(&create_bus("tokenless-bus", None))
        .await;
    assert_refused(
        case,
        status,
        &body,
        INVALID_INPUT_STATUS,
        INVALID_INPUT_EXCEPTION,
        Some(CLIENT_TOKEN_REQUIRED),
    );

    let case = "an event-source create stating the member not at all";
    let (status, body) = wire
        .call::<CreateEventSource<InMemoryEngine>>(&create_source("tokenless-source", &host, None))
        .await;
    assert_refused(
        case,
        status,
        &body,
        INVALID_INPUT_STATUS,
        INVALID_INPUT_EXCEPTION,
        Some(CLIENT_TOKEN_REQUIRED),
    );

    let case = "a subscriber create stating the member not at all";
    let (status, body) = wire
        .call::<CreateSubscriber<InMemoryEngine>>(&create_subscriber(
            "tokenless-subscriber",
            &host,
            None,
        ))
        .await;
    assert_refused(
        case,
        status,
        &body,
        INVALID_INPUT_STATUS,
        INVALID_INPUT_EXCEPTION,
        Some(CLIENT_TOKEN_REQUIRED),
    );

    // Nothing any of the refused creates asked for is in the store.
    let case = "what the tokenless creates left behind";
    let buses = bus_names(&wire, case).await;
    assert!(
        !buses.contains(&"tokenless-bus".to_string()),
        "case {case:?}: a refused create must mint no bus, got {buses:?}"
    );
    let sources = source_names(&wire, case, &host).await;
    assert!(
        !sources.contains(&"tokenless-source".to_string()),
        "case {case:?}: a refused create must mint no event source, got {sources:?}"
    );
    let subscribers = subscriber_names(&wire, case, &host).await;
    assert!(
        !subscribers.contains(&"tokenless-subscriber".to_string()),
        "case {case:?}: a refused create must mint no subscriber, got {subscribers:?}"
    );

    // And the same create, stating a token, is served: the refusals above are about the member
    // and not about the operation.
    let served = wire
        .ok::<CreateEventBus<InMemoryEngine>>(
            "the same bus create stating a token",
            &create_bus("tokenless-bus", Some("a-stated-token")),
        )
        .await;
    assert_eq!(
        served.name.as_deref(),
        Some("tokenless-bus"),
        "case {case:?}: the create stating a token must report the name it asked for, got {:?}",
        served.name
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

/// The rule over the PAYLOAD: a bus create stating no token is refused whatever else it carries,
/// and mints nothing — so the payload is no part of what decides the answer. The same request
/// stating a token is served, which is what says the refusal is the member's.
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
            Some(CLIENT_TOKEN_REQUIRED),
        );
    }

    // No row's bus is in the store: each refused create minted nothing at all.
    let case = "what the tokenless creates left behind";
    let held = bus_names(&wire, case).await;
    for row in bus_rows() {
        assert!(
            !held.contains(&row.name),
            "case {case:?}: the create carrying {} must mint no bus, got {held:?}",
            row.carries
        );
    }

    // The same requests, each stating a token, are served — and the one naming a retention period
    // reports it, so nothing but the member was at fault.
    for (index, row) in bus_rows().into_iter().enumerate() {
        let case = format!("a bus create carrying {} and a token", row.carries);
        let served = wire
            .ok::<CreateEventBus<InMemoryEngine>>(
                &case,
                &row.request(Some(format!("token-{index}"))),
            )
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
}

// ---------------------------------------------------------------------------
// What the refusal OUTRANKS: the resource the request names
// ---------------------------------------------------------------------------

/// A create stating no token on a bus that does not exist is refused for the MEMBER: the
/// parameter is read from the request alone, so it is answered before the bus it names is
/// resolved.
#[tokio::test]
async fn a_tokenless_create_is_refused_before_the_bus_it_names_is_resolved() {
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
        INVALID_INPUT_STATUS,
        INVALID_INPUT_EXCEPTION,
        Some(CLIENT_TOKEN_REQUIRED),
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
        INVALID_INPUT_STATUS,
        INVALID_INPUT_EXCEPTION,
        Some(CLIENT_TOKEN_REQUIRED),
    );
}

// ---------------------------------------------------------------------------
// The call that takes the member and mints no resource
// ---------------------------------------------------------------------------

/// The one call that takes the member and mints no resource — the rotation of a webhook
/// credential — is held to the same rule: a request stating the member not at all is refused, and
/// the credential it would have rotated is left exactly as it was.
#[tokio::test]
async fn a_rotation_that_states_no_token_is_refused() {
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
        Some(CLIENT_TOKEN_REQUIRED),
    );
    assert_eq!(
        wire.credential(case, &secret_arn).await,
        before,
        "case {case:?}: a refused rotation must leave the credential that was there"
    );

    // The same rotation stating a token is served and really does replace the credential.
    let case = "the same rotation stating a token";
    let rotated = wire
        .ok::<RotateWebhookCredentials<InMemoryEngine>>(
            case,
            &RotateWebhookCredentialsInput {
                event_source_arn: source_arn,
                credential: None,
                client_token: Some("a-rotation-token".to_string()),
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
// What the rule does NOT reach
// ---------------------------------------------------------------------------

/// A call whose input declares no such member states no token and is served: the rule reaches the
/// calls the model declares the member on, and no others.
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
