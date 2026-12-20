// SPDX-License-Identifier: CC0-1.0

//! HOW this service words a refusal of a value one of its input constraints does not admit,
//! driven over HTTP through the same `MultiServiceRouter` the emulator serves with.
//!
//! RULE under test, in two halves:
//!
//! * THE ENVELOPE: a refusal this service's request-validation layer states names the member path
//!   the request carried the value under and the rule it broke — and NOTHING the caller sent, for
//!   every constraint class: a string past its `@length`, a number past its `@range`, a collection
//!   shorter than its minimum, and a member the request left out. So the length and the content of
//!   the refusal do not vary with the request, and no caller input is reflected back into the
//!   response. On the plane whose recordings carry that layer's own shape, `x-amzn-errortype`
//!   names it in the form that layer names a shape in, while the body names it bare.
//! * THE SERVICE'S OWN WORDS: where this service states a sentence of its own for a member it
//!   refuses — a date the hours-of-operation plane cannot read, a resource type outside the set
//!   its enum declares, a page size past the metric endpoints' ceiling, a metric a report cannot
//!   be ordered by — that sentence is answered under one of the operation's own modelled errors
//!   instead of the envelope, and it quotes only the variable part AWS words into it (the metric
//!   to drop, the modelled limit), never the rejected value and never the set or the expression
//!   the value had to satisfy.
//!
//! Each suite is driven over a TABLE spanning what its rule generalises over — the constraint
//! class, the member, the position of a member inside a list, both ends of a bound and one past
//! each, every value an enum admits and several it does not, and several forms of a misread date
//! — rather than over the one recorded row.

use serde_json::{json, Value};
use service_com_amazonaws_connect_amazonconnectservice::state::{
    self as connect_state, MAX_RESULT_100_MAXIMUM, MAX_RESULT_100_MINIMUM,
};

use super::harness::{connect_managed, Answer, Connect, ABSENT_ID};

/// The error shape the data-table VALUE plane states a request-validation refusal under: one of
/// the operations' own modelled 400s, which is what its recorded refusals name, rather than the
/// validation layer's own shape.
const MODELLED_VALIDATION_ERROR_TYPE: &str = "InvalidRequestException";

/// The modelled `@length` maximum of `com.amazonaws.connect#DataTableValueAttributeName`, the
/// shape a data-table value identifier's `AttributeName` targets
/// (`smithy_query(query="shape",shape="DataTableValueIdentifier")` -> `AttributeName` length min 1
/// max 127).
const ATTRIBUTE_NAME_MAX_LENGTH: usize = 127;

/// The expression that same member publishes, as a refusal quotes it: the model's `@pattern`
/// (`smithy_query(query="shape",shape="DataTableValueIdentifier")` -> `AttributeName` pattern
/// `^[\p{L}\p{Z}\p{N}\-_.:=@'|]+$`) without the pair of anchors written around it to make it a
/// whole-value match.
const ATTRIBUTE_NAME_PUBLISHED_PATTERN: &str = r"[\p{L}\p{Z}\p{N}\-_.:=@'|]+";

/// The modelled `@range` bounds of `com.amazonaws.connect#MaxResult1000`, the shape
/// `ListDataTableValues`' page size targets
/// (`smithy_query(query="operation",operation="ListDataTableValues")` -> range min 1 max 1000).
const MAX_RESULT_1000_MINIMUM: i32 = 1;
/// See [`MAX_RESULT_1000_MINIMUM`].
const MAX_RESULT_1000_MAXIMUM: i32 = 1000;

/// The `@length` minimum `BatchCreateDataTableValue` and `BatchUpdateDataTableValue` declare for
/// their value list (`smithy_query(query="operation",operation="BatchCreateDataTableValue")` ->
/// `Values` length min 1).
const VALUES_MINIMUM_LENGTH: usize = 1;

/// An identifier of the form this service mints that names nothing, beside [`ABSENT_ID`], so a
/// row can name two resources neither of which was ever stored.
const OTHER_ID: &str = "22222222-3333-4444-5555-666666666666";

/// The `message` member of an answered error, whichever of the two keys this service's stacks
/// carry it in.
fn sentence_of(body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The envelope this service states a member-level constraint violation in.
fn envelope(member: &str, requirement: &str) -> String {
    format!("1 validation error detected: Value at '{member}' failed to satisfy constraint: {requirement}")
}

/// One data-table value identifier naming `attribute_name`.
fn identifier(attribute_name: &str) -> Value {
    json!({ "AttributeName": attribute_name, "Value": "any" })
}

impl Connect {
    /// `BatchDescribeDataTableValue`: `POST /data-tables/{InstanceId}/{DataTableId}/values/describe`.
    async fn describe_data_table_values(&self, values: Value) -> Answer {
        self.data_table_values("describe", json!({ "Values": values }))
            .await
    }

    /// One `POST` on the data-table VALUE plane of a table this account does not hold — which is
    /// every table, since the plane that records one is still a scaffold: the refusals under test
    /// are stated ahead of any lookup, so the store behind them decides nothing here.
    async fn data_table_values(&self, action: &str, body: Value) -> Answer {
        self.send_answer(
            "POST",
            &format!("/data-tables/{ABSENT_ID}/{ABSENT_ID}/values/{action}"),
            Some(body),
        )
        .await
    }

    /// `ListDataTableValues`, asking for a page of `max_results` entries.
    async fn list_data_table_values(&self, max_results: i32) -> Answer {
        self.send_answer(
            "POST",
            &format!("/data-tables/{ABSENT_ID}/{ABSENT_ID}/values/list?maxResults={max_results}"),
            Some(json!({})),
        )
        .await
    }

    /// `GetEffectiveHoursOfOperations`: `GET /effective-hours-of-operations/{InstanceId}/{Id}`.
    async fn effective_hours(&self, instance_id: &str, from_date: &str, to_date: &str) -> Answer {
        self.send_answer(
            "GET",
            &format!(
                "/effective-hours-of-operations/{instance_id}/{ABSENT_ID}\
                 ?fromDate={from_date}&toDate={to_date}"
            ),
            None,
        )
        .await
    }

    /// `GetFlowAssociation`: `GET /flow-associations/{InstanceId}/{ResourceId}/{ResourceType}`.
    async fn flow_association(&self, instance_id: &str, resource_type: &str) -> Answer {
        self.send_answer(
            "GET",
            &format!("/flow-associations/{instance_id}/{ABSENT_ID}/{resource_type}"),
            None,
        )
        .await
    }

    /// `GetCurrentUserData`: `POST /metrics/userdata/{InstanceId}`.
    async fn current_user_data(&self, instance_id: &str, max_results: i32) -> Answer {
        self.send_answer(
            "POST",
            &format!("/metrics/userdata/{instance_id}"),
            Some(json!({ "Filters": { "Queues": [ABSENT_ID] }, "MaxResults": max_results })),
        )
        .await
    }

    /// `GetCurrentMetricData`: `POST /metrics/current/{InstanceId}`, ordered by `sort_by_metric`.
    async fn current_metric_data(
        &self,
        instance_id: &str,
        queue_id: &str,
        sort_by_metric: &str,
    ) -> Answer {
        self.send_answer(
            "POST",
            &format!("/metrics/current/{instance_id}"),
            Some(json!({
                "Filters": { "Queues": [queue_id] },
                "CurrentMetrics": [{ "Name": "CONTACTS_IN_QUEUE", "Unit": "COUNT" }],
                "SortCriteria": [{ "SortByMetric": sort_by_metric }],
            })),
        )
        .await
    }
}

/// Assert `answer` is the validation envelope for `member` and `requirement`, quoting nothing the
/// caller sent.
fn assert_envelope(case: &str, answer: &Answer, member: &str, requirement: &str, sent: &str) {
    let expected = envelope(member, requirement);
    let actual = sentence_of(&answer.body);
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {} {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code, MODELLED_VALIDATION_ERROR_TYPE,
        "case {case:?}: expected {MODELLED_VALIDATION_ERROR_TYPE}, got {:?}",
        answer.error_code
    );
    assert_eq!(
        answer.body["__type"],
        json!(MODELLED_VALIDATION_ERROR_TYPE),
        "case {case:?}: the body names the same shape the header does, got {}",
        answer.body
    );
    assert_eq!(
        actual, expected,
        "case {case:?}: expected {expected:?}, got {actual:?}"
    );
    assert!(
        !answer.body.to_string().contains(sent),
        "case {case:?}: the envelope quotes nothing the caller sent, got {}",
        answer.body
    );
}

/// RULE (the envelope quotes no value): every constraint class the data-table value plane refuses
/// — a string past its `@length`, a page size past either end of its `@range`, and a value list
/// shorter than its minimum — is stated as the member path and the rule alone, under that plane's
/// own modelled error.
#[tokio::test]
async fn the_validation_envelope_states_the_member_and_the_rule_and_no_value() {
    let connect = Connect::new();

    // A string member, at every position a list can carry it in and at both sides of its bound.
    let at_the_bound = "n".repeat(ATTRIBUTE_NAME_MAX_LENGTH);
    for (case, position, length) in [
        ("one past the bound, in the only identifier", 1, ATTRIBUTE_NAME_MAX_LENGTH + 1),
        ("far past the bound, in the only identifier", 1, ATTRIBUTE_NAME_MAX_LENGTH * 3),
        ("one past the bound, in the second identifier", 2, ATTRIBUTE_NAME_MAX_LENGTH + 1),
    ] {
        let over = "n".repeat(length);
        let mut values: Vec<Value> = (1..position).map(|_| identifier("sku")).collect();
        values.push(identifier(&over));
        let answer = connect
            .describe_data_table_values(Value::Array(values))
            .await;
        assert_envelope(
            case,
            &answer,
            &format!("values.{position}.member.attributeName"),
            &format!("Member must have length less than or equal to {ATTRIBUTE_NAME_MAX_LENGTH}"),
            &over,
        );
    }

    // A value AT the bound is no constraint violation at all: the request gets past the boundary,
    // so whatever this still-scaffolded operation answers, it is not that refusal.
    let answered = connect
        .describe_data_table_values(json!([identifier(&at_the_bound)]))
        .await;
    assert_ne!(
        answered.status, 400,
        "case a name at the bound: expected no constraint refusal, got {} {}",
        answered.status, answered.body
    );

    // A string outside the EXPRESSION its member publishes: the requirement quotes that
    // expression as the service publishes it — without the pair of anchors the model writes
    // around it to make it a whole-value match — and still quotes no value.
    for (case, name) in [
        ("a character the expression admits nowhere", "price!"),
        ("a path separator", "price/each"),
        ("a name of only separators", "///"),
    ] {
        let answer = connect
            .describe_data_table_values(json!([identifier(name)]))
            .await;
        assert_envelope(
            case,
            &answer,
            "values.1.member.attributeName",
            &format!(
                "Member must satisfy regular expression pattern: {ATTRIBUTE_NAME_PUBLISHED_PATTERN}"
            ),
            name,
        );
    }

    // A numeric member, at both ends of its range and one past each.
    for (case, requested, requirement) in [
        (
            "one past the page-size ceiling",
            MAX_RESULT_1000_MAXIMUM + 1,
            format!("Member must have value less than or equal to {MAX_RESULT_1000_MAXIMUM}"),
        ),
        (
            "far past the page-size ceiling",
            MAX_RESULT_1000_MAXIMUM * 7,
            format!("Member must have value less than or equal to {MAX_RESULT_1000_MAXIMUM}"),
        ),
        (
            "one below the page-size floor",
            MAX_RESULT_1000_MINIMUM - 1,
            format!("Member must have value greater than or equal to {MAX_RESULT_1000_MINIMUM}"),
        ),
        (
            "a negative page size",
            -9,
            format!("Member must have value greater than or equal to {MAX_RESULT_1000_MINIMUM}"),
        ),
    ] {
        let answer = connect.list_data_table_values(requested).await;
        assert_envelope(
            case,
            &answer,
            "maxResults",
            &requirement,
            &requested.to_string(),
        );
    }
    for (case, requested) in [
        ("the page-size floor", MAX_RESULT_1000_MINIMUM),
        ("a page size inside the bound", 25),
        ("the page-size ceiling", MAX_RESULT_1000_MAXIMUM),
    ] {
        let answered = connect.list_data_table_values(requested).await;
        assert_ne!(
            answered.status, 400,
            "case {case:?}: expected no constraint refusal, got {} {}",
            answered.status, answered.body
        );
    }

    // A COLLECTION member shorter than its minimum: the refusal states the bound and never a
    // rendering of the collection — no count of the entries it carried.
    for action in ["create", "update"] {
        let answer = connect
            .data_table_values(action, json!({ "Values": [] }))
            .await;
        assert_envelope(
            &format!("an empty value list on /{action}"),
            &answer,
            "values",
            &format!("Member must have length greater than or equal to {VALUES_MINIMUM_LENGTH}"),
            "items",
        );
    }
}

/// RULE (the service's own words): a date the hours-of-operation plane cannot read is refused with
/// that plane's one fixed sentence under a modelled error, whatever the date's form, and a date of
/// the published form is not refused on that ground.
#[tokio::test]
async fn a_date_the_hours_of_operation_plane_cannot_read_is_its_own_sentence() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("dates")).await;

    // The rows span the separator, the width of each part and the length of the whole, and each
    // side of the window the read is bounded by.
    let misread = [
        ("slashes for separators", "2027/03/01"),
        ("no separators at all", "20270301"),
        ("a two-digit year", "27-03-01"),
        ("a one-digit month", "2027-3-01"),
        ("a date with a time on it", "2027-03-01T00%3A00%3AZ"),
        ("letters where the day goes", "2027-03-ab"),
    ];
    for (case, date) in misread {
        for (member, from_date, to_date) in [
            ("fromDate", date, "2027-03-31"),
            ("toDate", "2027-03-01", date),
        ] {
            let answer = connect.effective_hours(&instance_id, from_date, to_date).await;
            let actual = sentence_of(&answer.body);
            let case = format!("{case:?} as {member}");
            assert_eq!(
                answer.status, 400,
                "case {case}: expected HTTP 400, got {} {}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.error_code, "InvalidRequestException",
                "case {case}: expected the modelled request error, got {:?}",
                answer.error_code
            );
            assert_eq!(
                actual,
                connect_state::INVALID_DATE_MESSAGE,
                "case {case}: expected this plane's fixed sentence, got {actual:?}"
            );
            assert!(
                !answer.body.to_string().contains(date),
                "case {case}: the refusal quotes no date, got {}",
                answer.body
            );
        }
    }

    // Dates of the published form are read: the request gets past that rule, so whatever this
    // still-scaffolded operation answers, it is not the date refusal.
    for (case, from_date, to_date) in [
        ("a window inside one month", "2027-03-01", "2027-03-31"),
        ("a window of one day", "2027-03-01", "2027-03-01"),
        ("a window across a year", "2026-12-31", "2027-01-01"),
    ] {
        let answered = connect.effective_hours(&instance_id, from_date, to_date).await;
        assert_ne!(
            sentence_of(&answered.body),
            connect_state::INVALID_DATE_MESSAGE,
            "case {case:?}: a readable date is not refused as one, got {}",
            answered.body
        );
    }

    // A request that carries no date AT ALL is a different refusal class — the parameter is
    // missing rather than unreadable — and it is not this plane's date refusal. It is answered
    // ahead of this operation entirely: the route the model publishes requires both dates as
    // query bindings, so a request missing one names no operation of this service at all, which
    // is what the framework's own routing answers and is nothing this rule states.
}

/// RULE (the service's own words): a resource type outside the set the model's enum declares is
/// refused by naming that member and nothing else — not the rejected label and not the set — while
/// every value the set carries gets past that rule.
#[tokio::test]
async fn a_resource_type_outside_the_modelled_set_names_only_the_member() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("associations")).await;
    let expected = "Invalid parameter value for ResourceType";

    for (case, resource_type) in [
        ("a type of no AWS service", "PAGER_NUMBER"),
        ("an accepted type in lower case", "sms_phone_number"),
        ("an accepted type misspelled", "INBOUND-EMAIL"),
        ("a type of the listing enum beside it", "VOICE_PHONE_NUMBER"),
    ] {
        let answer = connect.flow_association(&instance_id, resource_type).await;
        let actual = sentence_of(&answer.body);
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code, "InvalidRequestException",
            "case {case:?}: expected the modelled request error, got {:?}",
            answer.error_code
        );
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
        assert!(
            !answer.body.to_string().contains(resource_type),
            "case {case:?}: the refusal quotes no value, got {}",
            answer.body
        );
    }

    // The accepted set is the model's own, and every member of it gets past this rule.
    for resource_type in
        service_com_amazonaws_connect_amazonconnectservice::ops::types::FLOW_ASSOCIATION_RESOURCE_TYPE_VALUES
    {
        let answered = connect.flow_association(&instance_id, resource_type).await;
        assert_ne!(
            sentence_of(&answered.body),
            expected,
            "case {resource_type:?}: a type the model declares is not refused, got {}",
            answered.body
        );
    }
}

/// RULE (the service's own words): the metric endpoints state their own sentence for a page size
/// past the ceiling their member's modelled `@range` declares — naming that modelled limit and not
/// the value asked for — while a page size inside the bound gets past the rule and one below the
/// floor keeps the envelope.
#[tokio::test]
async fn a_page_size_past_the_metric_ceiling_is_the_metric_familys_sentence() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("user-data")).await;
    let expected = format!("Requesting maxResults is breaching the upper limit: {MAX_RESULT_100_MAXIMUM}");

    for (case, requested) in [
        ("one past the ceiling", MAX_RESULT_100_MAXIMUM + 1),
        ("far past the ceiling", MAX_RESULT_100_MAXIMUM * 10),
    ] {
        let answer = connect.current_user_data(&instance_id, requested).await;
        let actual = sentence_of(&answer.body);
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code, "InvalidParameterException",
            "case {case:?}: expected the modelled parameter error, got {:?}",
            answer.error_code
        );
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
        assert!(
            !answer.body.to_string().contains(&requested.to_string()),
            "case {case:?}: the refusal quotes no page size, got {}",
            answer.body
        );
    }

    // Below the floor this endpoint states no sentence of its own, so the bound keeps the
    // envelope, which names the member path and the rule.
    for (case, requested) in [
        ("one below the floor", MAX_RESULT_100_MINIMUM - 1),
        ("a negative page size", -3),
    ] {
        let answer = connect.current_user_data(&instance_id, requested).await;
        let actual = sentence_of(&answer.body);
        let wanted = envelope(
            "maxResults",
            &format!("Member must have value greater than or equal to {MAX_RESULT_100_MINIMUM}"),
        );
        assert_eq!(
            (answer.status, actual.as_str()),
            (400, wanted.as_str()),
            "case {case:?}: expected HTTP 400 {wanted:?}, got {} {}",
            answer.status,
            answer.body
        );
    }

    for (case, requested) in [
        ("the floor", MAX_RESULT_100_MINIMUM),
        ("a page size inside the bound", 25),
        ("the ceiling", MAX_RESULT_100_MAXIMUM),
    ] {
        let answered = connect.current_user_data(&instance_id, requested).await;
        assert_ne!(
            sentence_of(&answered.body),
            expected,
            "case {case:?}: a page size inside the bound is not refused, got {}",
            answered.body
        );
    }
}

/// RULE (the service's own words): the real-time report is narrowed along ONE of the two resource
/// dimensions its filter names — so a filter naming both, and one naming neither, are each refused
/// in the sentence this endpoint publishes for that cause, ahead of resolving anything.
#[tokio::test]
async fn the_real_time_report_is_narrowed_by_one_resource_dimension() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("filters")).await;
    let (queue_id, _) = connect.born_queue(&instance_id).await;

    // (case, the filter, the sentence this endpoint states for it — `None` for one it narrows
    // by). The rows span which of the two dimensions the filter names, both of them at once and
    // neither.
    let rows: Vec<(&str, Value, Option<&str>)> = vec![
        (
            "a queue alone",
            json!({ "Queues": [queue_id.clone()] }),
            None,
        ),
        (
            "a routing profile alone",
            json!({ "RoutingProfiles": [ABSENT_ID] }),
            None,
        ),
        (
            "a queue beside a channel",
            json!({ "Queues": [queue_id.clone()], "Channels": ["CHAT"] }),
            None,
        ),
        (
            "both dimensions",
            json!({ "Queues": [queue_id.clone()], "RoutingProfiles": [ABSENT_ID] }),
            Some(connect_state::QUEUE_AND_ROUTING_PROFILE_EXCLUSIVE_MESSAGE),
        ),
        (
            "both dimensions beside a channel",
            json!({
                "Queues": [queue_id.clone()],
                "RoutingProfiles": [ABSENT_ID, OTHER_ID],
                "Channels": ["VOICE"],
            }),
            Some(connect_state::QUEUE_AND_ROUTING_PROFILE_EXCLUSIVE_MESSAGE),
        ),
        (
            "neither dimension",
            json!({ "Channels": ["CHAT"] }),
            Some(connect_state::QUEUE_OR_ROUTING_PROFILE_REQUIRED_MESSAGE),
        ),
    ];

    for (case, filters, sentence) in rows {
        let answer = connect
            .send_answer(
                "POST",
                &format!("/metrics/current/{instance_id}"),
                Some(json!({
                    "Filters": filters,
                    "CurrentMetrics": [{ "Name": "CONTACTS_IN_QUEUE", "Unit": "COUNT" }],
                })),
            )
            .await;
        let actual = sentence_of(&answer.body);
        match sentence {
            Some(expected) => {
                assert_eq!(
                    (answer.status, answer.error_code.as_str()),
                    (400, "InvalidParameterException"),
                    "case {case:?}: expected HTTP 400 InvalidParameterException, got {} {}",
                    answer.status,
                    answer.body
                );
                assert_eq!(
                    actual, expected,
                    "case {case:?}: expected {expected:?}, got {actual:?}"
                );
            }
            None => assert_eq!(
                answer.status, 200,
                "case {case:?}: expected the report, got {} {}",
                answer.status, answer.body
            ),
        }
    }

    // The combination is judged BEFORE the instance is resolved: a request that was never valid
    // is the client fault it is, whatever this account holds.
    let unknown_instance = connect
        .send_answer(
            "POST",
            &format!("/metrics/current/{ABSENT_ID}"),
            Some(json!({
                "Filters": { "Queues": [queue_id], "RoutingProfiles": [ABSENT_ID] },
                "CurrentMetrics": [{ "Name": "CONTACTS_IN_QUEUE", "Unit": "COUNT" }],
            })),
        )
        .await;
    assert_eq!(
        (
            unknown_instance.status,
            sentence_of(&unknown_instance.body).as_str()
        ),
        (
            400,
            connect_state::QUEUE_AND_ROUTING_PROFILE_EXCLUSIVE_MESSAGE
        ),
        "case an instance this account does not hold: expected the filter refusal, got {} {}",
        unknown_instance.status,
        unknown_instance.body
    );
}

/// RULE (the service's own words): a metric the real-time report cannot be ordered by is refused
/// by NAMING that metric — the one thing the caller has to drop — and every metric it can be
/// ordered by is reported.
#[tokio::test]
async fn an_unsortable_metric_is_named_by_the_refusal_that_states_it() {
    let connect = Connect::new();
    let (instance_id, _) = connect.create_instance(connect_managed("sorting")).await;
    let (queue_id, _) = connect.born_queue(&instance_id).await;

    for name in service_com_amazonaws_connect_amazonconnectservice::ops::types::CURRENT_METRIC_NAME_VALUES
    {
        let answer = connect
            .current_metric_data(&instance_id, &queue_id, name)
            .await;
        let actual = sentence_of(&answer.body);
        if connect_state::UNSORTABLE_CURRENT_METRICS.contains(name) {
            let expected = format!("The metric name {name} is not valid for sorting.");
            assert_eq!(
                answer.status, 400,
                "case sorting on {name:?}: expected HTTP 400, got {} {}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.error_code, "InvalidParameterException",
                "case sorting on {name:?}: expected the modelled parameter error, got {:?}",
                answer.error_code
            );
            assert_eq!(
                actual, expected,
                "case sorting on {name:?}: expected {expected:?}, got {actual:?}"
            );
        } else {
            assert_eq!(
                answer.status, 200,
                "case sorting on {name:?}: expected the report, got {} {}",
                answer.status, answer.body
            );
        }
    }
}
