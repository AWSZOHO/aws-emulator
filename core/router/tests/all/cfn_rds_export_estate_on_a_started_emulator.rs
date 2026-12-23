// SPDX-License-Identifier: CC0-1.0

//! The snapshot-export ESTATE and the export it exists to run, driven against the emulator a
//! customer STARTS: the built binary, in its own process, on its own port, with request
//! authentication on and every call signed and verified over TLS.
//!
//! RULE: **a stack declaring the resources a snapshot export needs — a destination bucket, an
//! IAM role the export principal may assume, a KMS key and a DB instance — reaches a TERMINAL
//! status with every declared output resolved; the DB instance it reports created is one Amazon
//! RDS reports `available`; a manual snapshot of that instance leaves `creating` for
//! `available`; and `StartExportTask` against it is DECIDED on the call — a destination the
//! object store holds no bucket under is refused with HTTP 400 and the modelled
//! `InvalidS3BucketFault`, carrying the sentence that fault words for the bucket the REQUEST
//! named, and records no task at all, while the same export to the bucket the stack created is
//! accepted at a running status.** No step of the chain may leave a client polling.
//!
//! What this suite adds is ONE axis, and it is the only thing that differs from the suites that
//! already drive this chain: the emulator is the BINARY, out of process. The same rows run in
//! process on a router that verifies nothing
//! ([`crate::cloudformation_rds_s3_export_estate_chain`], which this suite takes its declaration
//! and the fault's sentence from) and on a router that verifies every signature
//! ([`crate::cloudformation_rds_export_estate_on_a_signing_router`]); neither of those is this
//! process. Here the credentials are the ones that process PUBLISHED, each call arrives over its
//! own TLS connection to a port it chose, the request is parsed off the wire by its own front
//! door, and the deployment's task runs on the binary's own multi-thread runtime while the client
//! reads — so a chain that holds in process and stalls or answers differently on the started
//! binary is a failure a test reports rather than one only a client sees.
//! [`crate::cloudformation_rds_stack_settles_without_being_read`] drives the DEPLOY on that
//! binary already; what reaches it for the first time here is the leg this chain exists for — the
//! refusal, its status, its code, its sentence, and the absence of a task behind it.
//!
//! Only a cross-service suite can pin it: the chain is served by five services over ONE engine,
//! exactly as `core/router/src/lib.rs` mounts them — CloudFormation deploys the estate and
//! publishes its outputs, Amazon S3 owns the destination bucket, IAM the export role, AWS KMS
//! the key the exported data is encrypted under, and Amazon RDS the DB instance, its snapshot
//! and the export task.
//!
//! The rows differ along what the rule generalises over: WHICH destination the export names —
//! two well-formed names of different form and length the object store holds nothing under, and
//! the bucket the stack itself created, which is the control that must be accepted. The
//! declaration deployed is the one the in-process chain suite writes, named here with this
//! suite's own resources through the template's parameters, so the two suites differ along the
//! emulator they drive and nothing else.
//!
//! The emulator is started by the harness every suite of this kind shares
//! ([`crate::started_emulator`]); ONE start is paid for, since starting the binary costs what
//! starting the emulator costs. Every wait is on the CONDITION the next step needs, looked at
//! again until it holds or a deadline far beyond this emulator's own spans passes, so a loaded
//! host cannot decide any outcome here.

use std::time::{Duration, Instant};

// The estate's own declaration and the sentence the missing-destination fault carries, written
// once by the suite that deploys the same estate on a router assembled in this process.
use crate::cloudformation_rds_s3_export_estate_chain::{
    invalid_bucket_sentence, template, MASTER_PASSWORD,
};
use crate::query_wire::{element, elements, form_encode, opt_element, outputs_of, unescape};
use crate::started_emulator::{Started, LOOK_INTERVAL};

/// The Region every call below is signed for, and so the Region the estate lives in.
const REGION: &str = "us-east-1";

/// How long a condition is waited for. Generous: what is asserted is that each step settles at
/// all, never how fast the host runs. How long a start may take to publish its files, and how
/// often it is looked for, are the shared harness's ([`crate::started_emulator`]).
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// The `StackStatus` the deployment must reach, and the suffix every status of an operation
/// still in flight ends with — which is what a deploying client polls past.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const IN_PROGRESS: &str = "_IN_PROGRESS";

/// The stack the estate is deployed as, and the names its parameters give what it declares.
const STACK: &str = "started-rds-export-estate";
const GOOD_BUCKET: &str = "started-rds-export-estate-destination";
const EXPORT_ROLE: &str = "started-rds-export-estate-role";
const INSTANCE: &str = "started-rds-export-estate-instance";

/// The manual snapshot of [`INSTANCE`] every export below reads.
const SNAPSHOT: &str = "started-rds-export-estate-snapshot";

/// `DBInstance$DBInstanceStatus` / `DBSnapshot$Status` — the status either resource SERVES in,
/// and the one a new one is still coming up out of.
const AVAILABLE: &str = "available";
const CREATING: &str = "creating";

/// `ExportTask$Status` — the statuses an accepted export can be reported at while it is still
/// running, which is what the start call itself may answer.
const RUNNING_EXPORT_STATUSES: [&str; 2] = ["STARTING", "IN_PROGRESS"];

/// One row: the destination an export names, and whether the object store holds a bucket under
/// that name — the stack's own destination.
struct Row {
    case: &'static str,
    /// The export task's own identifier, so each row is a task of its own.
    task: &'static str,
    /// The destination bucket, as the request names it.
    bucket: &'static str,
    held: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a destination the object store holds nothing under",
        task: "started-rds-export-estate-absent",
        bucket: "started-rds-export-estate-no-such-bucket",
        held: false,
    },
    Row {
        // Another absent destination, of a different form and length: the refusal is about the
        // destination not being there, not about one particular name.
        case: "a second absent destination, named differently",
        task: "started-rds-export-estate-absent-two",
        bucket: "exports.started-elsewhere-99",
        held: false,
    },
    Row {
        case: "the destination the stack itself created",
        task: "started-rds-export-estate-held",
        bucket: GOOD_BUCKET,
        held: true,
    },
];

/// This suite's own calls on the emulator the shared harness started
/// ([`crate::started_emulator::Started`], which spawns the binary, reads back the files it
/// publishes and signs each request). It reaches the harness's own reads through `Deref`.
struct Suite(Started);

impl ::std::ops::Deref for Suite {
    type Target = Started;

    fn deref(&self) -> &Started {
        &self.0
    }
}

impl Suite {
    /// One signed call, answered with its status and body text.
    fn call(
        &self,
        signing_name: &str,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: Vec<u8>,
    ) -> (u16, String) {
        let uri = format!("https://127.0.0.1:{}{path}", self.port());
        let mut request = http::Request::builder().method(method).uri(uri);
        request = request.header("host", format!("{signing_name}.{REGION}.amazonaws.com"));
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let digest = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(&body));
        request = request.header("x-amz-content-sha256", digest);
        let request = request.body(body).expect("a well-formed request");
        let signed = self.signed(request, signing_name, REGION);
        let response = self
            .client()
            .execute(signed.try_into().expect("a request reqwest can send"))
            .expect("the emulator answers");
        let status = response.status().as_u16();
        (status, response.text().unwrap_or_default())
    }

    /// One form-wire (`awsQuery`) call against the service whose signing name is `signing_name`.
    fn form_call(
        &self,
        signing_name: &str,
        version: &str,
        action: &str,
        members: &[(&str, &str)],
    ) -> (u16, String) {
        let mut body = format!("Action={action}&Version={version}");
        for (key, value) in members {
            body.push('&');
            body.push_str(&form_encode(key));
            body.push('=');
            body.push_str(&form_encode(value));
        }
        self.call(
            signing_name,
            "POST",
            "/",
            &[("content-type", "application/x-www-form-urlencoded")],
            body.into_bytes(),
        )
    }

    /// One CloudFormation call over its awsQuery wire.
    fn cloudformation(&self, action: &str, members: &[(&str, &str)]) -> (u16, String) {
        self.form_call("cloudformation", "2010-05-15", action, members)
    }

    /// One Amazon RDS call over its awsQuery wire.
    fn rds(&self, action: &str, members: &[(&str, &str)]) -> (u16, String) {
        self.form_call("rds", "2014-10-31", action, members)
    }

    /// One Amazon RDS call that must be SERVED, answered with its body.
    fn served_rds(&self, case: &str, action: &str, members: &[(&str, &str)]) -> String {
        let (status, body) = self.rds(action, members);
        assert_eq!(
            status, 200,
            "case {case:?}: Amazon RDS {action} must answer 200, got {status} with {body}; the \
             log:\n{}",
            self.log()
        );
        body
    }

    /// The reasons the stack's own events carry, which is what a deployment that did not reach
    /// the status it must quotes.
    fn stack_failures(&self) -> Vec<String> {
        let (_, events) = self.cloudformation("DescribeStackEvents", &[("StackName", STACK)]);
        elements(&events, "ResourceStatusReason")
    }
}

#[test]
fn a_started_emulator_decides_the_deployed_estates_snapshot_export() {
    let case = "the started emulator's export estate";
    let suite = Suite(Started::start("cfn-rds-export-estate"));

    // ---- the estate: the stack settles at CREATE_COMPLETE and publishes what it created ----
    let template = template();
    let (status, submitted) = suite.cloudformation(
        "CreateStack",
        &[
            ("StackName", STACK),
            ("TemplateBody", &template),
            ("Capabilities.member.1", "CAPABILITY_NAMED_IAM"),
            ("Parameters.member.1.ParameterKey", "RoleName"),
            ("Parameters.member.1.ParameterValue", EXPORT_ROLE),
            ("Parameters.member.2.ParameterKey", "GoodBucketName"),
            ("Parameters.member.2.ParameterValue", GOOD_BUCKET),
            ("Parameters.member.3.ParameterKey", "DbInstanceId"),
            ("Parameters.member.3.ParameterValue", INSTANCE),
            ("Parameters.member.4.ParameterKey", "MasterUserPassword"),
            ("Parameters.member.4.ParameterValue", MASTER_PASSWORD),
        ],
    );
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack must answer 200, got {status} with {submitted}; the log:\n{}",
        suite.log()
    );

    let giving_up_at = Instant::now() + SETTLE_DEADLINE;
    let described = loop {
        let (status, described) = suite.cloudformation("DescribeStacks", &[("StackName", STACK)]);
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeStacks must answer 200, got {status} with {described}"
        );
        let reported = opt_element(&described, "StackStatus").unwrap_or_default();
        if !reported.is_empty() && !reported.ends_with(IN_PROGRESS) {
            break described;
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: expected the estate to leave the statuses an operation in flight \
             carries, got {reported:?}; the reasons its events carry: {:?}; the log:\n{}",
            suite.stack_failures(),
            suite.log()
        );
        std::thread::sleep(LOOK_INTERVAL);
    };
    let settled = element(&described, "StackStatus");
    assert_eq!(
        settled, CREATE_COMPLETE,
        "case {case:?}: expected the estate to settle at {CREATE_COMPLETE}, got {settled:?}; the \
         reasons its events carry: {:?}; the log:\n{}",
        suite.stack_failures(),
        suite.log()
    );
    let outputs = outputs_of(&described);
    for (key, expected) in [
        ("GoodBucketName", GOOD_BUCKET),
        ("DbInstanceId", INSTANCE),
    ] {
        assert_eq!(
            outputs.get(key).map(String::as_str),
            Some(expected),
            "case {case:?}: expected the stack to publish {key} as {expected:?}, got {outputs:?}"
        );
    }
    let role_arn = outputs
        .get("ExportRoleArn")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the stack publishes its role, got {outputs:?}"));
    let key_arn = outputs
        .get("ExportKmsKeyArn")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the stack publishes its key, got {outputs:?}"));
    assert!(
        key_arn.starts_with(&format!("arn:aws:kms:{REGION}:")),
        "case {case:?}: expected the key ARN AWS KMS minted, got {key_arn:?}"
    );

    // ---- the DB instance the stack reports created is READY in the service that owns it ----
    let instance = suite.served_rds(
        case,
        "DescribeDBInstances",
        &[("DBInstanceIdentifier", INSTANCE)],
    );
    assert_eq!(
        element(&instance, "DBInstanceStatus"),
        AVAILABLE,
        "case {case:?}: expected Amazon RDS to report the deployed instance {AVAILABLE} once the \
         stack reports it created, got {instance}"
    );

    // ---- the manual snapshot the exports read leaves `creating` for `available` ----
    let taken = suite.served_rds(
        case,
        "CreateDBSnapshot",
        &[
            ("DBInstanceIdentifier", INSTANCE),
            ("DBSnapshotIdentifier", SNAPSHOT),
        ],
    );
    assert_eq!(
        element(&taken, "Status"),
        CREATING,
        "case {case:?}: a snapshot that has just been taken is still {CREATING:?}, got {taken}"
    );
    let giving_up_at = Instant::now() + SETTLE_DEADLINE;
    let snapshot = loop {
        let body = suite.served_rds(
            case,
            "DescribeDBSnapshots",
            &[("DBSnapshotIdentifier", SNAPSHOT)],
        );
        if element(&body, "Status") == AVAILABLE {
            break body;
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: expected the manual snapshot to reach {AVAILABLE}, got {body}"
        );
        std::thread::sleep(LOOK_INTERVAL);
    };
    let snapshot_arn = element(&snapshot, "DBSnapshotArn");

    // ---- the exports: each destination decided on the call ----
    for row in ROWS {
        let Row { case, task, .. } = row;
        let (status, body) = suite.rds(
            "StartExportTask",
            &[
                ("ExportTaskIdentifier", task),
                ("SourceArn", &snapshot_arn),
                ("S3BucketName", row.bucket),
                ("IamRoleArn", &role_arn),
                ("KmsKeyId", &key_arn),
            ],
        );
        if !row.held {
            assert_eq!(
                status, 400,
                "case {case:?}: expected the export to a destination nobody holds to be refused \
                 with HTTP 400, got {status} with {body}"
            );
            assert_eq!(
                opt_element(&body, "Code").unwrap_or_default(),
                "InvalidS3BucketFault",
                "case {case:?}: expected the fault that reports a destination this export cannot \
                 be run to, got {body}"
            );
            let expected = invalid_bucket_sentence(row.bucket);
            let message = unescape(&opt_element(&body, "Message").unwrap_or_default());
            assert_eq!(
                message, expected,
                "case {case:?}: expected the sentence that fault carries for the bucket the \
                 request named, got {message:?}"
            );
            // The refused call created NOTHING: a client that reads the identifier it tried
            // finds no task under it.
            let read = suite.served_rds(
                case,
                "DescribeExportTasks",
                &[("ExportTaskIdentifier", task)],
            );
            assert!(
                opt_element(&read, "ExportTaskIdentifier").is_none(),
                "case {case:?}: a refused export must record no task, got {read}"
            );
            continue;
        }

        assert_eq!(
            status, 200,
            "case {case:?}: expected the export to the bucket the stack created to be accepted, \
             got {status} with {body}"
        );
        let accepted = element(&body, "Status");
        assert!(
            RUNNING_EXPORT_STATUSES.contains(&accepted.as_str()),
            "case {case:?}: expected the accepted export to be reported running, got \
             {accepted:?} in {body}"
        );
        assert_eq!(
            element(&body, "S3Bucket"),
            row.bucket,
            "case {case:?}: the task reports the destination the request named, got {body}"
        );
    }
}
