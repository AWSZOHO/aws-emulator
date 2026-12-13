// SPDX-License-Identifier: CC0-1.0

//! What the CASE of a key-name `suffix` rule decides, in BOTH directions, read through the only
//! thing a client can see: the object the invoked handler writes back into the bucket.
//!
//! RULE: a key-name `FilterRule` is compared with an object's key BYTE FOR BYTE — a `suffix` rule
//! as a literal trailing substring of the whole key, "the value that the filter searches for in
//! object key names" (`FilterRule$Value`) — so a configuration is published an object event only
//! while every rule it carries admits that key literally; a key differing from a rule's value
//! only in the case of its characters, or carrying that value anywhere but at the END, is
//! published to nobody, whichever of the two spells the lower case and however the destination's
//! own handler would have judged that key.
//!
//! The sibling suite [`crate::notification_lambda_handler_run`] spans which rule kinds a
//! configuration carries and how a key fails one of two rules, and owns the emulator and the
//! deployment package this suite drives. What only this suite reaches is the SYMMETRY of the
//! comparison: a configuration whose rule value is itself spelled in upper case admits the
//! upper-case key and suppresses the lower-case one, which is what tells a byte comparison from a
//! matcher that folds one side's case before comparing — the two are indistinguishable while
//! every rule value a suite states is lower case.
//!
//! The rows differ along what the rule generalises over: the case the RULE's value is spelled in
//! (lower, upper), the case the KEY's own suffix is spelled in (the rule's own, the opposite,
//! mixed) and WHERE in the key the rule's value sits (at the end, inside it). Each bucket carries
//! one configuration, so a row's outcome is its own configuration's verdict; the handler deployed
//! here converts every record it is handed whose key holds the CSV extension anywhere in any
//! case, so a row that stays unconverted can only have stayed unconverted because Amazon S3 never
//! published it.
//!
//! Every absence is read only after the admitted rows have been converted, so an absence is the
//! delivery Amazon S3 did not make rather than one it has not made yet.
//!
//! Amazon S3, Lambda, IAM and the token service are mounted on ONE engine, exactly as
//! `core/router/src/lib.rs` mounts them, so the buckets this suite reads are the buckets the
//! handler wrote.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};

use crate::bucket_lifecycle::elements_of;
use crate::notification_lambda_handler_run::{
    package, Emulator, BUDGET, CSV_BODY, FUNCTIONS_URI, INVOKE_ACTION, LOOK, REGION,
    S3_PRINCIPAL, XMLNS,
};

/// The function and the execution role this suite drives. One function serves both buckets, so
/// the only thing that differs between them is the configuration each carries.
const FUNCTION: &str = "suffix-case-converter";
const ROLE: &str = "suffix-case-converter-role";
const ROLE_POLICY: &str = "convert";

/// The handler the function runs, as the module and attribute the package carries it under.
const HANDLER: &str = "lambda_function.handler";

/// The event class each configuration names: the whole-type wildcard that stands for every way an
/// object is created (`smithy_query(query="shape",shape="Event")`), so the one `suffix` rule is
/// the only thing that can exclude a write.
const OBJECT_CREATED: &str = "s3:ObjectCreated:*";

/// Where the handler writes what it converted. No configuration here filters on a prefix, so what
/// keeps a conversion from triggering another one is its own suffix: the handler writes `.json`,
/// which neither rule value below admits.
const OUTPUT_PREFIX: &str = "converted/";

/// How long each bucket's output listing is watched once every admitted row has been converted,
/// before the absence of every other conversion is read as an absence.
const QUIET_WINDOW: Duration = Duration::from_secs(4);

/// The handler the pipeline runs: for every record it is handed it reads the object the record
/// named and writes the rows it parsed back into the SAME bucket under [`OUTPUT_PREFIX`].
///
/// A record's key "is URL encoded" (Amazon S3 User Guide, *Event message structure*), so it is
/// decoded before being used as a key again. The handler's own admission of a key is
/// case-INSENSITIVE and does not care where the extension sits, so every key uploaded below would
/// be converted had Amazon S3 published it: the rows that expect no conversion can only pass
/// because the delivery never happened.
const ANY_CSV_HANDLER: &str = r#"
import csv
import io
import json
import urllib.parse

import boto3

CLIENT = boto3.client("s3")

OUTPUT_PREFIX = "converted/"


def handler(event, context):
    written = []
    for record in event["Records"]:
        bucket = record["s3"]["bucket"]["name"]
        key = urllib.parse.unquote_plus(record["s3"]["object"]["key"])
        if ".csv" not in key.lower():
            continue
        source = CLIENT.get_object(Bucket=bucket, Key=key)["Body"].read().decode("utf-8")
        rows = [row for row in csv.reader(io.StringIO(source)) if row]
        output = OUTPUT_PREFIX + key + ".json"
        CLIENT.put_object(
            Bucket=bucket,
            Key=output,
            Body=json.dumps(rows).encode("utf-8"),
        )
        written.append(output)
    return {"written": written}
"#;

/// The rows [`CSV_BODY`] holds, as the document the handler above writes reports them.
fn source_cells() -> Value {
    json!([["id", "total"], ["1", "42"], ["2", "7"]])
}

/// One armed bucket: the value its one `suffix` rule carries, and the bucket it is armed on.
struct Armed {
    case: &'static str,
    bucket: &'static str,
    suffix: &'static str,
}

/// The two configurations, differing only in the CASE of the one rule value they carry. One
/// bucket each, so each row's outcome is the verdict of the configuration it was written into.
const ARMED: [Armed; 2] = [
    Armed {
        case: "a suffix rule spelled in lower case",
        bucket: "notification-suffix-case-lower",
        suffix: ".csv",
    },
    Armed {
        case: "a suffix rule spelled in upper case",
        bucket: "notification-suffix-case-upper",
        suffix: ".CSV",
    },
];

/// One row: the key a client writes into `bucket`, and whether that bucket's one `suffix` rule
/// admits it.
struct Row {
    case: &'static str,
    bucket: &'static str,
    key: &'static str,
    admitted: bool,
}

/// The rows span the case the rule's value is spelled in, the case the key's own suffix is spelled
/// in — with the two readings of a case mismatch stated for EACH rule value, which is what makes
/// the comparison's symmetry visible — and the value sitting inside the key rather than at its
/// end.
const ROWS: [Row; 6] = [
    Row {
        case: "the key's suffix spelled as the lower-case rule spells it",
        bucket: "notification-suffix-case-lower",
        key: "orders.csv",
        admitted: true,
    },
    Row {
        case: "the key's suffix in upper case against the lower-case rule",
        bucket: "notification-suffix-case-lower",
        key: "upper.CSV",
        admitted: false,
    },
    Row {
        case: "the rule's value inside the key rather than at its end",
        bucket: "notification-suffix-case-lower",
        key: "middle.csv.bak",
        admitted: false,
    },
    Row {
        case: "the key's suffix spelled as the upper-case rule spells it",
        bucket: "notification-suffix-case-upper",
        key: "reports.CSV",
        admitted: true,
    },
    Row {
        case: "the key's suffix in lower case against the upper-case rule",
        bucket: "notification-suffix-case-upper",
        key: "lower.csv",
        admitted: false,
    },
    Row {
        case: "the key's suffix in mixed case against the upper-case rule",
        bucket: "notification-suffix-case-upper",
        key: "mixed.cSV",
        admitted: false,
    },
];

/// The key the handler owes for `key`, had the event been published to it.
fn output_key(key: &str) -> String {
    format!("{OUTPUT_PREFIX}{key}.json")
}

/// `PUT /<bucket>?notification` with ONE Lambda configuration naming `function_arn` for
/// [`OBJECT_CREATED`], filtered by one `suffix` rule and nothing else.
///
/// The elements are the ones this service's model binds the Lambda list to
/// (`smithy_query(query="shape",shape="NotificationConfiguration")`:
/// `LambdaFunctionConfigurations` is bound as `CloudFunctionConfiguration`, whose ARN member is
/// bound as `CloudFunction`), and `suffix` is a value of `FilterRuleName`
/// (`smithy_query(query="shape",shape="FilterRuleName")` reports `[prefix, suffix]`).
async fn arm(emulator: &Emulator, case: &str, bucket: &str, suffix: &str, function_arn: &str) {
    let body = format!(
        "<NotificationConfiguration xmlns=\"{XMLNS}\"><CloudFunctionConfiguration>\
         <Id>convert-the-uploaded-csv</Id><CloudFunction>{function_arn}</CloudFunction>\
         <Event>{OBJECT_CREATED}</Event><Filter><S3Key>\
         <FilterRule><Name>suffix</Name><Value>{suffix}</Value></FilterRule>\
         </S3Key></Filter></CloudFunctionConfiguration></NotificationConfiguration>"
    );
    emulator
        .s3_ok(case, "PUT", &format!("/{bucket}?notification"), body.as_bytes())
        .await;
}

/// The keys `bucket` holds under [`OUTPUT_PREFIX`] right now, read through `ListObjectsV2`.
async fn output_keys(emulator: &Emulator, case: &str, bucket: &str) -> Vec<String> {
    // The prefix travels on the query as a client sends it, with its separator escaped.
    let prefix = OUTPUT_PREFIX.replace('/', "%2F");
    let answer = emulator
        .s3(
            "GET",
            &format!("/{bucket}?list-type=2&prefix={prefix}"),
            &[],
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: ListObjectsV2({bucket:?}) must succeed, got {} with {}",
        answer.status, answer.body
    );
    let mut keys = elements_of(&answer.body, "Key");
    keys.sort();
    keys
}

/// Wait until the object at `key` of `bucket` is served, and answer what it held. A delivery is
/// asynchronous, so this waits for the CONDITION rather than for a span of this suite's own
/// choosing.
async fn converted_within(emulator: &Emulator, case: &str, bucket: &str, key: &str) -> String {
    let deadline = Instant::now() + BUDGET;
    loop {
        let answer = emulator.s3("GET", &format!("/{bucket}/{key}"), &[]).await;
        if (200..300).contains(&answer.status) {
            return answer.body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the armed configuration never converted anything to {key:?} in \
             {bucket:?} (last read answered {} with {})",
            answer.status,
            answer.body
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// Stand the estate up: the execution role the handler's own Amazon S3 calls are made as, the
/// function holding [`ANY_CSV_HANDLER`], and the two buckets — each with the grant Amazon S3
/// publishes under and the configuration that arms it.
async fn install_pipelines(emulator: &Emulator, account: &str) {
    emulator
        .query(
            "setup",
            "iam",
            "CreateRole",
            &[
                ("RoleName", ROLE.to_string()),
                (
                    "AssumeRolePolicyDocument",
                    json!({
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": {"Service": "lambda.amazonaws.com"},
                            "Action": "sts:AssumeRole",
                        }],
                    })
                    .to_string(),
                ),
            ],
        )
        .await;
    emulator
        .query(
            "setup",
            "iam",
            "PutRolePolicy",
            &[
                ("RoleName", ROLE.to_string()),
                ("PolicyName", ROLE_POLICY.to_string()),
                (
                    "PolicyDocument",
                    json!({
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Action": ["s3:GetObject", "s3:PutObject"],
                            "Resource": ARMED
                                .iter()
                                .map(|armed| format!("arn:aws:s3:::{}/*", armed.bucket))
                                .collect::<Vec<String>>(),
                        }],
                    })
                    .to_string(),
                ),
            ],
        )
        .await;
    let created = emulator
        .lambda(
            "POST",
            FUNCTIONS_URI,
            serde_json::to_vec(&json!({
                "FunctionName": FUNCTION,
                "Role": format!("arn:aws:iam::{account}:role/{ROLE}"),
                "Runtime": "python3.12",
                "Handler": HANDLER,
                "Timeout": 30,
                "Code": {
                    "ZipFile": base64::engine::general_purpose::STANDARD
                        .encode(package(ANY_CSV_HANDLER)),
                },
            }))
            .expect("the create body serializes"),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "case \"setup\": CreateFunction must succeed, got {} with {}",
        created.status, created.body
    );

    // An invocation needs a function in `Active`, which the clock owes: waited for by LOOKING
    // rather than by sleeping a span of this suite's own choosing.
    let deadline = Instant::now() + BUDGET;
    loop {
        let read = emulator
            .lambda("GET", &format!("{FUNCTIONS_URI}/{FUNCTION}"), Vec::new())
            .await;
        assert_eq!(
            read.status, 200,
            "case \"setup\": GetFunction must succeed, got {} with {}",
            read.status, read.body
        );
        let reported: Value = serde_json::from_str(&read.body).unwrap_or(Value::Null);
        let state = reported["Configuration"]["State"].as_str().unwrap_or("");
        if state == "Active" {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case \"setup\": the function never reached Active, last reported {state:?}"
        );
        tokio::time::sleep(LOOK).await;
    }

    let function_arn = format!("arn:aws:lambda:{REGION}:{account}:function:{FUNCTION}");
    for armed in &ARMED {
        emulator
            .s3_ok(armed.case, "PUT", &format!("/{}", armed.bucket), &[])
            .await;
        // The grant Amazon S3 reads before it records a configuration: "in the case of Lambda
        // destinations, Amazon S3 verifies that the Lambda function permissions grant Amazon S3
        // permission to invoke the function from the Amazon S3 bucket"
        // (`PutBucketNotificationConfiguration`'s own documentation) — one statement per
        // publishing bucket, since each grant is scoped to the bucket that invokes.
        let granted = emulator
            .lambda(
                "POST",
                &format!("{FUNCTIONS_URI}/{FUNCTION}/policy"),
                serde_json::to_vec(&json!({
                    "StatementId": format!("allow-{}", armed.bucket),
                    "Action": INVOKE_ACTION,
                    "Principal": S3_PRINCIPAL,
                    "SourceArn": format!("arn:aws:s3:::{}", armed.bucket),
                }))
                .expect("the permission body serializes"),
            )
            .await;
        assert_eq!(
            granted.status, 201,
            "case {:?}: AddPermission must succeed, got {} with {}",
            armed.case, granted.status, granted.body
        );
        arm(
            emulator,
            armed.case,
            armed.bucket,
            armed.suffix,
            &function_arn,
        )
        .await;
    }
}

/// RULE: a key-name `suffix` rule is compared with an object's key byte for byte, so each armed
/// bucket converts exactly the keys whose own suffix is spelled as its rule spells it — whichever
/// of the two is the lower-case one — and converts no key that differs from it only in case or
/// carries it anywhere but at the end.
#[tokio::test]
async fn a_suffix_rule_admits_the_key_that_spells_it_byte_for_byte() {
    let emulator = Emulator::new();
    let account = engine::emulator_account_id();

    // Every row is written into one of the buckets ARMED names: a row naming any other would be
    // written into a bucket carrying no configuration at all, where an absence would hold for a
    // reason this suite is not about.
    for row in &ROWS {
        assert!(
            ARMED.iter().any(|armed| armed.bucket == row.bucket),
            "case {:?}: {:?} is no bucket this suite arms, so the row would prove nothing; the \
             armed buckets are {:?}",
            row.case,
            row.bucket,
            ARMED.iter().map(|armed| armed.bucket).collect::<Vec<_>>()
        );
    }

    install_pipelines(&emulator, account).await;

    // Every row's upload, in one pass, so the keys no configuration admits are already written
    // when the admitted ones are read back.
    for row in &ROWS {
        emulator
            .s3_ok(
                row.case,
                "PUT",
                &format!("/{}/{}", row.bucket, row.key),
                CSV_BODY.as_bytes(),
            )
            .await;
    }

    // The ADMITTED rows: the conversion the published event owes, with no further API call than
    // the write itself.
    for row in ROWS.iter().filter(|row| row.admitted) {
        let target = output_key(row.key);
        let served = converted_within(&emulator, row.case, row.bucket, &target).await;
        let recorded: Value = serde_json::from_str(&served).unwrap_or_else(|error| {
            panic!(
                "case {:?}: the converted object must carry the rows the handler read ({error}), \
                 got {served:?}",
                row.case
            )
        });
        assert_eq!(
            recorded,
            source_cells(),
            "case {:?}: expected the rows of the uploaded CSV, got {recorded}",
            row.case
        );
    }

    // And every other key reached the function not at all, however long this keeps looking — read
    // against a pipeline the rows above have already shown live and shown to have drained an
    // event. Each bucket is read on its own, so one bucket's conversion cannot stand in for the
    // other's.
    let expected: BTreeMap<&str, Vec<String>> = ARMED
        .iter()
        .map(|armed| {
            let mut keys: Vec<String> = ROWS
                .iter()
                .filter(|row| row.admitted && row.bucket == armed.bucket)
                .map(|row| output_key(row.key))
                .collect();
            keys.sort();
            (armed.bucket, keys)
        })
        .collect();
    let until = Instant::now() + QUIET_WINDOW;
    loop {
        for armed in &ARMED {
            let held = output_keys(&emulator, armed.case, armed.bucket).await;
            assert_eq!(
                Some(&held),
                expected.get(armed.bucket),
                "case {:?}: expected {:?} to hold exactly the conversions of the keys its rule \
                 {:?} admits, got {held:?}",
                armed.case,
                armed.bucket,
                armed.suffix
            );
        }
        if Instant::now() >= until {
            break;
        }
        tokio::time::sleep(LOOK).await;
    }
}
