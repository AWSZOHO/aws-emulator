// SPDX-License-Identifier: CC0-1.0

//! WHICH layer refuses a bad request body, and the words each of them refuses it in — driven over
//! HTTP through the same `MultiServiceRouter` the emulator serves with.
//!
//! RULE under test, in two halves:
//!
//! * THE BODY THE GATEWAY COULD NOT READ. A request body the layer in FRONT of these operations
//!   could not read against the model — a member carrying a JSON value of a class its modelled
//!   type cannot be read from, or a member the model requires that the request left out — is
//!   refused 400 by that gateway, under its own error shape, with the one fixed sentence
//!   `Invalid request body` in a document that names no shape; it discloses neither the member,
//!   nor the value, nor anything of the reader that could not read it.
//! * THE LIMIT THE SERVICE PUBLISHES. A body that WAS read and then broke a limit Amazon Connect
//!   publishes its own sentence for is refused by the operation behind that gateway, under a
//!   MODELLED Connect error shape: how many resources of one kind a metric filter may name is
//!   stated by naming that kind of resource and the limit, and an attribute name outside the
//!   requirements its element shape declares is stated in the validation envelope, which names
//!   the member path the value sat at and the WHOLE set of requirements that shape declares.
//!   Neither sentence quotes anything the caller sent.
//!
//! Each suite is driven over a TABLE spanning what its rule generalises over — the operation, the
//! member, the class of value sent, both ends of each published bound and one past it — rather
//! than over the one recorded row.

use serde_json::{json, Value};
use service_com_amazonaws_connect_amazonconnectservice::state::{
    attribute_name_requirement, DATA_TABLE_NAME_MAX_LENGTH, FILTER_RESOURCE_MAXIMUM,
    INVALID_REQUEST_BODY_MESSAGE, QUEUE_RESOURCE_KIND, ROUTING_PROFILE_RESOURCE_KIND,
};

use super::harness::{connect_managed, Answer, Connect, ABSENT_ID};

/// The error shape the gateway in front of these operations names for a body it could not read.
/// This model declares it for no operation, because it is that gateway's own rather than one of
/// the service's — asked of the shared module every REST front door's refusal is worded by, so no
/// second copy of the name lives here.
fn body_rejection_shape() -> &'static str {
    service_common::front_door::BAD_REQUEST_EXCEPTION
}

/// The modelled 400s this service's own handlers answer.
const INVALID_PARAMETER_SHAPE: &str = "InvalidParameterException";
/// See [`INVALID_PARAMETER_SHAPE`].
const INVALID_REQUEST_SHAPE: &str = "InvalidRequestException";

/// The error shape the framework's own constraint report would name, which this model declares
/// for no operation: no refusal of a body the gateway could not read may carry it.
const UNMODELLED_SHAPE: &str = "ValidationException";

/// The text of an answered failure, whichever of the two keys this service's stacks carry it in.
fn sentence_of(body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// `count` resource identifiers, as a filter's own list names them.
fn resources(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|slot| json!(format!("11111111-2222-3333-4444-{slot:012}")))
            .collect(),
    )
}

/// A `CurrentMetrics` entry of the model's own vocabulary
/// (`smithy_query(query="shape",shape="CurrentMetricName,Unit")`).
fn current_metric() -> Value {
    json!([{ "Name": "AGENTS_ONLINE", "Unit": "COUNT" }])
}

/// A `HistoricalMetrics` entry of the model's own vocabulary
/// (`smithy_query(query="shape",shape="HistoricalMetricName,Statistic,Unit")`).
fn historical_metric() -> Value {
    json!([{ "Name": "CONTACTS_HANDLED", "Statistic": "SUM", "Unit": "COUNT" }])
}

/// The instant a metric window is anchored to: the newest five-minute boundary that is not in
/// the future, which is the interval both v1 endpoints publish for their own window members — so
/// no row here depends on when it runs.
fn anchor() -> u64 {
    let interval = 5 * 60;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::SystemTime::UNIX_EPOCH)
        .expect("an instant after the epoch")
        .as_secs();
    now / interval * interval
}

impl Connect {
    /// `GetCurrentMetricData`: `POST /metrics/current/{InstanceId}`, with `filters`.
    async fn current_filter_report(&self, instance_id: &str, filters: Value) -> Answer {
        self.send_answer(
            "POST",
            &format!("/metrics/current/{instance_id}"),
            Some(json!({ "Filters": filters, "CurrentMetrics": current_metric() })),
        )
        .await
    }

    /// `GetMetricData`: `POST /metrics/historical/{InstanceId}`, with `filters`.
    async fn historical_filter_report(&self, instance_id: &str, filters: Value) -> Answer {
        let anchor = anchor();
        self.send_answer(
            "POST",
            &format!("/metrics/historical/{instance_id}"),
            Some(json!({
                "StartTime": anchor - 5 * 60,
                "EndTime": anchor,
                "Filters": filters,
                "HistoricalMetrics": historical_metric(),
            })),
        )
        .await
    }

    /// `EvaluateDataTableValues`: `POST /data-tables/{InstanceId}/{DataTableId}/values/evaluate`,
    /// with one evaluation set per entry of `attribute_names`, each naming a primary value so the
    /// only rule a row can break is the one it is about.
    async fn evaluate_values(&self, sets: &[Vec<String>]) -> Answer {
        let values: Vec<Value> = sets
            .iter()
            .map(|names| {
                json!({
                    "PrimaryValues": [{ "AttributeName": "sku", "Value": "a" }],
                    "AttributeNames": names,
                })
            })
            .collect();
        self.send_answer(
            "POST",
            &format!("/data-tables/{ABSENT_ID}/{ABSENT_ID}/values/evaluate"),
            Some(json!({ "Values": values })),
        )
        .await
    }
}

/// RULE: a body the gateway in front of these operations could not READ — a member carrying a
/// value of a class its modelled type cannot be read from, or a `@required` member carried as
/// `null` or left out — is refused 400 under that gateway's own shape with its one fixed
/// sentence, in a document naming no shape and disclosing neither the member nor the value.
///
/// The rows span four operations of three planes, every class a caller can send for a string
/// member, a structure and a list member handed a scalar, a map member handed a string, and both
/// ways a required member can be missing.
#[tokio::test]
async fn a_body_the_gateway_could_not_read_is_its_one_fixed_sentence() {
    let connect = Connect::new();

    // (case, method, uri, the body, the strings the refusal must NOT reflect back)
    let rows: Vec<(&str, &str, String, Value, Vec<&str>)> = vec![
        (
            "a contact identifier sent as a number",
            "POST",
            "/contact/stop-contact-media-processing".to_string(),
            json!({ "InstanceId": ABSENT_ID, "ContactId": 7 }),
            vec!["ContactId", "contactId", "string", "number"],
        ),
        (
            "an instance identifier sent as a flag",
            "POST",
            "/contact/stop-contact-media-processing".to_string(),
            json!({ "InstanceId": true, "ContactId": ABSENT_ID }),
            vec!["InstanceId", "instanceId", "boolean"],
        ),
        (
            "a contact identifier sent as a list",
            "POST",
            "/contact/stop-contact-media-processing".to_string(),
            json!({ "InstanceId": ABSENT_ID, "ContactId": [ABSENT_ID] }),
            vec!["ContactId", "contactId", "list"],
        ),
        (
            "an idempotency token sent as a number",
            "PUT",
            format!("/test-cases/{ABSENT_ID}/{ABSENT_ID}/start-execution"),
            json!({ "ClientToken": 7 }),
            vec!["ClientToken", "clientToken", "string", "number"],
        ),
        (
            "an attribute map sent as a string",
            "POST",
            "/contact/attributes".to_string(),
            json!({
                "InitialContactId": ABSENT_ID,
                "InstanceId": ABSENT_ID,
                "Attributes": "name=value",
            }),
            vec!["Attributes", "attributes", "map", "name=value"],
        ),
        (
            "a required attribute map left out altogether",
            "POST",
            "/contact/attributes".to_string(),
            json!({ "InitialContactId": ABSENT_ID, "InstanceId": ABSENT_ID }),
            vec!["attributes", "must not be null"],
        ),
        (
            "a filter structure sent as a number",
            "POST",
            format!("/metrics/current/{ABSENT_ID}"),
            json!({ "Filters": 7, "CurrentMetrics": current_metric() }),
            vec!["Filters", "filters", "structure"],
        ),
        (
            "a metric list sent as a string",
            "POST",
            format!("/metrics/current/{ABSENT_ID}"),
            json!({ "Filters": { "Queues": [ABSENT_ID] }, "CurrentMetrics": "AGENTS_ONLINE" }),
            vec!["CurrentMetrics", "currentMetrics", "list"],
        ),
    ];

    for (case, method, uri, body, withheld) in rows {
        let answer = connect.send_answer(method, &uri, Some(body)).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code,
            body_rejection_shape(),
            "case {case:?}: expected {}, got {:?} {}",
            body_rejection_shape(),
            answer.error_code,
            answer.body
        );
        assert!(
            !answer.error_code.contains(UNMODELLED_SHAPE),
            "case {case:?}: {UNMODELLED_SHAPE} is no shape of this service, got {:?}",
            answer.error_code
        );
        let sentence = sentence_of(&answer.body);
        assert_eq!(
            sentence, INVALID_REQUEST_BODY_MESSAGE,
            "case {case:?}: expected the gateway's fixed sentence, got {sentence:?}"
        );
        assert!(
            answer.body.get("__type").is_none(),
            "case {case:?}: the gateway's document names no shape, got {}",
            answer.body
        );
        let rendered = answer.body.to_string();
        for needle in withheld {
            assert!(
                !rendered.contains(needle),
                "case {case:?}: the refusal must not reflect {needle:?} back, got {rendered}"
            );
        }
    }
}

/// RULE, the other half: a body the gateway COULD read is not its refusal at all — the operation
/// behind it answers, about the state the request addressed.
#[tokio::test]
async fn a_body_the_gateway_could_read_reaches_the_operation_behind_it() {
    let connect = Connect::new();

    // (case, method, uri, the body, the status the operation behind the gateway answers)
    let rows: Vec<(&str, &str, String, Value, u16)> = vec![
        (
            "a media-processing stop whose members are both strings",
            "POST",
            "/contact/stop-contact-media-processing".to_string(),
            json!({ "InstanceId": ABSENT_ID, "ContactId": ABSENT_ID }),
            404,
        ),
        (
            "a real-time metric request whose filter names a queue",
            "POST",
            format!("/metrics/current/{ABSENT_ID}"),
            json!({ "Filters": { "Queues": [ABSENT_ID] }, "CurrentMetrics": current_metric() }),
            404,
        ),
    ];

    for (case, method, uri, body, status) in rows {
        let answer = connect.send_answer(method, &uri, Some(body)).await;
        assert_eq!(
            answer.status, status,
            "case {case:?}: expected HTTP {status}, got {} {}",
            answer.status, answer.body
        );
        assert_ne!(
            answer.error_code,
            body_rejection_shape(),
            "case {case:?}: a body the gateway read is not its refusal, got {}",
            answer.body
        );
    }
}

/// RULE: how many resources of one kind a metric filter may name is the maximum that list's own
/// member declares, and a filter past it is refused 400 under a modelled Connect error by naming
/// the KIND of resource whose list is over the limit and the limit itself — never how many the
/// request carried, and never one of them. A filter inside every maximum is served.
///
/// The rows span both resource lists, both v1 endpoints, the maximum itself, one past it and far
/// past it.
#[tokio::test]
async fn a_filters_resource_list_is_held_to_the_maximum_its_member_publishes() {
    let connect = Connect::new();
    let (instance_id, _) = connect
        .create_instance(connect_managed("filter-resource-bounds"))
        .await;

    let queue_sentence =
        format!("Requesting resource {QUEUE_RESOURCE_KIND} number is more than maximum: {FILTER_RESOURCE_MAXIMUM}");
    let profile_sentence = format!(
        "Requesting resource {ROUTING_PROFILE_RESOURCE_KIND} number is more than maximum: \
         {FILTER_RESOURCE_MAXIMUM}"
    );

    // (case, the filter, the sentence the real-time endpoint states, whether the historical
    // endpoint states the same one)
    let rows: Vec<(&str, Value, Option<&str>, bool)> = vec![
        (
            "a queue list at the maximum",
            json!({ "Queues": resources(FILTER_RESOURCE_MAXIMUM) }),
            None,
            false,
        ),
        (
            "a queue list one past the maximum",
            json!({ "Queues": resources(FILTER_RESOURCE_MAXIMUM + 1) }),
            Some(queue_sentence.as_str()),
            true,
        ),
        (
            "a queue list far past the maximum",
            json!({ "Queues": resources(FILTER_RESOURCE_MAXIMUM * 3) }),
            Some(queue_sentence.as_str()),
            true,
        ),
        (
            "a routing-profile list at the maximum",
            json!({ "RoutingProfiles": resources(FILTER_RESOURCE_MAXIMUM) }),
            None,
            false,
        ),
        (
            "a routing-profile list one past the maximum",
            json!({ "RoutingProfiles": resources(FILTER_RESOURCE_MAXIMUM + 1) }),
            Some(profile_sentence.as_str()),
            false,
        ),
        (
            "a queue list past the maximum beside a channel",
            json!({
                "Queues": resources(FILTER_RESOURCE_MAXIMUM + 1),
                "Channels": ["CHAT"],
            }),
            Some(queue_sentence.as_str()),
            true,
        ),
    ];

    for (case, filters, sentence, historical_too) in rows {
        let answer = connect
            .current_filter_report(&instance_id, filters.clone())
            .await;
        match sentence {
            Some(expected) => {
                assert_eq!(
                    (answer.status, answer.error_code.as_str()),
                    (400, INVALID_PARAMETER_SHAPE),
                    "case {case:?} on the real-time endpoint: expected HTTP 400 \
                     {INVALID_PARAMETER_SHAPE}, got {} {}",
                    answer.status,
                    answer.body
                );
                let actual = sentence_of(&answer.body);
                assert_eq!(
                    actual, expected,
                    "case {case:?} on the real-time endpoint: expected {expected:?}, got \
                     {actual:?}"
                );
                let rendered = answer.body.to_string();
                for needle in ["11111111-2222", "101", "300"] {
                    assert!(
                        !rendered.contains(needle),
                        "case {case:?}: the sentence quotes nothing the request carried, got \
                         {rendered}"
                    );
                }
            }
            None => assert_eq!(
                answer.status, 200,
                "case {case:?} on the real-time endpoint: a filter inside every maximum is \
                 served, got {} {}",
                answer.status, answer.body
            ),
        }

        if historical_too {
            let answered = connect.historical_filter_report(&instance_id, filters).await;
            let actual = sentence_of(&answered.body);
            assert_eq!(
                (answered.status, answered.error_code.as_str(), actual.as_str()),
                (400, INVALID_PARAMETER_SHAPE, sentence.unwrap_or_default()),
                "case {case:?} on the historical endpoint: expected the same refusal, got {} {}",
                answered.status,
                answered.body
            );
        }
    }
}

/// RULE: an attribute name outside the requirements its element shape declares is a value the
/// gateway READ, so it is refused by the operation in the validation envelope — which names the
/// member path the value sat at (the LIST, by the position of its set, counted from one) and the
/// WHOLE set of requirements that shape declares, and quotes nothing the caller sent.
///
/// The rows span both published length bounds and one past each, a name the published expression
/// refuses, the position of the offending set in the list, and the names the member admits.
#[tokio::test]
async fn an_attribute_name_outside_its_requirements_is_the_validation_envelope() {
    let connect = Connect::new();
    let maximum = usize::try_from(DATA_TABLE_NAME_MAX_LENGTH).expect("a positive maximum");
    let name = |count: usize| "a".repeat(count);

    // (case, the evaluation sets' attribute names, the set position the refusal names)
    type Row = (&'static str, Vec<Vec<String>>, Option<usize>);
    let rows: Vec<Row> = vec![
        (
            "names the member admits, at both ends of the bound",
            vec![vec![name(1), name(maximum), "price per unit".to_string()]],
            None,
        ),
        (
            "a name carrying the punctuation the expression publishes",
            vec![vec!["a-b_c.d:e=f@g'h|i".to_string()]],
            None,
        ),
        (
            "a name one past the maximum, in the only set",
            vec![vec![name(maximum + 1)]],
            Some(1),
        ),
        (
            "a name far past the maximum",
            vec![vec![name(maximum * 8)]],
            Some(1),
        ),
        (
            "an empty name, which the minimum rules out",
            vec![vec![String::new()]],
            Some(1),
        ),
        (
            "a name carrying punctuation the expression does not publish",
            vec![vec!["price!".to_string()]],
            Some(1),
        ),
        (
            "a name past the maximum in the second of two sets",
            vec![vec![name(4)], vec![name(4), name(maximum + 1)]],
            Some(2),
        ),
    ];

    for (case, sets, position) in rows {
        let answer = connect.evaluate_values(&sets).await;
        let Some(position) = position else {
            assert_eq!(
                answer.status, 404,
                "case {case:?}: names the member admits reach the lookup, got {} {}",
                answer.status, answer.body
            );
            continue;
        };
        let expected = format!(
            "1 validation error detected: Value at 'values.{position}.member.attributeNames' \
             failed to satisfy constraint: {}",
            attribute_name_requirement()
        );
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (400, INVALID_REQUEST_SHAPE),
            "case {case:?}: expected HTTP 400 {INVALID_REQUEST_SHAPE}, got {} {}",
            answer.status,
            answer.body
        );
        let actual = sentence_of(&answer.body);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
        for needle in ["aaaa", "price!"] {
            assert!(
                !actual.contains(needle),
                "case {case:?}: the envelope quotes nothing the caller sent, got {actual:?}"
            );
        }
    }
}
