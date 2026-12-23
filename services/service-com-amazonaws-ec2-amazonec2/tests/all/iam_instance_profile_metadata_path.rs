// SPDX-License-Identifier: CC0-1.0

//! The instance metadata path a disassociated IAM instance profile reports, over the wire the
//! service speaks (`ec2Query`, an `application/x-www-form-urlencoded` POST answered with XML —
//! README.md / OPERATIONS.md "Wire protocol").
//!
//! THE RULE: `DisassociateIamInstanceProfile` answers with the association it took away, and
//! that answer names the instance metadata path the profile's credentials were served under —
//! the category this service's own metadata service publishes them at
//! ([`ec2::state::IAM_SECURITY_CREDENTIALS_METADATA_PATH`]), so a client that derives the IMDS
//! credential path from the association report reads the path the guest really serves. The
//! element is this operation's own projection: the published model snapshot declares it nowhere
//! on the shape (`smithy-model/LOCAL-ADDITIONS.md`) and the recorded corpus carries it on the
//! disassociation alone, so the association report of the associate carries none.
//!
//! The rows differ along what the rule generalises over: how the request spells the profile (by
//! name and by ARN), which profile each instance runs as, and whether the disassociation is the
//! first call or a second one over an association already on its way out — the path is a fact of
//! where credentials are published, not of any one request.

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::elements;
use super::wire::{child, child_text, document, param, Param};

/// The Region every call here is signed for: the account's default VPC and subnets are seeded
/// for the emulator's default Region, and the instances are launched into one of them.
const REGION: &str = "us-east-1";

/// The AMI every launch here names. Which image an instance came from has nothing to do with
/// the profile it runs as, so one serves every row.
const AMI: &str = "ami-0123456789abcdef0";

/// One EC2 emulator over its own engine.
fn emulator() -> MultiServiceRouter {
    super::ec2_query::emulator().0
}

/// One `action` call carrying `params`, required to succeed, as its body.
async fn ok(router: &MultiServiceRouter, case: &str, action: &str, params: &[Param]) -> String {
    let (status, body) = super::ec2_query::call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// Launch one instance and answer its id.
async fn launch(router: &MultiServiceRouter, case: &str) -> String {
    let body = ok(
        router,
        case,
        "RunInstances",
        &[
            param("ImageId", AMI),
            param("MinCount", "1"),
            param("MaxCount", "1"),
        ],
    )
    .await;
    let launched = elements(&body, "instanceId");
    let [instance_id] = launched.as_slice() else {
        panic!("case {case:?}: one launched instance, got {launched:?}");
    };
    instance_id.clone()
}

/// The `instanceMetadataPathPrefix` the one association in `body` reports, and `None` when the
/// association carries no such element at all.
fn reported_path_prefix(case: &str, body: &str) -> Option<String> {
    let parsed = document(case, body);
    let association = parsed
        .descendants()
        .find(|node| node.is_element() && child(*node, "associationId").is_some())
        .unwrap_or_else(|| panic!("case {case:?}: no association in {body}"));
    child_text(association, "instanceMetadataPathPrefix")
}

/// The association id the one association in `body` carries.
fn reported_association_id(case: &str, body: &str) -> String {
    let parsed = document(case, body);
    let association = parsed
        .descendants()
        .find(|node| node.is_element() && child(*node, "associationId").is_some())
        .unwrap_or_else(|| panic!("case {case:?}: no association in {body}"));
    child_text(association, "associationId")
        .unwrap_or_else(|| panic!("case {case:?}: the association carries no id: {body}"))
}

/// One row: the case, and the profile the instance is given, as the request spells it.
fn rows() -> Vec<(&'static str, Vec<Param>)> {
    vec![
        (
            "a profile named by name",
            vec![param("IamInstanceProfile.Name", "app-server")],
        ),
        (
            "a profile named by ARN",
            vec![param(
                "IamInstanceProfile.Arn",
                &engine::emulator_arn("iam", "", "instance-profile/batch-worker"),
            )],
        ),
        (
            "a profile whose name carries punctuation",
            vec![param("IamInstanceProfile.Name", "team_app.server-1")],
        ),
    ]
}

#[tokio::test]
async fn a_disassociated_profile_names_the_metadata_path_its_credentials_were_served_at() {
    let router = emulator();
    let published = ec2::state::IAM_SECURITY_CREDENTIALS_METADATA_PATH;
    // The member names the SAME category the metadata service serves those credentials at, so
    // the path a client derives from this answer is the path the guest publishes.
    assert!(
        ec2::state::IAM_SECURITY_CREDENTIALS_PATH.ends_with(published),
        "the published credential path {:?} must end in the category {published:?}",
        ec2::state::IAM_SECURITY_CREDENTIALS_PATH
    );

    for (case, profile) in rows() {
        let instance_id = launch(&router, case).await;
        let mut params = vec![param("InstanceId", &instance_id)];
        params.extend_from_slice(&profile);
        let associated = ok(&router, case, "AssociateIamInstanceProfile", &params).await;
        // Recorded behaviour: the association report of an ASSOCIATE carries no such element,
        // so the projection is the disassociation's own.
        assert_eq!(
            reported_path_prefix(case, &associated),
            None,
            "case {case:?}: the associate reports no metadata path, got {associated}"
        );
        let association_id = reported_association_id(case, &associated);

        let disassociated = ok(
            &router,
            case,
            "DisassociateIamInstanceProfile",
            &[param("AssociationId", &association_id)],
        )
        .await;
        assert_eq!(
            reported_path_prefix(case, &disassociated).as_deref(),
            Some(published),
            "case {case:?}: the disassociation must name the metadata path the profile's \
             credentials were served under, got {disassociated}"
        );

        // A second disassociation of the association already on its way out answers it as it
        // stands — and answers the same path, because the path is a fact of where credentials
        // are published rather than of the call.
        let again = ok(
            &router,
            case,
            "DisassociateIamInstanceProfile",
            &[param("AssociationId", &association_id)],
        )
        .await;
        assert_eq!(
            reported_path_prefix(case, &again).as_deref(),
            Some(published),
            "case {case:?}: a repeated disassociation names the same path, got {again}"
        );
    }
}
