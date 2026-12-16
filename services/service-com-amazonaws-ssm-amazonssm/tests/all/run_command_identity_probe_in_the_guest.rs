// SPDX-License-Identifier: CC0-1.0

//! The identity PROBE a client runs inside a managed node: a script that captures the output of
//! `aws sts get-caller-identity` in a variable, captures that call's return code in another, and
//! reports both — with Systems Manager, Amazon EC2, IAM, AWS STS and Amazon S3 on one engine
//! ([`super::ec2_instance_managed_nodes`]).
//!
//! RULE under test: the AWS CLI belongs to the image a managed node runs ("the AWS CLI is
//! preinstalled on Amazon Linux 2023", Amazon Linux 2023 User Guide) and the shell the
//! `AWS-RunShellScript` document runs a script with resolves it, under its name or the path it is
//! installed at — so a line that captures the program's output and a following `$?` captures the
//! return code of the CALL rather than of a program the shell could not find, and the variables it
//! set are read back by the lines after it. What the invocation then reports is the SCRIPT's own
//! outcome, not that of a command whose status the script captured: a probe whose last command
//! succeeds is answered `Success` with `ResponseCode` 0 and a zero-length `StandardErrorContent`
//! (`GetCommandInvocation` answers `Status`, `ResponseCode`, `StandardOutputContent` and
//! `StandardErrorContent`), even when a call it captured was refused — and the identity it
//! captured is the assumed-role session of the role the node's instance profile carries, named for
//! the instance, whose `UserId` is that role's own id, a colon and the instance's id.
//!
//! Why a client cares: using the machine's own credentials through the CLI is the single most
//! common guest pattern — user data, bootstrap scripts, Run Command runbooks and deployment hooks
//! all check "which role did I get" first, and all of them capture each call's return code so the
//! script itself can report. A guest that answers the shell's `command not found` for the program,
//! and so leaves the variable the return code was to be held in unset, both fails the probe and
//! leaves the client unable to tell an absent program from a denied call; and an invocation that
//! reports `Failed` for a script that ran to completion misreports the script's own outcome.
//!
//! The rows differ along what the rule generalises over: the FORM the probe captures the call's
//! output and return code in (one line separated by a semicolon, the return code on the next line,
//! braced expansions, the backquoted spelling of the capture, the program named by its absolute
//! path, the whole probe carried as one multi-line script line). What the captured call came to is
//! its own case, over calls the service refuses for two different reasons.

use serde_json::Value;

use super::ec2_instance_managed_nodes::{
    launched_long_enough_ago, Emulator, AL2023_NAME_PATTERN, REGION,
};
use super::guest_instance_profile_identity::{online, profile_carrying_role, settled_invocation};

/// The role the node runs as, and the instance profile carrying it.
const ROLE: &str = "identity-probe-role";
const PROFILE: &str = "identity-probe-profile";

/// What the probe's report line is named, so the script's own line is told from anything else on
/// standard output.
const MARK: &str = "MARK rc=";

/// The word the probe's report separates the captured return code from the captured output with.
const CAPTURED: &str = " out=";

/// What a shell reports for a program it could not find, and for a parameter an expansion found
/// no value for — neither of which a probe of a node whose image ships the CLI may produce.
const NOT_FOUND: &str = "command not found";
const NOT_SET: &str = "parameter not set";

/// The status the AWS CLI exits with when it made its call ("0 -- The command was successful"),
/// and the one it exits with when the service refused the request it made ("254 -- The command
/// was successfully parsed and a request was made to the specified service but the service
/// returned an error", AWS CLI return codes).
const CALL_MADE: &str = "0";
const SERVICE_REFUSED: &str = "254";

/// The bucket the refused-write case addresses, which a client really created — what it lacks is
/// a statement admitting the node's role.
const BUCKET: &str = "identity-probe-reports";

/// A bucket no client created, which the second refused-write row addresses.
const ABSENT_BUCKET: &str = "identity-probe-no-such-bucket";

/// The key both refused writes address, which must hold nothing afterwards.
const KEY: &str = "refused/report";

/// The code Amazon S3 answers a call its authorization refuses with ("AccessDenied — Access
/// Denied", Amazon S3 "Error responses"), and the one it answers for a bucket that does not
/// exist ("NoSuchBucket — The specified bucket does not exist").
const ACCESS_DENIED: &str = "AccessDenied";
const NO_SUCH_BUCKET: &str = "NoSuchBucket";

/// One probe: how it captures the call's output and return code.
struct Probe {
    case: &'static str,
    /// The lines of the script, as a client passes them in the document's `commands` parameter.
    lines: &'static [&'static str],
}

/// The forms a probe is written in — the axis the rule generalises over. Every one of them
/// reports the same two things: the captured return code and the captured output.
const PROBES: &[Probe] = &[
    Probe {
        case: "the capture and its return code on one line, separated by a semicolon",
        lines: &[
            "OUT=$(aws sts get-caller-identity 2>&1); ARC=$?",
            "echo \"MARK rc=$ARC out=$OUT\"",
        ],
    },
    Probe {
        case: "the return code taken on the line after the capture",
        lines: &[
            "OUT=$(aws sts get-caller-identity 2>&1)",
            "ARC=$?",
            "echo \"MARK rc=$ARC out=$OUT\"",
        ],
    },
    Probe {
        case: "the captured values read back with braced expansions",
        lines: &[
            "OUT=$(aws sts get-caller-identity 2>&1); ARC=$?",
            "echo \"MARK rc=${ARC} out=${OUT}\"",
        ],
    },
    Probe {
        case: "the backquoted spelling of the same capture",
        lines: &[
            "OUT=`aws sts get-caller-identity 2>&1`; ARC=$?",
            "echo \"MARK rc=$ARC out=$OUT\"",
        ],
    },
    Probe {
        case: "the program named by the absolute path its image installs it at",
        lines: &[
            "OUT=$(/usr/bin/aws sts get-caller-identity 2>&1); ARC=$?",
            "echo \"MARK rc=$ARC out=$OUT\"",
        ],
    },
    Probe {
        case: "the whole probe carried as one multi-line script line",
        lines: &["OUT=$(aws sts get-caller-identity 2>&1)\nARC=$?\necho \"MARK rc=$ARC out=$OUT\""],
    },
];

/// What one probe reported: the return code it captured and the output it captured.
struct Reported {
    return_code: String,
    captured: String,
}

/// The session ARN AWS reports for the calls an instance makes with its instance profile: a
/// session of the profile's role, named for the instance.
fn session_arn(instance_id: &str) -> String {
    format!(
        "arn:aws:sts::{}:assumed-role/{ROLE}/{instance_id}",
        engine::emulator_account_id()
    )
}

/// Run `lines` in the node's guest, assert the SCRIPT ran to completion — `Success`, response
/// code 0, nothing on standard error, and no line of the shell's own about a program it could not
/// find or a parameter it found no value for — and answer what the probe reported.
async fn probed(emulator: &Emulator, case: &str, instance_id: &str, lines: &[&str]) -> Reported {
    let commands: Vec<String> = lines.iter().map(|line| (*line).to_string()).collect();
    let invocation: Value = settled_invocation(emulator, case, instance_id, &commands).await;
    assert_eq!(
        invocation["Status"].as_str().unwrap_or_default(),
        "Success",
        "case {case:?}: expected the probe script to run to completion, got {invocation}"
    );
    assert_eq!(
        invocation["ResponseCode"].as_i64(),
        Some(0),
        "case {case:?}: expected response code 0 for a script whose last command succeeded, got \
         {invocation}"
    );
    let said = invocation["StandardErrorContent"]
        .as_str()
        .unwrap_or("-")
        .to_string();
    assert_eq!(
        said, "",
        "case {case:?}: expected nothing on standard error, got {said:?}"
    );
    for absent in [NOT_FOUND, NOT_SET] {
        assert!(
            !said.contains(absent),
            "case {case:?}: the node's image ships the CLI, so no line about {absent:?} may be \
             produced, got {said:?}"
        );
    }
    let written = invocation["StandardOutputContent"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    // The report runs to the END of what the script wrote, because a captured document carries
    // newlines of its own and the expansion that reports it keeps them.
    let (_, rest) = written.split_once(MARK).unwrap_or_else(|| {
        panic!("case {case:?}: expected the probe's own report, got {written:?}")
    });
    let (return_code, captured) = rest.split_once(CAPTURED).unwrap_or_else(|| {
        panic!("case {case:?}: expected the report to carry both captures, got {rest:?}")
    });
    Reported {
        return_code: return_code.to_string(),
        captured: captured.to_string(),
    }
}

/// Create the bucket the refused-write case addresses.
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

/// The unique id IAM minted for the role the node runs as, which the session's `UserId`
/// composite is built from.
async fn role_id(emulator: &Emulator, case: &str) -> String {
    let reported = emulator.iam(case, "GetRole", &[("RoleName", ROLE)]).await;
    Emulator::answered(&reported, "RoleId")
        .unwrap_or_else(|| panic!("case {case:?}: GetRole must report the role's id: {reported}"))
}

/// RULE: every form of the probe runs to completion in the guest and captures the identity the
/// node's instance profile projects — the return code of a call that was MADE, and the session of
/// the profile's role whose user id is the `<role id>:<instance id>` composite.
#[tokio::test]
async fn an_identity_probe_captures_the_call_it_made_in_the_guest() {
    let case = "a node whose profile carries a role its agent registers with";
    let emulator = Emulator::new();
    let image = emulator.image(case, AL2023_NAME_PATTERN).await;
    let profile = profile_carrying_role(&emulator, case, PROFILE, ROLE).await;
    let instance = emulator.launch(case, &image, Some(&profile)).await;
    emulator.launched_ago(&instance, launched_long_enough_ago());
    online(&emulator, case, &instance).await;
    let role = role_id(&emulator, case).await;

    for probe in PROBES {
        let reported = probed(&emulator, probe.case, &instance, probe.lines).await;
        assert_eq!(
            reported.return_code, CALL_MADE,
            "case {:?}: expected the captured return code of a call that was made, got {:?} \
             (captured {:?})",
            probe.case, reported.return_code, reported.captured
        );
        let captured = reported.captured.trim();
        let document: Value = serde_json::from_str(captured).unwrap_or_else(|error| {
            panic!(
                "case {:?}: the probe must have captured the response document ({error}): \
                 {captured:?}",
                probe.case
            )
        });
        assert_eq!(
            document["UserId"].as_str().unwrap_or_default(),
            format!("{role}:{instance}"),
            "case {:?}: expected the <role id>:<instance id> composite, got {document}",
            probe.case
        );
        assert_eq!(
            document["Arn"].as_str().unwrap_or_default(),
            session_arn(&instance),
            "case {:?}: expected the session of the node's own role, got {document}",
            probe.case
        );
        assert_eq!(
            document["Account"].as_str().unwrap_or_default(),
            engine::emulator_account_id(),
            "case {:?}: expected the account the node is in, got {document}",
            probe.case
        );
    }
}

/// RULE's other half: what the invocation reports is the SCRIPT's own outcome — a probe whose
/// captured call was REFUSED still runs to completion, carries the refusal's own words in the
/// variable it captured them in, and goes on to report the identity it signs as.
#[tokio::test]
async fn a_probe_whose_captured_call_was_refused_still_runs_to_completion() {
    let case = "a node whose role no statement admits the write of";
    let emulator = Emulator::new();
    bucket(&emulator, case).await;
    let image = emulator.image(case, AL2023_NAME_PATTERN).await;
    let profile = profile_carrying_role(&emulator, case, PROFILE, ROLE).await;
    let instance = emulator.launch(case, &image, Some(&profile)).await;
    emulator.launched_ago(&instance, launched_long_enough_ago());
    online(&emulator, case, &instance).await;
    let role = role_id(&emulator, case).await;

    // (what the row is, the bucket the captured write addresses, the code its refusal names)
    let rows: [(&str, &str, &str); 2] = [
        (
            "a write to a bucket no statement of the node's role admits",
            BUCKET,
            ACCESS_DENIED,
        ),
        (
            "a write to a bucket no client created",
            ABSENT_BUCKET,
            NO_SUCH_BUCKET,
        ),
    ];
    for (row, bucket_name, code) in rows {
        let write = format!("aws s3api put-object --bucket {bucket_name} --key {KEY}");
        let reported = probed(
            &emulator,
            row,
            &instance,
            &[
                &format!("OUT=$({write} 2>&1); ARC=$?"),
                "echo \"MARK rc=$ARC out=$OUT\"",
            ],
        )
        .await;
        assert_eq!(
            reported.return_code, SERVICE_REFUSED,
            "case {row:?}: expected the captured status of a call the service refused, got {:?} \
             (captured {:?})",
            reported.return_code, reported.captured
        );
        assert!(
            reported.captured.contains(code),
            "case {row:?}: expected the refusal the script captured to name {code:?}, got {:?}",
            reported.captured
        );

        // ... and nothing the refused write would have landed is there.
        let (status, length, _) = emulator.s3_head(&format!("/{BUCKET}/{KEY}")).await;
        assert_eq!(
            status, 404,
            "case {row:?}: expected no object at {KEY}, the write the refusal withheld, got \
             {status} (content length {length:?})"
        );
    }

    // The line the probe runs AFTER the refused one: the script went on, and the identity it
    // reports is the composite of the node's own role id and its instance id.
    let reported = probed(
        &emulator,
        case,
        &instance,
        &[
            &format!("OUT=$(aws s3api put-object --bucket {BUCKET} --key {KEY} 2>&1); ARC=$?"),
            "ID=$(aws sts get-caller-identity --query UserId --output text)",
            "echo \"MARK rc=$ARC out=$ID\"",
        ],
    )
    .await;
    assert_eq!(
        reported.captured.trim(),
        format!("{role}:{instance}"),
        "case {case:?}: expected the line after the refused one to report the composite, got {:?}",
        reported.captured
    );
}
