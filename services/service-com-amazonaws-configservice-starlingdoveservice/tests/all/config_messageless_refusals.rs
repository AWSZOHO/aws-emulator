// SPDX-License-Identifier: CC0-1.0

//! Two Config refusals whose envelope carries the error CODE alone, on the wire.
//!
//! Both errors declare `message` as an OPTIONAL member
//! (`smithy_query(query="shape", shape="InvalidNextTokenException,InvalidTimeRangeException")`),
//! and for these two refusals Config populates no message at all — the member is absent
//! from the body, so a client reads no message rather than a sentence. The two rules
//! pinned here:
//!
//! 1. `DescribeRemediationExecutionStatus` refuses a `NextToken` it did not issue with
//!    HTTP 400 `InvalidNextTokenException` carrying its code alone, whatever the
//!    submitted value looks like and whether or not the rule the request names exists or
//!    has a remediation configuration — the token alone decides it, ahead of that
//!    lookup;
//! 2. every Config read that models `InvalidTimeRangeException` refuses a window whose
//!    earlier end is not chronologically before its later end with HTTP 400
//!    `InvalidTimeRangeException` carrying its code alone — here
//!    `GetResourceConfigHistory`, whatever resource key the request names and whether or
//!    not the inventory holds a configuration item for it, and
//!    `ListResourceEvaluations`, which models the same error.
//!
//! The controls are what each rule does NOT reach: the OTHER refusals of the same two
//! operations keep the sentences Config words them with (the remediation read's
//! `NoSuchRemediationConfigurationException` and the history read's
//! `ResourceNotDiscoveredException`), a sibling paged read's `InvalidNextTokenException`
//! keeps its own fixed sentence, and a request that asks for no page and a window whose
//! bounds are ordered (equal bounds included) are served.
//!
//! Every case drives the emulator the way a client does — an `awsJson1_1` `POST /`
//! through the same `MultiServiceRouter` the production router builds — reusing the
//! `Emulator` harness `config_setup_and_rule_loop` defines.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_configservice_starlingdoveservice::state::{
    encode_page_token, service_state, DiscoveredResourceEntry, INVALID_NEXT_TOKEN_MESSAGE,
};

use crate::config_setup_and_rule_loop::{
    managed_rule, recorder_request, with_recorder_and_channel, Emulator, ROLE_ARN,
};

/// The remediation read whose page-token refusal rule 1 is about.
const REMEDIATION_STATUS: &str = "DescribeRemediationExecutionStatus";

/// The history read whose time-window refusal rule 2 is about.
const HISTORY: &str = "GetResourceConfigHistory";

/// The remediation target a configuration names: an SSM automation document, the only
/// published `RemediationTargetType`
/// (`smithy_query(query="shape", shape="RemediationTargetType")`).
const TARGET_TYPE: &str = "SSM_DOCUMENT";
/// See [`TARGET_TYPE`].
const TARGET_ID: &str = "AWS-EnableS3BucketVersioning";

/// The `Parameters` key carrying the role a remediation runs as, which
/// `PutRemediationConfigurations` requires.
const AUTOMATION_ASSUME_ROLE: &str = "AutomationAssumeRole";

/// A role ARN a remediation hands to SSM; its value is only ever read back.
const AUTOMATION_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/config-remediation";

/// Resource types the history rows name. Entries of
/// `com.amazonaws.configservice#ResourceType`, from
/// `smithy_query(query="shape", shape="ResourceType")`, including types the issue's
/// recording did not use.
const S3_BUCKET: &str = "AWS::S3::Bucket";
/// See [`S3_BUCKET`].
const EC2_VOLUME: &str = "AWS::EC2::Volume";
/// See [`S3_BUCKET`].
const DYNAMODB_TABLE: &str = "AWS::DynamoDB::Table";

/// The resource whose two recorded states the history rows read.
const DISCOVERED_ID: &str = "vol-00000000000000009";

/// A resource key no recording pass ever captured anything for.
const UNDISCOVERED_ID: &str = "vol-00000000000000099";

/// A fixed instant in the past the window bounds are built around, so every bound is
/// before the call that reads them and no case depends on how fast the host runs.
const BASE_SECS: f64 = 1_700_000_000.0;

/// The status, the error code and the whole parsed body of the refusal `operation` must
/// answer `body` with — the body, because what these rules are about is a member being
/// ABSENT, which a helper that folds a missing message into an empty string cannot tell
/// apart from an empty one.
async fn refusal(emulator: &Emulator, operation: &str, body: &Value) -> (u16, String, Value) {
    let (status, parsed) = emulator.call(operation, body).await;
    let code = parsed
        .get("__type")
        .and_then(Value::as_str)
        .map(|wire| wire.rsplit('#').next().unwrap_or(wire).to_string())
        .unwrap_or_else(|| format!("<no __type in {parsed}>"));
    (status, code, parsed)
}

/// The message member of a refusal body, in either spelling the wire uses, or `None`
/// when the envelope carries none at all.
fn message_of(parsed: &Value) -> Option<&str> {
    ["message", "Message"]
        .iter()
        .find_map(|key| parsed.get(*key).and_then(Value::as_str))
}

/// An emulator holding the rule `rule`, with a remediation configuration attached — so
/// a request naming it gets past the `NoSuchRemediationConfigurationException`
/// precondition and the page token is the only thing left to refuse about.
async fn emulator_with_remediated_rule(rule: &str) -> Emulator {
    let emulator = Emulator::new();
    with_recorder_and_channel(&emulator).await;
    emulator.ok("PutConfigRule", &managed_rule(rule)).await;
    let answered = emulator
        .ok(
            "PutRemediationConfigurations",
            &json!({
                "RemediationConfigurations": [{
                    "ConfigRuleName": rule,
                    "TargetType": TARGET_TYPE,
                    "TargetId": TARGET_ID,
                    "Parameters": {
                        AUTOMATION_ASSUME_ROLE: {
                            "StaticValue": { "Values": [AUTOMATION_ROLE_ARN] },
                        },
                    },
                }],
            }),
        )
        .await;
    assert_eq!(
        answered["FailedBatches"].as_array().map(Vec::len),
        Some(0),
        "the remediation configuration of {rule:?} is stored, got {answered}"
    );
    emulator
}

#[tokio::test]
async fn an_unissued_remediation_page_token_is_refused_with_its_code_alone() {
    // Two emulators, so every token form is judged both against a rule this account
    // does not hold and against one that holds a remediation configuration: the token
    // decides the refusal ahead of that lookup either way.
    let remediated_rule = "remediated-rule";
    let holding = emulator_with_remediated_rule(remediated_rule).await;
    let empty = Emulator::new();

    // Rows differ along the FORM of the value sent as a page token — the token is
    // opaque, so what makes each of these no page is only that this report never issued
    // it: a hyphenated word, punctuation, a value carrying whitespace, an id-looking
    // value, and a value that IS of the opaque form this service encodes with but
    // carries no resource key for this read to resume at.
    let forged: [(&str, String); 5] = [
        ("a hyphenated word", "unissued-page-marker-0001".to_string()),
        ("punctuation", "%%%%".to_string()),
        ("a value carrying whitespace", "page two".to_string()),
        ("an id-looking value", "0123456789-abcdef".to_string()),
        (
            "this service's own codec over no resource key",
            encode_page_token("DescribeRemediationExecutionStatus", "resume-here"),
        ),
    ];

    for (case, token) in &forged {
        for (account, emulator, rule) in [
            ("a rule that was never created", &empty, "never-created-rule"),
            (
                "a rule holding a remediation configuration",
                &holding,
                remediated_rule,
            ),
        ] {
            let row = format!("{case} against {account}");
            let (status, code, parsed) = refusal(
                emulator,
                REMEDIATION_STATUS,
                &json!({ "ConfigRuleName": rule, "NextToken": token }),
            )
            .await;
            assert_eq!(
                (status, code.as_str()),
                (400, "InvalidNextTokenException"),
                "case {row:?}: expected HTTP 400 InvalidNextTokenException, got {status} \
                 {code} in {parsed}"
            );
            assert_eq!(
                message_of(&parsed),
                None,
                "case {row:?}: the refusal carries its code alone, got {parsed}"
            );
        }
    }

    // The controls. The OTHER refusal of this same operation keeps the sentence Config
    // words it with, so the rule is about the token envelope and not about every refusal
    // this read makes; a request that asks for no page at all is served for a rule that
    // has a remediation configuration; and a sibling paged read's refusal of a token it
    // did not issue keeps its own fixed sentence.
    let (status, code, parsed) = refusal(
        &empty,
        REMEDIATION_STATUS,
        &json!({ "ConfigRuleName": "never-created-rule" }),
    )
    .await;
    assert_eq!(
        (status, code.as_str()),
        (400, "NoSuchRemediationConfigurationException"),
        "case \"no token, and no remediation configuration\": expected HTTP 400 \
         NoSuchRemediationConfigurationException, got {status} {code} in {parsed}"
    );
    assert_eq!(
        message_of(&parsed),
        Some("There is no RemediationConfiguration setup for AWS Config rule never-created-rule."),
        "case \"no token, and no remediation configuration\": this refusal keeps its own \
         sentence, got {parsed}"
    );

    let served = holding
        .ok(
            REMEDIATION_STATUS,
            &json!({ "ConfigRuleName": remediated_rule }),
        )
        .await;
    assert!(
        served["RemediationExecutionStatuses"].is_array(),
        "case \"a first page, asking for no token\": expected a reported list, got {served}"
    );

    let (status, code, parsed) = refusal(
        &empty,
        "DescribeConfigRules",
        &json!({ "NextToken": "unissued-page-marker-0001" }),
    )
    .await;
    assert_eq!(
        (status, code.as_str()),
        (400, "InvalidNextTokenException"),
        "case \"a sibling paged read\": expected HTTP 400 InvalidNextTokenException, got \
         {status} {code} in {parsed}"
    );
    assert_eq!(
        message_of(&parsed),
        Some(INVALID_NEXT_TOKEN_MESSAGE),
        "case \"a sibling paged read\": that read keeps its own fixed sentence, got {parsed}"
    );
}

/// An emulator with a customer managed configuration recorder, holding two recorded
/// states of [`DISCOVERED_ID`] for each of `types` — the inventory a history read needs
/// before anything but the window can be what it refuses about.
async fn emulator_holding(types: &[&str]) -> Emulator {
    let emulator = Emulator::new();
    emulator
        .ok(
            "PutConfigurationRecorder",
            &recorder_request(json!({ "roleARN": ROLE_ARN })),
        )
        .await;
    let state = service_state(&*emulator.engine).expect("the test engine is the shared engine");
    let mut store = state.lock();
    for resource_type in types {
        // Two states, each with a different configuration document — which is what makes
        // the inventory keep the one it replaces as a state the resource LEFT — captured
        // a day and an hour before the window bounds the rows are built around.
        for (step, offset) in [(0, -86_400.0), (1, -82_800.0)] {
            let captured =
                SystemTime::UNIX_EPOCH + Duration::from_secs_f64(BASE_SECS + offset);
            store.record_discovered_resource(DiscoveredResourceEntry {
                resource_type: (*resource_type).to_string(),
                resource_id: DISCOVERED_ID.to_string(),
                resource_name: Some(DISCOVERED_ID.to_string()),
                schema_version_id: Some("1.0".to_string()),
                configuration: Some(json!({ "state": step }).to_string()),
                first_recorded_at: Some(captured),
                last_recorded_at: Some(captured),
                ..DiscoveredResourceEntry::default()
            });
        }
    }
    drop(store);
    emulator
}

#[tokio::test]
async fn a_reversed_history_window_is_refused_with_its_code_alone() {
    let emulator = emulator_holding(&[S3_BUCKET, EC2_VOLUME, DYNAMODB_TABLE]).await;

    // Rows differ along what the rule generalises over: how far the window is inverted
    // (by a second, by an hour, by days, by years, and with the later end at the Unix
    // epoch), the resource type the key names, and whether the inventory holds any
    // configuration item for that key at all.
    let inverted: [(&str, f64, f64); 5] = [
        ("inverted by one second", BASE_SECS + 1.0, BASE_SECS),
        ("inverted by an hour", BASE_SECS + 3_600.0, BASE_SECS),
        (
            "inverted by days",
            BASE_SECS,
            BASE_SECS - 3.0 * 86_400.0,
        ),
        ("a later end at the Unix epoch", BASE_SECS, 0.0),
        (
            "inverted by years",
            BASE_SECS,
            BASE_SECS - 5.0 * 31_536_000.0,
        ),
    ];

    for (case, earlier, later) in inverted {
        for resource_type in [S3_BUCKET, EC2_VOLUME, DYNAMODB_TABLE] {
            for (inventory, resource_id) in [
                ("a resource the inventory holds", DISCOVERED_ID),
                ("a resource never discovered", UNDISCOVERED_ID),
            ] {
                let row = format!("{case} for {resource_type} as {inventory}");
                let (status, code, parsed) = refusal(
                    &emulator,
                    HISTORY,
                    &json!({
                        "resourceType": resource_type,
                        "resourceId": resource_id,
                        "earlierTime": earlier,
                        "laterTime": later,
                    }),
                )
                .await;
                assert_eq!(
                    (status, code.as_str()),
                    (400, "InvalidTimeRangeException"),
                    "case {row:?}: expected HTTP 400 InvalidTimeRangeException, got {status} \
                     {code} in {parsed}"
                );
                assert_eq!(
                    message_of(&parsed),
                    None,
                    "case {row:?}: the refusal carries its code alone, got {parsed}"
                );
            }
        }
    }

    // The same rule on the other operation that models this error: an inverted
    // `Filters.TimeWindow` carries the code alone there too.
    let (status, code, parsed) = refusal(
        &emulator,
        "ListResourceEvaluations",
        &json!({
            "Filters": { "TimeWindow": { "StartTime": BASE_SECS, "EndTime": BASE_SECS - 1.0 } },
        }),
    )
    .await;
    assert_eq!(
        (status, code.as_str()),
        (400, "InvalidTimeRangeException"),
        "case \"an inverted window on the evaluation list\": expected HTTP 400 \
         InvalidTimeRangeException, got {status} {code} in {parsed}"
    );
    assert_eq!(
        message_of(&parsed),
        None,
        "case \"an inverted window on the evaluation list\": the refusal carries its code \
         alone, got {parsed}"
    );

    // The controls. The boundary the rule is stated at — equal bounds are a valid
    // (degenerate) window — and an ordered window are both served; and a key the
    // inventory holds nothing for, asked about over an ORDERED window, reaches the
    // refusal this read is otherwise about, which keeps the sentence Config words it
    // with.
    for (case, earlier, later) in [
        ("equal bounds", BASE_SECS, BASE_SECS),
        ("an ordered window", BASE_SECS - 2.0 * 86_400.0, BASE_SECS),
    ] {
        let served = emulator
            .ok(
                HISTORY,
                &json!({
                    "resourceType": S3_BUCKET,
                    "resourceId": DISCOVERED_ID,
                    "earlierTime": earlier,
                    "laterTime": later,
                }),
            )
            .await;
        assert!(
            served["configurationItems"].is_array(),
            "case {case:?}: an ordered window names an interval and is served, got {served}"
        );
    }

    let (status, code, parsed) = refusal(
        &emulator,
        HISTORY,
        &json!({
            "resourceType": S3_BUCKET,
            "resourceId": UNDISCOVERED_ID,
            "earlierTime": BASE_SECS - 2.0 * 86_400.0,
            "laterTime": BASE_SECS,
        }),
    )
    .await;
    assert_eq!(
        (status, code.as_str()),
        (400, "ResourceNotDiscoveredException"),
        "case \"an ordered window over a key the inventory holds nothing for\": expected \
         HTTP 400 ResourceNotDiscoveredException, got {status} {code} in {parsed}"
    );
    let expected = format!(
        "Resource {UNDISCOVERED_ID} of resourceType:{S3_BUCKET} is unknown or has not \
         been discovered"
    );
    assert_eq!(
        message_of(&parsed),
        Some(expected.as_str()),
        "case \"an ordered window over a key the inventory holds nothing for\": this \
         refusal keeps its own sentence, got {parsed}"
    );
}
