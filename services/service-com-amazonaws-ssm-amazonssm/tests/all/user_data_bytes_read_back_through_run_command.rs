// SPDX-License-Identifier: CC0-1.0

//! The USER DATA a launch carried, read back OUT OF THE GUEST through Run Command — the flow a
//! client that bootstraps an instance and then checks, from the node itself, that the machine got
//! what the control plane was given depends on.
//!
//! RULE under test: **the bytes a launch is handed as "the user data to make available to the
//! instance" (`RunInstancesRequest$UserData`, a blob the wire carries base64-encoded) are kept
//! VERBATIM on that instance's own storage at cloud-init's user-data path, whatever form or size
//! that document has** — so a program inside the guest, a Run Command invocation among them,
//! reads back exactly the bytes the client submitted, and the control plane's own report of the
//! attribute agrees with them. A launch carrying no user data leaves no such file, which is what
//! makes the reading an observation rather than an invention.
//!
//! Why a client cares: every bootstrap pattern that depends on user data — node registration,
//! agent installation, configuration injection — is a program reading that payload back inside
//! the machine. A guest whose copy is absent or truncated leaves such a program with nothing,
//! and no call anywhere reports a failure.
//!
//! The rows differ along what the rule generalises over: the FORM of the document (a `#!`
//! script, a `#cloud-config`, a `#cloud-boothook`, and a form this emulator runs no program
//! for), the bytes it holds (punctuation a shell would act on, text outside ASCII, a document
//! with no trailing line terminator) and its SIZE (one line against several kilobytes). Each row
//! asserts the same four readings of one launch — the digest the guest computes over the kept
//! file, that file's size in bytes, its bytes themselves, and what
//! `DescribeInstanceAttribute(Attribute=userData)` reports — against the very bytes the launch
//! was handed, so a row passes only if the machine holds that document byte for byte.
//!
//! Every call goes through a front door: the launch and the attribute read over Amazon EC2's
//! `ec2Query` wire, the role, policy and instance profile over IAM's `awsQuery` wire, and
//! `DescribeInstanceInformation`, `SendCommand` and `GetCommandInvocation` over this service's
//! `awsJson1_1` wire. The harness, the instance-profile chain and the clock seams are the
//! sibling managed-node suites' ([`super::ec2_instance_managed_nodes`],
//! [`super::run_command_in_the_guest`], [`super::user_data_written_file_read_by_run_command`],
//! which asks what the boot PROGRAM wrote rather than what the payload itself was); this suite
//! adds only its own axis. Nothing here waits a fixed time: each owed instant is moved through
//! the store and each answer is looked at again until it is there.

use serde_json::Value;
use service_com_amazonaws_ec2_amazonec2 as ec2;
use sha2::{Digest as _, Sha256};

use crate::command_fan_out_per_node_invocations::online;
use crate::ec2_instance_managed_nodes::{
    launched_long_enough_ago, Emulator, Grant, AL2023_NAME_PATTERN, SSM_CORE_POLICY_ARN,
};
use crate::run_command_in_the_guest::{finish_due, finished, send};

/// The prefix each line the probe script writes carries, so a reading can be told from
/// everything else on the stream.
const MARKER: &str = "GUEST-UD";

/// The status a shell's reader answers for a path the machine does not hold.
const READ_FAILED: i64 = 1;

/// The lowercase hexadecimal SHA-256 of `bytes`, which is what the guest's own `sha256sum`
/// writes for a file holding them.
fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// The value the probe wrote for `reading`, or the empty string when it wrote none — the way
/// a client that frames its own answer between markers reads one back.
fn marker(written: &str, reading: &str) -> String {
    let prefix = format!("{MARKER} {reading} ");
    written
        .lines()
        .find_map(|line| line.strip_prefix(prefix.as_str()))
        .unwrap_or_default()
        .trim()
        .to_string()
}

/// One row: the payload the launch carries.
struct Row {
    case: &'static str,
    /// The bytes handed to the launch as its user data, before the encoding the wire adds.
    payload: String,
}

/// The rows of the table, built once so the long row can state its own size.
fn rows() -> Vec<Row> {
    // A document of several kilobytes: far longer than one line, and well inside both the
    // ceiling on the user data a launch admits and the ceiling on a document this emulator
    // reads a program out of
    // (`service_com_amazonaws_ec2_amazonec2::state::guest_user_data::MAX_GUEST_DOCUMENT_BYTES`).
    let long: String = (0..128)
        .map(|line| format!("echo line-{line:03} padded-with-{}\n", "x".repeat(16)))
        .collect();
    vec![
        Row {
            case: "a user-data script, which cloud-init runs once per instance",
            payload: "#!/bin/bash\necho ready > /tmp/ready\n".to_string(),
        },
        Row {
            case: "a cloud-config document",
            payload: "#cloud-config\nruncmd:\n  - echo from-runcmd\n".to_string(),
        },
        Row {
            case: "a boothook, which cloud-init runs on every boot",
            payload: "#cloud-boothook\n#!/bin/sh\necho from-the-boothook\n".to_string(),
        },
        Row {
            case: "a document in a form this emulator runs no program for",
            payload: "#include\nhttps://example.invalid/program\n".to_string(),
        },
        Row {
            case: "a payload carrying bytes a shell would act on",
            payload: "#!/bin/sh\necho 'alpha,beta;gamma=1 $(id) `date` \"quoted\"'\n".to_string(),
        },
        Row {
            case: "a payload of text outside ASCII",
            payload: "#!/bin/sh\n# h\u{e9}llo w\u{f6}rld \u{2705}\necho done\n".to_string(),
        },
        Row {
            case: "a payload with no trailing line terminator",
            payload: "#!/bin/sh\necho no-terminator".to_string(),
        },
        Row {
            case: "a payload of several kilobytes",
            payload: format!("#!/bin/sh\n{long}"),
        },
    ]
}

/// Launch one instance running as `profile` and carrying `user_data` when the case has any,
/// and answer the instance id — with its launch instant moved back past the registration span,
/// so the case waits on an answer rather than on a clock.
async fn launch(
    emulator: &Emulator,
    case: &str,
    image: &str,
    profile: &str,
    user_data: Option<&str>,
) -> String {
    let instance = emulator
        .launch_with_user_data(case, image, Some(profile), user_data)
        .await;
    emulator.launched_ago(&instance, launched_long_enough_ago());
    instance
}

/// Run `commands` in `instance`'s guest through Run Command and answer the finished
/// invocation.
///
/// The instant the run was owed is moved to now, so the case does not spend that span before it
/// looks at what the guest answered.
async fn run(emulator: &Emulator, case: &str, instance: &str, commands: &[&str]) -> Value {
    let command_id = send(emulator, case, instance, commands).await;
    finish_due(emulator, &command_id);
    finished(emulator, case, &command_id, instance).await
}

/// What `DescribeInstanceAttribute(Attribute=userData)` reports for `instance`: the attribute's
/// own value, as the control plane holds it.
async fn reported_user_data(emulator: &Emulator, case: &str, instance: &str) -> String {
    let body = emulator
        .ec2(
            case,
            "DescribeInstanceAttribute",
            &[("InstanceId", instance), ("Attribute", "userData")],
        )
        .await;
    Emulator::answered(&body, "value").unwrap_or_default()
}

/// RULE: the bytes a launch was handed as its user data are kept verbatim on the instance's own
/// storage, so a Run Command invocation reads back exactly them — and the attribute the control
/// plane reports stands for the same bytes.
#[tokio::test]
async fn an_invocation_reads_back_the_user_data_the_launch_was_handed() {
    let emulator = Emulator::new();
    let image = emulator
        .image("the user-data payload table", AL2023_NAME_PATTERN)
        .await;
    let profile = emulator
        .profile(
            "the user-data payload table",
            "user-data-payload-role",
            &Grant::Attached(SSM_CORE_POLICY_ARN),
        )
        .await;
    let path = ec2::state::GUEST_USER_DATA_PATH;

    // Every row's instance is launched first, so each one's registration and each one's boot are
    // owed before any of them is asked about.
    let rows = rows();
    let mut launched: Vec<(&Row, String)> = Vec::new();
    for row in &rows {
        let instance = launch(&emulator, row.case, &image, &profile, Some(&row.payload)).await;
        launched.push((row, instance));
    }

    for (row, instance) in &launched {
        let case = row.case;
        online(&emulator, case, instance).await;

        // What the guest itself makes of the file the init system kept: the digest over its
        // bytes and how many of them there are, framed so each reading is its own answer.
        let probe = run(
            &emulator,
            case,
            instance,
            &[
                &format!("echo \"{MARKER} DIGEST $(sha256sum {path} | cut -c1-64)\""),
                &format!("echo \"{MARKER} BYTES $(cat {path} | wc -c)\""),
            ],
        )
        .await;
        assert_eq!(
            probe["Status"].as_str(),
            Some("Success"),
            "case {case:?}: the probe of the kept user data must succeed, got {probe}"
        );
        let written = probe["StandardOutputContent"].as_str().unwrap_or_default();
        let expected = digest(row.payload.as_bytes());
        assert_eq!(
            marker(written, "DIGEST"),
            expected,
            "case {case:?}: expected the guest to digest the bytes the launch was handed \
             ({expected}), got {probe}"
        );
        assert_eq!(
            marker(written, "BYTES"),
            row.payload.len().to_string(),
            "case {case:?}: expected the kept file to hold the {} bytes the launch was handed, \
             got {probe}",
            row.payload.len()
        );

        // ... and the bytes themselves, which is the reading the digest stands for.
        let read = run(&emulator, case, instance, &[&format!("cat {path}")]).await;
        assert_eq!(
            read["ResponseCode"].as_i64(),
            Some(0),
            "case {case:?}: reading the kept user data exits cleanly, got {read}"
        );
        assert_eq!(
            read["StandardOutputContent"].as_str(),
            Some(row.payload.as_str()),
            "case {case:?}: expected the guest to hold the launch's own bytes at {path}, got \
             {read}"
        );

        // ... and the control plane reports the same document, in the encoding the API carries
        // it in.
        let reported = reported_user_data(&emulator, case, instance).await;
        assert_eq!(
            reported,
            ::aws_smithy_types::base64::encode(row.payload.as_str()),
            "case {case:?}: expected the attribute to report the submitted document, got \
             {reported:?}"
        );
    }
}

/// RULE's corollary: a launch carrying NO user data leaves the machine no such file, so the
/// read of it fails the way a shell's own reader fails for a path the machine does not hold.
#[tokio::test]
async fn a_guest_whose_launch_carried_no_user_data_holds_no_such_file() {
    let case = "a launch carrying no user data at all";
    let emulator = Emulator::new();
    let image = emulator.image(case, AL2023_NAME_PATTERN).await;
    let profile = emulator
        .profile(
            case,
            "user-data-absent-role",
            &Grant::Attached(SSM_CORE_POLICY_ARN),
        )
        .await;
    let instance = launch(&emulator, case, &image, &profile, None).await;
    let path = ec2::state::GUEST_USER_DATA_PATH;

    online(&emulator, case, &instance).await;
    let read = run(&emulator, case, &instance, &[&format!("cat {path}")]).await;
    assert_eq!(
        read["ResponseCode"].as_i64(),
        Some(READ_FAILED),
        "case {case:?}: expected the status a reader answers for a path the machine does not \
         hold, got {read}"
    );
    assert_eq!(
        read["StandardOutputContent"].as_str(),
        Some(""),
        "case {case:?}: a reader that read nothing wrote nothing, got {read}"
    );
    assert_eq!(
        read["StandardErrorContent"].as_str(),
        Some(format!("cat: {path}: No such file or directory\n").as_str()),
        "case {case:?}: expected the reader's own diagnostic, got {read}"
    );
}
