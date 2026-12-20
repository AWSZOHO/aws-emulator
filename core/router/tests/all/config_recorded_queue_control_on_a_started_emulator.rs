// SPDX-License-Identifier: CC0-1.0

//! What AWS Config answers about a queue it RECORDED and about one nothing ever created, on
//! the emulator a customer STARTS: the built binary, on its own port, with request
//! authentication on, reached over TLS with SigV4-signed calls.
//!
//! The rule under test: **the documented Config bring-up is served as it is asked for — every
//! leg answers success on its FIRST attempt, with no refusal for a client to retry past — and
//! a resource created under the recorder it leaves recording is readable through Config's
//! read paths straight away: `GetResourceConfigHistory` answers HTTP 200 with at least one
//! configuration item whose `arn` is the ARN the owning service minted, and
//! `BatchGetResourceConfig` answers one `baseConfigurationItem` carrying that same ARN in its
//! configuration document — while a well-formed resource key the account recorded nothing for
//! is refused HTTP 400 `ResourceNotDiscoveredException` by the history read and answered by
//! OMISSION, HTTP 200 with nothing in it, by `BatchGetResourceConfig` (empty
//! `baseConfigurationItems` AND empty `unprocessedResourceKeys`) and by
//! `SelectResourceConfig` (no row).**
//!
//! The recorded resource is the CONTROL the refusal is read against: a refusal answered by an
//! account that records nothing at all would say only that, so both legs are asserted against
//! ONE account, and the control is read again afterwards to show the refusal left it where it
//! was.
//!
//! The sibling suite `all/config_recorded_queue_is_the_control_for_an_unrecorded_refusal`
//! pins the same rule IN PROCESS, spanning the forms a queue is configured in. This one is
//! the same contract over a client's own transport: a started binary, verified signatures and
//! TLS, with the queue urls the client holds being the ones that endpoint minted. A bring-up
//! that converges in process and stalls on the started emulator — or a configuration item
//! recorded under an address no client holds — is a failure only a client sees otherwise, and
//! a client that has to retry its way through the bring-up has nothing left for the reads
//! that follow it.
//!
//! ONE start serves the whole table, because starting the binary costs what starting the
//! emulator costs. The rows differ along what the rule generalises over: the FORM of a key the
//! account recorded nothing for (a queue url of the control's own shape, a bare queue name, a
//! url at Amazon SQS' own regional endpoint, a key of another resource type), and whether the
//! account the bring-up runs against is EMPTY or already holds the recorder and the delivery
//! channel a client has to clear first. Nothing here asserts on elapsed time or sleeps for a
//! span: the clock-owed recording of the account is waited for by polling the CONDITION under
//! a generous deadline, and nothing here calls `PutResourceConfig` — every configuration item
//! asserted on is one the recorder observed for itself.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::cfn_deployed_pipeline_on_a_started_emulator::Started;

/// The Region every call below is signed for, which is the Region every resource belongs to.
const REGION: &str = "us-east-1";

/// The account id every generated emulator presents, which every ARN below carries.
const ACCOUNT: &str = "000000000000";

/// Config's `X-Amz-Target` prefix (its model's service shape, `StarlingDoveService`) and the
/// signing name its credential scope carries (`sigv4Name: config`).
const CONFIG_TARGET_PREFIX: &str = "StarlingDoveService";
/// See [`CONFIG_TARGET_PREFIX`].
const CONFIG_SIGNING_NAME: &str = "config";

/// Amazon SQS' `X-Amz-Target` prefix and signing name.
const SQS_TARGET_PREFIX: &str = "AmazonSQS";
/// See [`SQS_TARGET_PREFIX`].
const SQS_SIGNING_NAME: &str = "sqs";

/// IAM's awsQuery API version, from that crate's `OPERATIONS.md` wire-protocol section.
const IAM_VERSION: &str = "2010-05-08";

/// The service principal Config assumes the recorder's role as, which the role's trust policy
/// admits and the delivery bucket's policy names.
const CONFIG_PRINCIPAL: &str = "config.amazonaws.com";

/// The AWS managed policy a Config recorder's role carries, as AWS documents the bring-up.
const CONFIG_ROLE_POLICY: &str = "arn:aws:iam::aws:policy/service-role/AWS_ConfigRole";

/// The resource type Config records an Amazon SQS queue under, and one other published type,
/// both `com.amazonaws.configservice#ResourceType` values
/// (`smithy_query(query="shape", shape="ResourceType")`).
const QUEUE_TYPE: &str = "AWS::SQS::Queue";
/// See [`QUEUE_TYPE`].
const BUCKET_TYPE: &str = "AWS::S3::Bucket";

/// The attribute Amazon SQS reports a queue's own ARN under
/// (`com.amazonaws.sqs#QueueAttributeName`), which is what the queue's configuration item
/// carries as its `arn`.
const QUEUE_ARN_ATTRIBUTE: &str = "QueueArn";

/// The names this suite provisions the account under: one role, one delivery bucket, one
/// recorder, one delivery channel and the control queue.
const RECORDER_ROLE: &str = "started-config-recorder-role";
/// See [`RECORDER_ROLE`].
const DELIVERY_BUCKET: &str = "started-config-delivery";
/// See [`RECORDER_ROLE`].
const RECORDER: &str = "started-config-recorder";
/// See [`RECORDER_ROLE`].
const CHANNEL: &str = "started-config-channel";
/// See [`RECORDER_ROLE`].
const CONTROL_QUEUE: &str = "started-config-control-queue";
/// The recorder and the channel the RE-PROVISIONING leg puts, after clearing the two the
/// account already holds.
const SECOND_RECORDER: &str = "started-config-recorder-again";
/// See [`SECOND_RECORDER`].
const SECOND_CHANNEL: &str = "started-config-channel-again";

/// The error a configuration-item read answers for a well-formed resource key the account has
/// recorded no configuration item for, and the status it carries
/// (`smithy_query(query="operation", operation="GetResourceConfigHistory")`).
const NOT_DISCOVERED: &str = "ResourceNotDiscoveredException";
/// See [`NOT_DISCOVERED`].
const CLIENT_ERROR: u16 = 400;

/// The `RecorderStatus` a started recorder reports while it is recording, once the recording
/// event it is processing has been processed (`smithy_query(query="shape",
/// shape="RecorderStatus")`).
const RECORDER_STATUS_SUCCESS: &str = "Success";

/// How long a poll waits for work the recorder's own clock owes. Many passes' worth of slack:
/// every wait below ends on its CONDITION, and this budget is there only so a wedged emulator
/// fails instead of hanging.
const OWED_DEADLINE: Duration = Duration::from_secs(180);

/// How long a poll waits between two reads: short enough that the wait is the condition's own,
/// long enough not to spin.
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// One Config call (`awsJson1_1`), as its status and the text it answered.
fn config(emulator: &Started, operation: &str, body: &Value) -> (u16, String) {
    emulator.rpc(
        CONFIG_SIGNING_NAME,
        &format!("{CONFIG_TARGET_PREFIX}.{operation}"),
        "application/x-amz-json-1.1",
        body,
    )
}

/// A Config call that must be SERVED on its first attempt, as the JSON it answered.
fn config_ok(emulator: &Started, case: &str, operation: &str, body: &Value) -> Value {
    let (status, answered) = config(emulator, operation, body);
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} to be served on its first attempt, got HTTP \
         {status} with {answered}; the emulator's log:\n{}",
        emulator.log()
    );
    serde_json::from_str(&answered).unwrap_or(Value::Null)
}

/// An Amazon SQS call (`awsJson1_0`) that must be served, as the JSON it answered.
fn sqs_ok(emulator: &Started, case: &str, operation: &str, body: &Value) -> Value {
    let (status, answered) = emulator.rpc(
        SQS_SIGNING_NAME,
        &format!("{SQS_TARGET_PREFIX}.{operation}"),
        "application/x-amz-json-1.0",
        body,
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} to be served, got HTTP {status} with {answered}"
    );
    serde_json::from_str(&answered).unwrap_or(Value::Null)
}

/// The wire error code of a Config refusal: awsJson1_1 carries it as the body's `__type`.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit(['#', '/'])
        .next()
        .unwrap_or("<no __type>")
        .to_string()
}

/// The `message` of a Config refusal.
fn error_message(body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// How Config words the refusal of a resource key it has recorded nothing for, with the id and
/// the type taken from the request.
fn not_discovered_message(resource_id: &str, resource_type: &str) -> String {
    format!(
        "Resource {resource_id} of resourceType:{resource_type} is unknown or has not been \
         discovered"
    )
}

/// The trust policy that lets Config assume the recorder's role: one `Allow` of
/// `sts:AssumeRole` to the Config service principal.
fn trust_policy() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": CONFIG_PRINCIPAL },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// The bucket policy AWS documents for a Config delivery channel's bucket: the permissions
/// check on the bucket, the existence check, and the delivery itself conditioned on the canned
/// ACL Config writes a delivered object with.
fn delivery_bucket_policy() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [
            {
                "Sid": "AWSConfigBucketPermissionsCheck",
                "Effect": "Allow",
                "Principal": { "Service": CONFIG_PRINCIPAL },
                "Action": "s3:GetBucketAcl",
                "Resource": format!("arn:aws:s3:::{DELIVERY_BUCKET}"),
            },
            {
                "Sid": "AWSConfigBucketExistenceCheck",
                "Effect": "Allow",
                "Principal": { "Service": CONFIG_PRINCIPAL },
                "Action": "s3:ListBucket",
                "Resource": format!("arn:aws:s3:::{DELIVERY_BUCKET}"),
            },
            {
                "Sid": "AWSConfigBucketDelivery",
                "Effect": "Allow",
                "Principal": { "Service": CONFIG_PRINCIPAL },
                "Action": "s3:PutObject",
                "Resource": format!("arn:aws:s3:::{DELIVERY_BUCKET}/AWSLogs/{ACCOUNT}/Config/*"),
                "Condition": {
                    "StringEquals": { "s3:x-amz-acl": "bucket-owner-full-control" },
                },
            },
        ],
    })
    .to_string()
}

/// Provision the account the way AWS documents it and START the recorder, asserting that each
/// leg is served on its FIRST attempt: the role Config assumes with the managed policy AWS
/// names for it, the delivery bucket with its tags and the policy that admits the delivery,
/// the recorder recording every supported resource type, and its delivery channel.
///
/// Answers the ARN of the role the recorder runs as, so a reader can see nothing else was
/// needed.
fn given_recording(emulator: &Started, case: &str) -> String {
    let (status, created) = emulator.form_call(
        "iam",
        IAM_VERSION,
        "CreateRole",
        &[
            ("RoleName", RECORDER_ROLE),
            ("AssumeRolePolicyDocument", &trust_policy()),
        ],
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected iam:CreateRole to be served, got HTTP {status} with {created}"
    );
    let (status, attached) = emulator.form_call(
        "iam",
        IAM_VERSION,
        "AttachRolePolicy",
        &[("RoleName", RECORDER_ROLE), ("PolicyArn", CONFIG_ROLE_POLICY)],
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected iam:AttachRolePolicy to be served, got HTTP {status} with \
         {attached}"
    );

    for (leg, path, body) in [
        ("s3:CreateBucket", format!("/{DELIVERY_BUCKET}"), String::new()),
        (
            "s3:PutBucketTagging",
            format!("/{DELIVERY_BUCKET}?tagging"),
            "<Tagging><TagSet><Tag><Key>purpose</Key><Value>config-delivery</Value></Tag>\
             </TagSet></Tagging>"
                .to_string(),
        ),
        (
            "s3:PutBucketPolicy",
            format!("/{DELIVERY_BUCKET}?policy"),
            delivery_bucket_policy(),
        ),
    ] {
        let (status, answered) = emulator.s3("PUT", &path, &body);
        assert!(
            (200..300).contains(&status),
            "case {case:?}: expected {leg} to be served on its first attempt, got HTTP {status} \
             with {answered}"
        );
    }

    // The role ARN the recorder is given is the one IAM minted for the role above, read back
    // from IAM itself rather than composed here.
    let role_arn = created
        .split("<Arn>")
        .nth(1)
        .and_then(|rest| rest.split("</Arn>").next())
        .unwrap_or_else(|| panic!("case {case:?}: expected an <Arn> in {created}"))
        .to_string();

    config_ok(
        emulator,
        case,
        "PutConfigurationRecorder",
        &json!({
            "ConfigurationRecorder": {
                "name": RECORDER,
                "roleARN": role_arn,
                "recordingGroup": {
                    "allSupported": true,
                    "includeGlobalResourceTypes": false,
                },
            }
        }),
    );
    config_ok(
        emulator,
        case,
        "PutDeliveryChannel",
        &json!({ "DeliveryChannel": { "name": CHANNEL, "s3BucketName": DELIVERY_BUCKET } }),
    );
    config_ok(
        emulator,
        case,
        "StartConfigurationRecorder",
        &json!({ "ConfigurationRecorderName": RECORDER }),
    );

    // The recorder reports that it is recording as soon as it has been started; the recording
    // event it is processing settles on its own clock, which this polls for rather than
    // sleeping through.
    let deadline = Instant::now() + OWED_DEADLINE;
    loop {
        let reported = config_ok(
            emulator,
            case,
            "DescribeConfigurationRecorderStatus",
            &json!({ "ConfigurationRecorderNames": [RECORDER] }),
        );
        let status = &reported["ConfigurationRecordersStatus"][0];
        assert_eq!(
            status["recording"].as_bool(),
            Some(true),
            "case {case:?}: expected the started recorder to report that it is recording, got \
             {reported}"
        );
        if status["lastStatus"].as_str() == Some(RECORDER_STATUS_SUCCESS) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the running recorder's processed recording event to reach \
             {RECORDER_STATUS_SUCCESS}, last read {reported}; the emulator's log:\n{}",
            emulator.log()
        );
        std::thread::sleep(LOOK_AGAIN);
    }
    role_arn
}

/// The configuration items `GetResourceConfigHistory` reports for one resource key, or `None`
/// for a key Config refuses as undiscovered — which is how that read answers a key the account
/// recorded nothing for. Any other answer is a failure naming what came back.
fn history(emulator: &Started, case: &str, resource_type: &str, resource_id: &str) -> Option<Vec<Value>> {
    let (status, answered) = config(
        emulator,
        "GetResourceConfigHistory",
        &json!({ "resourceType": resource_type, "resourceId": resource_id }),
    );
    let parsed: Value = serde_json::from_str(&answered).unwrap_or(Value::Null);
    if status == CLIENT_ERROR && error_code(&parsed) == NOT_DISCOVERED {
        assert_eq!(
            error_message(&parsed),
            not_discovered_message(resource_id, resource_type),
            "case {case:?}: expected the refusal of {resource_id:?} to be worded as Config \
             words it, got {parsed}"
        );
        return None;
    }
    assert_eq!(
        status, 200,
        "case {case:?}: the history of {resource_id:?} must be served or refused as \
         undiscovered, got HTTP {status} with {answered}"
    );
    Some(
        parsed["configurationItems"]
            .as_array()
            .cloned()
            .unwrap_or_default(),
    )
}

/// What `BatchGetResourceConfig` answers for ONE resource key: its base configuration items
/// and the keys it could not process.
fn batch(
    emulator: &Started,
    case: &str,
    resource_type: &str,
    resource_id: &str,
) -> (Vec<Value>, Vec<Value>) {
    let answered = config_ok(
        emulator,
        case,
        "BatchGetResourceConfig",
        &json!({
            "resourceKeys": [{ "resourceType": resource_type, "resourceId": resource_id }],
        }),
    );
    (
        answered["baseConfigurationItems"]
            .as_array()
            .cloned()
            .unwrap_or_default(),
        answered["unprocessedResourceKeys"]
            .as_array()
            .cloned()
            .unwrap_or_default(),
    )
}

/// The rows `SelectResourceConfig` answers for one resource key, read through the query a
/// client asks that question with.
fn selected(emulator: &Started, case: &str, resource_type: &str, resource_id: &str) -> Vec<Value> {
    let answered = config_ok(
        emulator,
        case,
        "SelectResourceConfig",
        &json!({
            "Expression": format!(
                "SELECT resourceId WHERE resourceId = '{resource_id}' AND resourceType = \
                 '{resource_type}'"
            ),
        }),
    );
    answered["Results"].as_array().cloned().unwrap_or_default()
}

/// One key of the refused leg: a well-formed resource key this account recorded nothing for.
struct Absent {
    case: &'static str,
    resource_type: &'static str,
    /// Built from the control queue's own url, so each row is the same SHAPE of key as the
    /// control's and differs only in what it names.
    resource_id: fn(&str) -> String,
}

/// The keys the refused leg asks about. The rows differ along the FORM of a key the account
/// holds nothing for: a queue url of the same shape as the control's, a bare queue name, a url
/// addressed at Amazon SQS' own regional endpoint, and a key of another resource type
/// altogether — because what decides the refusal is that nothing was recorded for the key, not
/// how the key is spelled.
const ABSENT_KEYS: [Absent; 4] = [
    Absent {
        case: "a queue url of the same shape as the control's",
        resource_type: QUEUE_TYPE,
        resource_id: |control| format!("{control}-never-created"),
    },
    Absent {
        case: "a bare queue name",
        resource_type: QUEUE_TYPE,
        resource_id: |_| "started-config-never-created".to_string(),
    },
    Absent {
        case: "a queue url at Amazon SQS' own regional endpoint",
        resource_type: QUEUE_TYPE,
        resource_id: |_| {
            format!("https://sqs.{REGION}.amazonaws.com/{ACCOUNT}/started-config-never-created")
        },
    },
    Absent {
        case: "a key of another resource type altogether",
        resource_type: BUCKET_TYPE,
        resource_id: |_| "started-config-never-created-bucket".to_string(),
    },
];

/// RULE: see the suite docs — the documented bring-up is served as asked on the started
/// emulator, the queue created under the recorder it leaves recording is readable through
/// every Config read path, and a key the account recorded nothing for is refused by the
/// history read and omitted by the other two.
#[test]
fn the_recorded_queue_is_the_control_for_an_unrecorded_refusal_on_a_started_emulator() {
    let emulator = Started::start();
    let case = "the bring-up on a started emulator";
    given_recording(&emulator, case);

    // The control is created AFTER the recorder started recording, so the item asserted on is
    // one the recorder observed for itself — nothing here ingests a configuration document.
    let created = sqs_ok(
        &emulator,
        case,
        "CreateQueue",
        &json!({
            "QueueName": CONTROL_QUEUE,
            "Attributes": { "VisibilityTimeout": "137" },
        }),
    );
    let control = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a QueueUrl, got {created}"))
        .to_string();
    let read = sqs_ok(
        &emulator,
        case,
        "GetQueueAttributes",
        &json!({ "QueueUrl": &control, "AttributeNames": ["All"] }),
    );
    let queue_arn = read["Attributes"][QUEUE_ARN_ATTRIBUTE]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a {QUEUE_ARN_ATTRIBUTE}, got {read}"))
        .to_string();

    // The CONTROL: the queue the account holds has a configuration item, under the very url
    // this client was handed.
    let control_case = "the control queue, recorded under the url this client holds";
    let deadline = Instant::now() + OWED_DEADLINE;
    let items = loop {
        match history(&emulator, control_case, QUEUE_TYPE, &control) {
            Some(items) if !items.is_empty() => break items,
            reported => assert!(
                Instant::now() < deadline,
                "case {control_case:?}: expected the running recorder to record a {QUEUE_TYPE} \
                 configuration item for {control:?}, last read {reported:?}; the emulator's \
                 log:\n{}",
                emulator.log()
            ),
        }
        std::thread::sleep(LOOK_AGAIN);
    };
    let newest = &items[0];
    assert_eq!(
        newest["arn"].as_str(),
        Some(queue_arn.as_str()),
        "case {control_case:?}: expected the newest item's arn to be the ARN Amazon SQS minted \
         ({queue_arn}), got {newest}"
    );
    assert_eq!(
        newest["resourceId"].as_str(),
        Some(control.as_str()),
        "case {control_case:?}: expected the item to record the queue under {control:?}, got \
         {newest}"
    );

    let (recorded_items, unprocessed) = batch(&emulator, control_case, QUEUE_TYPE, &control);
    assert_eq!(
        recorded_items.len(),
        1,
        "case {control_case:?}: expected one baseConfigurationItem for the control, got \
         {recorded_items:?}"
    );
    assert!(
        unprocessed.is_empty(),
        "case {control_case:?}: expected no unprocessed key for the control, got {unprocessed:?}"
    );
    let configuration = recorded_items[0]["configuration"].as_str().unwrap_or_default();
    assert!(
        configuration.contains(&queue_arn),
        "case {control_case:?}: expected the configuration document to carry the queue's \
         {QUEUE_ARN_ATTRIBUTE} ({queue_arn}), got {configuration:?}"
    );
    assert_eq!(
        recorded_items[0]["resourceId"].as_str(),
        Some(control.as_str()),
        "case {control_case:?}: expected the base item to name {control:?}, got \
         {:?}",
        recorded_items[0]
    );

    // The REFUSED leg, read against that control: every form of a key this account recorded
    // nothing for is refused by the history read and OMITTED by the other two.
    for row in &ABSENT_KEYS {
        let case = row.case;
        let absent = (row.resource_id)(&control);
        let reported = history(&emulator, case, row.resource_type, &absent);
        assert!(
            reported.is_none(),
            "case {case:?}: expected {absent:?} to be refused as undiscovered, got {reported:?}"
        );
        let (items, unprocessed) = batch(&emulator, case, row.resource_type, &absent);
        assert!(
            items.is_empty() && unprocessed.is_empty(),
            "case {case:?}: expected BatchGetResourceConfig to omit {absent:?} from both lists, \
             got items {items:?} and unprocessed {unprocessed:?}"
        );
        let rows = selected(&emulator, case, row.resource_type, &absent);
        assert!(
            rows.is_empty(),
            "case {case:?}: expected SelectResourceConfig to report no row for {absent:?}, got \
             {rows:?}"
        );
    }

    // The control is read again: a refusal about a key the account holds nothing for left the
    // recorded resource exactly where it was.
    let after = history(&emulator, control_case, QUEUE_TYPE, &control);
    assert_eq!(
        after.as_ref().map(Vec::len),
        Some(items.len()),
        "case {control_case:?}: expected the control's history to be unchanged by the refusals, \
         got {after:?}"
    );

    // The same rule read for the OTHER input a client arrives with: an account that ALREADY
    // holds the two singletons, which a client clears before it provisions its own. Each leg of
    // that clearing and of the re-provisioning is served on its first attempt too, and the
    // configuration items the account recorded outlive the recorder that captured them —
    // deleting a recorder deletes no history.
    let again = "an account that already holds a recorder and a delivery channel";
    let held = config_ok(&emulator, again, "DescribeConfigurationRecorders", &json!({}));
    assert_eq!(
        held["ConfigurationRecorders"][0]["name"].as_str(),
        Some(RECORDER),
        "case {again:?}: expected the recorder this suite provisioned to be the one held, got \
         {held}"
    );
    config_ok(
        &emulator,
        again,
        "StopConfigurationRecorder",
        &json!({ "ConfigurationRecorderName": RECORDER }),
    );
    config_ok(
        &emulator,
        again,
        "DeleteConfigurationRecorder",
        &json!({ "ConfigurationRecorderName": RECORDER }),
    );
    config_ok(
        &emulator,
        again,
        "DeleteDeliveryChannel",
        &json!({ "DeliveryChannelName": CHANNEL }),
    );
    config_ok(
        &emulator,
        again,
        "PutConfigurationRecorder",
        &json!({
            "ConfigurationRecorder": {
                "name": SECOND_RECORDER,
                "roleARN": format!("arn:aws:iam::{ACCOUNT}:role/{RECORDER_ROLE}"),
                "recordingGroup": {
                    "allSupported": true,
                    "includeGlobalResourceTypes": false,
                },
            }
        }),
    );
    config_ok(
        &emulator,
        again,
        "PutDeliveryChannel",
        &json!({
            "DeliveryChannel": { "name": SECOND_CHANNEL, "s3BucketName": DELIVERY_BUCKET },
        }),
    );
    config_ok(
        &emulator,
        again,
        "StartConfigurationRecorder",
        &json!({ "ConfigurationRecorderName": SECOND_RECORDER }),
    );
    let restarted = config_ok(
        &emulator,
        again,
        "DescribeConfigurationRecorderStatus",
        &json!({ "ConfigurationRecorderNames": [SECOND_RECORDER] }),
    );
    assert_eq!(
        restarted["ConfigurationRecordersStatus"][0]["recording"].as_bool(),
        Some(true),
        "case {again:?}: expected the re-provisioned recorder to report that it is recording, \
         got {restarted}"
    );
    let kept = history(&emulator, again, QUEUE_TYPE, &control);
    assert!(
        kept.as_ref().is_some_and(|items| !items.is_empty()),
        "case {again:?}: expected the control's configuration items to outlive the recorder \
         that captured them, got {kept:?}"
    );
}
