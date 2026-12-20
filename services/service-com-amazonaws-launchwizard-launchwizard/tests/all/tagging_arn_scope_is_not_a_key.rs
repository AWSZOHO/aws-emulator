// SPDX-License-Identifier: CC0-1.0

//! Cover for WHICH part of a tagging `resourceArn` decides the resource, driven over HTTP
//! through the same router the production emulator serves with.
//!
//! The rule under test: for the three resource-tagging operations the resource the call acts
//! on is decided by the deployment ID in the ARN's resource field, so an ARN whose id names no
//! deployment is refused by the shared tagging layer in front of the service in its OWN
//! vocabulary — HTTP 404, wire code `NotFoundException`, the fixed sentence `Resource was not
//! found` — whatever partition, region and account the ARN names, and the refusal renders none
//! of them. The sibling `tagging_layer_not_found` suite spans the operations and the payloads
//! they carry; this one spans the ARN's scope, which neither it nor `tagging_layer_invalid_arn`
//! varies.
//!
//! Every assertion runs over a TABLE whose rows differ along what the rule generalises over:
//! the partition, the region and the account the ARN names (the scope this endpoint serves,
//! another region of it, another account, and the other published partitions), crossed with the
//! three tagging operations and with an id that is absent and one that is stored.
//!
//! Whether a tagging call reaches a resource through an ARN naming ANOTHER account or another
//! partition is a question neither this service's model nor the recording this suite's issue
//! carries answers, so nothing here pins a success for one: the rows outside the scope this
//! endpoint serves appear only in the not-found half, where the answer is the same either way,
//! and the half that asserts a stored deployment is reached runs over the served scope alone.

use serde_json::{json, Value};

use crate::deployment_lifecycle::ACCOUNT;
use crate::harness::{Harness, REGION};
use crate::resource_tagging::{
    deployment_arn, deployment_tags, deployment_to_tag, listed_tags, tags_path, untag_path,
};
use crate::tagging_layer_not_found::{
    absent_deployment_ids, assert_tagging_not_found, call, TAGGING_OPERATIONS,
};

/// A deployment id this service never minted, in the form one is minted in — taken from the
/// table of absent ids the sibling suite owns, so what counts as "absent but well-formed" is
/// defined in ONE place and the rows here vary the scope around it instead.
fn absent_deployment_id() -> String {
    absent_deployment_ids()
        .into_iter()
        .next()
        .expect("the shared table names at least one absent deployment id")
        .1
}

/// An account id that is NOT the one this emulator answers under, in the form an account id
/// takes (twelve digits).
const OTHER_ACCOUNT: &str = "210987654321";

/// One scope an ARN can name: a label, the partition, the region and the account, and whether
/// it is inside the scope this endpoint serves — the partition and account it answers under.
struct Scope {
    case: &'static str,
    partition: &'static str,
    region: &'static str,
    account: &'static str,
    served: bool,
}

/// The scopes a well-formed Launch Wizard ARN can name. An ARN is
/// `arn:<partition>:<service>:<region>:<account-id>:<resource>`, and the partitions below are
/// the ones AWS publishes for the ARN format (`aws` for the commercial regions, `aws-cn` for
/// China, `aws-us-gov` for GovCloud, `aws-iso*` for the isolated regions), each paired with a
/// region of that partition. The first two rows are inside the scope this endpoint serves (its
/// own account in the commercial partition); the rest name another account or another
/// partition and are the rows the not-found half alone runs over.
fn arn_scopes() -> Vec<Scope> {
    vec![
        Scope {
            case: "the region the endpoint serves",
            partition: "aws",
            region: REGION,
            account: ACCOUNT,
            served: true,
        },
        Scope {
            case: "another region of the same partition and account",
            partition: "aws",
            region: "ap-southeast-2",
            account: ACCOUNT,
            served: true,
        },
        Scope {
            case: "another account",
            partition: "aws",
            region: REGION,
            account: OTHER_ACCOUNT,
            served: false,
        },
        Scope {
            case: "the China partition",
            partition: "aws-cn",
            region: "cn-north-1",
            account: OTHER_ACCOUNT,
            served: false,
        },
        Scope {
            case: "the GovCloud partition",
            partition: "aws-us-gov",
            region: "us-gov-west-1",
            account: ACCOUNT,
            served: false,
        },
        Scope {
            case: "an isolated partition",
            partition: "aws-iso",
            region: "us-iso-east-1",
            account: ACCOUNT,
            served: false,
        },
    ]
}

impl Scope {
    /// The deployment ARN this scope names `deployment_id` by.
    fn arn(&self, deployment_id: &str) -> String {
        let Scope {
            partition,
            region,
            account,
            ..
        } = self;
        format!("arn:{partition}:launchwizard:{region}:{account}:deployment/{deployment_id}")
    }
}

#[tokio::test]
async fn an_absent_deployment_is_not_found_whatever_scope_the_arn_names() {
    let harness = Harness::new();
    // A deployment exists throughout, so a refusal below is about the id the ARN carries and
    // not about an empty store.
    deployment_to_tag(&harness, "arn-scope-absent").await;
    let absent = absent_deployment_id();

    for scope in arn_scopes() {
        let arn = scope.arn(&absent);
        for operation in TAGGING_OPERATIONS {
            let payload = vec![("Owner".to_string(), "team".to_string())];
            let reply = call(&harness, operation, &arn, &payload).await;
            let case = format!("{operation} against {}", scope.case);
            assert_tagging_not_found(&case, &reply, &absent);
            // The sentence is fixed, so nothing the scope named is rendered into it either.
            let message = reply.body["message"].as_str().unwrap_or_default();
            for probe in [scope.region, scope.account, arn.as_str()] {
                assert!(
                    !message.contains(probe),
                    "case {case:?}: the message must not render {probe:?}, got {message:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn the_stored_deployment_is_reached_by_its_id_in_the_scope_the_endpoint_serves() {
    let harness = Harness::new();
    let id = deployment_to_tag(&harness, "arn-scope-stored").await;
    // The ARN this service itself hands out for that deployment: every row below has to reach
    // the very same record, which is what reading back through this one proves.
    let canonical = deployment_arn(&id);

    for (index, scope) in arn_scopes()
        .into_iter()
        .filter(|scope| scope.served)
        .enumerate()
    {
        let arn = scope.arn(&id);
        let case = format!("tagging through {}", scope.case);
        let key = format!("Scope{index}");
        let value = scope.case.to_string();

        // The write goes through the scoped ARN ...
        let written: serde_json::Map<String, Value> =
            std::iter::once((key.clone(), json!(value))).collect();
        harness
            .expect_ok(
                &case,
                "POST",
                &tags_path(&arn),
                Some(&json!({"tags": written})),
            )
            .await;

        // ... and lands on the one stored deployment, as both of its readers report: the
        // tagging read through the ARN this service hands out, and the deployment's own read.
        let listed = listed_tags(&harness, &case, &canonical).await;
        assert_eq!(
            listed.get(&key),
            Some(&value),
            "case {case:?}: the write must land on the deployment the id names, got {listed:?}"
        );
        let on_record = deployment_tags(&harness, &case, &id).await;
        assert_eq!(
            on_record, listed,
            "case {case:?}: both readers must report one tag set, got {on_record:?} against \
             {listed:?}"
        );

        // Reading through the scoped ARN reports that same set: inside the scope this endpoint
        // serves, the region the ARN names selects nothing of its own.
        let through_scope = listed_tags(&harness, &case, &arn).await;
        assert_eq!(
            through_scope, listed,
            "case {case:?}: the scoped ARN must report the same tags as the service's own, got \
             {through_scope:?} against {listed:?}"
        );

        // And the removal goes through the scoped ARN too, leaving the record as it was.
        harness
            .expect_ok(
                &case,
                "DELETE",
                &untag_path(&arn, std::slice::from_ref(&key)),
                None,
            )
            .await;
        let after = listed_tags(&harness, &case, &canonical).await;
        assert!(
            !after.contains_key(&key),
            "case {case:?}: the removal must land on the deployment the id names, got {after:?}"
        );
    }
}
