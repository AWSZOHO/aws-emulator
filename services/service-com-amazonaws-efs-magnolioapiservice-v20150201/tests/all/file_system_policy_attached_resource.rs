// SPDX-License-Identifier: CC0-1.0

//! RULE: a statement of an attached resource-based policy that names NO resource of its own —
//! neither `Resource` nor its complement `NotResource` — is scoped to the resource the policy
//! is attached to, so the document the file system CARRIES holds that statement with `Resource`
//! set to THAT file system's own ARN, the one `DescribeFileSystems` reports as
//! `FileSystemArn`. Every other element the statement was submitted with is carried unchanged,
//! and a statement that names a resource of its own keeps the one it named.
//!
//! `tests/all/file_system_policy_settled_spellings.rs` sweeps the SPELLINGS a submitted element
//! may be written in, against one file system. This suite covers the other half of what the rule
//! generalises over: WHICH resource is written in. Every row is replayed against more than one
//! file system of the account — two in the Region the suite opens in and one in a second Region
//! of the same account — so a document scoped to a constant, to the first file system, or to an
//! ARN built from anything but the attached file system is caught, and the ARN the statements
//! carry is never written out here: it is read off the file system's own description.
//!
//! The rows differ along what the rule generalises over: how many statements the document holds,
//! which of them name a resource of their own, the element a statement names its resources
//! under, the arity of the actions, the effect, and whether the statement carries a `Sid` or a
//! `Condition`.
//!
//! No statement here reaches `elasticfilesystem:PutFileSystemPolicy`, so the POLICY LOCKOUT
//! SAFETY CHECK (covered by `tests/all/file_system_policy.rs`) applies to none of them.

use serde_json::{json, Value};

use crate::harness::Emulator;

/// The policy-language version every document here declares, one of the two the IAM JSON policy
/// reference defines.
const POLICY_VERSION: &str = "2012-10-17";

/// The service ARN namespace every action named here belongs to — this service's own
/// (`awsService$arnNamespace`), which is also the one an attached file-system ARN is written
/// under.
const ARN_NAMESPACE: &str = "elasticfilesystem";

/// One row of the sweep: the statements a document is submitted with, as the request writes
/// them.
struct Row {
    case: &'static str,
    statements: Vec<Value>,
}

/// The statements submitted, differing along what the rule generalises over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one statement naming no resource of its own",
            statements: vec![json!({
                "Effect": "Deny",
                "Principal": {"AWS": "*"},
                "Action": "elasticfilesystem:ClientMount",
            })],
        },
        Row {
            case: "one statement with a list of actions and a condition",
            statements: vec![json!({
                "Effect": "Allow",
                "Principal": {"AWS": "arn:aws:iam::210987654321:root"},
                "Action": [
                    "elasticfilesystem:ClientMount",
                    "elasticfilesystem:ClientWrite",
                ],
                "Condition": {"Bool": {"elasticfilesystem:AccessedViaMountTarget": "true"}},
            })],
        },
        Row {
            case: "one statement carrying a Sid",
            statements: vec![json!({
                "Sid": "ScopedByTheService",
                "Effect": "Allow",
                "Principal": {"Service": "ec2.amazonaws.com"},
                "Action": "elasticfilesystem:ClientRootAccess",
            })],
        },
        Row {
            case: "two statements, neither naming a resource of its own",
            statements: vec![
                json!({
                    "Effect": "Allow",
                    "Principal": {"AWS": "arn:aws:iam::210987654321:root"},
                    "Action": "elasticfilesystem:ClientMount",
                }),
                json!({
                    "Sid": "WritersOnly",
                    "Effect": "Deny",
                    "Principal": {"AWS": "*"},
                    "Action": [
                        "elasticfilesystem:ClientWrite",
                        "elasticfilesystem:ClientRootAccess",
                    ],
                    "Condition": {
                        "StringEquals": {"aws:PrincipalTag/team": "red"},
                    },
                }),
            ],
        },
        Row {
            case: "three statements, the middle one naming the wildcard resource itself",
            statements: vec![
                json!({
                    "Effect": "Allow",
                    "Principal": {"AWS": "*"},
                    "Action": "elasticfilesystem:ClientMount",
                }),
                json!({
                    "Effect": "Deny",
                    "Principal": {"AWS": "*"},
                    "Action": "elasticfilesystem:ClientWrite",
                    "Resource": "*",
                }),
                json!({
                    "Effect": "Allow",
                    "Principal": {"AWS": "*"},
                    "Action": "elasticfilesystem:ClientRootAccess",
                }),
            ],
        },
        Row {
            case: "a statement naming its resources through the complement element",
            statements: vec![
                json!({
                    "Effect": "Deny",
                    "Principal": {"AWS": "*"},
                    "Action": "elasticfilesystem:ClientWrite",
                    "NotResource": "*",
                }),
                json!({
                    "Effect": "Allow",
                    "Principal": {"AWS": "*"},
                    "Action": "elasticfilesystem:ClientMount",
                }),
            ],
        },
    ]
}

/// The document a row submits, as the text `PutFileSystemPolicy` takes.
fn submitted_text(statements: &[Value]) -> String {
    json!({ "Version": POLICY_VERSION, "Statement": statements }).to_string()
}

/// The statement the file system must CARRY for `submitted`: the submitted statement, with the
/// attached file system's own ARN written in as its `Resource` where it named no resource of
/// its own.
fn carried_statement(submitted: &Value, own_arn: &str) -> Value {
    let mut carried = submitted.clone();
    let members = carried
        .as_object_mut()
        .expect("every statement of this suite is an object");
    if !members.contains_key("Resource") && !members.contains_key("NotResource") {
        members.insert("Resource".to_string(), json!(own_arn));
    }
    carried
}

/// The ARN `file_system_id` reports for itself in `region`, read off that file system's own
/// description, plus the check that it has the form a file-system ARN is published in:
/// `arn:aws:elasticfilesystem:<region>:<account-id>:file-system/<FileSystemId>`, whose account
/// id is the account's own and so is never written out here.
async fn own_arn(efs: &Emulator, file_system_id: &str) -> String {
    let described = efs
        .describe_file_systems(&format!("FileSystemId={file_system_id}"))
        .await;
    let reported = described.get("FileSystems")[0]["FileSystemArn"].clone();
    let arn = reported
        .as_str()
        .unwrap_or_else(|| {
            panic!("file system {file_system_id} must report its ARN, got {reported}")
        })
        .to_string();
    let prefix = format!("arn:aws:{ARN_NAMESPACE}:{}:", efs.region());
    let suffix = format!(":file-system/{file_system_id}");
    assert!(
        arn.starts_with(&prefix) && arn.ends_with(&suffix),
        "file system {file_system_id}: expected an ARN of the form {prefix}<account-id>{suffix}, \
         got {arn:?}"
    );
    arn
}

/// Attach each row's document to `file_system_id` and read it back: every statement comes back
/// as it was submitted, with the file system's own ARN written into the statements that named
/// no resource of their own.
async fn assert_scoped_to_its_own_file_system(efs: &Emulator, file_system_id: &str, held: &str) {
    let own = own_arn(efs, file_system_id).await;
    for row in rows() {
        let case = format!("{}, on {held} ({file_system_id})", row.case);
        let put = efs
            .put_file_system_policy(
                file_system_id,
                json!({ "Policy": submitted_text(&row.statements) }),
            )
            .await;
        assert_eq!(
            put.status, 200,
            "case {case:?}: PutFileSystemPolicy expected 200, got {} {:?}",
            put.status, put.body
        );
        let described = efs.describe_file_system_policy(file_system_id).await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: DescribeFileSystemPolicy expected 200, got {} {:?}",
            described.status, described.body
        );
        assert_eq!(
            described.string("FileSystemId"),
            file_system_id,
            "case {case:?}: expected the read to report the file system the policy is on, got \
             {:?}",
            described.body
        );
        let document: Value = ::serde_json::from_str(&described.string("Policy"))
            .unwrap_or_else(|error| panic!("case {case:?}: expected a JSON document ({error})"));
        assert_eq!(
            document["Version"],
            json!(POLICY_VERSION),
            "case {case:?}: expected the declared version, got {:?}",
            document["Version"]
        );
        let carried = document["Statement"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            carried.len(),
            row.statements.len(),
            "case {case:?}: expected {} statement(s), got {carried:?}",
            row.statements.len()
        );
        for (index, submitted) in row.statements.iter().enumerate() {
            let expected = carried_statement(submitted, &own);
            assert_eq!(
                carried[index], expected,
                "case {case:?}: expected statement {index} to be carried as {expected}, got {}",
                carried[index]
            );
        }
        // And the write reports that same document, so neither direction serves a statement the
        // other does not.
        let written: Value = ::serde_json::from_str(&put.string("Policy"))
            .unwrap_or_else(|error| panic!("case {case:?}: expected a JSON document ({error})"));
        assert_eq!(
            written, document,
            "case {case:?}: expected the write to report the carried document {document}, got \
             {written}"
        );
    }
}

#[tokio::test]
async fn a_statement_naming_no_resource_is_scoped_to_the_file_system_it_is_attached_to() {
    let efs = Emulator::new();
    let elsewhere = efs.in_other_region("eu-west-1");
    // Every file system is created first and waited for afterwards, so the clock-owed
    // `creating` -> `available` spans overlap instead of running one after another.
    let created = [
        (&efs, "attached-resource-first"),
        (&efs, "attached-resource-second"),
        (&elsewhere, "attached-resource-elsewhere"),
    ];
    let mut file_systems = Vec::new();
    for (emulator, token) in created {
        let reply = emulator
            .create_file_system(json!({ "CreationToken": token }))
            .await;
        assert_eq!(
            reply.status, 201,
            "creating {token}: expected 201, got {} {:?}",
            reply.status, reply.body
        );
        file_systems.push((emulator, token, reply.string("FileSystemId")));
    }
    for (emulator, _, file_system_id) in &file_systems {
        emulator.wait_until_available(file_system_id).await;
    }

    // Each of the account's file systems carries ITS OWN ARN, in its own Region: the same
    // documents are attached to every one of them.
    for (emulator, token, file_system_id) in &file_systems {
        assert_scoped_to_its_own_file_system(emulator, file_system_id, token).await;
    }

    // What each file system carries names that file system and no other, so the scoping is not
    // one ARN the service wrote into every document.
    let mut scoped = Vec::new();
    for (emulator, _, file_system_id) in &file_systems {
        let described = emulator.describe_file_system_policy(file_system_id).await;
        let document = described.string("Policy");
        for (_, _, other) in &file_systems {
            let names_other = document.contains(&format!(":file-system/{other}"));
            assert_eq!(
                names_other,
                other == file_system_id,
                "file system {file_system_id}: expected its carried document to name {}, got \
                 {document}",
                if other == file_system_id {
                    format!("its own id {other}")
                } else {
                    format!("no file system but its own (it names {other})")
                }
            );
        }
        scoped.push(document);
    }
    assert_eq!(
        scoped.len(),
        file_systems.len(),
        "every file system of the sweep must report the document it carries, got {scoped:?}"
    );
}
