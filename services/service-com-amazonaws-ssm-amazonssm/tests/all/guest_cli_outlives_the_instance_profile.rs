// SPDX-License-Identifier: CC0-1.0

//! What a managed node's guest HAS once its instance stops running as an IAM instance profile,
//! with Systems Manager, Amazon EC2, IAM, AWS STS and Amazon S3 on one engine
//! ([`super::ec2_instance_managed_nodes`]).
//!
//! RULE under test: the AWS CLI belongs to the IMAGE the machine runs ("the AWS CLI is
//! preinstalled on Amazon Linux 2023", Amazon Linux 2023 User Guide), so a guest provides the
//! program whether or not the machine holds a credential to sign a call with — what the
//! credential decides is what the command REPORTS. A machine whose instance profile is gone
//! locates none, so every command of the CLI reports that ("Unable to locate credentials") and
//! makes no call; none of them is answered the shell's report of a program it could not find,
//! and nothing a withheld call would have written lands.
//!
//! Its premise is the other half of the same rule: a managed node's REGISTRATION is not
//! withdrawn by its instance's profile going away. The states that make a node unreachable by
//! Run Command are its instance's lifecycle states (`SendCommand`'s `InvalidInstanceId`:
//! "the managed node isn't in a valid state. Valid states are: Running, Pending, Stopped, and
//! Stopping"), and an instance profile is none of them — so the node of a still-running
//! instance is still reported `Online` and still takes a command after the profile is gone.
//!
//! Why a client cares: removing an instance profile is how a client WITHDRAWS a machine's
//! credentials, and the only way to observe that from outside is to run something inside the
//! guest and read what it says. A guest that answers `command not found` leaves a client
//! unable to tell a machine whose credentials were withdrawn from one whose image ships no
//! CLI at all, and a node that drops off Run Command with the profile leaves no way to look
//! at the machine or to repair it.
//!
//! The rows differ along what the rule generalises over: the CLI command GROUP the line asks
//! for (the identity report, a parameter read, an object call, a high-level transfer) and,
//! for the premise, whether the machine carries an instance profile at that moment (none,
//! after the one it registered with was disassociated, and another one associated afterwards).

use serde_json::{json, Value};

use super::ec2_instance_managed_nodes::{
    launched_long_enough_ago, Emulator, AL2023_NAME_PATTERN, REGION,
};
use super::guest_instance_profile_identity::{online, profile_carrying_role, settled_invocation};

/// The bucket the object rows address.
const BUCKET: &str = "guest-cli-withdrawn-credentials";

/// What the CLI writes in FRONT of a diagnostic of its own: its program name and the severity.
/// Written out here rather than read off the implementation, so a wrong prefix there cannot
/// make this suite pass.
const DIAGNOSTIC_PREFIX: &str = "aws: [ERROR]: ";

/// What the CLI reports when it can locate no credential to sign with ("Unable to locate
/// credentials", AWS CLI), written out here for the same reason.
const NO_CREDENTIAL: &str = "Unable to locate credentials";

/// What a shell reports for a program it could not find, which is what the guest must NOT
/// answer for the CLI.
const NOT_FOUND: &str = "command not found";

/// The statuses the CLI exits with are its own per command group (AWS CLI return codes: "1 --
/// Limited errors" for a transfer that was not made, the API groups' own codes for a call that
/// was not carried out), so what every row of this suite pins is that the command FAILED and
/// what it said — which is what tells a credential-less machine from an absent program.
const COMMAND_SUCCEEDED: i64 = 0;

/// The parameter one row reads, which the store really holds: the only thing missing in that
/// row is the credential.
const PARAMETER: &str = "/fleet/withdrawn";

/// The keys the object rows address, which must hold nothing afterwards.
const API_KEY: &str = "withheld/api-object";
const TRANSFER_KEY: &str = "withheld/transferred-object";

/// The local path the transfer row carries, written by the line before it.
const PAYLOAD: &str = "/tmp/payload";

/// One row: the lines the script runs, and the whole line the guest must read back on standard
/// error.
struct Row {
    case: &'static str,
    commands: Vec<String>,
    said: String,
}

/// The rows: one per command group of the CLI, each asked for in a guest holding no credential.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the identity report, which is what a credential-chain probe runs",
            commands: vec!["aws sts get-caller-identity".to_string()],
            said: format!("{DIAGNOSTIC_PREFIX}{NO_CREDENTIAL}"),
        },
        Row {
            case: "a parameter read of a parameter the store really holds",
            commands: vec![format!(
                "aws ssm get-parameter --name {PARAMETER} --query Parameter.Value --output text"
            )],
            said: format!("{DIAGNOSTIC_PREFIX}{NO_CREDENTIAL}"),
        },
        Row {
            case: "an object call of the API group",
            commands: vec![format!(
                "aws s3api put-object --bucket {BUCKET} --key {API_KEY}"
            )],
            said: format!("{DIAGNOSTIC_PREFIX}{NO_CREDENTIAL}"),
        },
        Row {
            case: "a high-level transfer, which reports a transfer it did not make in its own \
                   words",
            commands: vec![
                format!("printf '%s' withheld > {PAYLOAD}"),
                format!("aws s3 cp {PAYLOAD} s3://{BUCKET}/{TRANSFER_KEY}"),
            ],
            said: format!(
                "upload failed: {PAYLOAD} to s3://{BUCKET}/{TRANSFER_KEY} {NO_CREDENTIAL}"
            ),
        },
    ]
}

/// Create the bucket the object rows address.
async fn bucket(emulator: &Emulator, case: &str) {
    let location = format!(
        "<CreateBucketConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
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

/// The association the instance `instance_id` runs its profile under, read the way a client
/// reads it before taking it away.
async fn association_of(emulator: &Emulator, case: &str, instance_id: &str) -> String {
    let body = emulator
        .ec2(
            case,
            "DescribeIamInstanceProfileAssociations",
            &[
                ("Filter.1.Name", "instance-id"),
                ("Filter.1.Value.1", instance_id),
            ],
        )
        .await;
    Emulator::answered(&body, "associationId").unwrap_or_else(|| {
        panic!("case {case:?}: the instance must run under an association: {body}")
    })
}

/// The node `instance_id` names as this endpoint reports it, or `None` when it reports none.
async fn reported_node(emulator: &Emulator, case: &str, instance_id: &str) -> Option<Value> {
    let (status, answered) = emulator
        .ssm(
            REGION,
            "DescribeInstanceInformation",
            &json!({"Filters": [{"Key": "InstanceIds", "Values": [instance_id]}]}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeInstanceInformation must be served, got {status}: {answered}"
    );
    answered["InstanceInformationList"]
        .as_array()
        .and_then(|nodes| nodes.first())
        .cloned()
}

/// RULE: a guest whose machine holds no credential still HAS the CLI — every group's command
/// reports that it located none, with no call made and nothing written.
#[tokio::test]
async fn the_guests_cli_reports_no_credential_once_the_profile_is_gone() {
    let case = "a node whose instance profile is disassociated while it runs";
    let role = "withdrawn-credentials-role";
    let emulator = Emulator::new();
    bucket(&emulator, case).await;
    let image = emulator.image(case, AL2023_NAME_PATTERN).await;
    let profile =
        profile_carrying_role(&emulator, case, "withdrawn-credentials-profile", role).await;
    let instance = emulator.launch(case, &image, Some(&profile)).await;
    emulator.launched_ago(&instance, launched_long_enough_ago());
    online(&emulator, case, &instance).await;
    let (status, answered) = emulator
        .ssm(
            REGION,
            "PutParameter",
            &json!({"Name": PARAMETER, "Type": "String", "Value": "on"}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutParameter must be served, got {status}: {answered}"
    );

    // The control: while the machine runs as its profile, the same program is answered the
    // session of the role that profile carries — so the rows below differ from this one in the
    // credential alone.
    let held = settled_invocation(
        &emulator,
        case,
        &instance,
        &["aws sts get-caller-identity --query Arn --output text".to_string()],
    )
    .await;
    let expected = format!(
        "arn:aws:sts::{}:assumed-role/{role}/{instance}",
        engine::emulator_account_id()
    );
    assert_eq!(
        held["StandardOutputContent"].as_str().map(str::trim),
        Some(expected.as_str()),
        "case {case:?}: expected the session of the node's own role, got {held}"
    );

    // The one change: the association the instance runs its profile under is taken away.
    let association = association_of(&emulator, case, &instance).await;
    emulator
        .ec2(
            case,
            "DisassociateIamInstanceProfile",
            &[("AssociationId", association.as_str())],
        )
        .await;

    for row in rows() {
        let invocation = settled_invocation(&emulator, row.case, &instance, &row.commands).await;
        assert_ne!(
            invocation["ResponseCode"].as_i64(),
            Some(COMMAND_SUCCEEDED),
            "case {:?}: expected the command to report that it made no call, got {invocation}",
            row.case
        );
        let written = invocation["StandardOutputContent"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            written, "",
            "case {:?}: a call that was not made writes nothing on standard output, got \
             {written:?}",
            row.case
        );
        let said = invocation["StandardErrorContent"]
            .as_str()
            .unwrap_or_default()
            .trim_end()
            .to_string();
        assert_eq!(
            said, row.said,
            "case {:?}: expected {:?} on standard error, got {said:?}",
            row.case, row.said
        );
        assert!(
            !said.contains(NOT_FOUND),
            "case {:?}: the guest's image ships the CLI, so no line of it may report a program \
             the shell could not find, got {said:?}",
            row.case
        );
    }

    // Nothing the withheld calls would have written landed: the object store holds neither key.
    for (why, key) in [
        ("the API group's write", API_KEY),
        ("the transfer", TRANSFER_KEY),
    ] {
        let (status, length, _) = emulator.s3_head(&format!("/{BUCKET}/{key}")).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected no object at {key}, which {why} never made, got {status} \
             (content length {length:?})"
        );
    }
}

/// RULE's premise: the node's registration is not withdrawn by the machine ceasing to carry
/// an instance profile — the still-running instance is still reported `Online` and still takes
/// a command, both while it carries none and once another profile is associated, and the
/// identity its guest's CLI reports follows whichever profile it carries NOW.
#[tokio::test]
async fn a_node_outlives_the_profile_its_agent_registered_with() {
    let case = "a node whose profile is taken away and given back";
    let emulator = Emulator::new();
    let image = emulator.image(case, AL2023_NAME_PATTERN).await;
    let first_role = "outlives-first-role";
    let profile = profile_carrying_role(&emulator, case, "outlives-first-profile", first_role).await;
    // The profile the machine is given back, carrying a role of its own: which identity the
    // guest signs as follows the association in force, not the one its agent registered with.
    let second_role = "outlives-second-role";
    let second_profile =
        profile_carrying_role(&emulator, case, "outlives-second-profile", second_role).await;
    let instance = emulator.launch(case, &image, Some(&profile)).await;
    emulator.launched_ago(&instance, launched_long_enough_ago());
    online(&emulator, case, &instance).await;

    let association = association_of(&emulator, case, &instance).await;
    emulator
        .ec2(
            case,
            "DisassociateIamInstanceProfile",
            &[("AssociationId", association.as_str())],
        )
        .await;

    // (what the row is, the identity the guest's CLI reports in it)
    let rows: [(&str, Option<&str>); 2] = [
        ("while the machine carries no instance profile", None),
        (
            "once another instance profile is associated with it",
            Some(second_role),
        ),
    ];
    for (row, signing_as) in rows {
        if signing_as.is_some() {
            emulator
                .ec2(
                    row,
                    "AssociateIamInstanceProfile",
                    &[
                        ("InstanceId", instance.as_str()),
                        ("IamInstanceProfile.Name", second_profile.as_str()),
                    ],
                )
                .await;
        }
        let node = reported_node(&emulator, row, &instance)
            .await
            .unwrap_or_else(|| {
                panic!("case {row:?}: expected {instance} to still be a managed node")
            });
        assert_eq!(
            node["PingStatus"].as_str(),
            Some("Online"),
            "case {row:?}: expected the node's agent to be reporting still, got {node}"
        );
        // And Run Command still reaches it: the send is served (the helper asserts it) and the
        // script the node ran is what the invocation reports.
        let invocation = settled_invocation(
            &emulator,
            row,
            &instance,
            &["printf 'reached %s\\n' \"$HOSTNAME\"".to_string()],
        )
        .await;
        assert_eq!(
            invocation["StandardOutputContent"].as_str().map(str::trim),
            Some(
                format!(
                    "reached {}",
                    node["ComputerName"].as_str().unwrap_or_default()
                )
                .as_str()
            ),
            "case {row:?}: expected the node's own script output, got {invocation}"
        );
        // ... and what its guest's CLI reports is the identity of the profile in force now:
        // the session of the role the current association carries, or that it located no
        // credential at all.
        let reported = reported_identity(&emulator, row, &instance).await;
        let expected = match signing_as {
            Some(role) => format!(
                "arn:aws:sts::{}:assumed-role/{role}/{instance}",
                engine::emulator_account_id()
            ),
            None => format!("{DIAGNOSTIC_PREFIX}{NO_CREDENTIAL}"),
        };
        assert_eq!(
            reported, expected,
            "case {row:?}: expected the guest's CLI to report {expected:?}, got {reported:?}"
        );
    }
}

/// What the guest's CLI reports for its own identity: the session ARN it printed on standard
/// output, or the line it wrote on standard error when it located no credential.
async fn reported_identity(emulator: &Emulator, case: &str, instance_id: &str) -> String {
    let invocation = settled_invocation(
        emulator,
        case,
        instance_id,
        &["aws sts get-caller-identity --query Arn --output text".to_string()],
    )
    .await;
    let written = invocation["StandardOutputContent"]
        .as_str()
        .unwrap_or_default()
        .trim()
        .to_string();
    if written.is_empty() {
        return invocation["StandardErrorContent"]
            .as_str()
            .unwrap_or_default()
            .trim_end()
            .to_string();
    }
    written
}
