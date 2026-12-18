// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the role ASSUME behind every credential this service vends.
//!
//! RULE: a queue's and a fleet's `roleArn` is a role of the account that this service assumes
//! on the caller's behalf, so a vend of it is served only while the role's own trust policy —
//! as the account's IAM holds it at the moment of the call — grants `sts:AssumeRole` to
//! Deadline Cloud's credential-vending service principal for the FARM the resource belongs to,
//! which is the `aws:SourceArn` such an assume carries. A role whose trust policy withholds
//! that grant is refused the modelled 403 `AccessDeniedException`, worded as AWS words it —
//! fixed text around the role's own ARN — and nothing is minted for it. A role the account's
//! IAM holds no record of is evidence of nothing and is vended, as it is for every other
//! service of this tree that resolves a caller-named role.
//!
//! The rows span what the rule generalises over: the form of the grant (unconditioned, scoped
//! to the farm's ARN exactly, scoped by a wildcard over it, scoped by account), which farm and
//! which account the condition names, which principal and which action the statement names, an
//! explicit deny beside the grant, a clause the assume carries no value for, and a role IAM
//! holds nothing for at all. Two operations are driven — the queue read-role vend and the
//! fleet worker-role vend — because the assume is the same step of both.
//!
//! Every call goes through the same front door a client uses: the shared [`Emulator`] harness
//! of this test target, with the account's IAM and token services mounted on the same engine,
//! so the trust policy a row writes is the very record the handler reads.

use serde_json::{json, Value};

use crate::assume_queue_role_for_read::held_sessions;
use crate::farm_queue_job::{error_code, string_at, Emulator, DEFAULT_ACCESS_KEY_ID};
use crate::fleet::{create_fleet_path, customer_managed};
use crate::queue_read_credentials_cap_log_writes::query;
use crate::worker::create_worker;

/// The Region every call of this harness signs for, and so the Region of the farm ARN an
/// assume made for one of its farms carries.
const REGION: &str = "us-east-1";

/// The service principal Deadline Cloud assumes a queue's or a fleet's role as, as AWS
/// publishes it. Spelled here independently of the crate under test.
const VENDING_PRINCIPAL: &str = "credentials.deadline.amazonaws.com";

/// The wire error code of an authorization refusal on this service's protocol.
const ACCESS_DENIED: &str = "AccessDeniedException";

/// The emulator's account: every role and farm named here belongs to it.
fn account() -> String {
    engine::emulator_account_id().to_string()
}

/// The ARN of the farm `farm_id`, as a trust policy scoped to one farm names it. Spelled here
/// independently of the crate under test.
fn farm_arn(farm_id: &str) -> String {
    format!("arn:aws:deadline:{REGION}:{}:farm/{farm_id}", account())
}

/// The whole sentence AWS refuses an assume its trust policy withholds with: fixed text around
/// the ARN of the role whose policy withheld it. Spelled here independently of the crate under
/// test, so one sentence stands for every row.
fn could_not_assume(role_arn: &str) -> String {
    format!(
        "Could not sts:AssumeRole {role_arn}. Please check its trust policy to verify that it \
         allows sts:AssumeRole by {VENDING_PRINCIPAL}"
    )
}

/// A trust policy carrying `statements` as its `Statement` element.
fn trust(statements: Value) -> String {
    json!({"Version": "2012-10-17", "Statement": statements}).to_string()
}

/// One statement granting `principal` `action` on the role, under `condition` (`Value::Null`
/// for a statement with no `Condition` element at all).
fn statement(principal: &str, action: &str, condition: Value) -> Value {
    let mut entry = json!({
        "Effect": "Allow",
        "Principal": {"Service": principal},
        "Action": action,
    });
    if !condition.is_null() {
        entry["Condition"] = condition;
    }
    entry
}

/// The trust policy AWS documents for a Deadline Cloud queue or fleet role: the vending
/// principal, the assume, and the confused-deputy guard scoped to ONE farm.
fn scoped_to_farm(farm_id: &str) -> String {
    trust(json!([statement(
        VENDING_PRINCIPAL,
        "sts:AssumeRole",
        json!({
            "StringEquals": {"aws:SourceAccount": account()},
            "ArnEquals": {"aws:SourceArn": farm_arn(farm_id)},
        }),
    )]))
}

/// Create an IAM role of the account carrying `trust_document`, and answer its ARN.
async fn create_role(aws: &Emulator, role_name: &str, trust_document: &str) -> String {
    query(
        aws,
        DEFAULT_ACCESS_KEY_ID,
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", role_name.to_string()),
            ("AssumeRolePolicyDocument", trust_document.to_string()),
        ],
    )
    .await;
    format!("arn:aws:iam::{}:role/{role_name}", account())
}

/// Replace the trust policy of the role `role_name` with `trust_document`.
async fn rewrite_trust(aws: &Emulator, role_name: &str, trust_document: &str) {
    query(
        aws,
        DEFAULT_ACCESS_KEY_ID,
        "iam",
        "2010-05-08",
        "UpdateAssumeRolePolicy",
        &[
            ("RoleName", role_name.to_string()),
            ("PolicyDocument", trust_document.to_string()),
        ],
    )
    .await;
}

/// Create a queue of `farm_id` carrying `role_arn`, and answer its id.
async fn create_queue(aws: &Emulator, farm_id: &str, display_name: &str, role_arn: &str) -> String {
    let (status, created) = aws
        .post(
            &format!("/2023-10-12/farms/{farm_id}/queues"),
            json!({"displayName": display_name, "roleArn": role_arn}),
        )
        .await;
    assert_eq!(
        status, 200,
        "CreateQueue {display_name:?}: expected 200, got {status} with {created}"
    );
    string_at(&created, "queueId")
}

/// `AssumeQueueRoleForRead` on one queue.
async fn read_roles(aws: &Emulator, farm_id: &str, queue_id: &str) -> (u16, Value) {
    aws.get(&format!(
        "/2023-10-12/farms/{farm_id}/queues/{queue_id}/read-roles"
    ))
    .await
}

/// Hold one answer to be the refusal the trust policy of `role_arn` owes: the modelled 403,
/// carrying AWS's own sentence for it.
fn assert_refused(case: &str, role_arn: &str, status: u16, body: &Value) {
    assert_eq!(
        (status, error_code(body).as_str()),
        (403, ACCESS_DENIED),
        "case {case:?}: expected a 403 {ACCESS_DENIED}, got {status} with {body}"
    );
    let expected = could_not_assume(role_arn);
    assert_eq!(
        body.get("message").and_then(Value::as_str),
        Some(expected.as_str()),
        "case {case:?}: expected the refusal to read {expected:?}, got {body}"
    );
}

/// Hold one answer to be a served vend: the 200 and every member the modelled `AwsCredentials`
/// declares, each of which is `@required` (`smithy_query(query="shape",
/// shape="AwsCredentials")`).
fn assert_served(case: &str, status: u16, body: &Value) {
    assert_eq!(
        status, 200,
        "case {case:?}: expected the vend to be served, got {status} with {body}"
    );
    let credentials = body
        .get("credentials")
        .unwrap_or_else(|| panic!("case {case:?}: expected credentials in {body}"));
    for member in ["accessKeyId", "secretAccessKey", "sessionToken", "expiration"] {
        assert!(
            credentials.get(member).is_some(),
            "case {case:?}: expected {member} in the vended credentials {credentials}"
        );
    }
}

#[tokio::test]
async fn the_queue_roles_trust_policy_decides_whether_read_credentials_are_vended() {
    let aws = Emulator::with_cloud_watch_logs_and_identity();
    let farm_id = aws.farm("trusted").await;
    let other_farm_id = aws.farm("another").await;
    // An account that is not this emulator's, for the rows whose guard names the wrong one.
    let other_account = "111122223333";

    // Each row: the case, the trust document the queue's role carries, and whether the vend is
    // served under it.
    let rows: Vec<(&str, String, bool)> = vec![
        (
            "the published trust policy, scoped to this farm",
            scoped_to_farm(&farm_id),
            true,
        ),
        (
            "a grant with no condition at all",
            trust(json!([statement(
                VENDING_PRINCIPAL,
                "sts:AssumeRole",
                Value::Null
            )])),
            true,
        ),
        (
            "a guard scoped by a wildcard covering this farm",
            trust(json!([statement(
                VENDING_PRINCIPAL,
                "sts:AssumeRole",
                json!({"ArnLike": {"aws:SourceArn": format!("arn:aws:deadline:{REGION}:{}:farm/*", account())}}),
            )])),
            true,
        ),
        (
            "a grant under a wildcard action",
            trust(json!([statement(
                VENDING_PRINCIPAL,
                "sts:Assume*",
                Value::Null
            )])),
            true,
        ),
        (
            "the same guard naming ANOTHER farm",
            scoped_to_farm(&other_farm_id),
            false,
        ),
        (
            "a guard naming another account",
            trust(json!([statement(
                VENDING_PRINCIPAL,
                "sts:AssumeRole",
                json!({"StringEquals": {"aws:SourceAccount": other_account}}),
            )])),
            false,
        ),
        (
            "a grant to another service's principal only",
            trust(json!([statement(
                "ec2.amazonaws.com",
                "sts:AssumeRole",
                Value::Null
            )])),
            false,
        ),
        (
            // A trust policy may name only the STS role-session actions, so the row that
            // governs something else names one of those rather than another service's.
            "a statement naming a session action that is not the assume",
            trust(json!([statement(
                VENDING_PRINCIPAL,
                "sts:TagSession",
                Value::Null
            )])),
            false,
        ),
        (
            "an explicit deny beside the grant",
            trust(json!([
                statement(VENDING_PRINCIPAL, "sts:AssumeRole", Value::Null),
                {
                    "Effect": "Deny",
                    "Principal": {"Service": VENDING_PRINCIPAL},
                    "Action": "sts:AssumeRole",
                },
            ])),
            false,
        ),
        (
            "a clause over a key this assume carries no value for",
            trust(json!([statement(
                VENDING_PRINCIPAL,
                "sts:AssumeRole",
                json!({"StringEquals": {"sts:ExternalId": "shared"}}),
            )])),
            false,
        ),
    ];

    for (index, (case, document, served)) in rows.iter().enumerate() {
        let role_name = format!("DeadlineQueueTrust{index}");
        let role_arn = create_role(&aws, &role_name, document).await;
        let queue_id = create_queue(&aws, &farm_id, case, &role_arn).await;
        let before = held_sessions(&aws);
        let (status, body) = read_roles(&aws, &farm_id, &queue_id).await;
        if *served {
            assert_served(case, status, &body);
        } else {
            assert_refused(case, &role_arn, status, &body);
            assert_eq!(
                held_sessions(&aws),
                before,
                "case {case:?}: expected a refused vend to mint no session, got {body}"
            );
        }
    }
}

#[tokio::test]
async fn a_role_the_accounts_iam_holds_no_record_of_is_evidence_of_nothing() {
    // The rule's other half: this service refuses only what it can SHOW, so a `roleArn` the
    // account's IAM holds nothing for — one of another account, or provisioned out of band —
    // is vended. The rows differ along the account the role ARN names and the path it sits
    // under.
    let aws = Emulator::with_cloud_watch_logs_and_identity();
    let farm_id = aws.farm("unheld").await;
    let rows: Vec<(&str, String)> = vec![
        (
            "a role of another account",
            "arn:aws:iam::111122223333:role/DeadlineQueue".to_string(),
        ),
        (
            "a role of THIS account that IAM holds no record of",
            // Built from the account this emulator presents, so only the absent IAM record
            // tells this row from a role the account really holds.
            format!("arn:aws:iam::{}:role/NeverCreated", account()),
        ),
        (
            "a role under a path, of another account",
            "arn:aws:iam::444455556666:role/service-role/deadline/QueueRole".to_string(),
        ),
    ];

    for (case, role_arn) in &rows {
        let queue_id = create_queue(&aws, &farm_id, case, role_arn).await;
        let (status, body) = read_roles(&aws, &farm_id, &queue_id).await;
        assert_served(case, status, &body);
    }
}

#[tokio::test]
async fn rewriting_the_trust_policy_decides_the_very_next_vend() {
    // The rule holds at the moment of the call: the trust policy is read per vend rather than
    // copied onto the queue, so rewriting it to name another farm refuses the next call and
    // restoring it serves again — with the queue, the role and the farm left exactly as they
    // were throughout.
    let aws = Emulator::with_cloud_watch_logs_and_identity();
    let farm_id = aws.farm("rewritten").await;
    let other_farm_id = aws.farm("elsewhere").await;
    let role_name = "DeadlineQueueRewritten";
    let role_arn = create_role(&aws, role_name, &scoped_to_farm(&farm_id)).await;
    let queue_id = create_queue(&aws, &farm_id, "rewritten", &role_arn).await;

    let (status, body) = read_roles(&aws, &farm_id, &queue_id).await;
    assert_served("the trust names this farm", status, &body);

    rewrite_trust(&aws, role_name, &scoped_to_farm(&other_farm_id)).await;
    let before = held_sessions(&aws);
    let (status, body) = read_roles(&aws, &farm_id, &queue_id).await;
    assert_refused("the trust names another farm", &role_arn, status, &body);
    assert_eq!(
        held_sessions(&aws),
        before,
        "case \"the trust names another farm\": expected no session to be minted, got {body}"
    );

    rewrite_trust(&aws, role_name, &scoped_to_farm(&farm_id)).await;
    let (status, body) = read_roles(&aws, &farm_id, &queue_id).await;
    assert_served("the farm-scoped trust restored", status, &body);
}

#[tokio::test]
async fn the_same_trust_decision_gates_the_fleet_role_a_worker_is_vended() {
    // The assume is the same step of every vend this service makes, so the fleet role a worker
    // asks for is decided by the same reading of the same document: the rows are the two
    // verdicts, over a fleet of the same farm.
    let aws = Emulator::with_cloud_watch_logs_and_identity();
    let farm_id = aws.farm("fleet-trust").await;
    let other_farm_id = aws.farm("fleet-elsewhere").await;

    for (case, role_name, document, served) in [
        (
            "the published trust policy, scoped to this farm",
            "DeadlineFleetTrusted",
            scoped_to_farm(&farm_id),
            true,
        ),
        (
            "the same guard naming another farm",
            "DeadlineFleetUntrusted",
            scoped_to_farm(&other_farm_id),
            false,
        ),
    ] {
        let role_arn = create_role(&aws, role_name, &document).await;
        let (status, created) = aws
            .post(
                &create_fleet_path(&farm_id),
                json!({
                    "displayName": case,
                    "roleArn": role_arn,
                    "maxWorkerCount": 4,
                    "configuration": customer_managed("LINUX", "x86_64", json!({})),
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateFleet to answer 200, got {status} with {created}"
        );
        let fleet_id = string_at(&created, "fleetId");
        let (status, worker) = create_worker(&aws, &farm_id, &fleet_id, json!({}), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateWorker to answer 200, got {status} with {worker}"
        );
        let worker_id = string_at(&worker, "workerId");

        let (status, body) = aws
            .get(&format!(
                "/2023-10-12/farms/{farm_id}/fleets/{fleet_id}/workers/{worker_id}/fleet-roles"
            ))
            .await;
        if served {
            assert_served(case, status, &body);
        } else {
            assert_refused(case, &role_arn, status, &body);
        }
    }
}
