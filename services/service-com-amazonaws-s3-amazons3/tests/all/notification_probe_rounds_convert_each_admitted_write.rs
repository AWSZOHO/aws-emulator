// SPDX-License-Identifier: CC0-1.0

//! What an armed Lambda notification configuration does over SUCCESSIVE ROUNDS of writes —
//! the shape a client probes a freshly armed pipeline in: a new key each round, beside keys
//! the filter rejects written again in every round.
//!
//! RULE: a bucket whose notification configuration names a Lambda function for an event class
//! decides each WRITE on its own — "the event types that you want Amazon S3 to publish"
//! together with the key-name `Filter` the configuration carries
//! (`PutBucketNotificationConfiguration`'s own documentation) — so once the configuration is
//! recorded it goes on publishing every later write whose key every rule of that filter admits,
//! however many rounds of writes have already been delivered and in whatever order the writes
//! of one round were made, and it publishes a key no rule admits not once however many times
//! that key is written. The objects the invoked handler leaves behind are therefore exactly one
//! conversion per admitted write and nothing else.
//!
//! The sibling suite [`crate::notification_lambda_handler_run`] pins which keys ONE round of
//! writes reaches the function through, and owns the emulator, the deployment package and the
//! converting handler this suite drives; [`crate::notification_covers_writes_after_it_is_recorded`]
//! pins the other edge of the configuration's life, and
//! [`crate::notification_pipeline_dismantling`] what the delivery does once a part of the
//! pipeline is taken away. What only this suite reaches is the SERIES: that round 3's write is
//! published as readily as round 1's, that a rejected key written in every round converts in
//! none of them, and that the output prefix holds the conversions of the admitted writes and
//! nothing else — an emulator that armed a configuration for one round, that let a rejected key
//! through on a later attempt, or that converted something no probe wrote would pass every other
//! notification suite in this crate. How many times ONE write is delivered is a count this
//! suite cannot see (a second delivery of one write overwrites the same derived object) and is
//! `core/router/tests/all/s3_notification_delivers_once_per_object_write.rs`'s, which counts the
//! invocations themselves.
//!
//! The rows differ along what the rule generalises over: the round the write is made in (first,
//! second, third), the ORDER the round makes its writes in (the rejected keys first, the
//! admitted keys first, the two interleaved), how deep under the prefix the admitted key sits,
//! and which rule of the filter a rejected key fails (the suffix's case, the prefix).
//!
//! Every absence is read only after an admitted key written LATER than the rejected write has
//! been converted, so an absence is the delivery Amazon S3 did not make rather than one it has
//! not made yet.
//!
//! Amazon S3, Lambda, IAM and the token service are mounted on ONE engine, exactly as
//! `core/router/src/lib.rs` mounts them, so the bucket this suite reads is the bucket the
//! handler wrote.

use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};

use crate::bucket_lifecycle::elements_of;
use crate::notification_lambda_handler_run::{
    converted_document, converted_key, lambda_configuration, package, Emulator, BUDGET,
    CONVERTED_PREFIX, CONVERTING_HANDLER, CSV_BODY, FUNCTIONS_URI, HANDLER, INVOKE_ACTION, LOOK,
    REGION, S3_PRINCIPAL,
};

/// The bucket, the function and the execution role this suite drives.
const BUCKET: &str = "notification-probe-rounds";
const FUNCTION: &str = "probe-round-converter";
const ROLE: &str = "probe-round-converter-role";
const ROLE_POLICY: &str = "convert";

/// The event class the configuration covers: the whole-type wildcard that stands for every way
/// an object is created (`smithy_query(query="shape",shape="Event")`), so the filter is the only
/// thing that can exclude a write.
const OBJECT_CREATED: &str = "s3:ObjectCreated:*";

/// The two keys EVERY round writes again and which no rule of the filter admits: one whose
/// suffix is spelled in another case, one under another prefix.
const REJECTED_KEYS: [(&str, &str); 2] = [
    ("the suffix spelled in another case", "raw/upper.CSV"),
    ("a key under another prefix", "staging/outside.csv"),
];

/// How long the rejected keys are watched for an arrival once every round has been delivered.
/// Read only after the last round's conversions, so the pipeline is known live and known to
/// have drained the events of that round by then.
const QUIET_WINDOW: Duration = Duration::from_secs(4);

/// The order one round makes its writes in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Order {
    /// The keys the filter rejects first, then the keys it admits.
    RejectedFirst,
    /// The keys the filter admits first, then the keys it rejects.
    AdmittedFirst,
    /// One admitted key, then the rejected keys, then the other admitted key.
    Interleaved,
}

/// One round of probe writes.
struct Round {
    case: &'static str,
    /// Which round this is, which is what the keys below are named for.
    number: usize,
    order: Order,
}

/// The rounds, in the order they run. The LAST one writes its rejected keys first, so the
/// barrier that follows covers every rejected write of the run: a rejected write made in an
/// earlier round precedes the admitted writes of the round after it.
const ROUNDS: [Round; 3] = [
    Round {
        case: "the first round, admitted keys first",
        number: 1,
        order: Order::AdmittedFirst,
    },
    Round {
        case: "a second round, its writes interleaved",
        number: 2,
        order: Order::Interleaved,
    },
    Round {
        case: "a third round, rejected keys first",
        number: 3,
        order: Order::RejectedFirst,
    },
];

/// The two keys round `number` writes that every rule of the filter admits: a flat one, and one
/// nested several elements deep under the prefix. Each round's keys are its own, so one round's
/// conversion can never stand in for another's.
fn admitted_keys(number: usize) -> [String; 2] {
    [
        format!("raw/probe-{number}.csv"),
        format!("raw/nested/{number}/deep-{number}.csv"),
    ]
}

/// Wait until the object at `key` is served, and answer what it held. A delivery is
/// asynchronous, so this waits for the CONDITION rather than for a span of this suite's own
/// choosing.
async fn converted_within(emulator: &Emulator, case: &str, key: &str) -> String {
    let deadline = Instant::now() + BUDGET;
    loop {
        let answer = emulator.s3("GET", &format!("/{BUCKET}/{key}"), &[]).await;
        if (200..300).contains(&answer.status) {
            return answer.body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the armed configuration never converted anything to {key:?} (last \
             read answered {} with {})",
            answer.status,
            answer.body
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// The keys the bucket holds under [`CONVERTED_PREFIX`], which is what the handler's own writes
/// left behind — read the way a client reads them, through the bucket's own listing.
async fn converted_keys(emulator: &Emulator, case: &str) -> Vec<String> {
    // The prefix travels on the query as a client sends it, with its separator escaped.
    let prefix = CONVERTED_PREFIX.replace('/', "%2F");
    let answer = emulator
        .s3(
            "GET",
            &format!("/{BUCKET}?list-type=2&prefix={prefix}"),
            &[],
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: ListObjectsV2 must succeed, got {} with {}",
        answer.status, answer.body
    );
    let mut keys = elements_of(&answer.body, "Key");
    keys.sort();
    keys
}

/// Write `key` with the CSV every object of this suite holds.
async fn written(emulator: &Emulator, case: &str, key: &str) {
    emulator
        .s3_ok(case, "PUT", &format!("/{BUCKET}/{key}"), CSV_BODY.as_bytes())
        .await;
}

/// Make the writes of one round, in the order that round asks for.
async fn make_round_writes(emulator: &Emulator, round: &Round) {
    let admitted = admitted_keys(round.number);
    match round.order {
        Order::RejectedFirst => {
            for (_, key) in REJECTED_KEYS {
                written(emulator, round.case, key).await;
            }
            for key in &admitted {
                written(emulator, round.case, key).await;
            }
        }
        Order::AdmittedFirst => {
            for key in &admitted {
                written(emulator, round.case, key).await;
            }
            for (_, key) in REJECTED_KEYS {
                written(emulator, round.case, key).await;
            }
        }
        Order::Interleaved => {
            written(emulator, round.case, &admitted[0]).await;
            for (_, key) in REJECTED_KEYS {
                written(emulator, round.case, key).await;
            }
            written(emulator, round.case, &admitted[1]).await;
        }
    }
}

/// Stand the estate up: the execution role the handler's own Amazon S3 calls are made as, the
/// function holding the converting handler, the grant Amazon S3 publishes under, the bucket, and
/// the configuration that arms it.
async fn install_pipeline(emulator: &Emulator, account: &str) {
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
                            "Resource": format!("arn:aws:s3:::{BUCKET}/*"),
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
                        .encode(package(CONVERTING_HANDLER)),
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

    // The grant S3 reads before it records the configuration: "in the case of Lambda
    // destinations, Amazon S3 verifies that the Lambda function permissions grant Amazon S3
    // permission to invoke the function from the Amazon S3 bucket"
    // (`PutBucketNotificationConfiguration`'s own documentation).
    let granted = emulator
        .lambda(
            "POST",
            &format!("{FUNCTIONS_URI}/{FUNCTION}/policy"),
            serde_json::to_vec(&json!({
                "StatementId": "s3-invoke",
                "Action": INVOKE_ACTION,
                "Principal": S3_PRINCIPAL,
                "SourceArn": format!("arn:aws:s3:::{BUCKET}"),
            }))
            .expect("the permission body serializes"),
        )
        .await;
    assert_eq!(
        granted.status, 201,
        "case \"setup\": AddPermission must succeed, got {} with {}",
        granted.status, granted.body
    );

    emulator
        .s3_ok("setup", "PUT", &format!("/{BUCKET}"), &[])
        .await;
    let function_arn = format!("arn:aws:lambda:{REGION}:{account}:function:{FUNCTION}");
    let configuration = lambda_configuration(&function_arn, OBJECT_CREATED);
    emulator
        .s3_ok(
            "setup",
            "PUT",
            &format!("/{BUCKET}?notification"),
            configuration.as_bytes(),
        )
        .await;
}

/// RULE: an armed configuration publishes every later write its filter admits, round after
/// round, and no write it does not — so the output prefix holds exactly one conversion per
/// admitted write.
#[tokio::test]
async fn every_probe_round_converts_its_admitted_writes_and_no_rejected_one() {
    let emulator = Emulator::new();
    let account = engine::emulator_account_id();
    install_pipeline(&emulator, account).await;

    // Round after round: the writes of the round, then the conversions each of its admitted
    // keys owes. A round whose write was not published would stop here, naming the round.
    let mut expected: Vec<String> = Vec::new();
    for round in &ROUNDS {
        make_round_writes(&emulator, round).await;
        for key in admitted_keys(round.number) {
            let target = converted_key(&key);
            let served = converted_within(&emulator, round.case, &target).await;
            let document: Value = serde_json::from_str(&served).unwrap_or_else(|error| {
                panic!(
                    "case {:?}: expected the handler's converted document for {key:?}, got \
                     {error} for {served:?}",
                    round.case
                )
            });
            assert_eq!(
                document,
                converted_document(),
                "case {:?}: expected {key:?} converted row for row, got {document}",
                round.case
            );
            expected.push(target);
        }
    }

    // Every rejected key was written in every round, each time before a later admitted write
    // that has since been converted, and is watched once more here: nothing may ever appear for
    // it.
    let until = Instant::now() + QUIET_WINDOW;
    loop {
        for (case, key) in REJECTED_KEYS {
            let target = converted_key(key);
            let answer = emulator
                .s3("GET", &format!("/{BUCKET}/{target}"), &[])
                .await;
            assert_eq!(
                answer.status, 404,
                "case {case:?}: {key:?} passes no rule of the filter in any round, so nothing \
                 may be written to {target:?}; the read answered {} with {}",
                answer.status, answer.body
            );
        }
        if Instant::now() >= until {
            break;
        }
        tokio::time::sleep(LOOK).await;
    }

    // And what the handler left behind is exactly the conversions of the admitted writes: no
    // round's key is missing, and no rejected key produced anything under the prefix the
    // conversions are written to.
    expected.sort();
    let listed = converted_keys(&emulator, "the whole run").await;
    assert_eq!(
        listed, expected,
        "case \"the whole run\": {CONVERTED_PREFIX:?} must hold exactly the conversions of the \
         admitted writes, got {listed:?}"
    );
}
