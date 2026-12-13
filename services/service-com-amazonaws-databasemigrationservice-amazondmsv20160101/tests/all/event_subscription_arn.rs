// SPDX-License-Identifier: CC0-1.0

//! The ARN an event notification subscription reports for itself, and the sentence DMS
//! refuses a second subscription under a name the account already holds with.
//!
//! The rule under test: a DMS resource reports its own ARN on every answer that carries the
//! resource, composed from the Region the request was signed for, the account the emulator
//! serves and the resource's own handle — for an event subscription,
//! `arn:aws:dms:<region>:<account>:es:<subscription-name>`, with the name as the request
//! carried it, since `SubscriptionName` is the only handle a create, a modify, a delete and a
//! narrowed describe address one by. It is derived from the record rather than minted per
//! call, so the create's answer, a describe of the same subscription, a modify of it and the
//! delete that takes it off the account all carry the one value — and that value is the handle
//! the `event-subscription-arn` filter resolves the subscription by.
//!
//! The ARN's fixed parts — the `arn:aws:dms` prefix and the `es` resource type — are what the
//! recorded `CreateEventSubscription`, `DescribeEventSubscriptions`, `ModifyEventSubscription`
//! and `DeleteEventSubscription` responses carry; its variable parts are the segments of the
//! general ARN layout
//! `arn:<partition>:<service>:<region>:<account-id>:<resource-type>:<resource-id>`. The member
//! itself is absent from the model snapshot and is declared from this crate's overlay model
//! (`smithy-model/local-additions.json`, see `smithy-model/LOCAL-ADDITIONS.md`).
//!
//! The second rule: a `SubscriptionName` another subscription of the account already holds is
//! refused with one FIXED sentence — no name, ARN or count of its own — while the ARN of the
//! subscription that holds the name is reported by the fault's own `ResourceArn` member, which
//! is the same handle the first rule is about.
//!
//! The rows span what the rules generalise over: the case, alphabet and length of the
//! subscription's name (the longest the member doc allows included), what the subscription
//! subscribes to, the Region the create is signed for, and which operation the ARN is read
//! off.

use serde_json::{json, Value};
use service_com_amazonaws_databasemigrationservice_amazondmsv20160101::state::SUBSCRIPTION_NAME_MAX_LEN;

use crate::migration_task_slice::{error_code, text, Emulator, ACCOUNT, REGION};

/// The sentence DMS answers a `SubscriptionName` another subscription of the account already
/// holds: recorded behaviour, all fixed text with no variable part at all.
const SUBSCRIPTION_ALREADY_EXISTS: &str = "Subscription already exists";

/// The ARN the subscription named `name` must report when its create was signed for `region`:
/// the layout above, over the `dms` service segment, the [`ACCOUNT`] every ARN this emulator
/// mints carries, the `es` resource type and the subscription's name.
///
/// Built here from the request's own inputs rather than taken from the service, so the
/// assertion is independent of how the handler composes the value.
fn expected_arn(region: &str, name: &str) -> String {
    format!("arn:aws:dms:{region}:{ACCOUNT}:es:{name}")
}

/// An Amazon SNS topic ARN in `region`, which is what a subscription's delivery target has to
/// be written as.
fn topic_arn(region: &str, topic: &str) -> String {
    format!("arn:aws:sns:{region}:{ACCOUNT}:{topic}")
}

/// The ARN the subscription named `name` reports in a `DescribeEventSubscriptions` answer, or
/// a marker naming its absence.
fn described_arn(described: &Value, name: &str) -> String {
    described
        .pointer("/EventSubscriptionsList")
        .and_then(Value::as_array)
        .and_then(|subscriptions| {
            subscriptions
                .iter()
                .find(|subscription| text(subscription, "/CustSubscriptionId") == name)
        })
        .map(|subscription| text(subscription, "/EventSubscriptionArn"))
        .unwrap_or_else(|| "<no such subscription>".to_string())
}

/// One subscription the rule is asserted over: what this row varies, the name it is created
/// under, and what it subscribes to beside the required pair.
struct Row {
    case: &'static str,
    name: String,
    asks: Value,
}

/// Every row: the name's alphabet, case and length — up to the longest the member doc allows
/// ("This name must be less than 255 characters",
/// `CreateEventSubscription$SubscriptionName`) — beside what the subscription subscribes to,
/// which the ARN names nothing of.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a plain name, nothing beyond the required pair",
            name: "es-arn-plain".to_string(),
            asks: json!({}),
        },
        Row {
            case: "upper case throughout, one source type",
            name: "ES-ARN-UPPER".to_string(),
            asks: json!({ "SourceType": "replication-instance" }),
        },
        Row {
            case: "mixed case, periods and underscores, with categories",
            name: "Es.Arn_Mixed-1".to_string(),
            asks: json!({
                "SourceType": "replication-task",
                "EventCategories": ["state change", "failure"],
            }),
        },
        Row {
            case: "digits only, with source ids",
            name: "20260101".to_string(),
            asks: json!({ "SourceIds": ["task-one", "task-two"] }),
        },
        Row {
            case: "a single character, not activated",
            name: "e".to_string(),
            asks: json!({ "Enabled": false }),
        },
        Row {
            case: "the longest name the member doc allows",
            name: "e".repeat(SUBSCRIPTION_NAME_MAX_LEN),
            asks: json!({}),
        },
    ]
}

/// The create body for `row`, signed-for Region `region`.
fn create_body(row: &Row, region: &str) -> Value {
    let mut body = json!({
        "SubscriptionName": row.name,
        "SnsTopicArn": topic_arn(region, "es-arn-topic"),
    });
    for (member, value) in row.asks.as_object().into_iter().flatten() {
        body[member.clone()] = value.clone();
    }
    body
}

#[tokio::test]
async fn a_subscription_reports_its_own_es_arn_on_every_answer_that_carries_it() {
    for row in rows() {
        // One account per row, so a row reads the subscription it created and nothing a
        // previous row left behind.
        let emulator = Emulator::new();
        let case = row.case;
        let name = row.name.clone();
        let expected = expected_arn(REGION, &name);

        let created = emulator
            .ok(case, "CreateEventSubscription", &create_body(&row, REGION))
            .await;
        assert_eq!(
            text(&created, "/EventSubscription/EventSubscriptionArn"),
            expected,
            "case {case:?}: expected the create to answer the subscription's own ARN, got \
             {created}"
        );

        // The ROUND TRIP: the same subscription read back through the describe reports the
        // same ARN, because both read it off the one record.
        let described = emulator
            .ok(
                case,
                "DescribeEventSubscriptions",
                &json!({ "SubscriptionName": name }),
            )
            .await;
        assert_eq!(
            described_arn(&described, &name),
            expected,
            "case {case:?}: expected the describe to report the ARN the create answered, got \
             {described}"
        );

        // The ARN the answers carry is the HANDLE the subscription is addressable by: the
        // filter named after it selects the subscription the ARN was read off.
        let filtered = emulator
            .ok(
                case,
                "DescribeEventSubscriptions",
                &json!({
                    "Filters": [{
                        "Name": "event-subscription-arn",
                        "Values": [expected.clone()],
                    }],
                }),
            )
            .await;
        assert_eq!(
            described_arn(&filtered, &name),
            expected,
            "case {case:?}: expected the reported ARN to select the subscription it names, got \
             {filtered}"
        );

        // A modify answers the record it changed, so it states the same ARN: the ARN names the
        // subscription, not what it subscribes to.
        let modified = emulator
            .ok(
                case,
                "ModifyEventSubscription",
                &json!({
                    "SubscriptionName": name,
                    "SnsTopicArn": topic_arn(REGION, "es-arn-elsewhere"),
                }),
            )
            .await;
        assert_eq!(
            text(&modified, "/EventSubscription/EventSubscriptionArn"),
            expected,
            "case {case:?}: expected the modify to report the subscription's own ARN, got \
             {modified}"
        );

        // The delete's answer is the record it took off the account, in its `deleting` status,
        // and it carries that record's ARN too.
        let deleted = emulator
            .ok(
                case,
                "DeleteEventSubscription",
                &json!({ "SubscriptionName": name }),
            )
            .await;
        assert_eq!(
            text(&deleted, "/EventSubscription/EventSubscriptionArn"),
            expected,
            "case {case:?}: expected the delete to report the subscription's own ARN, got \
             {deleted}"
        );

        // Derived from the record, not minted per call: the name taken again reports the same
        // ARN.
        let again = emulator
            .ok(case, "CreateEventSubscription", &create_body(&row, REGION))
            .await;
        assert_eq!(
            text(&again, "/EventSubscription/EventSubscriptionArn"),
            expected,
            "case {case:?}: expected a re-created subscription to report the same ARN, got \
             {again}"
        );
    }
}

#[tokio::test]
async fn the_arn_carries_the_region_the_create_was_signed_for() {
    let emulator = Emulator::new();

    // Regions of the commercial partition, spanning three of its geographies. The Region comes
    // from the request's SigV4 credential scope, and a subscription belongs to the Region it
    // was created in, so each row is read back in the Region it was created in.
    for region in ["us-east-1", "us-west-2", "eu-central-1", "ap-southeast-2"] {
        let case = region;
        let name = format!("es-arn-{region}");
        let expected = expected_arn(region, &name);
        let row = Row {
            case,
            name: name.clone(),
            asks: json!({}),
        };

        let created = emulator
            .ok_in_region(
                case,
                region,
                "CreateEventSubscription",
                &create_body(&row, region),
            )
            .await;
        assert_eq!(
            text(&created, "/EventSubscription/EventSubscriptionArn"),
            expected,
            "case {case:?}: expected the ARN to carry the Region the create was signed for, \
             got {created}"
        );

        let described = emulator
            .ok_in_region(
                case,
                region,
                "DescribeEventSubscriptions",
                &json!({ "SubscriptionName": name }),
            )
            .await;
        assert_eq!(
            described_arn(&described, &name),
            expected,
            "case {case:?}: expected the describe to report the ARN the create answered, got \
             {described}"
        );
    }
}

#[tokio::test]
async fn a_name_the_account_already_holds_is_refused_with_one_fixed_sentence() {
    // The rows span the name the collision is about and what the subscription that holds it
    // subscribes to: the sentence states none of it, and the ARN the fault reports is the
    // holder's own.
    for row in rows() {
        let emulator = Emulator::new();
        let case = row.case;
        let name = row.name.clone();
        let holder_arn = expected_arn(REGION, &name);
        emulator
            .ok(case, "CreateEventSubscription", &create_body(&row, REGION))
            .await;

        // A second create under the same name, asking for something else entirely: what is
        // refused is the NAME, so the rest of the request changes nothing about the refusal.
        let (status, response) = emulator
            .call(
                "CreateEventSubscription",
                &json!({
                    "SubscriptionName": name,
                    "SnsTopicArn": topic_arn(REGION, "es-arn-second"),
                    "SourceType": "replication-instance",
                }),
            )
            .await;
        assert_eq!(
            (
                status,
                error_code(&response),
                text(&response, "/message"),
                text(&response, "/resourceArn"),
            ),
            (
                400,
                "ResourceAlreadyExistsFault".to_string(),
                SUBSCRIPTION_ALREADY_EXISTS.to_string(),
                holder_arn.clone(),
            ),
            "case {case:?}: expected the second create to be refused with DMS's own sentence, \
             got {status} {response}"
        );

        // The refusal changed nothing: the subscription that holds the name still reports its
        // own topic and its own ARN.
        let described = emulator
            .ok(
                case,
                "DescribeEventSubscriptions",
                &json!({ "SubscriptionName": name }),
            )
            .await;
        assert_eq!(
            (
                described_arn(&described, &name),
                text(
                    described
                        .pointer("/EventSubscriptionsList/0")
                        .unwrap_or(&Value::Null),
                    "/SnsTopicArn"
                ),
            ),
            (holder_arn, topic_arn(REGION, "es-arn-topic")),
            "case {case:?}: expected the held subscription to be unchanged by the refusal, got \
             {described}"
        );
    }
}
