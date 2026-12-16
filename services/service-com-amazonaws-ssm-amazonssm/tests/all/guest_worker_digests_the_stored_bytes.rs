// SPDX-License-Identifier: CC0-1.0

//! The ANSWER an in-guest worker computes over an object it read: the digest of the stored
//! bytes and the salt its message carried — driven end to end with Systems Manager, Amazon EC2,
//! IAM, Amazon SQS and Amazon S3 on one engine.
//!
//! RULE under test: THE BYTES A PROGRAM IN THE GUEST READS BACK FOR AN OBJECT ARE THE BYTES THE
//! BUCKET HOLDS, whatever is in them — so the digest the worker computes over an input object
//! and the salt its job carried is the digest computed here over those same bytes, and not
//! merely a value of the right length.
//!
//! WHY IT MATTERS: a client that ships a worker to a machine it can only reach from inside the
//! VPC grades the worker by what it COMPUTED. A read that hands the program bytes of the right
//! length but the wrong content leaves every such answer wrong while every status, count and
//! size still looks right.
//!
//! Every call goes through a front door: `AmazonSSM.SendCommand` and
//! `AmazonSSM.GetCommandInvocation` over `awsJson1_1`, the instance over EC2's `ec2Query` wire,
//! its role and instance profile over IAM's `awsQuery` wire, the queue and its messages over
//! Amazon SQS's `awsJson1_0` wire and the objects over Amazon S3's `restXml` wire. The node is
//! the managed node the launched instance became (`tests/all/ec2_instance_managed_nodes.rs`) and
//! the send and the read are the shared ones the sibling guest suites drive
//! (`tests/all/run_command_in_the_guest.rs`).
//!
//! The jobs span what the rule generalises over: how many bytes the input holds, whether those
//! bytes are text at all, and how long the salt is. Each answer is compared against the digest
//! this suite computes itself, never against anything the guest reported.

use serde_json::{json, Value};
use sha2::Digest;

use super::ec2_instance_managed_nodes::{
    launched_long_enough_ago, Emulator, Grant, AL2023_NAME_PATTERN, REGION, SSM_CORE_POLICY_ARN,
};
use super::run_command_in_the_guest::{finish_due, finished, send};

/// The bucket the jobs' inputs are read from and their results written to.
const BUCKET: &str = "guest-worker-digest-bucket";

/// The XML namespace a client puts on an Amazon S3 request payload.
const S3_XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The prefixes the inputs are read from and the results written under.
const INPUT_PREFIX: &str = "in/";
const OUTPUT_PREFIX: &str = "out/";

/// How many passes over the queue the worker's loop makes: more than the one a receive of every
/// queued message needs, so the worker still drains the queue if one pass is handed fewer.
const WORKER_PASSES: usize = 6;

/// How long one pass asks the service to wait for a message. Short because the messages are
/// already on the queue when the worker runs; nothing here is timed.
const POLL_SECONDS: u32 = 1;

/// One job: its name, the bytes its input object holds and the salt its message carries.
struct Job {
    name: &'static str,
    input: Vec<u8>,
    salt: String,
}

/// The bytes an input object of `count` bytes holds: a fixed pattern that covers the whole byte
/// range, zero and `0xFF` included, so an input of any size is bytes rather than text.
fn pattern(count: usize) -> Vec<u8> {
    (0..count)
        .map(|index| u8::try_from((index * 37 + 11) % 256).unwrap_or_default())
        .collect()
}

/// The jobs one worker drains, differing along what the rule generalises over.
fn jobs() -> Vec<Job> {
    vec![
        Job {
            name: "job-text",
            input: b"the first job's input\n".to_vec(),
            salt: "salt-00".to_string(),
        },
        Job {
            // The shape the recorded in-guest jobs have: a few kibibytes of bytes that are no
            // text at all, under a salt of its own.
            name: "job-bytes",
            input: pattern(4096),
            salt: "a".repeat(42),
        },
        Job {
            // Past the bytes one receive, one answer and one digest block come to, so a read cut
            // short anywhere would show here.
            name: "job-large",
            input: pattern(70_000),
            salt: "s".to_string(),
        },
        Job {
            name: "job-utf8",
            input: "テキストの入力".repeat(8).into_bytes(),
            salt: "salt-with-a-longer-tail".to_string(),
        },
    ]
}

/// Launch an instance that becomes a managed node, running as a role that may read and write the
/// bucket and work the queue, and answer its id.
async fn node(emulator: &Emulator, case: &str, role: &str) -> String {
    let profile = emulator
        .profile(case, role, &Grant::Attached(SSM_CORE_POLICY_ARN))
        .await;
    emulator
        .iam(
            case,
            "PutRolePolicy",
            &[
                ("RoleName", role),
                ("PolicyName", "guest-worker-digest"),
                (
                    "PolicyDocument",
                    &json!({
                        "Version": "2012-10-17",
                        "Statement": [
                            {
                                "Effect": "Allow",
                                "Action": ["s3:GetObject", "s3:PutObject"],
                                "Resource": format!("arn:aws:s3:::{BUCKET}/*"),
                            },
                            {
                                "Effect": "Allow",
                                "Action": ["s3:ListBucket"],
                                "Resource": format!("arn:aws:s3:::{BUCKET}"),
                            },
                            {
                                "Effect": "Allow",
                                "Action": ["sqs:ReceiveMessage", "sqs:DeleteMessage"],
                                "Resource": "arn:aws:sqs:*:*:*",
                            },
                        ],
                    })
                    .to_string(),
                ),
            ],
        )
        .await;
    let image = emulator.image(case, AL2023_NAME_PATTERN).await;
    let instance = emulator.launch(case, &image, Some(&profile)).await;
    emulator.launched_ago(&instance, launched_long_enough_ago());
    let reported = emulator.nodes(case, REGION).await;
    assert!(
        reported.contains_key(&instance),
        "case {case:?}: the launched instance must become a managed node first, got {:?}",
        reported.keys().collect::<Vec<_>>()
    );
    instance
}

/// Create the bucket the jobs are read from and written to.
async fn bucket(emulator: &Emulator, case: &str) {
    let location = format!(
        "<CreateBucketConfiguration xmlns=\"{S3_XMLNS}\">\
         <LocationConstraint>{REGION}</LocationConstraint></CreateBucketConfiguration>"
    );
    let (status, body) = emulator
        .s3("PUT", &format!("/{BUCKET}"), &location, "application/xml")
        .await;
    assert!(
        (200..300).contains(&status),
        "case {case:?}: CreateBucket must be served, got {status}: {body}"
    );
}

/// Store `contents` under `key` — the BYTES themselves, which is what the rule is about.
async fn store(emulator: &Emulator, case: &str, key: &str, contents: &[u8]) {
    let (status, body) = emulator
        .s3_bytes(
            "PUT",
            &format!("/{BUCKET}/{key}"),
            contents,
            "application/octet-stream",
        )
        .await;
    assert!(
        (200..300).contains(&status),
        "case {case:?}: the input object {key} must be stored, got {status}: {}",
        String::from_utf8_lossy(&body)
    );
}

/// The WORKER the script ships to the guest: a program that makes several passes over the queue
/// and, for each message it is handed, reads the job's input object, writes ONE result object
/// holding the digest it computed over those bytes and the salt, and deletes the message.
fn worker_script(url: &str) -> Vec<String> {
    let mut lines = vec!["set -e".to_string(), "python3 - <<'PY'".to_string()];
    lines.extend([
        "import hashlib".to_string(),
        "import json".to_string(),
        "import boto3".to_string(),
        format!("QUEUE = {url:?}"),
        format!("BUCKET = {BUCKET:?}"),
        format!("OUTPUT = {OUTPUT_PREFIX:?}"),
        format!("PASSES = {WORKER_PASSES}"),
        format!("WAIT = {POLL_SECONDS}"),
        "objects = boto3.client('s3')".to_string(),
        "queues = boto3.client('sqs')".to_string(),
        "done = []".to_string(),
        "for _ in range(PASSES):".to_string(),
        "    answered = queues.receive_message(".to_string(),
        "        QueueUrl=QUEUE, WaitTimeSeconds=WAIT, MaxNumberOfMessages=10)".to_string(),
        "    for message in answered.get('Messages', []):".to_string(),
        "        job = json.loads(message['Body'])".to_string(),
        "        read = objects.get_object(Bucket=BUCKET, Key=job['input_key'])".to_string(),
        "        held = read['Body'].read()".to_string(),
        "        digest = hashlib.sha256(held + job['salt'].encode()).hexdigest()".to_string(),
        "        body = 'sha256=' + digest + ' bytes=' + str(len(held) + len(job['salt']))"
            .to_string(),
        "        objects.put_object(".to_string(),
        "            Bucket=BUCKET, Key=OUTPUT + job['job'] + '.out', Body=body.encode())"
            .to_string(),
        "        queues.delete_message(".to_string(),
        "            QueueUrl=QUEUE, ReceiptHandle=message['ReceiptHandle'])".to_string(),
        "        done.append({'job': job['job'], 'bytes': len(held)})".to_string(),
        "print(json.dumps({'done': done}))".to_string(),
    ]);
    lines.push("PY".to_string());
    lines
}

/// Send the worker to the node, look at the invocation until it ends and answer the document it
/// printed — asserting first that the invocation reports the guest's own success.
async fn worker_report(emulator: &Emulator, case: &str, instance: &str, url: &str) -> Value {
    let script = worker_script(url);
    let commands: Vec<&str> = script.iter().map(String::as_str).collect();
    let command_id = send(emulator, case, instance, &commands).await;
    finish_due(emulator, &command_id);
    let answered = finished(emulator, case, &command_id, instance).await;
    assert_eq!(
        (
            answered["Status"].as_str(),
            answered["ResponseCode"].as_i64(),
            answered["StandardErrorContent"].as_str(),
        ),
        (Some("Success"), Some(0), Some("")),
        "case {case:?}: expected the worker to run to its end in the guest, got {answered}"
    );
    let written = answered["StandardOutputContent"]
        .as_str()
        .unwrap_or_default();
    let line = written
        .lines()
        .rfind(|line| !line.trim().is_empty())
        .unwrap_or_default();
    serde_json::from_str(line).unwrap_or_else(|error| {
        panic!("case {case:?}: expected the worker's own JSON line, got {written:?}: {error}")
    })
}

/// The bytes the bucket holds under `key`, and `None` for a key it holds nothing under.
async fn stored(emulator: &Emulator, key: &str) -> Option<String> {
    let (status, body) = emulator
        .s3(
            "GET",
            &format!("/{BUCKET}/{key}"),
            "",
            "application/octet-stream",
        )
        .await;
    (status == 200).then_some(body)
}

/// The digest of `input` alone, computed here: the value every reading of those bytes in the
/// guest has to come to.
fn digest_of(input: &[u8]) -> String {
    let mut hasher = ::sha2::Sha256::new();
    hasher.update(input);
    format!("{:x}", hasher.finalize())
}

/// RULE: the bytes a transfer leaves on the machine are the object's own, so every reading of
/// that file in the guest — the interpreter's and the shell's own digest utility — digests to the
/// value computed here over the stored bytes.
#[tokio::test]
async fn the_file_a_transfer_left_digests_to_the_stored_bytes() {
    let case = "a job that fetches its input onto the machine";
    let emulator = Emulator::new();
    bucket(&emulator, case).await;
    let instance = node(&emulator, case, "guest-transfer-digest-role").await;

    let input = pattern(4096);
    let key = format!("{INPUT_PREFIX}fetched");
    store(&emulator, case, &key, &input).await;

    let script = vec![
        "set -uo pipefail".to_string(),
        format!(
            "aws s3api get-object --bucket {BUCKET} --key {key} --region {REGION} /tmp/src \
             > /dev/null"
        ),
        "python3 - <<'PY'".to_string(),
        "import hashlib".to_string(),
        "with open('/tmp/src', 'rb') as fh:".to_string(),
        "    held = fh.read()".to_string(),
        "print(hashlib.sha256(held).hexdigest(), len(held))".to_string(),
        "PY".to_string(),
        "sha256sum /tmp/src".to_string(),
        // The other spelling of the same reading: the file standard input was redirected from is
        // the same file the operand names.
        "sha256sum < /tmp/src".to_string(),
    ];
    let commands: Vec<&str> = script.iter().map(String::as_str).collect();
    let command_id = send(&emulator, case, &instance, &commands).await;
    finish_due(&emulator, &command_id);
    let answered = finished(&emulator, case, &command_id, &instance).await;
    assert_eq!(
        (
            answered["Status"].as_str(),
            answered["ResponseCode"].as_i64(),
            answered["StandardErrorContent"].as_str(),
        ),
        (Some("Success"), Some(0), Some("")),
        "case {case:?}: expected the transfer and both readings to run, got {answered}"
    );
    let written = answered["StandardOutputContent"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let expected = digest_of(&input);
    let interpreter = written.lines().next().unwrap_or_default();
    assert_eq!(
        interpreter,
        format!("{expected} {}", input.len()),
        "case {case:?}: expected the interpreter to read the stored bytes, got {written:?}"
    );
    let utility = written.lines().nth(1).unwrap_or_default();
    assert_eq!(
        utility,
        format!("{expected}  /tmp/src"),
        "case {case:?}: expected the digest utility to digest the file's own bytes, got \
         {written:?}"
    );
    let redirected = written.lines().nth(2).unwrap_or_default();
    assert_eq!(
        redirected,
        format!("{expected}  -"),
        "case {case:?}: expected the same digest of the file standard input was redirected from, \
         got {written:?}"
    );
}

/// The answer the worker's program computes for a job, computed here independently: the digest of
/// the input object's bytes followed by the salt the message carried, and how many bytes that is.
fn answer_for(input: &[u8], salt: &str) -> String {
    let mut hasher = ::sha2::Sha256::new();
    hasher.update(input);
    hasher.update(salt.as_bytes());
    let digest = hasher.finalize();
    format!("sha256={digest:x} bytes={}", input.len() + salt.len())
}

/// RULE: every result object holds the digest of the bytes the bucket holds for that job's input
/// and the salt its message carried.
#[tokio::test]
async fn every_result_object_holds_the_digest_of_the_bytes_the_bucket_holds() {
    let case = "a worker draining one queue";
    let emulator = Emulator::new();
    bucket(&emulator, case).await;
    let instance = node(&emulator, case, "guest-worker-digest-role").await;
    let created = emulator
        .sqs(
            case,
            "CreateQueue",
            &json!({"QueueName": "guest-worker-digest-jobs"}),
        )
        .await;
    let url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateQueue must answer a URL: {created}"))
        .to_string();

    let jobs = jobs();
    for job in &jobs {
        let key = format!("{INPUT_PREFIX}{}", job.name);
        store(&emulator, case, &key, &job.input).await;
        emulator
            .sqs(
                case,
                "SendMessage",
                &json!({
                    "QueueUrl": url,
                    "MessageBody": json!({
                        "job": job.name,
                        "input_key": key,
                        "salt": job.salt,
                    })
                    .to_string(),
                }),
            )
            .await;
    }

    let report = worker_report(&emulator, case, &instance, &url).await;

    // The worker did every job, and read as many bytes for each as the bucket holds for it.
    for job in &jobs {
        let read = report["done"]
            .as_array()
            .and_then(|done| {
                done.iter()
                    .find(|held| held["job"].as_str() == Some(job.name))
            })
            .cloned()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected the worker to report {:?} done, got {report}",
                    job.name
                )
            });
        assert_eq!(
            read["bytes"].as_u64(),
            Some(job.input.len() as u64),
            "case {case:?}: expected the worker to read the {} bytes the bucket holds for {:?}, \
             got {read}",
            job.input.len(),
            job.name
        );
    }

    // ... and each result object holds the answer computed HERE over those same bytes: a digest
    // of the right length over the wrong content is exactly what this rule is about.
    for job in &jobs {
        let expected = answer_for(&job.input, &job.salt);
        let held = stored(&emulator, &format!("{OUTPUT_PREFIX}{}.out", job.name)).await;
        assert_eq!(
            held.as_deref(),
            Some(expected.as_str()),
            "case {case:?}: expected the result object of {:?} to hold the digest of the stored \
             bytes and its salt, got {held:?}",
            job.name
        );
    }
}
