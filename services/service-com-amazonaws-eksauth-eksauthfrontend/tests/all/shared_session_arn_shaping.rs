// SPDX-License-Identifier: CC0-1.0

//! THE ONE WRITING OF A SESSION'S ARN: the assumed-role identity this exchange reports for
//! the session it vends is shaped by the workspace's shared writing of that form,
//! `::service_common::iam_role::assumed_role_session_arn`, rather than by a spelling of
//! this crate's own — so the ARN this operation reports and every other service's rendering
//! of the same identity are one value.
//!
//! RULE: for a session of a role, the assumed-role user's ARN is the shared shaping of that
//! role's OWN ARN and the session's name — the partition, the account and the role name
//! read off the role ARN — whichever of the two session-vending paths produced it: the
//! direct one, where the association's own role is the role vended, and the CHAINED one,
//! where the target role at the end of the chain is. Both paths asked a private copy of the
//! shaping for that value before this test; both ask the shared writing now.
//!
//! The rows span what the shaping generalises over: the form of the role's ARN (a role at
//! the root of the account, a role under a nested path, a role of another partition),
//! whether IAM holds a record of the role at all, and which of the two paths vended the
//! session.

use service_com_amazonaws_eksauth_eksauthfrontend::state::{
    service_state, ProgrammedAssociation, ServiceAccountTokenRequest, DEFAULT_REGION,
};

use crate::assume_role_for_pod_identity::Harness;
use crate::assumed_role_user_id::{
    create_role, harness_with_iam, open_trust_policy, role_arn, session_name_of,
};

/// The cluster these rows run in — its own, so the shared harness's seeded clusters are
/// left exactly as they were.
const CLUSTER: &str = "shared-session-arn-cluster";

/// The Kubernetes namespace every row's service account lives in.
const NAMESPACE: &str = "default";

/// The role the chaining row's association binds: the role the chain assumes FROM, whose
/// session is one of the two principals the target role's trust policy judges — the other
/// former call site of the private shaping.
const CHAIN_SOURCE_ROLE: &str = "shared-arn-chain-source-role";

/// The role that chain ends at: the role the vended credentials really speak for, and so
/// the role the reported session must be a session OF.
const CHAIN_TARGET_ROLE: &str = "shared-arn-chain-target-role";

/// One row: the association the control plane published, and the role at the end of its
/// chain.
#[derive(Debug, Clone)]
struct Row {
    case: &'static str,
    service_account: &'static str,
    /// The `roleArn` of the association, as the control plane published it.
    association_role_arn: String,
    /// The `targetRoleArn` of the association, where it chains into one.
    target_role_arn: Option<String>,
    /// The ARN of the role at the end of the chain — the role whose session is reported.
    vended_role_arn: String,
}

/// The pod every row's token is projected into, which the session name carries.
fn pod_name(service_account: &str) -> String {
    format!("{service_account}-pod")
}

/// One association as the EKS control plane published it.
fn published(index: usize, row: &Row) -> ProgrammedAssociation {
    let account = engine::emulator_account_id();
    let association_id = format!("a-sharedarn{index:04}");
    ProgrammedAssociation {
        association_arn: format!(
            "arn:aws:eks:{DEFAULT_REGION}:{account}:podidentityassociation/{CLUSTER}\
             /{association_id}"
        ),
        association_id,
        namespace: NAMESPACE.to_string(),
        service_account: row.service_account.to_string(),
        role_arn: row.association_role_arn.clone(),
        policy: None,
        target_role_arn: row.target_role_arn.clone(),
        external_id: None,
        disable_session_tags: None,
        workload_identity_provider_arn: None,
    }
}

/// Program `associations` onto [`CLUSTER`], registering it, and insist every one was
/// recorded.
fn program(harness: &Harness, associations: &[ProgrammedAssociation]) {
    let state = service_state(&*harness.engine).expect("the in-memory engine carries this state");
    let count = state
        .lock()
        .program_pod_identity_associations(CLUSTER, DEFAULT_REGION, associations);
    assert_eq!(
        count,
        associations.len(),
        "setup: every association must be programmed, got {count}"
    );
}

/// Exchange a token [`CLUSTER`] issues for `service_account`, projected into that service
/// account's own pod, and answer the status and the parsed body of the exchange.
async fn exchange(harness: &Harness, service_account: &str) -> (u16, serde_json::Value) {
    let token = harness.token_request(
        CLUSTER,
        ServiceAccountTokenRequest::for_pod(NAMESPACE, service_account, &pod_name(service_account)),
    );
    harness.assume(CLUSTER, &token).await
}

/// The rows this suite drives, with the IAM records the chaining row needs in place.
async fn rows(harness: &Harness) -> Vec<Row> {
    let account = engine::emulator_account_id();
    let root = format!("arn:aws:iam::{account}:root");

    // The chain: the role it assumes FROM has to exist before a trust policy may name it,
    // and the role it ends AT admits exactly that role.
    create_role(harness, CHAIN_SOURCE_ROLE, &open_trust_policy(&root)).await;
    create_role(
        harness,
        CHAIN_TARGET_ROLE,
        &open_trust_policy(&role_arn(CHAIN_SOURCE_ROLE)),
    )
    .await;
    create_role(harness, "shared-arn-held-role", &open_trust_policy(&root)).await;

    vec![
        Row {
            case: "a role at the root of the account, IAM holds no record of",
            service_account: "shared-arn-root-sa",
            association_role_arn: format!("arn:aws:iam::{account}:role/shared-arn-root-role"),
            target_role_arn: None,
            vended_role_arn: format!("arn:aws:iam::{account}:role/shared-arn-root-role"),
        },
        Row {
            case: "a role under a nested path, which IAM addresses by its name alone",
            service_account: "shared-arn-path-sa",
            association_role_arn: format!(
                "arn:aws:iam::{account}:role/team/platform/shared-arn-path-role"
            ),
            target_role_arn: None,
            vended_role_arn: format!(
                "arn:aws:iam::{account}:role/team/platform/shared-arn-path-role"
            ),
        },
        Row {
            case: "a role of another partition, named in that partition",
            service_account: "shared-arn-gov-sa",
            association_role_arn: format!("arn:aws-us-gov:iam::{account}:role/shared-arn-gov-role"),
            target_role_arn: None,
            vended_role_arn: format!("arn:aws-us-gov:iam::{account}:role/shared-arn-gov-role"),
        },
        Row {
            case: "a role IAM holds a record of",
            service_account: "shared-arn-held-sa",
            association_role_arn: role_arn("shared-arn-held-role"),
            target_role_arn: None,
            vended_role_arn: role_arn("shared-arn-held-role"),
        },
        Row {
            case: "an association that chains into a target role: the END of the chain",
            service_account: "shared-arn-chain-sa",
            association_role_arn: role_arn(CHAIN_SOURCE_ROLE),
            target_role_arn: Some(role_arn(CHAIN_TARGET_ROLE)),
            vended_role_arn: role_arn(CHAIN_TARGET_ROLE),
        },
    ]
}

/// THE RULE: whichever path vended the session — the direct mint of the association's own
/// role, or the chain into a target role, the two places this crate asked a private copy of
/// the shaping — the assumed-role user's ARN the exchange reports is the SHARED writing of
/// that form over the vended role's own ARN and the session's name.
#[tokio::test]
async fn the_reported_session_arn_is_the_shared_shaping_of_the_vended_role() {
    let harness = harness_with_iam();
    let rows = rows(&harness).await;
    let associations: Vec<ProgrammedAssociation> = rows
        .iter()
        .enumerate()
        .map(|(index, row)| published(index, row))
        .collect();
    program(&harness, &associations);

    for row in &rows {
        let (status, body) = exchange(&harness, row.service_account).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the exchange to be served, got {status} {body}",
            row.case
        );
        let reported = body["assumedRoleUser"]["arn"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let assume_role_id = body["assumedRoleUser"]["assumeRoleId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let session_name = session_name_of(&assume_role_id);
        assert!(
            !session_name.is_empty(),
            "case {:?}: the exchange reports the session it minted, got \
             {assume_role_id:?}",
            row.case
        );

        // The value the WORKSPACE writes for that identity, asked of the shared writing
        // itself — so a spelling of this crate's own could not answer this row.
        let expected = ::service_common::iam_role::assumed_role_session_arn(
            &row.vended_role_arn,
            session_name,
        );
        assert_eq!(
            reported, expected,
            "case {:?}: expected the shared shaping {expected:?} of the session that was \
             minted, got {reported:?}",
            row.case
        );
        // A chained row is the END of its chain: the session reported is never one of the
        // role the chain assumed FROM, whose own session ARN the chain is judged by.
        if row.target_role_arn.is_some() {
            let source = ::service_common::iam_role::assumed_role_session_arn(
                &row.association_role_arn,
                session_name,
            );
            assert_ne!(
                reported, source,
                "case {:?}: the session vended is one of the target role, not of the role \
                 the chain assumed from",
                row.case
            );
        }
    }
}
