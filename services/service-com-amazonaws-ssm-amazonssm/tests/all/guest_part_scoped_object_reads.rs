// SPDX-License-Identifier: CC0-1.0

//! The PART-SCOPED object reads a program in a managed node's guest makes, driven end to end with
//! Systems Manager, Amazon EC2, IAM and Amazon S3 on one engine.
//!
//! RULE under test: THE GUEST'S `aws s3api` READS EVERY PARAMETER ITS COMMAND'S MODELLED INPUT
//! HAS AND DISPATCHES THE CALL WITH IT — so `--part-number` reaches the object store as
//! `partNumber`, and a part-scoped read is answered that PART's own `ContentLength` beside "the
//! count of parts this object has" (`HeadObjectOutput$PartsCount`, reported only where the object
//! was uploaded as a multipart upload). An invocation whose parameters the shim did not read is a
//! call nothing makes, which is the defect this suite pins: the program is installed in the guest,
//! so such a line can never be answered as a program the machine does not have.
//!
//! WHY IT MATTERS: a client that asks a managed node to inspect an object's multipart layout
//! before reducing it needs S3's answer or S3's error. A shell diagnostic carries no error code to
//! branch on, so the guest's retry and authorization logic cannot work at all, and a denial is
//! indistinguishable from a missing binary.
//!
//! Every call goes through a front door: `AmazonSSM.SendCommand` and
//! `AmazonSSM.GetCommandInvocation` over `awsJson1_1`, the instance over EC2's `ec2Query` wire,
//! its role and instance profile over IAM's `awsQuery` wire, and the bucket, the multipart upload
//! and the objects over Amazon S3's `restXml` wire. The node is the managed node the launched
//! instance became (`tests/all/ec2_instance_managed_nodes.rs`) and the send and the read are the
//! shared ones the sibling guest suites drive (`tests/all/run_command_in_the_guest.rs`).
//!
//! The rows span what the rule generalises over: which part of a multipart object is addressed
//! (the first, the short last one), a question about the whole object beside them, a part-scoped
//! question about an object ONE write stored, the two forms the answer is printed in, a read that
//! carries the part's bytes onto the machine, a part number the object has no part under, and a
//! key the instance role may not read at all — whose refusal names the session this guest's calls
//! are made as, the action it was refused and the object it addressed.

use serde_json::json;

use super::ec2_instance_managed_nodes::{
    launched_long_enough_ago, Emulator, Grant, AL2023_NAME_PATTERN, REGION, SSM_CORE_POLICY_ARN,
};
use super::run_command_in_the_guest::{finish_due, finished, send};

/// The bucket the objects this suite reads live in.
const BUCKET: &str = "guest-part-scoped-bucket";

/// The role the node runs as, which the refusal of a key outside its one grant names.
const ROLE: &str = "guest-part-scoped-role";

/// The XML namespace a client puts on an Amazon S3 request payload.
const S3_XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The key the MULTIPART object is stored under.
const MULTIPART_KEY: &str = "input/payload.bin";

/// The key an object ONE write stored is under, which reports no part count whatever a read asks
/// for.
const WHOLE_KEY: &str = "input/whole.bin";

/// A key OUTSIDE the one prefix the instance role may read, for the refusal the issue's own
/// scenario pairs with the part-scoped probe: the store's own `AccessDenied`, naming the session
/// that made the call.
const DENIED_KEY: &str = "denied/secret.bin";

/// The prefix the instance role's one grant covers.
const GRANTED_PREFIX: &str = "input/";

/// How many bytes the FIRST part of the multipart object holds: "Part size: 5 MiB to 5 GiB. There
/// is no minimum size limit on the last part of your multipart upload" (Amazon S3 User Guide,
/// Amazon S3 multipart upload limits), so every part but the last is at least this.
const FIRST_PART_BYTES: usize = 5 * 1024 * 1024;

/// What the LAST part holds, which that floor exempts — short, so the two parts answer different
/// lengths and a read of the wrong one cannot pass for a read of the right one.
const LAST_PART: &[u8] = b"the tail\n";

/// How many bytes the object ONE write stored holds.
const WHOLE_BYTES: usize = 1024;

/// A part number the object has NO part under, which S3 refuses rather than answers.
const ABSENT_PART: i32 = 9;

/// The status Amazon S3 refuses a read whose `partNumber` names no part of the object with:
/// `InvalidPartNumber`, carrying the fixed sentence that code publishes.
const ABSENT_PART_CODE: &str = "InvalidPartNumber";

/// The sentence that code carries, written out here rather than imported so the assertion cannot
/// agree with a constant that is wrong.
const ABSENT_PART_SENTENCE: &str = "The requested partnumber is not satisfiable";

/// The code a read the caller's policies do not allow is refused with.
const DENIED_CODE: &str = "AccessDenied";

/// What the CLI prints to standard error for a call the service refused: its own diagnostic
/// — the program's name, the severity, then the sentence — in front of "An error occurred
/// (<code>) when calling the <operation> operation: <message>". Written out here rather than
/// imported, so the assertion cannot agree with a wording that is wrong.
fn diagnosed_refusal(code: &str, operation: &str, message: &str) -> String {
    format!(
        "aws: [ERROR]: An error occurred ({code}) when calling the {operation} operation: {message}"
    )
}

/// The sentence Amazon S3 words a read no identity-based policy allows in: fixed text around the
/// session that made the call, the action it asked for and the object it named — every variable
/// part taken from the caller's own identity and from the request. `principal` is the session the
/// token service reports for this guest, so the two surfaces are compared against each other
/// rather than against an identity written out here.
fn not_authorized(principal: &str, key: &str) -> String {
    format!(
        "User: {principal} is not authorized to perform: s3:GetObject on resource: \
         \"arn:aws:s3:::{BUCKET}/{key}\" because no identity-based policy allows the \
         s3:GetObject action"
    )
}

/// The bytes an object of `count` bytes holds: a fixed pattern covering the whole byte range, zero
/// and `0xFF` included, so the object is bytes rather than text.
fn pattern(count: usize) -> Vec<u8> {
    (0..count)
        .map(|index| u8::try_from((index * 31 + 7) % 256).unwrap_or_default())
        .collect()
}

/// Launch an instance that becomes a managed node, running as a role that may read the bucket, and
/// answer its id.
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
                ("PolicyName", "guest-part-scoped-reads"),
                (
                    "PolicyDocument",
                    &json!({
                        "Version": "2012-10-17",
                        "Statement": [
                            {
                                "Effect": "Allow",
                                "Action": ["s3:GetObject"],
                                "Resource": format!("arn:aws:s3:::{BUCKET}/{GRANTED_PREFIX}*"),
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

/// Create the bucket the objects live in.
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

/// The text of the one `<name>` element of `document`, for reading an `UploadId` out of the answer
/// a multipart upload was initiated with.
fn element(document: &str, name: &str) -> String {
    document
        .split_once(&format!("<{name}>"))
        .and_then(|(_, rest)| rest.split_once(&format!("</{name}>")))
        .map(|(held, _)| held.to_string())
        .unwrap_or_default()
}

/// Store `contents` under `key` as ONE write.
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
        "case {case:?}: the object {key} must be stored, got {status}: {}",
        String::from_utf8_lossy(&body)
    );
}

/// Store the parts of `MULTIPART_KEY` as a GENUINE multipart upload, so the object really has the
/// parts a part-scoped read addresses.
async fn store_multipart(emulator: &Emulator, case: &str, parts: &[Vec<u8>]) {
    let (status, initiated) = emulator
        .s3(
            "POST",
            &format!("/{BUCKET}/{MULTIPART_KEY}?uploads"),
            "",
            "application/octet-stream",
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateMultipartUpload must be served, got {status}: {initiated}"
    );
    let upload_id = element(&initiated, "UploadId");
    assert!(
        !upload_id.is_empty(),
        "case {case:?}: the upload must be named, got {initiated}"
    );
    let mut named = String::new();
    for (index, part) in parts.iter().enumerate() {
        let number = index + 1;
        let (status, etag) = emulator
            .s3_bytes_etag(
                "PUT",
                &format!("/{BUCKET}/{MULTIPART_KEY}?partNumber={number}&uploadId={upload_id}"),
                part,
                "application/octet-stream",
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: UploadPart {number} must be served, got {status}"
        );
        let etag = etag.unwrap_or_else(|| {
            panic!("case {case:?}: UploadPart {number} must report an ETag, got {status}")
        });
        named.push_str(&format!(
            "<Part><PartNumber>{number}</PartNumber><ETag>{etag}</ETag></Part>"
        ));
    }
    let payload = format!("<CompleteMultipartUpload>{named}</CompleteMultipartUpload>");
    let (status, body) = emulator
        .s3(
            "POST",
            &format!("/{BUCKET}/{MULTIPART_KEY}?uploadId={upload_id}"),
            &payload,
            "application/xml",
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CompleteMultipartUpload must be served, got {status}: {body}"
    );
}

/// What the guest's program PRINTS, as the `name=value` lines it writes: one per reading the rows
/// below are about.
fn reported(written: &str, name: &str) -> String {
    written
        .lines()
        .find_map(|line| line.strip_prefix(&format!("{name}=")))
        .unwrap_or_default()
        .trim_end()
        .to_string()
}

/// RULE: `--part-number` reaches the object store, so a part-scoped read in the guest is answered
/// that part's own length and the object's part count — and a read the store refuses is answered
/// that store's own refusal, in the words the CLI reports one in, rather than a diagnostic of the
/// machine's shell.
#[tokio::test]
async fn a_part_scoped_read_in_the_guest_is_answered_by_the_object_store() {
    let case = "a guest reading one part of a multipart object";
    let emulator = Emulator::new();
    bucket(&emulator, case).await;
    let instance = node(&emulator, case, ROLE).await;

    let parts = vec![pattern(FIRST_PART_BYTES), LAST_PART.to_vec()];
    store_multipart(&emulator, case, &parts).await;
    store(&emulator, case, WHOLE_KEY, &pattern(WHOLE_BYTES)).await;
    store(&emulator, case, DENIED_KEY, &pattern(WHOLE_BYTES)).await;

    let head = |key: &str, part: Option<i32>, member: &str| {
        let scope = part.map_or_else(String::new, |part| format!(" --part-number {part}"));
        format!(
            "aws s3api head-object --bucket {BUCKET} --key {key}{scope} --region {REGION} \
             --query {member} --output text"
        )
    };
    let script = vec![
        "set -uo pipefail".to_string(),
        format!(
            "echo \"first_length=$({})\"",
            head(MULTIPART_KEY, Some(1), "ContentLength")
        ),
        format!(
            "echo \"first_count=$({})\"",
            head(MULTIPART_KEY, Some(1), "PartsCount")
        ),
        format!(
            "echo \"last_length=$({})\"",
            head(MULTIPART_KEY, Some(2), "ContentLength")
        ),
        format!(
            "echo \"last_count=$({})\"",
            head(MULTIPART_KEY, Some(2), "PartsCount")
        ),
        // A question about the WHOLE object answers the whole object's length and no part count:
        // "this value is only returned if you specify partNumber in your request".
        format!(
            "echo \"whole_length=$({})\"",
            head(MULTIPART_KEY, None, "ContentLength")
        ),
        format!(
            "echo \"whole_count=$({})\"",
            head(MULTIPART_KEY, None, "PartsCount")
        ),
        // ... and a part-scoped question about an object ONE write stored answers that object's
        // single part and still no count, since it was not uploaded as a multipart upload.
        format!(
            "echo \"single_length=$({})\"",
            head(WHOLE_KEY, Some(1), "ContentLength")
        ),
        format!(
            "echo \"single_count=$({})\"",
            head(WHOLE_KEY, Some(1), "PartsCount")
        ),
        // The default output format carries the same answer as a document, which is the form a
        // program that reads several members at once takes.
        format!(
            "echo \"document=$(aws s3api head-object --bucket {BUCKET} --key {MULTIPART_KEY} \
             --part-number 2 --region {REGION} --query PartsCount)\""
        ),
        // A READ scoped to one part carries that part's bytes onto the machine and nothing else.
        format!(
            "aws s3api get-object --bucket {BUCKET} --key {MULTIPART_KEY} --part-number 2 \
             --region {REGION} /tmp/part > /dev/null"
        ),
        "echo \"read_bytes=$(wc -c < /tmp/part)\"".to_string(),
        "echo \"read_text=$(cat /tmp/part)\"".to_string(),
        // ... and a number the object has no part under is the STORE's refusal, carried back with
        // the status the CLI gives a command a service refused.
        format!(
            "ABSENT=$(aws s3api head-object --bucket {BUCKET} --key {MULTIPART_KEY} \
             --part-number {ABSENT_PART} --region {REGION} 2>&1)"
        ),
        "echo \"absent_status=$?\"".to_string(),
        "echo \"absent=$ABSENT\"".to_string(),
        // ... and a key the instance role may NOT read is refused by the store too, naming the
        // session this guest's calls are made as — which the token service reports itself.
        format!(
            "echo \"whoami=$(aws sts get-caller-identity --region {REGION} --query Arn \
             --output text)\""
        ),
        format!(
            "DENIED_GET=$(aws s3api get-object --bucket {BUCKET} --key {DENIED_KEY} \
             --region {REGION} /tmp/denied 2>&1)"
        ),
        "echo \"denied_get_status=$?\"".to_string(),
        "echo \"denied_get=$DENIED_GET\"".to_string(),
        format!(
            "DENIED_HEAD=$(aws s3api head-object --bucket {BUCKET} --key {DENIED_KEY} \
             --region {REGION} 2>&1)"
        ),
        "echo \"denied_head_status=$?\"".to_string(),
        "echo \"denied_head=$DENIED_HEAD\"".to_string(),
    ];
    let commands: Vec<&str> = script.iter().map(String::as_str).collect();
    let command_id = send(&emulator, case, &instance, &commands).await;
    finish_due(&emulator, &command_id);
    let answered = finished(&emulator, case, &command_id, &instance).await;
    assert_eq!(
        (
            answered["Status"].as_str(),
            answered["ResponseCode"].as_i64(),
        ),
        (Some("Success"), Some(0)),
        "case {case:?}: every line of the program must run in the guest, got {answered}"
    );
    let written = answered["StandardOutputContent"]
        .as_str()
        .unwrap_or_default()
        .to_string();

    // WHO this guest's calls are made as, reported by the token service itself: the session the
    // refusals below have to name.
    let principal = reported(&written, "whoami");
    assert!(
        principal.contains(&format!("assumed-role/{ROLE}/{instance}")),
        "case {case:?}: expected the guest to run as the role the instance profile carries, got \
         {principal:?}"
    );

    // (case, the line the program printed, what the store answers for it)
    let rows: [(&str, &str, String); 17] = [
        (
            "the first part's own length",
            "first_length",
            FIRST_PART_BYTES.to_string(),
        ),
        ("the object's part count", "first_count", "2".to_string()),
        (
            "the short last part's own length",
            "last_length",
            LAST_PART.len().to_string(),
        ),
        (
            "the same count for the last part",
            "last_count",
            "2".to_string(),
        ),
        (
            "the whole object's length",
            "whole_length",
            (FIRST_PART_BYTES + LAST_PART.len()).to_string(),
        ),
        (
            "no count for a question naming no part",
            "whole_count",
            "None".to_string(),
        ),
        (
            "the single part of an object one write stored",
            "single_length",
            WHOLE_BYTES.to_string(),
        ),
        (
            "no count for an object no multipart upload assembled",
            "single_count",
            "None".to_string(),
        ),
        (
            "the same answer printed as the default format's document",
            "document",
            "2".to_string(),
        ),
        (
            "the bytes a part-scoped read carried onto the machine",
            "read_bytes",
            LAST_PART.len().to_string(),
        ),
        (
            "which are that part's own",
            "read_text",
            String::from_utf8_lossy(LAST_PART).trim_end().to_string(),
        ),
        (
            "the status a refused call gives the command",
            "absent_status",
            service_error_status().to_string(),
        ),
        (
            // The store's OWN code and sentence, in the words the CLI reports a refusal in — not
            // a diagnostic of the machine's shell, which carries no code to branch on at all.
            "the whole refusal of a part the object has no part under",
            "absent",
            diagnosed_refusal(ABSENT_PART_CODE, "HeadObject", ABSENT_PART_SENTENCE),
        ),
        (
            "the status a read the role may not make gives the command",
            "denied_get_status",
            service_error_status().to_string(),
        ),
        (
            "the whole refusal of a read no policy allows",
            "denied_get",
            diagnosed_refusal(
                DENIED_CODE,
                "GetObject",
                &not_authorized(&principal, DENIED_KEY),
            ),
        ),
        (
            "the same status for the question about it",
            "denied_head_status",
            service_error_status().to_string(),
        ),
        (
            "the whole refusal of the question about it",
            "denied_head",
            diagnosed_refusal(
                DENIED_CODE,
                "HeadObject",
                &not_authorized(&principal, DENIED_KEY),
            ),
        ),
    ];
    for (row, name, expected) in rows {
        let held = reported(&written, name);
        assert_eq!(
            held, expected,
            "case {row:?}: expected {name} to be {expected:?}, got {held:?} in {written:?}"
        );
    }

    assert!(
        !written.contains("command not found"),
        "case {case:?}: the CLI is installed in the guest, so no line of it may be answered as a \
         program the machine does not have, got {written:?}"
    );
}

/// The status the CLI exits with when "a request was made to the specified service but the service
/// returned an error" (AWS CLI return codes), read off the one statement of it this workspace has.
fn service_error_status() -> i32 {
    ::service_common::aws_s3_cli::API_SERVICE_ERROR
}
