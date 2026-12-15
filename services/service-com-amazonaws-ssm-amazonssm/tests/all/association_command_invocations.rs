// SPDX-License-Identifier: CC0-1.0

//! The Run Command COMMAND a State Manager association's run is — driven end to end over each
//! service's own wire, with Systems Manager, Amazon EC2 and IAM on one engine
//! ([`super::ec2_instance_managed_nodes`]).
//!
//! RULE under test: **State Manager applies a COMMAND document to the nodes an association's
//! run reached by running it on each of them through Run Command, so that application is a
//! command invocation of that document on that node** — "an invocation is a copy of a command
//! sent to a specific managed node" (`CommandInvocation`) — reported by
//! `ListCommandInvocations` and `GetCommandInvocation` under a command of that document, and
//! reaching a terminal `CommandInvocationStatus` with what the document's script wrote in the
//! guest. A document whose run this service performs in its own store instead of in a node's
//! guest — the patch-baseline document, whose steps declare no script — is applied without any
//! such command.
//!
//! Why it matters: a client that deployed an association and waits for it to have been applied
//! on a node reads that node's invocation; an association that reports a run Run Command holds
//! nothing for leaves that client waiting for a record nothing ever writes.
//!
//! The rows differ along what the rule generalises over: the document the association applies
//! (one Systems Manager publishes, one the caller created, and the patch-baseline document
//! whose run is performed elsewhere) and the form in which the association names the node it
//! runs on (a tag criterion, a node-id criterion, and the deprecated `InstanceId` member).
//!
//! Nothing here waits a fixed time: a run's span and an invocation's are stored due instants,
//! which a case moves into the past through the store the way this crate's other clock-owed
//! suites do, and every read LOOKS AGAIN until the condition holds or a generous deadline
//! passes.

use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};

use super::ec2_instance_managed_nodes::{
    launched_long_enough_ago, Emulator, Grant, AL2023_NAME_PATTERN, REGION, SSM_CORE_POLICY_ARN,
};

/// The documents Systems Manager PUBLISHES that the rows apply: the command document that runs
/// a shell script on a node, and the one Patch Manager uses, whose one step declares the
/// patch-baseline operation rather than a script.
const RUN_SHELL_SCRIPT: &str = "AWS-RunShellScript";
const RUN_PATCH_BASELINE: &str = "AWS-RunPatchBaseline";

/// The tag key the tag-targeted rows name, and the value their instance carries.
const TAG_KEY: &str = "CommandEstate";
const TAG_VALUE: &str = "estate-7c31a9";

/// The marker the shell rows have their script echo, which is what proves the script itself ran
/// in the node's guest rather than a status being reported for work nothing did.
const MARKER: &str = "association-applied";

/// How long a case looks for an invocation to settle, far longer than any span the clock owes
/// one, so the case does not depend on how fast the host runs.
const DEADLINE: Duration = Duration::from_secs(60);

/// How long one look-again cycle pauses.
const POLL_PAUSE: Duration = Duration::from_millis(50);

/// The terminal status the application of a document that ran reaches
/// (`CommandInvocationStatus`).
const SUCCESS: &str = "Success";

/// How a row names the node its association runs on.
enum Names {
    /// A tag criterion, which is how a template targets an estate.
    Tag,
    /// A node-id criterion.
    NodeId,
    /// The deprecated `InstanceId` member, which pairs the association with one node.
    DeprecatedMember,
}

/// One row: the document an association applies, how it names its node, and whether applying it
/// is a Run Command command at all.
struct Row {
    case: &'static str,
    /// The document the association applies; `None` for a row that creates one of its own.
    published: Option<&'static str>,
    names: Names,
    /// Whether the application is delivered to the node's guest as a command.
    sends_a_command: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "the published shell document, applied by a tag criterion",
        published: Some(RUN_SHELL_SCRIPT),
        names: Names::Tag,
        sends_a_command: true,
    },
    Row {
        case: "a document the caller created, applied by a node-id criterion",
        published: None,
        names: Names::NodeId,
        sends_a_command: true,
    },
    Row {
        case: "the published shell document, applied to the node the deprecated member names",
        published: Some(RUN_SHELL_SCRIPT),
        names: Names::DeprecatedMember,
        sends_a_command: true,
    },
    Row {
        case: "the patch-baseline document, whose run this service performs in its own store",
        published: Some(RUN_PATCH_BASELINE),
        names: Names::Tag,
        sends_a_command: false,
    },
];

/// The content of the command document a row creates for itself: one step whose plugin runs a
/// shell script, with the lines to run taken from the document's own parameter — the shape
/// `AWS-RunShellScript` is published in, written at schema 2.2.
fn created_content() -> String {
    json!({
        "schemaVersion": "2.2",
        "description": "echo a marker on the estate's managed nodes",
        "parameters": {
            "commands": {
                "type": "StringList",
                "description": "(Required) The commands to run.",
            }
        },
        "mainSteps": [{
            "action": "aws:runShellScript",
            "name": "runEcho",
            "inputs": { "runCommand": ["{{ commands }}"] },
        }],
    })
    .to_string()
}

#[tokio::test]
async fn an_association_run_of_a_command_document_is_a_command_invocation_on_each_node() {
    for row in ROWS {
        let case = row.case;
        let emulator = Emulator::new();
        let image = emulator.image(case, AL2023_NAME_PATTERN).await;
        let profile = emulator
            .profile(
                case,
                "command-estate-role",
                &Grant::Attached(SSM_CORE_POLICY_ARN),
            )
            .await;
        let instance = launch_tagged(&emulator, case, &image, &profile).await;
        // The node has been up long enough for its agent to have registered and its guest to
        // have come up, which is what makes it a node a run reaches and a command is delivered
        // to.
        emulator.launched_ago(&instance, launched_long_enough_ago());
        let document = match row.published {
            Some(published) => published.to_string(),
            None => created_document(&emulator, case).await,
        };
        let association = created(&emulator, case, row, &document, &instance).await;
        // The run the create dispatched is one the clock has brought to its end, so the case is
        // about WHAT that run applied rather than spent waiting the span out.
        finish_the_run(&emulator, case, &association);

        if !row.sends_a_command {
            // The association still settles — its run applied the document on the node — and
            // Run Command holds nothing for it, because nothing was delivered to a guest.
            let overview = settled_overview(&emulator, case, &association).await;
            assert_eq!(
                overview["Status"].as_str(),
                Some(SUCCESS),
                "case {case:?}: expected the association's own run to settle, got {overview}"
            );
            let reported = invocations(&emulator, case, &instance).await;
            assert!(
                reported.is_empty(),
                "case {case:?}: expected no command invocation for a document whose run is \
                 performed in this service's own store, got {reported:?}"
            );
            continue;
        }

        let settled = settled_invocation(&emulator, case, &instance).await;
        assert_eq!(
            settled["Status"].as_str(),
            Some(SUCCESS),
            "case {case:?}: expected the application to reach {SUCCESS}, got {settled}"
        );
        assert_eq!(
            settled["DocumentName"].as_str(),
            Some(document.as_str()),
            "case {case:?}: expected the invocation of the document the association applies, \
             got {settled}"
        );
        assert_eq!(
            settled["InstanceId"].as_str(),
            Some(instance.as_str()),
            "case {case:?}: expected the invocation of the node the run reached, got {settled}"
        );
        let command_id = settled["CommandId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the invocation must name its command"))
            .to_string();
        assert_eq!(
            command_id.len(),
            36,
            "case {case:?}: expected the modelled CommandId form, got {command_id:?}"
        );

        // The script of that document really ran in the node's guest: what the invocation
        // reports is what the guest wrote.
        let (status, answered) = emulator
            .ssm(
                REGION,
                "GetCommandInvocation",
                &json!({"CommandId": command_id, "InstanceId": instance}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetCommandInvocation must be served, got {status}: {answered}"
        );
        assert_eq!(
            answered["Status"].as_str(),
            Some(SUCCESS),
            "case {case:?}: expected the invocation read to agree, got {answered}"
        );
        assert_eq!(
            answered["ResponseCode"].as_i64(),
            Some(0),
            "case {case:?}: expected the script's own exit code, got {answered}"
        );
        let wrote = answered["StandardOutputContent"]
            .as_str()
            .unwrap_or_default();
        assert!(
            wrote.contains(MARKER),
            "case {case:?}: expected what the script echoed in the guest, got {answered}"
        );

        // ... and the command it belongs to is the one State Manager sent, carrying the
        // association's own parameters.
        let command = sent_command(&emulator, case, &command_id).await;
        assert_eq!(
            command["DocumentName"].as_str(),
            Some(document.as_str()),
            "case {case:?}: expected the command of that document, got {command}"
        );
        if matches!(row.names, Names::DeprecatedMember) {
            assert_eq!(
                command["InstanceIds"],
                json!([instance]),
                "case {case:?}: expected the command to name the node it was requested \
                 against, got {command}"
            );
        }

        // Reading again sends nothing further: the run carries the command it was sent as, so
        // two reads of the node's invocations report the one application.
        let again = invocations(&emulator, case, &instance).await;
        assert_eq!(
            again.len(),
            1,
            "case {case:?}: expected the one application of the run, got {again:?}"
        );
    }
}

/// Launch one instance running as `profile` and carrying the tag the tag-targeted rows name, as
/// the instance id Amazon EC2 minted.
async fn launch_tagged(emulator: &Emulator, case: &str, image_id: &str, profile: &str) -> String {
    let body = emulator
        .ec2(
            case,
            "RunInstances",
            &[
                ("ImageId", image_id),
                ("InstanceType", "t3.micro"),
                ("MinCount", "1"),
                ("MaxCount", "1"),
                ("IamInstanceProfile.Name", profile),
                ("TagSpecification.1.ResourceType", "instance"),
                ("TagSpecification.1.Tag.1.Key", TAG_KEY),
                ("TagSpecification.1.Tag.1.Value", TAG_VALUE),
            ],
        )
        .await;
    Emulator::answered(&body, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: RunInstances must mint an instance: {body}"))
}

/// Create the command document a row applies, as the name it was created under.
async fn created_document(emulator: &Emulator, case: &str) -> String {
    let name = "EstateEcho";
    let (status, answered) = emulator
        .ssm(
            REGION,
            "CreateDocument",
            &json!({
                "Name": name,
                "DocumentType": "Command",
                "DocumentFormat": "JSON",
                "Content": created_content(),
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateDocument must be served, got {status}: {answered}"
    );
    name.to_string()
}

/// Create the association a row describes, as the id the create minted.
async fn created(
    emulator: &Emulator,
    case: &str,
    row: &Row,
    document: &str,
    instance: &str,
) -> String {
    let mut request = json!({ "Name": document });
    // The patch-baseline document takes the operation it performs rather than a script.
    if row.published == Some(RUN_PATCH_BASELINE) {
        request["Parameters"] = json!({"Operation": ["Scan"]});
    } else {
        request["Parameters"] = json!({"commands": [format!("echo {MARKER}")]});
    }
    match row.names {
        Names::Tag => {
            request["Targets"] = json!([{"Key": format!("tag:{TAG_KEY}"), "Values": [TAG_VALUE]}]);
        }
        Names::NodeId => {
            request["Targets"] = json!([{"Key": "InstanceIds", "Values": [instance]}]);
        }
        Names::DeprecatedMember => {
            request["InstanceId"] = json!(instance);
        }
    }
    let (status, answered) = emulator.ssm(REGION, "CreateAssociation", &request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateAssociation must be served, got {status}: {answered}"
    );
    answered["AssociationDescription"]["AssociationId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the create must mint an id: {answered}"))
        .to_string()
}

/// The command invocations Systems Manager reports for `instance`.
async fn invocations(emulator: &Emulator, case: &str, instance: &str) -> Vec<Value> {
    let (status, answered) = emulator
        .ssm(
            REGION,
            "ListCommandInvocations",
            &json!({"InstanceId": instance, "Details": true}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListCommandInvocations must be served, got {status}: {answered}"
    );
    answered["CommandInvocations"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// Look again until `instance` holds an invocation at all, or [`DEADLINE`] passes, and answer
/// the FIRST one reported.
///
/// What the first report says matters: the run the invocation is of was dispatched and was over
/// before any of these reads, so a client reading the node's applications afterwards reads a
/// finished one — when the script was performed is the emulator's own business and is not
/// something a caller can see.
async fn settled_invocation(emulator: &Emulator, case: &str, instance: &str) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let reported = invocations(emulator, case, instance).await;
        if let Some(first) = reported.first() {
            return first.clone();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the association's application to be an invocation on \
             {instance}, got {reported:?}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// The command `command_id` names, as `ListCommands` reports it.
async fn sent_command(emulator: &Emulator, case: &str, command_id: &str) -> Value {
    let (status, answered) = emulator
        .ssm(REGION, "ListCommands", &json!({"CommandId": command_id}))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListCommands must be served, got {status}: {answered}"
    );
    answered["Commands"]
        .as_array()
        .and_then(|commands| commands.first().cloned())
        .unwrap_or_else(|| panic!("case {case:?}: the command must be reported: {answered}"))
}

/// Look again until the association's own progress has settled, or [`DEADLINE`] passes.
async fn settled_overview(emulator: &Emulator, case: &str, association_id: &str) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (status, answered) = emulator
            .ssm(
                REGION,
                "DescribeAssociation",
                &json!({"AssociationId": association_id}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeAssociation must be served, got {status}: {answered}"
        );
        let overview = answered["AssociationDescription"]["Overview"].clone();
        if overview["Status"].as_str().is_some_and(|reported| {
            reported == SUCCESS || reported == "Failed"
        }) {
            return overview;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the association to settle, got {overview}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// Move the instant the association's run was dispatched at far enough into the past that the
/// run has finished, the way this crate's other clock-owed suites move a stored due instant.
fn finish_the_run(emulator: &Emulator, case: &str, association_id: &str) {
    let state = emulator.ssm_state();
    let mut store = state.lock();
    let association = store
        .association_mut(REGION, association_id)
        .unwrap_or_else(|| panic!("case {case:?}: the store must hold the association"));
    let run = association
        .last_run_mut()
        .unwrap_or_else(|| panic!("case {case:?}: the create must have dispatched a run"));
    run.started_at = SystemTime::now() - Duration::from_secs(60);
}
