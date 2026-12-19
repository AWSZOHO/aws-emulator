// SPDX-License-Identifier: CC0-1.0

//! How this service answers an `Arn` outside the form its model requires of one.
//!
//! The RULE: `Arn` targets `NotificationRuleArn`, whose `@pattern`
//! (`^arn:aws[^:\s]*:codestar-notifications:[^:\s]+:\d{12}:notificationrule\/(.*\S)?$`) is a
//! MODELLED constraint, so the framework's boundary constraint walk judges it before any
//! handler runs and a value outside it is refused HTTP 400 `ValidationException` in this
//! service's one wording for a constraint refusal — the same answer, from the same layer,
//! every other constrained member of this service gets. A handler therefore judges only
//! what the model cannot state, and answers only the errors its own model declares; the
//! answer a WELL-FORMED ARN naming no rule gets is each operation's own absence answer.
//!
//! Each suite asserts that rule over a TABLE: the rows differ in WHICH field of the ARN
//! form the value breaks (the resource type, the service namespace, the partition, the
//! region, the account, the resource prefix, trailing whitespace inside the id, no ARN at
//! all) crossed with every operation that carries the member, rather than pinning the one
//! malformed value an issue happened to quote.
//!
//! "Every operation that carries the member" includes the one that carries it somewhere
//! other than the JSON body: `UntagResource` binds `Arn` to `@httpLabel` and `TagKeys` to
//! `@httpQuery` (`POST /untagResource/{Arn}`), so the value under test travels in the
//! request URI and its refusal travels a different plumbing path from the body-carried
//! rows — the binding changes where the value is read from, never which layer judges it.
//! Each row therefore builds a request LINE as well as a body.
//!
//! The harness (`Emulator`, `error_code`, `message`, `string`, …) is the one
//! `notification_rule_lifecycle` already builds: one shared engine behind the same
//! `MultiServiceRouter` dispatch the emulator serves production requests with; the
//! `UntagResource` request line is the one `list_tags_for_resource` already builds.
//!
//! The last suite asserts the other side of that one rule: because a value outside the ARN
//! form is refused at the boundary, a rule is only ever MINTED under an ARN inside it —
//! whatever region the creating request's credential scope names.

use serde_json::{json, Value};
use service_com_amazonaws_codestarnotifications_codestarnotifications_20191015 as codestar;

use crate::list_tags_for_resource::untag_path;
use crate::notification_rule_lifecycle::{error_code, message, string, Emulator};
use crate::tag_resource::{over_tag_limit_message, reserved_message};

/// The region every call in this suite is signed for.
const REGION: &str = "us-east-1";

/// A target address used wherever an operation needs one.
const TARGET: &str = "arn:aws:sns:us-east-1:123456789012:authz-topic";

/// A well-formed `CreateNotificationRule` body.
fn create_body(name: &str) -> Value {
    json!({
        "Name": name,
        "Resource": "arn:aws:codecommit:us-east-1:123456789012:MyRepo",
        "DetailType": "BASIC",
        "EventTypeIds": ["codecommit-repository-comments-on-commits"],
        "Targets": [{ "TargetType": "SNS", "TargetAddress": TARGET }],
    })
}

/// The expression `NotificationRuleArn` carries, as the model spells it
/// (`smithy_query(query="shape",shape="NotificationRuleArn")`): the one every `Arn` member
/// of this service targets, and the one a boundary clause advertises for it.
const RULE_ARN_PATTERN: &str =
    r"^arn:aws[^:\s]*:codestar-notifications:[^:\s]+:\d{12}:notificationrule\/(.*\S)?$";

/// The whole 400 text a value outside that expression earns: this service's envelope over
/// the one clause, which names the member path, quotes the submitted value (the model does
/// not mark `NotificationRuleArn` `@sensitive`) and advertises the expression.
fn pattern_refusal(arn: &str) -> String {
    format!(
        "1 validation error detected: Value '{arn}' at 'arn' failed to satisfy constraint: \
         Member must satisfy regular expression pattern: {RULE_ARN_PATTERN}"
    )
}

/// Every operation of this service that names a notification rule by ARN — the whole set
/// whose input carries `NotificationRuleArn`, which is the set the boundary walk judges the
/// member for — each sent with a request that is otherwise well formed, so the ARN is the
/// only thing under test.
const RULE_ARN_OPERATIONS: &[(&str, &str)] = &[
    ("DescribeNotificationRule", "/describeNotificationRule"),
    ("DeleteNotificationRule", "/deleteNotificationRule"),
    ("UpdateNotificationRule", "/updateNotificationRule"),
    ("Subscribe", "/subscribe"),
    ("Unsubscribe", "/unsubscribe"),
    ("TagResource", "/tagResource"),
    ("ListTagsForResource", "/listTagsForResource"),
    ("UntagResource", "/untagResource"),
];

/// The request each of those operations sends for `arn`: the request LINE (the URI path,
/// with whatever the operation binds into it) and the JSON body.
fn request_for(path: &str, arn: &str) -> (String, Value) {
    match path {
        "/updateNotificationRule" => (
            path.to_string(),
            json!({ "Arn": arn, "Status": "DISABLED" }),
        ),
        "/subscribe" => (
            path.to_string(),
            json!({
                "Arn": arn,
                "Target": { "TargetType": "SNS", "TargetAddress": TARGET },
            }),
        ),
        "/unsubscribe" => (
            path.to_string(),
            json!({ "Arn": arn, "TargetAddress": TARGET }),
        ),
        "/tagResource" => (
            path.to_string(),
            json!({ "Arn": arn, "Tags": { "team": "dev" } }),
        ),
        // The one operation that carries neither member in the body: the ARN is a path
        // segment and the keys are the query string, so the whole request is its line.
        "/untagResource" => (untag_path(arn, &["team"]), json!({})),
        _ => (path.to_string(), json!({ "Arn": arn })),
    }
}

/// The malformed forms, each breaking ONE field of the ARN form. `id` is the rule id of a
/// rule that really exists, so nothing in a row depends on the resource being absent.
fn malformed_forms(id: &str) -> Vec<(String, String)> {
    vec![
        (
            "the resource-type segment is not notificationrule".to_string(),
            format!("arn:aws:codestar-notifications:{REGION}:000000000000:wrongsegment/{id}"),
        ),
        (
            "another service's namespace".to_string(),
            format!("arn:aws:codepipeline:{REGION}:000000000000:notificationrule/{id}"),
        ),
        (
            "a partition that is not an aws one".to_string(),
            format!("arn:notaws:codestar-notifications:{REGION}:000000000000:notificationrule/{id}"),
        ),
        (
            "an empty region".to_string(),
            format!("arn:aws:codestar-notifications::000000000000:notificationrule/{id}"),
        ),
        (
            "an account that is not twelve digits".to_string(),
            format!("arn:aws:codestar-notifications:{REGION}:12345:notificationrule/{id}"),
        ),
        (
            "an account that is not digits at all".to_string(),
            format!("arn:aws:codestar-notifications:{REGION}:00000000000a:notificationrule/{id}"),
        ),
        (
            "no resource prefix at all".to_string(),
            format!("arn:aws:codestar-notifications:{REGION}:000000000000:{id}"),
        ),
        (
            "an id that ends on whitespace".to_string(),
            format!("arn:aws:codestar-notifications:{REGION}:000000000000:notificationrule/{id} "),
        ),
        (
            "not an ARN at all".to_string(),
            "not-an-arn".to_string(),
        ),
        (
            "too few ARN fields".to_string(),
            "arn:aws:codestar-notifications:notificationrule/x".to_string(),
        ),
    ]
}

/// Values the modelled expression ADMITS, each one a field of the form spelled in a way a
/// field-by-field reading of the ARN is apt to get wrong. Every row is read off
/// `NotificationRuleArn`'s `@pattern`
/// (`smithy_query(query="shape",shape="NotificationRuleArn")`):
/// `^arn:aws[^:\s]*:codestar-notifications:[^:\s]+:\d{12}:notificationrule\/(.*\S)?$`.
fn admitted_forms() -> Vec<(String, String)> {
    vec![
        (
            // `aws[^:\s]*`: the partition is any run of non-space, non-colon characters
            // after `aws`.
            "another partition".to_string(),
            "arn:aws-cn:codestar-notifications:cn-north-1:000000000000:notificationrule/admitted"
                .to_string(),
        ),
        (
            // `[^:\s]+`: the region field is any such run, whatever a region is named.
            "a region no partition publishes".to_string(),
            "arn:aws:codestar-notifications:x:000000000000:notificationrule/admitted".to_string(),
        ),
        (
            // `(.*\S)?`: the id may be empty, so the resource segment may end at the slash.
            "an empty rule id".to_string(),
            "arn:aws:codestar-notifications:us-east-1:000000000000:notificationrule/".to_string(),
        ),
        (
            // `.*\S`: whitespace inside the id is admitted as long as the id ends on a
            // character that is not whitespace.
            "an id holding a space".to_string(),
            "arn:aws:codestar-notifications:us-east-1:000000000000:notificationrule/two words"
                .to_string(),
        ),
        (
            // `.` matches the ARN field separator too, so the id may carry colons.
            "an id holding the ARN field separator".to_string(),
            "arn:aws:codestar-notifications:us-east-1:000000000000:notificationrule/a:b:c"
                .to_string(),
        ),
        (
            // Nothing bounds the id's length in the expression.
            "a long id".to_string(),
            format!(
                "arn:aws:codestar-notifications:us-east-1:000000000000:notificationrule/{}",
                "i".repeat(300)
            ),
        ),
    ]
}

/// RULE: the boundary judges the `Arn` by the MODEL's expression, so a value the
/// expression admits reaches the handler and is answered by it — the operation's own
/// absence answer for a rule nothing created, never a constraint refusal.
///
/// The rows are the admitted forms above (the partition suffix, the region field, an empty
/// id, whitespace and the field separator inside an id, an unbounded length) crossed with a
/// body-carried reporting path, the `@httpLabel`-carried path, and the idempotent delete,
/// so neither where the value travels nor which operation reads it can key the answer.
#[tokio::test]
async fn an_arn_the_modelled_expression_admits_reaches_the_handler() {
    let emulator = Emulator::new();

    for (form, value) in admitted_forms() {
        // The two paths that report an absent rule, one taking the ARN in the body and one
        // in the request URI.
        for (operation, line, body) in [
            (
                "DescribeNotificationRule",
                "/describeNotificationRule".to_string(),
                json!({ "Arn": value }),
            ),
            (
                "UntagResource",
                untag_path(&value, &["team"]),
                json!({}),
            ),
        ] {
            let case = format!("{operation} with {form}");
            let (status, answered) = emulator.post(&line, &body).await;
            assert_eq!(
                status, 404,
                "case {case:?}: expected the handler's absence answer (404), got {status} \
                 with {answered}"
            );
            assert_eq!(
                error_code(&answered),
                "ResourceNotFoundException",
                "case {case:?}: got {answered}"
            );
            assert_ne!(
                message(&answered),
                pattern_refusal(&value),
                "case {case:?}: an admitted value must not be refused at the boundary, got \
                 {answered}"
            );
        }

        // And the idempotent delete, which has no absence answer: it serves the ARN it was
        // given, which is only possible once the value has reached the handler.
        let case = format!("DeleteNotificationRule with {form}");
        let (status, deleted) = emulator
            .post("/deleteNotificationRule", &json!({ "Arn": value }))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the idempotent delete to be served, got {status} with \
             {deleted}"
        );
        assert_eq!(
            string(&deleted, "Arn"),
            value,
            "case {case:?}: the delete answers for the ARN it was given, got {deleted}"
        );
    }
}

/// RULE: a value outside the modelled notification-rule ARN form is refused at the
/// BOUNDARY — HTTP 400 `ValidationException` naming the member, quoting the submitted
/// value and advertising the expression — by every operation that names a rule by ARN, for
/// every field of the form the value breaks.
#[tokio::test]
async fn an_arn_outside_the_modelled_form_is_refused_at_the_boundary() {
    let emulator = Emulator::new();

    // A rule that really exists, so a refusal cannot be mistaken for absence.
    let created = emulator
        .ok("seed", "/createNotificationRule", &create_body("authz-seed"))
        .await;
    let arn = string(&created, "Arn");
    let id = arn
        .rsplit_once('/')
        .map(|(_, id)| id.to_string())
        .expect("a rule ARN carries its id");

    for (form, value) in malformed_forms(&id) {
        for (operation, path) in RULE_ARN_OPERATIONS {
            let case = format!("{operation} with {form}");
            let (line, request) = request_for(path, &value);
            let (status, body) = emulator.post(&line, &request).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400, got {status} with {body}"
            );
            assert_eq!(
                error_code(&body),
                "ValidationException",
                "case {case:?}: got {body}"
            );
            let stated = message(&body);
            let expected = pattern_refusal(&value);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    // Nothing above touched the rule that exists: it still describes, with the one target
    // it was created with.
    let described = emulator
        .ok("seed", "/describeNotificationRule", &json!({ "Arn": arn }))
        .await;
    assert_eq!(
        string(&described, "Name"),
        "authz-seed",
        "a refused call must not have changed the rule, got {described}"
    );
    assert_eq!(
        described
            .get("Targets")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or_default(),
        1,
        "a refused call must not have changed the rule's targets, got {described}"
    );
    assert_eq!(
        string(&described, "Status"),
        "ENABLED",
        "a refused update must not have changed the status, got {described}"
    );
    assert!(
        described
            .get("Tags")
            .and_then(Value::as_object)
            .is_some_and(serde_json::Map::is_empty),
        "a refused tagging must not have tagged the rule, got {described}"
    );
}

/// RULE: a WELL-FORMED rule ARN that names no rule is a different answer — each
/// operation's own, and never the boundary refusal above. This is what the three-way
/// distinction (refused at the boundary / absent / served) rests on.
///
/// The rows differ in the form of the rule id the ARN carries, so the answer cannot be
/// keyed to one value.
#[tokio::test]
async fn a_well_formed_arn_no_rule_holds_is_not_answered_as_a_constraint_refusal() {
    let emulator = Emulator::new();

    // (operation, path, expected status, expected code)
    let expectations: &[(&str, &str, u16, &str)] = &[
        (
            "DescribeNotificationRule",
            "/describeNotificationRule",
            404,
            "ResourceNotFoundException",
        ),
        (
            "UpdateNotificationRule",
            "/updateNotificationRule",
            404,
            "ResourceNotFoundException",
        ),
        ("Subscribe", "/subscribe", 404, "ResourceNotFoundException"),
        ("TagResource", "/tagResource", 404, "ResourceNotFoundException"),
        (
            "ListTagsForResource",
            "/listTagsForResource",
            404,
            "ResourceNotFoundException",
        ),
        // The ARN travels in the URI here, so this row is also what shows the absence
        // answer of the label-carried path is the operation's own and not a refusal.
        (
            "UntagResource",
            "/untagResource",
            404,
            "ResourceNotFoundException",
        ),
        // Models no not-found error, so it states the absence in the one client error it
        // does model.
        ("Unsubscribe", "/unsubscribe", 400, "ValidationException"),
    ];

    for id in [
        "11111111-1111-4111-8111-111111111111",
        "r1",
        "a-notification-rule-id-of-some-length",
        "abcdef0123456789",
    ] {
        let arn =
            format!("arn:aws:codestar-notifications:{REGION}:000000000000:notificationrule/{id}");
        for (operation, path, expected_status, expected_code) in expectations {
            let case = format!("{operation} on an absent {id}");
            let (line, request) = request_for(path, &arn);
            let (status, body) = emulator.post(&line, &request).await;
            assert_eq!(
                status, *expected_status,
                "case {case:?}: expected {expected_status}, got {status} with {body}"
            );
            assert_eq!(
                error_code(&body),
                *expected_code,
                "case {case:?}: got {body}"
            );
            assert_ne!(
                message(&body),
                pattern_refusal(&arn),
                "case {case:?}: an absent rule is not reported as a constraint refusal, got \
                 {body}"
            );
        }

        // The idempotent delete answers for the ARN it was given, absent or not.
        let deleted = emulator
            .ok(
                "absent delete",
                "/deleteNotificationRule",
                &json!({ "Arn": arn }),
            )
            .await;
        assert_eq!(
            string(&deleted, "Arn"),
            arn,
            "case {id:?}: a delete of a well-formed absent ARN stays idempotent, got {deleted}"
        );
    }
}

/// RULE: the judgement is the ARN FORM's, not the region's — an ARN of this service's own
/// modelled form for ANOTHER region passes the boundary (nothing in the expression names a
/// region) and is then reported absent by the endpoint that does not hold it.
#[tokio::test]
async fn a_rule_arn_from_another_region_is_absent_rather_than_refused() {
    let emulator = Emulator::new();

    for (case, home, other) in [
        ("created in us-east-1", "us-east-1", "eu-west-1"),
        ("created in ap-south-1", "ap-south-1", "us-west-2"),
    ] {
        let (status, created) = emulator
            .post_in(
                home,
                "/createNotificationRule",
                // The name carries the region: a rule name is taken for the whole
                // account, so the next row cannot re-use this one's.
                &create_body(&format!("cross-region-{home}")),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the create must succeed, got {status} with {created}"
        );
        let arn = string(&created, "Arn");

        let (status, body) = emulator
            .post_in(other, "/describeNotificationRule", &json!({ "Arn": arn }))
            .await;
        assert_eq!(
            status, 404,
            "case {case:?}: another region reports it absent, not refused, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {case:?}: got {body}"
        );
    }
}

/// RULE: the boundary walk runs FIRST — before an operation tests anything else the
/// request carries — so a value outside the modelled rule-ARN form is refused 400
/// `ValidationException` even when the rest of the request would itself be refused by the
/// handler.
///
/// The rows are the two paths that take tag keys from a caller (one carrying them in the
/// body, one in the query string beside a `@httpLabel` ARN) crossed with the conditions
/// those keys would otherwise be refused for — the reserved key prefix and the per-rule
/// tag count bound, taken from the constant rather than a literal — so neither the path
/// the keys travel nor the refusal they would earn can displace the constraint refusal.
#[tokio::test]
async fn the_boundary_walk_precedes_every_test_a_handler_applies() {
    let emulator = Emulator::new();
    let max = codestar::state::MAX_TAGS_PER_RULE;

    // A rule that really exists, so each row's key set can first be shown to earn its own
    // refusal when the ARN is in form — without that, a constraint refusal for the
    // malformed ARN would say nothing about which layer judged the request first.
    let created = emulator
        .ok("seed", "/createNotificationRule", &create_body("authz-order"))
        .await;
    let seeded = string(&created, "Arn");

    let over_limit: Vec<String> = (0..=max).map(|index| format!("key-{index}")).collect();
    let over_limit: Vec<&str> = over_limit.iter().map(String::as_str).collect();

    // (case, the keys the request names, and the status, code and text those keys earn on
    // their own — the answer the boundary refusal must displace)
    let key_sets: &[(&str, &[&str], u16, &str, String)] = &[
        (
            "a reserved key",
            &["aws:reserved"],
            400,
            "ValidationException",
            reserved_message(&["aws:reserved"]),
        ),
        (
            "more keys than one rule holds",
            &over_limit,
            400,
            "LimitExceededException",
            over_tag_limit_message(),
        ),
    ];

    // The two paths that take tag keys from a caller: one carrying them in the body beside
    // the ARN, one carrying them in the query string beside a `@httpLabel` ARN.
    fn requests_for(arn: &str, keys: &[&str]) -> Vec<(&'static str, String, Value)> {
        vec![
            (
                "TagResource",
                "/tagResource".to_string(),
                json!({
                    "Arn": arn,
                    "Tags": keys
                        .iter()
                        .map(|key| ((*key).to_string(), json!("v")))
                        .collect::<serde_json::Map<String, Value>>(),
                }),
            ),
            ("UntagResource", untag_path(arn, keys), json!({})),
        ]
    }

    for (keys_case, keys, own_status, own_code, own_message) in key_sets {
        // First: in form, on a rule that exists, the key set earns its own refusal — so
        // the row's keys really are a condition that answers for itself.
        for (operation, line, request) in requests_for(&seeded, keys) {
            let case = format!("{operation} on a rule that exists with {keys_case}");
            let (status, body) = emulator.post(&line, &request).await;
            assert_eq!(
                status, *own_status,
                "case {case:?}: expected {own_status}, got {status} with {body}"
            );
            assert_eq!(error_code(&body), *own_code, "case {case:?}: got {body}");
            let stated = message(&body);
            assert_eq!(
                &stated, own_message,
                "case {case:?}: expected {own_message:?}, got {stated:?}"
            );
        }

        // Then: the same keys with an ARN outside the modelled form are answered by the
        // layer that judges the request first, for every field of the form the value
        // breaks — and the clause states the ARN, never the keys.
        for (form, value) in malformed_forms("11111111-1111-4111-8111-111111111111") {
            for (operation, line, request) in requests_for(&value, keys) {
                let case = format!("{operation} with {form} and {keys_case}");
                let (status, body) = emulator.post(&line, &request).await;
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected 400, got {status} with {body}"
                );
                assert_eq!(
                    error_code(&body),
                    "ValidationException",
                    "case {case:?}: got {body}"
                );
                let stated = message(&body);
                let expected = pattern_refusal(&value);
                assert_eq!(
                    stated, expected,
                    "case {case:?}: expected {expected:?}, got {stated:?}"
                );
            }
        }
    }

    // Nothing above tagged the rule that exists: every call was refused.
    let described = emulator
        .ok("seed", "/describeNotificationRule", &json!({ "Arn": seeded }))
        .await;
    assert!(
        described
            .get("Tags")
            .and_then(Value::as_object)
            .is_some_and(serde_json::Map::is_empty),
        "a refused tagging must not have tagged the rule, got {described}"
    );
}

/// A second target address, for the row that subscribes one.
const SECOND_TARGET: &str = "arn:aws:sns:us-east-1:123456789012:authz-topic-two";

/// Every operation of this service whose handler MUTATES a stored notification rule —
/// the whole set that has to resolve the rule region-scoped before it writes.
const WRITE_PATHS: &[&str] = &[
    "Subscribe",
    "UpdateNotificationRule",
    "TagResource",
    "UntagResource",
    "Unsubscribe",
];

/// A well-formed `CreateNotificationRule` body carrying one target and one tag, so every
/// write path below has something of the rule to change.
fn targeted_create_body(name: &str) -> Value {
    json!({
        "Name": name,
        "Resource": "arn:aws:codecommit:us-east-1:123456789012:MyRepo",
        "DetailType": "BASIC",
        "EventTypeIds": ["codecommit-repository-comments-on-commits"],
        "Targets": [{ "TargetType": "SNS", "TargetAddress": TARGET }],
        "Tags": { "team": "dev" },
    })
}

/// The request `operation` sends against `arn` — its request LINE and body — together
/// with the status, wire code and text of that operation's OWN absence answer, each taken
/// from the `state` module that states it rather than from a literal.
fn write_request(operation: &str, arn: &str) -> (String, Value, u16, &'static str, String) {
    let id = codestar::state::rule_id_of_arn(arn);
    match operation {
        "Subscribe" => (
            "/subscribe".to_string(),
            json!({
                "Arn": arn,
                "Target": { "TargetType": "SNS", "TargetAddress": SECOND_TARGET },
            }),
            404,
            "ResourceNotFoundException",
            // This path names the missing rule by the whole ARN it was given.
            codestar::state::no_rule_with_identifier(arn),
        ),
        "UpdateNotificationRule" => (
            "/updateNotificationRule".to_string(),
            json!({ "Arn": arn, "Status": "DISABLED" }),
            404,
            "ResourceNotFoundException",
            // This one names it by the id its ARN carries.
            codestar::state::no_rule_with_identifier(id),
        ),
        "TagResource" => (
            "/tagResource".to_string(),
            json!({ "Arn": arn, "Tags": { "env": "prod" } }),
            404,
            "ResourceNotFoundException",
            codestar::state::no_resource_with_arn(arn),
        ),
        "UntagResource" => (
            untag_path(arn, &["team"]),
            json!({}),
            404,
            "ResourceNotFoundException",
            codestar::state::no_resource_with_arn(arn),
        ),
        // Models no not-found error, so it states the same absence in the one client
        // error it does model.
        "Unsubscribe" => (
            "/unsubscribe".to_string(),
            json!({ "Arn": arn, "TargetAddress": TARGET }),
            400,
            "ValidationException",
            codestar::state::no_rule_with_identifier(id),
        ),
        other => panic!("no write request is defined for {other:?}"),
    }
}

/// Everything `region`'s endpoint reports about the rule at `arn`, as one value a case can
/// compare before and after a call.
async fn described_in(emulator: &Emulator, case: &str, region: &str, arn: &str) -> Value {
    let (status, described) = emulator
        .post_in(region, "/describeNotificationRule", &json!({ "Arn": arn }))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the region that holds the rule describes it, got {status} with {described}"
    );
    described
}

/// RULE: a handler that MUTATES a stored notification rule resolves it through the
/// region-scoped lookup — a rule is addressed through the endpoint of the region that
/// holds it — so every write path serves only that endpoint: another region answers that
/// operation's own absence answer and leaves the rule exactly as it was.
///
/// The rows are every write path of the service (the two that used to resolve the rule a
/// second time through the unscoped map among them) crossed with two (holding region,
/// asking region) pairs, so neither the answer nor the write can be keyed to one operation
/// or one region.
#[tokio::test]
async fn a_stored_rule_is_written_only_through_the_region_that_holds_it() {
    let emulator = Emulator::new();

    for (pair, home, other) in [
        (
            "held in us-east-1, asked in eu-west-1",
            "us-east-1",
            "eu-west-1",
        ),
        (
            "held in ap-south-1, asked in us-west-2",
            "ap-south-1",
            "us-west-2",
        ),
    ] {
        for operation in WRITE_PATHS {
            let case = format!("{operation}, {pair}");
            // One rule per row, created through the endpoint that is to hold it. The name
            // carries the row because a rule name is taken for the whole account.
            let (status, created) = emulator
                .post_in(
                    home,
                    "/createNotificationRule",
                    &targeted_create_body(&format!(
                        "regional-write-{home}-{}",
                        operation.to_lowercase()
                    )),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: the create must succeed, got {status} with {created}"
            );
            let arn = string(&created, "Arn");
            let before = described_in(&emulator, &case, home, &arn).await;

            // The endpoint that does not hold the rule answers this operation's own
            // absence answer — never a success, and never the refusal a malformed ARN gets.
            let (line, body, absent_status, absent_code, absent_message) =
                write_request(operation, &arn);
            let (status, refused) = emulator.post_in(other, &line, &body).await;
            assert_eq!(
                status, absent_status,
                "case {case:?}: expected {absent_status}, got {status} with {refused}"
            );
            assert_eq!(
                error_code(&refused),
                absent_code,
                "case {case:?}: got {refused}"
            );
            let stated = message(&refused);
            assert_eq!(
                stated, absent_message,
                "case {case:?}: expected {absent_message:?}, got {stated:?}"
            );

            // And it wrote nothing: the rule the other region holds is unchanged, down to
            // the instant it reports as the one it was most recently updated at.
            let untouched = described_in(&emulator, &case, home, &arn).await;
            assert_eq!(
                untouched, before,
                "case {case:?}: a refused write must change nothing, expected {before}, got {untouched}"
            );

            // The region that DOES hold the rule serves the very same request, and the
            // write it performs is what the next read reports.
            let (status, served) = emulator.post_in(home, &line, &body).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the holding region serves the write, got {status} with {served}"
            );
            let written = described_in(&emulator, &case, home, &arn).await;
            assert_ne!(
                written, before,
                "case {case:?}: the served write must have changed the rule, got {written}"
            );
        }
    }
}

/// The SigV4 credential scopes a create can arrive under, each beside the region the rule
/// it mints must land in: `None` is a request carrying no `Authorization` header at all, and
/// the rows differ in WHERE the character an ARN field cannot carry sits (inside the region,
/// at either end), WHICH character it is (a space, a tab, the ARN field separator), and
/// whether the scope names a region at all. A scope whose region an ARN can carry is served
/// in that region; every other row is served where a request with no scope is.
const CREDENTIAL_SCOPES: &[(&str, Option<&str>, &str)] = &[
    ("a well-formed region", Some("us-east-1"), "us-east-1"),
    (
        "another partition's region",
        Some("us-gov-west-1"),
        "us-gov-west-1",
    ),
    ("a region holding a space", Some("us east 1"), "us-east-1"),
    ("a region opening on a space", Some(" us-east-1"), "us-east-1"),
    ("a region ending on a space", Some("us-east-1 "), "us-east-1"),
    ("a region holding a tab", Some("us\teast-1"), "us-east-1"),
    (
        "a region holding the ARN field separator",
        Some("us:east:1"),
        "us-east-1",
    ),
    ("an empty region", Some(""), "us-east-1"),
    ("no credential scope at all", None, "us-east-1"),
];

/// The region field of a notification-rule ARN.
fn arn_region(arn: &str) -> &str {
    arn.split(':').nth(3).unwrap_or_default()
}

/// RULE: a notification rule is only ever minted under an ARN of the very modelled form
/// the boundary requires of an ARN a caller submits — so whatever region a request's
/// credential scope names, the rule it creates is reachable by every operation that
/// addresses a rule by ARN, and deleting it gives its name back to the account.
///
/// The rows are every form of credential scope a create can arrive under, including the
/// ones whose region no ARN field can carry: those are served in the region a scopeless
/// request is served in rather than minting an identifier the service would then refuse.
#[tokio::test]
async fn a_rule_is_minted_under_an_arn_this_service_addresses_whatever_region_is_signed_for() {
    let emulator = Emulator::new();

    for (index, (case, scope, expected_region)) in CREDENTIAL_SCOPES.iter().enumerate() {
        // A rule name is taken for the whole account, so each row brings its own.
        let name = format!("scoped-create-{index}");

        let (status, created) = emulator
            .post_scoped(*scope, "/createNotificationRule", &create_body(&name))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the create must succeed, got {status} with {created}"
        );
        let arn = string(&created, "Arn");

        // The minted ARN carries the region the request is served in, and the calls below
        // — a describe, an update and a delete that are all SERVED — are what show it
        // satisfies the expression the boundary judges a submitted ARN against.
        let expected_region = *expected_region;
        assert_eq!(
            arn_region(&arn),
            expected_region,
            "case {case:?}: expected the rule to be minted in {expected_region:?}, got {arn:?}"
        );

        // It reads back through the endpoint that minted it, and the region-keyed listing
        // names it.
        let (status, described) = emulator
            .post_scoped(*scope, "/describeNotificationRule", &json!({ "Arn": arn }))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the rule must describe, got {status} with {described}"
        );
        assert_eq!(
            string(&described, "Name"),
            name,
            "case {case:?}: expected the created rule, got {described}"
        );
        let (status, listed) = emulator
            .post_scoped(*scope, "/listNotificationRules", &json!({}))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the listing must be served, got {status} with {listed}"
        );
        assert!(
            listed
                .get("NotificationRules")
                .and_then(Value::as_array)
                .is_some_and(|rules| rules
                    .iter()
                    .any(|rule| string(rule, "Arn") == arn)),
            "case {case:?}: the region that holds the rule must list it, got {listed}"
        );

        // And it is writable and removable: a write path serves it, and the delete gives
        // the name back to the account, so the same name is free for a later create.
        let (status, updated) = emulator
            .post_scoped(
                *scope,
                "/updateNotificationRule",
                &json!({ "Arn": arn, "Status": "DISABLED" }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the update must be served, got {status} with {updated}"
        );
        let (status, deleted) = emulator
            .post_scoped(*scope, "/deleteNotificationRule", &json!({ "Arn": arn }))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the delete must be served, got {status} with {deleted}"
        );
        assert_eq!(
            string(&deleted, "Arn"),
            arn,
            "case {case:?}: the delete answers for the ARN it was given, got {deleted}"
        );

        let (status, recreated) = emulator
            .post("/createNotificationRule", &create_body(&name))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the deleted rule's name must be free again, got {status} with \
             {recreated}"
        );
        let (status, cleaned) = emulator
            .post(
                "/deleteNotificationRule",
                &json!({ "Arn": string(&recreated, "Arn") }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the replacement rule is removed again, got {status} with {cleaned}"
        );
    }
}
