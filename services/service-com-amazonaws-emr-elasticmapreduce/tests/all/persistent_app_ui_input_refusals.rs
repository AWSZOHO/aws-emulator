// SPDX-License-Identifier: CC0-1.0

//! What `CreatePersistentAppUI` says about an input it cannot use, end to end over the wire.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.<Op>` and an `awsJson1_1` body — through the router's
//! `dispatch`, using the harness `tests/all/job_flow_lifecycle.rs` owns, so these are the same
//! bytes an SDK client sends.
//!
//! THE RULES these tables assert:
//!
//! 1. the persistent application-UI plane words a value outside the value set one of its
//!    enum-valued members declares by naming the MEMBER alone — fixed text, with neither the
//!    rejected value nor the admissible set in it — under the request-validation identity, so
//!    the plane answers one sentence for every such value;
//! 2. an ARN names a resource by an id of the class that resource's ids are drawn from, so a
//!    target ARN carrying a value outside that class names no resource at all and is refused
//!    as the VALUE it was, quoting the whole ARN the request sent; a target ARN whose id IS of
//!    the class names a cluster, and one this account does not hold is refused by the
//!    cluster rule that plane states with no value in it.

use serde_json::json;

use crate::job_flow_lifecycle::{assert_refused, kept_alive_request, Emr};
use crate::refusal_messages::message;

/// The request-validation envelope's `__type`, which this plane answers a rejected input
/// under.
const REQUEST_VALIDATION: &str = "ValidationException";

/// Every value `ProfilerType` declares (`smithy_query(query="shape", shape="ProfilerType")`:
/// `SHS | TEZUI | YTS`), each of which must be SERVED rather than refused.
const PROFILER_TYPES: [&str; 3] = ["SHS", "TEZUI", "YTS"];

/// The sentence this plane states for a value outside an enum-valued member's value set.
const PROFILER_TYPE_NOT_VALID: &str = "ProfilerType is not valid.";

/// A cluster ARN of this account's Region and id form, carrying `cluster_id` as its resource
/// id — the form `RunJobFlow` mints an ARN in.
fn cluster_arn(cluster_id: &str) -> String {
    format!("arn:aws:elasticmapreduce:us-east-1:123456789012:cluster/{cluster_id}")
}

/// A cluster id of `characters` characters, drawn from the characters a minted id carries.
fn cluster_id_of_length(characters: usize) -> String {
    format!("j-{}", "K".repeat(characters.saturating_sub(2)))
}

/// RULE 1: a `ProfilerType` outside the declared value set is refused with the plane's own
/// sentence — the member named, no value echoed and no value set listed.
///
/// The rows span what the rule generalises over: the lower-cased spelling of a declared value,
/// a value of the NEIGHBOURING vocabulary the same interface is addressed by
/// (`PersistentAppUIType`'s `TEZ`), an unrelated word, a numeric-looking value and the empty
/// string.
#[tokio::test]
async fn a_profiler_type_outside_the_value_set_is_refused_naming_the_member_alone() {
    let emr = Emr::new();
    let live = emr.ok("RunJobFlow", kept_alive_request("profiler-type")).await;
    let target = live["ClusterArn"]
        .as_str()
        .unwrap_or_else(|| panic!("RunJobFlow must answer a ClusterArn, got {live}"))
        .to_string();

    for profiler in ["shs", "TEZ", "SPARKUI", "0", ""] {
        let case = format!("CreatePersistentAppUI with ProfilerType {profiler:?}");
        let (status, payload) = emr
            .call(
                "CreatePersistentAppUI",
                json!({ "TargetResourceArn": &target, "ProfilerType": profiler }),
            )
            .await;
        assert_refused(&case, status, &payload, REQUEST_VALIDATION);
        let said = message(&case, &payload);
        assert_eq!(
            said, PROFILER_TYPE_NOT_VALID,
            "case {case:?}: unexpected message in {payload}"
        );
        assert!(
            !said.contains(profiler) || profiler.is_empty(),
            "case {case:?}: the rejected value must not be echoed, got {said:?}"
        );
        for declared in PROFILER_TYPES {
            assert!(
                !said.contains(declared),
                "case {case:?}: the admissible set must not be listed, got {said:?}"
            );
        }
    }

    // Every value the set DOES declare is served, so the refusal above is about the value and
    // not about the member.
    for profiler in PROFILER_TYPES {
        let case = format!("CreatePersistentAppUI with ProfilerType {profiler:?}");
        let created = emr
            .ok(
                "CreatePersistentAppUI",
                json!({ "TargetResourceArn": &target, "ProfilerType": profiler }),
            )
            .await;
        assert!(
            created["PersistentAppUIId"].as_str().is_some(),
            "case {case:?}: a declared profiler type is served, got {created}"
        );
    }
}

/// RULE 2: a target ARN whose embedded cluster id is outside the class a cluster id is drawn
/// from is refused as the value it was, quoting the WHOLE ARN; an ARN whose id is of the class
/// names a cluster, so one this account does not hold draws the cluster rule instead.
///
/// The rows span what the rule generalises over: an id past the widest the plane resolves by
/// one character and far past it, ids carrying characters no minted id is drawn from (a space,
/// a slash and a dot), and — for the other half — ids of the class at the widest width the
/// plane resolves and at the form Amazon EMR mints.
#[tokio::test]
async fn a_target_arn_whose_cluster_id_is_outside_the_class_is_refused_quoting_the_arn() {
    let emr = Emr::new();
    let live = emr.ok("RunJobFlow", kept_alive_request("target-arn")).await;
    let live_arn = live["ClusterArn"]
        .as_str()
        .unwrap_or_else(|| panic!("RunJobFlow must answer a ClusterArn, got {live}"))
        .to_string();

    // Leg one: an id outside the class — the ARN around it is well formed, and the whole ARN
    // is what is quoted back.
    let rows: Vec<(&str, String)> = vec![
        (
            "one character past the width the plane resolves",
            cluster_id_of_length(131),
        ),
        ("far past that width", cluster_id_of_length(1_024)),
        ("an id carrying a space", "j-HAS A SPACE".to_string()),
        ("an id carrying a slash", "j-HAS/A/SLASH".to_string()),
        ("an id carrying a dot", "j-HAS.A.DOT".to_string()),
    ];
    for (case, cluster_id) in &rows {
        let target = cluster_arn(cluster_id);
        let case = format!("CreatePersistentAppUI with a cluster id {case}");
        let (status, payload) = emr
            .call(
                "CreatePersistentAppUI",
                json!({ "TargetResourceArn": &target }),
            )
            .await;
        assert_refused(&case, status, &payload, REQUEST_VALIDATION);
        assert_eq!(
            message(&case, &payload),
            format!("'{target}' is not valid."),
            "case {case:?}: the whole ARN as sent must be quoted, got {payload}"
        );
    }

    // Leg two: an id of the class names a cluster, so an ARN carrying one this account does
    // not hold draws the cluster rule — stated with no value in it.
    for (case, cluster_id) in [
        ("at the width the plane resolves", cluster_id_of_length(130)),
        ("of the form Amazon EMR mints", "j-ZZZZZZZZZZZZZ".to_string()),
    ] {
        let target = cluster_arn(&cluster_id);
        let case = format!("CreatePersistentAppUI with a cluster id {case}");
        let (status, payload) = emr
            .call(
                "CreatePersistentAppUI",
                json!({ "TargetResourceArn": &target }),
            )
            .await;
        assert_refused(&case, status, &payload, REQUEST_VALIDATION);
        assert_eq!(
            message(&case, &payload),
            "Cluster id is not valid.",
            "case {case:?}: an id of the class names a cluster, got {payload}"
        );
    }

    // The ARN of a cluster this account holds is still served, so nothing above was a blanket
    // refusal of the operation.
    let created = emr
        .ok(
            "CreatePersistentAppUI",
            json!({ "TargetResourceArn": &live_arn }),
        )
        .await;
    assert!(
        created["PersistentAppUIId"].as_str().is_some(),
        "a target this account holds is served, got {created}"
    );
}
