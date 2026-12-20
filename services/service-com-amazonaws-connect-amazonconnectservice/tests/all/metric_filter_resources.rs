// SPDX-License-Identifier: CC0-1.0

//! WHICH resources a v1 metric request's `Filters` has to name, and the words each endpoint
//! refuses a filter naming none of them in — driven over HTTP through the same
//! `MultiServiceRouter` the emulator serves with.
//!
//! RULE under test: a v1 metric endpoint narrows its report by the resource dimensions IT reports
//! for, so a `Filters` structure naming at least one of them is a filter that endpoint can narrow
//! by and one naming none of them is refused 400 `InvalidParameterException` in the whole sentence
//! that endpoint publishes for its own rule. The real-time endpoint reports for queues OR routing
//! profiles ("Metric data is retrieved only for the resources associated with the queues or
//! routing profiles, and by any channels included in the filter",
//! `smithy_query(query="doc",shape="GetCurrentMetricDataRequest",member="Filters")`); the
//! historical endpoint beside it reports for queues ("The queues, up to 100, or channels, to use
//! to filter the metrics returned", `shape="GetMetricDataRequest"`). Lists of other kinds —
//! channels, subtypes, agent statuses — narrow a scope rather than name one, so none of them
//! satisfies the rule, and the rule is the request's own, so it is applied before the addressed
//! instance is read.
//!
//! Each suite is driven over a TABLE spanning what the rule generalises over — which resource list
//! the filter names, in which of the two forms, how many entries it holds, what else the filter
//! carries and which instance the request addressed — rather than over one recorded call.

use serde_json::{json, Value};
use service_com_amazonaws_connect_amazonconnectservice::state::{
    QUEUE_OR_ROUTING_PROFILE_REQUIRED_MESSAGE, QUEUE_REQUIRED_MESSAGE,
};

use super::harness::{connect_managed, Answer, Connect, ABSENT_ID};

/// The modelled 400 both endpoints answer a filter they cannot narrow by with.
const INVALID_PARAMETER_SHAPE: &str = "InvalidParameterException";

/// A second identifier, so a row can name two resources in one list.
const OTHER_ID: &str = "99999999-8888-7777-6666-555555555555";

/// A routing profile named in the other of the two forms `Filters$RoutingProfiles` admits
/// ("A list of up to 100 routing profile IDs or ARNs").
fn routing_profile_arn(instance_id: &str) -> String {
    format!(
        "arn:aws:connect:us-east-1:123456789012:instance/{instance_id}/routing-profile/{ABSENT_ID}"
    )
}

/// The `Message` member the model declares for these operations' refusals.
fn message(answer: &Answer) -> Option<&str> {
    answer.body["Message"].as_str()
}

/// The instant a historical window is anchored to: the newest five-minute boundary that is not in
/// the future, so no case depends on when it runs.
fn anchor() -> u64 {
    let interval = 5 * 60;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::SystemTime::UNIX_EPOCH)
        .expect("an instant after the epoch")
        .as_secs();
    now / interval * interval
}

/// A `GetCurrentMetricData` body carrying `filters` and one metric of the model's own vocabulary
/// (`smithy_query(query="shape",shape="CurrentMetricName,Unit")`).
fn current_body(filters: Value) -> Value {
    json!({
        "Filters": filters,
        "CurrentMetrics": [{ "Name": "CONTACTS_IN_QUEUE", "Unit": "COUNT" }],
    })
}

/// A `GetMetricData` body over a window every other rule admits, carrying `filters`.
fn historical_body(filters: Value) -> Value {
    let anchor = anchor();
    json!({
        "StartTime": anchor - 5 * 60,
        "EndTime": anchor,
        "Filters": filters,
        "HistoricalMetrics": [{ "Name": "CONTACTS_QUEUED", "Unit": "COUNT", "Statistic": "SUM" }],
    })
}

impl Connect {
    /// `GetCurrentMetricData`: `POST /metrics/current/{InstanceId}`.
    async fn current_report(&self, instance_id: &str, body: Value) -> Answer {
        self.send_answer("POST", &format!("/metrics/current/{instance_id}"), Some(body))
            .await
    }

    /// `GetMetricData`: `POST /metrics/historical/{InstanceId}`.
    async fn historical_report(&self, instance_id: &str, body: Value) -> Answer {
        self.send_answer(
            "POST",
            &format!("/metrics/historical/{instance_id}"),
            Some(body),
        )
        .await
    }
}

/// RULE: the real-time endpoint narrows by a queue OR a routing profile, so a filter naming either
/// of them — in either form, beside whatever else it carries — is served, and only a filter naming
/// neither is refused, with the sentence that endpoint publishes for its own rule.
#[tokio::test]
async fn the_real_time_filter_takes_a_queue_or_a_routing_profile() {
    let connect = Connect::new();
    let (instance_id, _) = connect
        .create_instance(connect_managed("current-metric-filter"))
        .await;
    let (queue_id, queue_arn) = connect.born_queue(&instance_id).await;

    // (case, the filter). The rows span which of the two resource lists is named, the form each
    // is named in, how many entries it holds and what else the filter carries.
    let served: Vec<(&str, Value)> = vec![
        ("a queue by its id", json!({ "Queues": [queue_id.clone()] })),
        (
            "a queue by its ARN",
            json!({ "Queues": [queue_arn.clone()] }),
        ),
        (
            "a routing profile by its id",
            json!({ "RoutingProfiles": [ABSENT_ID] }),
        ),
        (
            "a routing profile by its ARN",
            json!({ "RoutingProfiles": [routing_profile_arn(&instance_id)] }),
        ),
        (
            "two routing profiles and no queue",
            json!({ "RoutingProfiles": [ABSENT_ID, OTHER_ID] }),
        ),
        (
            "a routing profile beside a channel",
            json!({ "RoutingProfiles": [ABSENT_ID], "Channels": ["CHAT"] }),
        ),
        (
            "a routing profile beside the other lists a filter may carry on its own",
            json!({
                "RoutingProfiles": [ABSENT_ID],
                "Channels": ["CHAT", "VOICE"],
            }),
        ),
        (
            "a queue beside a channel",
            json!({ "Queues": [queue_id.clone()], "Channels": ["CHAT"] }),
        ),
    ];

    for (case, filters) in served {
        let answer = connect
            .current_report(&instance_id, current_body(filters.clone()))
            .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: a filter naming a resource this endpoint reports for is served, \
             got {} {}",
            answer.status, answer.body
        );
        assert!(
            answer.body["MetricResults"].is_array(),
            "case {case:?}: the report carries a result list, got {}",
            answer.body
        );
    }

    // (case, the filter). The rows span what a filter can carry while naming neither resource.
    let refused: Vec<(&str, Value)> = vec![
        ("a filter naming nothing at all", json!({})),
        (
            "a filter naming only a channel",
            json!({ "Channels": ["CHAT"] }),
        ),
        (
            "a filter naming only a subtype",
            json!({ "Subtypes": ["connect:Guide"] }),
        ),
        (
            "a filter naming only agent statuses",
            json!({ "AgentStatuses": [ABSENT_ID, OTHER_ID] }),
        ),
        (
            "a filter naming every list but the two resource ones",
            json!({
                "Channels": ["CHAT", "VOICE"],
                "Subtypes": ["connect:Guide"],
                "AgentStatuses": [ABSENT_ID],
                "ValidationTestTypes": ["SELF_SERVICE"],
            }),
        ),
    ];

    for (case, filters) in refused {
        // The instance this account holds and one it does not: the rule is the request's own, so
        // both are answered about the filter rather than about the instance.
        for (addressed, instance) in [
            ("the instance it holds", instance_id.as_str()),
            ("an instance it does not hold", ABSENT_ID),
        ] {
            let answer = connect
                .current_report(instance, current_body(filters.clone()))
                .await;
            assert_eq!(
                (answer.status, answer.error_code.as_str()),
                (400, INVALID_PARAMETER_SHAPE),
                "case {case:?} against {addressed:?}: expected HTTP 400 \
                 {INVALID_PARAMETER_SHAPE}, got {} {}",
                answer.status,
                answer.body
            );
            assert_eq!(
                message(&answer),
                Some(QUEUE_OR_ROUTING_PROFILE_REQUIRED_MESSAGE),
                "case {case:?} against {addressed:?}: expected \
                 {QUEUE_OR_ROUTING_PROFILE_REQUIRED_MESSAGE:?}, got {}",
                answer.body
            );
            let rendered = answer.body.to_string();
            assert!(
                !rendered.contains(instance) && !rendered.contains(queue_id.as_str()),
                "case {case:?} against {addressed:?}: the sentence quotes nothing the request \
                 carried, got {rendered}"
            );
        }
    }
}

/// RULE, the other half: each endpoint asks for the resources IT reports for and words the refusal
/// itself, so one filter is judged differently by the two — a routing-profile-only filter is
/// served by the real-time endpoint and refused by the historical one, whose sentence is its own.
#[tokio::test]
async fn each_v1_endpoint_words_its_own_filter_refusal() {
    let connect = Connect::new();
    let (instance_id, _) = connect
        .create_instance(connect_managed("metric-filter-sentences"))
        .await;
    let (queue_id, _) = connect.born_queue(&instance_id).await;

    // (case, the filter, whether the historical endpoint refuses it). The real-time endpoint
    // serves every row, because each names a resource IT reports for.
    let rows: Vec<(&str, Value, bool)> = vec![
        (
            "a routing-profile-only filter",
            json!({ "RoutingProfiles": [ABSENT_ID] }),
            true,
        ),
        (
            "a routing-profile filter beside a channel",
            json!({ "RoutingProfiles": [ABSENT_ID], "Channels": ["CHAT"] }),
            true,
        ),
        (
            "a queue-only filter",
            json!({ "Queues": [queue_id.clone()] }),
            false,
        ),
    ];

    for (case, filters, historical_refused) in rows {
        let current = connect
            .current_report(&instance_id, current_body(filters.clone()))
            .await;
        assert_eq!(
            current.status, 200,
            "case {case:?} on the real-time endpoint: expected it to be served, got {} {}",
            current.status, current.body
        );

        let historical = connect
            .historical_report(&instance_id, historical_body(filters.clone()))
            .await;
        if historical_refused {
            assert_eq!(
                (historical.status, historical.error_code.as_str()),
                (400, INVALID_PARAMETER_SHAPE),
                "case {case:?} on the historical endpoint: expected HTTP 400 \
                 {INVALID_PARAMETER_SHAPE}, got {} {}",
                historical.status,
                historical.body
            );
            assert_eq!(
                message(&historical),
                Some(QUEUE_REQUIRED_MESSAGE),
                "case {case:?} on the historical endpoint: expected {QUEUE_REQUIRED_MESSAGE:?}, \
                 got {}",
                historical.body
            );
        } else {
            assert_eq!(
                historical.status, 200,
                "case {case:?} on the historical endpoint: expected it to be served, got {} {}",
                historical.status, historical.body
            );
        }
    }

    // The two sentences are different sentences: neither endpoint may answer the other's.
    assert_ne!(
        QUEUE_OR_ROUTING_PROFILE_REQUIRED_MESSAGE, QUEUE_REQUIRED_MESSAGE,
        "each endpoint publishes its own sentence for its own filter rule"
    );
}

/// RULE: a dimension a v1 metric filter narrows a scope by rather than naming a resource of its
/// own is held to the rule its own `Filters` member publishes for it — the three that have to
/// accompany a QUEUE are refused by naming that dimension, the routing step expression has to
/// accompany exactly one queue, and a channel these reports are not retrieved for is refused by
/// naming the channel. Each refusal is 400 under the modelled `InvalidParameterException`, and
/// quotes nothing the request carried.
///
/// The rows span every such dimension of that member, the queue that satisfies each rule, and
/// both ends of the routing-step-expression rule (no queue, and more than one).
#[tokio::test]
async fn each_filter_dimension_is_held_to_the_rule_its_member_publishes() {
    let connect = Connect::new();
    let (instance_id, _) = connect
        .create_instance(connect_managed("metric-filter-dimensions"))
        .await;
    let (queue_id, _) = connect.born_queue(&instance_id).await;

    // (case, the filter, the sentence the real-time endpoint states, or `None` when it serves it)
    let rows: Vec<(&str, Value, Option<String>)> = vec![
        (
            "agent statuses without a queue",
            json!({ "RoutingProfiles": [ABSENT_ID], "AgentStatuses": [ABSENT_ID] }),
            Some("AGENT_STATUS filter can only be used with QUEUE filter".to_string()),
        ),
        (
            "subtypes without a queue",
            json!({ "RoutingProfiles": [ABSENT_ID], "Subtypes": ["connect:Guide"] }),
            Some("SUBTYPE filter can only be used with QUEUE filter".to_string()),
        ),
        (
            "validation test types without a queue",
            json!({ "RoutingProfiles": [ABSENT_ID], "ValidationTestTypes": ["SELF_SERVICE"] }),
            Some("VALIDATION_TEST_TYPE filter can only be used with QUEUE filter".to_string()),
        ),
        (
            "agent statuses beside the queue they accompany",
            json!({ "Queues": [queue_id.clone()], "AgentStatuses": [ABSENT_ID] }),
            None,
        ),
        (
            "subtypes beside the queue they accompany",
            json!({ "Queues": [queue_id.clone()], "Subtypes": ["connect:Guide"] }),
            None,
        ),
        (
            "a routing step expression without a queue",
            json!({
                "RoutingProfiles": [ABSENT_ID],
                "RoutingStepExpressions": ["expression"],
            }),
            Some(
                "When filtering by Routing Step Expression, you must also specify one and only \
                 one Queue filter."
                    .to_string(),
            ),
        ),
        (
            "a routing step expression beside two queues",
            json!({
                "Queues": [queue_id.clone(), OTHER_ID],
                "RoutingStepExpressions": ["expression"],
            }),
            Some(
                "When filtering by Routing Step Expression, you must also specify one and only \
                 one Queue filter."
                    .to_string(),
            ),
        ),
        (
            "a routing step expression beside the one queue it narrows within",
            json!({
                "Queues": [queue_id.clone()],
                "RoutingStepExpressions": ["expression"],
            }),
            None,
        ),
        (
            "a channel these reports are not retrieved for",
            json!({ "Queues": [queue_id.clone()], "Channels": ["EMAIL"] }),
            Some("This channel EMAIL is not supported yet".to_string()),
        ),
        (
            "a channel they are",
            json!({ "Queues": [queue_id.clone()], "Channels": ["TASK"] }),
            None,
        ),
    ];

    for (case, filters, sentence) in rows {
        let answer = connect
            .current_report(&instance_id, current_body(filters.clone()))
            .await;
        match sentence {
            Some(expected) => {
                assert_eq!(
                    (answer.status, answer.error_code.as_str()),
                    (400, INVALID_PARAMETER_SHAPE),
                    "case {case:?}: expected HTTP 400 {INVALID_PARAMETER_SHAPE}, got {} {}",
                    answer.status,
                    answer.body
                );
                assert_eq!(
                    message(&answer),
                    Some(expected.as_str()),
                    "case {case:?}: expected {expected:?}, got {}",
                    answer.body
                );
                let rendered = answer.body.to_string();
                for needle in [queue_id.as_str(), ABSENT_ID, "expression"] {
                    assert!(
                        !rendered.contains(needle),
                        "case {case:?}: the sentence quotes nothing the request carried, got \
                         {rendered}"
                    );
                }
            }
            None => assert_eq!(
                answer.status, 200,
                "case {case:?}: a filter every rule admits is served, got {} {}",
                answer.status, answer.body
            ),
        }
    }

    // The historical endpoint does not aggregate by every dimension the model's enum names: the
    // one its own `Groupings` member publishes as invalid for it is refused by naming it.
    let grouped = connect
        .historical_report(
            &instance_id,
            {
                let mut body = historical_body(json!({ "Queues": [queue_id.clone()] }));
                body["Groupings"] = json!(["ROUTING_STEP_EXPRESSION"]);
                body
            },
        )
        .await;
    assert_eq!(
        (grouped.status, grouped.error_code.as_str()),
        (400, INVALID_PARAMETER_SHAPE),
        "a grouping this endpoint does not report by: expected HTTP 400, got {} {}",
        grouped.status,
        grouped.body
    );
    assert_eq!(
        message(&grouped),
        Some("This grouping ROUTING_STEP_EXPRESSION is not supported yet"),
        "a grouping this endpoint does not report by: got {}",
        grouped.body
    );

    // A grouping it does report by is not refused at all.
    let served = connect
        .historical_report(
            &instance_id,
            {
                let mut body = historical_body(json!({ "Queues": [queue_id.clone()] }));
                body["Groupings"] = json!(["QUEUE"]);
                body
            },
        )
        .await;
    assert_eq!(
        served.status, 200,
        "a grouping this endpoint reports by is served, got {} {}",
        served.status, served.body
    );
}

/// RULE, the aggregation side of the same split: a dimension the real-time endpoint aggregates by
/// only INSIDE a queue has to have the queue as the list's PRIMARY grouping — unconditionally for
/// the agent status, and as a SECONDARY grouping for the subtype and the validation test type,
/// which its member publishes the rule for in that position alone. A list that breaks it is
/// refused 400 under the modelled `InvalidParameterException` by naming the dimension.
///
/// The rows span each dimension, each position (primary and secondary), the queue that satisfies
/// the rule and a dimension the rule says nothing about.
#[tokio::test]
async fn a_grouping_that_aggregates_inside_a_queue_names_the_queue_first() {
    let connect = Connect::new();
    let (instance_id, _) = connect
        .create_instance(connect_managed("metric-grouping-dimensions"))
        .await;
    let (queue_id, _) = connect.born_queue(&instance_id).await;

    // (case, the grouping list, the sentence the endpoint states, or `None` when it serves it)
    let rows: Vec<(&str, Value, Option<&str>)> = vec![
        (
            "the agent status as the only grouping",
            json!(["AGENT_STATUS"]),
            Some("AGENT_STATUS grouping can only be used with QUEUE grouping"),
        ),
        (
            "the agent status after another dimension",
            json!(["CHANNEL", "AGENT_STATUS"]),
            Some("AGENT_STATUS grouping can only be used with QUEUE grouping"),
        ),
        (
            "the agent status behind the primary queue grouping",
            json!(["QUEUE", "AGENT_STATUS"]),
            None,
        ),
        (
            "the subtype as the primary grouping, which its member admits",
            json!(["SUBTYPE"]),
            None,
        ),
        (
            "the subtype as a secondary grouping without the queue",
            json!(["CHANNEL", "SUBTYPE"]),
            Some("SUBTYPE grouping can only be used with QUEUE grouping"),
        ),
        (
            "the validation test type as a secondary grouping without the queue",
            json!(["CHANNEL", "VALIDATION_TEST_TYPE"]),
            Some("VALIDATION_TEST_TYPE grouping can only be used with QUEUE grouping"),
        ),
        (
            "the subtype behind the primary queue grouping",
            json!(["QUEUE", "SUBTYPE"]),
            None,
        ),
        (
            "a dimension the rule says nothing about",
            json!(["CHANNEL", "ROUTING_PROFILE"]),
            None,
        ),
    ];

    for (case, groupings, sentence) in rows {
        let mut body = current_body(json!({ "Queues": [queue_id.clone()] }));
        body["Groupings"] = groupings.clone();
        let answer = connect.current_report(&instance_id, body).await;
        match sentence {
            Some(expected) => {
                assert_eq!(
                    (answer.status, answer.error_code.as_str()),
                    (400, INVALID_PARAMETER_SHAPE),
                    "case {case:?}: expected HTTP 400 {INVALID_PARAMETER_SHAPE}, got {} {}",
                    answer.status,
                    answer.body
                );
                assert_eq!(
                    message(&answer),
                    Some(expected),
                    "case {case:?}: expected {expected:?}, got {}",
                    answer.body
                );
            }
            None => assert_eq!(
                answer.status, 200,
                "case {case:?}: a list every rule admits is served, got {} {}",
                answer.status, answer.body
            ),
        }
    }
}
