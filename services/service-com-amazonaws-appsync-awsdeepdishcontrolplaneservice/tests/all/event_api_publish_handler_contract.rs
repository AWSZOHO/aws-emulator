// SPDX-License-Identifier: CC0-1.0

//! What an Event API publish does when a channel namespace's `onPublish` handler breaks the
//! CONTRACT its answer is read under.
//!
//! The rule these cases assert, one level above the call that showed it:
//!
//! > A handler "must return the events that should be published", each carrying the `id`
//! > AppSync gave it, so an answer naming an `id` of NO event of the request says nothing
//! > about the batch that was published: the handler returned an event it was never given.
//! > That is a failure of the dependency the API is configured to run rather than anything
//! > the caller stated, so the whole publish is refused — HTTP 502 carrying exactly one
//! > [`DEPENDENCY_FAILED`] error with its fixed sentence, with no `successful` and no
//! > `failed` member at all — and nothing of the batch reaches a subscriber. An answer that
//! > names only ids it was given is served as before, whatever it did with their payloads.
//!
//! The rows span what the rule generalises over: WHERE the invented entry sits in the answer
//! (alone, before the given events, after them), HOW the handler came by the id (a literal of
//! its own, one derived from an id it was given), how many events the publish carried, and
//! which endpoint the publish was made on — beside the answers that are NOT a contract break:
//! one that returns the events as given, one that filters an event out, and one whose entries
//! name no id at all.

use serde_json::{json, Value};

use crate::event_api_data_plane::{
    connected, create_event_api, create_namespace, delivered, emulator, exchange, publish, quiet,
};

/// The class AppSync answers when a dependency of the API failed, and the fixed sentence it
/// states; the service's own copies are `service::event_api::publish`'s
/// `DEPENDENCY_FAILED_ERROR_TYPE` and `DEPENDENCY_FAILED_MESSAGE`.
const DEPENDENCY_FAILED: &str = "DependencyFailedException";
const DEPENDENCY_FAILED_MESSAGE: &str = "Unable to process request";

/// Handlers that answer with an event they were NOT given, each coming by that id a different
/// way. Written as AppSync's own handlers are, over `ctx.events`.
const INVENTED_ALONE: &str = "export function onPublish(ctx) { \
     return [{ id: 'an-event-of-no-request', payload: { m: 'invented' } }] }";
const INVENTED_AFTER: &str = "export function onPublish(ctx) { \
     return ctx.events.concat([{ id: 'an-event-of-no-request', payload: {} }]) }";
const INVENTED_BEFORE: &str = "export function onPublish(ctx) { \
     return [{ id: 'an-event-of-no-request', payload: {} }].concat(ctx.events) }";
const DERIVED_ID: &str = "export function onPublish(ctx) { \
     return ctx.events.map((event) => ({ id: event.id + '-mine', payload: event.payload })) }";

/// And the answers that keep to the contract: the events as given, a filter over them, and
/// entries naming no id at all — which name no event of the request either, so they publish
/// nothing and refuse nothing.
const AS_GIVEN: &str = "export function onPublish(ctx) { return ctx.events }";
const FILTERED: &str =
    "export function onPublish(ctx) { return ctx.events.filter((e) => e.payload.keep === true) }";
const NAMELESS: &str = "export function onPublish(ctx) { \
     return ctx.events.map((event) => ({ payload: event.payload })) }";

/// The events a row publishes, `count` of them, each its own payload.
fn events(count: usize) -> Vec<Value> {
    (0..count)
        .map(|turn| json!({"turn": turn, "keep": true}))
        .collect()
}

#[tokio::test]
async fn an_on_publish_handler_returning_an_event_it_was_not_given_fails_the_publish() {
    let router = emulator();
    let api = create_event_api(&router, "Contract").await;

    // The rows span where the invented entry sits, how the handler came by its id, and how
    // many events the publish carried.
    let rows: &[(&str, &str, usize)] = &[
        ("the only entry the handler returned", INVENTED_ALONE, 1),
        ("an entry after the events it was given", INVENTED_AFTER, 2),
        ("an entry before the events it was given", INVENTED_BEFORE, 3),
        ("every entry, under an id it derived", DERIVED_ID, 2),
        ("one event, under an id it derived", DERIVED_ID, 1),
    ];
    for (index, (case, handler, count)) in rows.iter().enumerate() {
        let namespace = format!("broken{index}");
        create_namespace(&router, &api.api_id, &namespace, Some(handler)).await;
        let channel = format!("/{namespace}/room");
        let mut socket = connected(case, &api).await;
        let subscribed = exchange(
            case,
            &mut socket,
            &json!({"type": "subscribe", "id": "sub-1", "channel": channel}),
        )
        .await;
        assert_eq!(
            subscribed.as_ref().map(|frame| frame["type"].clone()),
            Some(json!("subscribe_success")),
            "case {case:?}: the subscribe must be answered subscribe_success, got {subscribed:?}"
        );

        let (status, body) = publish(case, &api, &channel, &events(*count), Some(&api.api_key)).await;
        assert_eq!(
            (
                status,
                body.pointer("/errors/0/errorType").and_then(Value::as_str),
                body.pointer("/errors/0/message").and_then(Value::as_str),
                body["errors"].as_array().map(Vec::len),
                body.get("successful"),
                body.get("failed"),
            ),
            (
                502,
                Some(DEPENDENCY_FAILED),
                Some(DEPENDENCY_FAILED_MESSAGE),
                Some(1),
                None,
                None,
            ),
            "case {case:?}: expected the dependency failure and no per-event arrays, got \
             {status} {body}"
        );
        quiet(case, "nothing delivered to the subscriber", &mut socket).await;
    }
}

#[tokio::test]
async fn the_same_break_refuses_a_publish_made_over_the_realtime_socket() {
    let router = emulator();
    let api = create_event_api(&router, "ContractSocket").await;
    create_namespace(&router, &api.api_id, "socketbroken", Some(INVENTED_AFTER)).await;
    let case = "a publish made over the subscriber's own socket";
    let mut socket = connected(case, &api).await;
    let subscribed = exchange(
        case,
        &mut socket,
        &json!({"type": "subscribe", "id": "sub-1", "channel": "/socketbroken/room"}),
    )
    .await;
    assert_eq!(
        subscribed.as_ref().map(|frame| frame["type"].clone()),
        Some(json!("subscribe_success")),
        "case {case:?}: the subscribe must be answered subscribe_success, got {subscribed:?}"
    );
    let carried: Vec<Value> = events(2)
        .iter()
        .map(|event| json!(event.to_string()))
        .collect();
    let frame = exchange(
        case,
        &mut socket,
        &json!({
            "type": "publish",
            "id": "pub-1",
            "channel": "/socketbroken/room",
            "events": carried,
        }),
    )
    .await
    .unwrap_or_else(|| panic!("case {case:?}: the publish must be answered"));
    assert_eq!(
        (
            frame["type"].as_str(),
            frame.pointer("/errors/0/errorType").and_then(Value::as_str),
            frame.pointer("/errors/0/message").and_then(Value::as_str),
            frame.get("successful"),
        ),
        (
            Some("error"),
            Some(DEPENDENCY_FAILED),
            Some(DEPENDENCY_FAILED_MESSAGE),
            None,
        ),
        "case {case:?}: expected the same dependency failure on the socket, got {frame}"
    );
    quiet(case, "nothing delivered to the subscriber", &mut socket).await;
}

#[tokio::test]
async fn an_answer_naming_only_the_events_it_was_given_is_published_as_before() {
    let router = emulator();
    let api = create_event_api(&router, "ContractKept").await;

    // The rows are the answers that keep to the contract: every event as given, a filter over
    // them, and entries naming no event of the request at all — which publish nothing and
    // refuse nothing, the publish itself still succeeding.
    let rows: &[(&str, &str, usize, usize)] = &[
        ("the events as given", AS_GIVEN, 3, 3),
        ("a filter over them", FILTERED, 2, 2),
        ("entries naming no id at all", NAMELESS, 2, 0),
    ];
    for (index, (case, handler, count, deliveries)) in rows.iter().enumerate() {
        let namespace = format!("kept{index}");
        create_namespace(&router, &api.api_id, &namespace, Some(handler)).await;
        let channel = format!("/{namespace}/room");
        let mut socket = connected(case, &api).await;
        let subscribed = exchange(
            case,
            &mut socket,
            &json!({"type": "subscribe", "id": "sub-1", "channel": channel}),
        )
        .await;
        assert_eq!(
            subscribed.as_ref().map(|frame| frame["type"].clone()),
            Some(json!("subscribe_success")),
            "case {case:?}: the subscribe must be answered subscribe_success, got {subscribed:?}"
        );
        let (status, body) = publish(case, &api, &channel, &events(*count), Some(&api.api_key)).await;
        assert_eq!(
            (status, body["successful"].as_array().map(Vec::len)),
            (200, Some(*count)),
            "case {case:?}: expected every event of the batch accepted, got {status} {body}"
        );
        let received = delivered(case, &mut socket, *deliveries).await;
        assert_eq!(
            received.len(),
            *deliveries,
            "case {case:?}: expected {deliveries} deliveries, got {received:?}"
        );
        quiet(case, "nothing more than what the handler returned", &mut socket).await;
    }
}
