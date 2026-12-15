// SPDX-License-Identifier: CC0-1.0

//! A member whose own documentation names the scheduler release it NEEDS, driven over the
//! awsJson1_0 wire through the same router the emulator serves from, on the harness
//! [`crate::cluster_lifecycle`] builds.
//!
//! RULE under test: a minimum scheduler release a member's documentation states is one the
//! service enforces against the release the OWNING CLUSTER runs — a request carrying that
//! member on a cluster whose scheduler is older is refused `ValidationException` naming the
//! member, and nothing of that request is persisted; a cluster on that release or newer takes
//! it, and a request that does not carry the member is served whatever release the cluster is
//! on. The member the service has such a requirement for today is a compute node group's
//! `scaleDownIdleTimeInSeconds`: "Requires Slurm version 25.11 or later"
//! (`smithy_query(query="doc",shape="ComputeNodeGroupSlurmConfiguration",member="scaleDownIdleTimeInSeconds")`,
//! worded identically on the create and the update request shapes), so both paths that write
//! it are read here.
//!
//! The rows span what the rule generalises over: the release the cluster runs, at each side of
//! the published bound and at the bound itself; the values the member admits, the documented
//! removal sentinel included, since it is the MEMBER and not its value that needs the release;
//! and both paths that write it.
//!
//! Each test builds its own engine, and nothing here waits on the wall clock: a transition
//! this service owes is materialised before the next request is answered.

use serde_json::{json, Value};
use service_com_amazonaws_pcs_awsparallelcomputingservice::service::wire::CLIENT_ERROR_STATUS;
use service_com_amazonaws_pcs_awsparallelcomputingservice::state::{
    REMOVE_SCALE_DOWN_IDLE_TIME_OVERRIDE, SCALE_DOWN_IDLE_TIME_OVERRIDE_MEMBER,
    SCALE_DOWN_IDLE_TIME_OVERRIDE_SCHEDULER_VERSION, STATUS_ACTIVE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::cluster_lifecycle::{call, create_cluster, create_compute_node_group, emulator};

/// Releases OLDER than the one the member requires, so a request carrying it is refused: a
/// major behind, the release before the bound in each of the two widths a label is written in,
/// and a label from before the scheme reached two-digit majors. Read against
/// [`SCALE_DOWN_IDLE_TIME_OVERRIDE_SCHEDULER_VERSION`], the release the member's own
/// documentation states.
const OLDER_RELEASES: &[&str] = &["24.11", "25.05", "25.10", "25.5", "9.1"];

/// Releases that are the required one or NEWER, so the same request is served: the published
/// bound itself, the same bound written with a patch component (a label that names the same
/// release), a patch release of it, the next minor, and the next major.
const SUPPORTED_RELEASES: &[&str] = &["25.11", "25.11.0", "25.11.2", "25.12", "26.05"];

/// Values the member admits, at each published bound of its `@range(min: -1, max: 10000000)`
/// and between them. `-1` is the value its documentation gives a meaning of its own — it
/// REMOVES the override — and it is here because the requirement is about the member, not
/// about the value it carries.
const OVERRIDE_VALUES: &[i64] = &[
    REMOVE_SCALE_DOWN_IDLE_TIME_OVERRIDE as i64,
    0,
    900,
    10_000_000,
];

/// The clause the service states about this member when the cluster's scheduler is older than
/// the release it requires, spelled out rather than built from the constants so this pins the
/// WORDING and not just the composition.
fn clause() -> String {
    "scaleDownIdleTimeInSeconds is only supported for Slurm version 25.11 or later.".to_string()
}

/// The whole sentence that refusal states: the member that was invalid, then the clause.
fn sentence() -> String {
    format!("Invalid scaleDownIdleTimeInSeconds: {}", clause())
}

/// A `CreateCluster` request whose scheduler runs `version`.
fn cluster_on(name: &str, version: &str) -> Value {
    let mut request = create_cluster(name, "SMALL");
    if let Some(target) = request.as_object_mut() {
        target.insert(
            "scheduler".to_string(),
            json!({"type": "SLURM", "version": version}),
        );
    }
    request
}

/// Create a cluster running `version` and answer its generated id. The request that follows a
/// create observes the cluster settled, so there is nothing to wait for.
async fn cluster_running(router: &MultiServiceRouter, name: &str, version: &str) -> String {
    let (status, created) = call(router, "CreateCluster", &cluster_on(name, version)).await;
    assert_eq!(
        status, 200,
        "setup: CreateCluster on {version}: got {status} with {created}"
    );
    created["cluster"]["id"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// A `CreateComputeNodeGroup` request carrying `seconds` as the per-group override.
fn create_with_override(cluster: &str, name: &str, seconds: i64) -> Value {
    let mut request = create_compute_node_group(cluster, name);
    if let Some(target) = request.as_object_mut() {
        target.insert(
            "slurmConfiguration".to_string(),
            json!({SCALE_DOWN_IDLE_TIME_OVERRIDE_MEMBER: seconds}),
        );
    }
    request
}

/// The stored compute node group, as `GetComputeNodeGroup` reports it, with the status the
/// read answered.
async fn read_group(router: &MultiServiceRouter, cluster: &str, group: &str) -> (u16, Value) {
    call(
        router,
        "GetComputeNodeGroup",
        &json!({
            "clusterIdentifier": cluster,
            "computeNodeGroupIdentifier": group,
        }),
    )
    .await
}

/// Assert `refused` is the modelled `ValidationException` this service states about the
/// member: the sentence, the `@required` reason, and one `fieldList` entry naming the member
/// and carrying the clause.
fn assert_refused_for_the_release(case: &str, status: u16, refused: &Value) {
    assert_eq!(
        (status, refused["__type"].as_str()),
        (CLIENT_ERROR_STATUS, Some("ValidationException")),
        "case {case}: expected the modelled validation failure, got {status} with {refused}"
    );
    assert_eq!(
        refused["message"].as_str(),
        Some(sentence().as_str()),
        "case {case}: expected {:?}, got {refused}",
        sentence()
    );
    assert_eq!(
        refused["reason"].as_str(),
        Some("fieldValidationFailed"),
        "case {case}: expected the reason a refusal about a member states, got {refused}"
    );
    assert_eq!(
        refused["fieldList"],
        json!([{"name": SCALE_DOWN_IDLE_TIME_OVERRIDE_MEMBER, "message": clause()}]),
        "case {case}: expected one fieldList entry naming the member, got {refused}"
    );
}

/// RULE: a compute node group CREATE carrying the override is refused on a cluster whose
/// scheduler is older than the release the member requires, and the group it asked for is not
/// created.
#[tokio::test]
async fn a_create_carrying_the_override_is_refused_on_an_older_scheduler() {
    for version in OLDER_RELEASES {
        let router = emulator();
        let cluster = cluster_running(&router, "feature-gate-create", version).await;

        for (index, seconds) in OVERRIDE_VALUES.iter().enumerate() {
            let case = format!("a cluster on {version} asked for an override of {seconds}");
            let group = format!("gate-create-{index}");
            let (status, refused) = call(
                &router,
                "CreateComputeNodeGroup",
                &create_with_override(&cluster, &group, *seconds),
            )
            .await;
            assert_refused_for_the_release(&case, status, &refused);

            // Nothing the refused create named was persisted: the group is not there.
            let (status, read) = read_group(&router, &cluster, &group).await;
            assert_eq!(
                (status, read["__type"].as_str()),
                (CLIENT_ERROR_STATUS, Some("ResourceNotFoundException")),
                "case {case}: expected the group never to have been created, got {status} \
                 with {read}"
            );
        }
    }
}

/// RULE: an UPDATE carrying the override is refused on such a cluster, and NOTHING of that
/// request is applied — not the override, and not the other members it carried.
#[tokio::test]
async fn an_update_carrying_the_override_applies_nothing_on_an_older_scheduler() {
    for version in OLDER_RELEASES {
        let router = emulator();
        let cluster = cluster_running(&router, "feature-gate-update", version).await;
        let (status, created) = call(
            &router,
            "CreateComputeNodeGroup",
            &create_compute_node_group(&cluster, "gate-update"),
        )
        .await;
        assert_eq!(
            status, 200,
            "setup: CreateComputeNodeGroup on {version}: got {status} with {created}"
        );
        let group = created["computeNodeGroup"]["id"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let (status, before) = read_group(&router, &cluster, &group).await;
        assert_eq!(
            status, 200,
            "setup: GetComputeNodeGroup on {version}: got {status} with {before}"
        );
        let stored = before["computeNodeGroup"].clone();

        for seconds in OVERRIDE_VALUES {
            let case = format!("a cluster on {version} asked for an override of {seconds}");
            // The request carries a scaling bound as well, so what a refusal must NOT have
            // applied is read on a member of the request other than the gated one too.
            let (status, refused) = call(
                &router,
                "UpdateComputeNodeGroup",
                &json!({
                    "clusterIdentifier": &cluster,
                    "computeNodeGroupIdentifier": &group,
                    "slurmConfiguration": {SCALE_DOWN_IDLE_TIME_OVERRIDE_MEMBER: seconds},
                    "scalingConfiguration": {"minInstanceCount": 1, "maxInstanceCount": 9},
                }),
            )
            .await;
            assert_refused_for_the_release(&case, status, &refused);

            // The stored group is exactly what it was: the override is still absent, the
            // scaling bounds the refused update asked for were never stored, and the group
            // was not even moved out of its settled status.
            let (status, read) = read_group(&router, &cluster, &group).await;
            assert_eq!(status, 200, "case {case}: GetComputeNodeGroup got {read}");
            assert_eq!(
                read["computeNodeGroup"], stored,
                "case {case}: expected the group exactly as it was stored ({stored}), got \
                 {read}"
            );
            assert_eq!(
                read["computeNodeGroup"]["status"].as_str(),
                Some(STATUS_ACTIVE),
                "case {case}: expected the refused update to have moved no status, got {read}"
            );
        }
    }
}

/// RULE, the other side of the bound: a cluster running the required release or a newer one
/// takes the override, through both paths that write it, and every later read reports it.
#[tokio::test]
async fn the_required_release_and_newer_ones_store_the_override() {
    for version in SUPPORTED_RELEASES {
        let router = emulator();
        let cluster = cluster_running(&router, "feature-gate-served", version).await;

        for (index, seconds) in OVERRIDE_VALUES.iter().enumerate() {
            // What the member reports once a request naming `seconds` has been served: the
            // documented sentinel removes the override rather than storing one, which is the
            // rule the sibling suite `super::compute_node_group_idle_time_override` reads.
            let expected = (*seconds != i64::from(REMOVE_SCALE_DOWN_IDLE_TIME_OVERRIDE))
                .then_some(json!(seconds));

            let case = format!("a cluster on {version} asked for an override of {seconds}");
            let group = format!("gate-served-{index}");
            let (status, created) = call(
                &router,
                "CreateComputeNodeGroup",
                &create_with_override(&cluster, &group, *seconds),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case}: expected the create to be served, got {status} with {created}"
            );
            let (status, read) = read_group(&router, &cluster, &group).await;
            assert_eq!(status, 200, "case {case}: GetComputeNodeGroup got {read}");
            assert_eq!(
                read["computeNodeGroup"]["slurmConfiguration"]
                    .get(SCALE_DOWN_IDLE_TIME_OVERRIDE_MEMBER)
                    .cloned(),
                expected,
                "case {case}: expected the create's override to be stored, got {read}"
            );

            // And the update path, against the same group: the member it carries is stored
            // too, so neither path refuses what the cluster's scheduler supports.
            let (status, updated) = call(
                &router,
                "UpdateComputeNodeGroup",
                &json!({
                    "clusterIdentifier": &cluster,
                    "computeNodeGroupIdentifier": &group,
                    "slurmConfiguration": {SCALE_DOWN_IDLE_TIME_OVERRIDE_MEMBER: seconds},
                }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case}: expected the update to be served, got {status} with {updated}"
            );
            let (status, read) = read_group(&router, &cluster, &group).await;
            assert_eq!(status, 200, "case {case}: GetComputeNodeGroup got {read}");
            assert_eq!(
                read["computeNodeGroup"]["slurmConfiguration"]
                    .get(SCALE_DOWN_IDLE_TIME_OVERRIDE_MEMBER)
                    .cloned(),
                expected,
                "case {case}: expected the update's override to be stored, got {read}"
            );
        }
    }
}

/// RULE, the half that keeps the gate about the MEMBER: a request that does not carry it is
/// served whatever release the cluster runs — including the oldest — and the other members of
/// the same Slurm configuration are not gated with it.
#[tokio::test]
async fn a_request_that_names_no_override_is_served_on_every_release() {
    for version in OLDER_RELEASES {
        let router = emulator();
        let cluster = cluster_running(&router, "feature-gate-ungated", version).await;

        let (status, created) = call(
            &router,
            "CreateComputeNodeGroup",
            &create_compute_node_group(&cluster, "ungated"),
        )
        .await;
        assert_eq!(
            status, 200,
            "case a cluster on {version} with no override: expected the create to be served, \
             got {status} with {created}"
        );
        let group = created["computeNodeGroup"]["id"]
            .as_str()
            .unwrap_or_default()
            .to_string();

        // The sibling members of the gated one, carried on their own: the member's own
        // documentation is what states a release requirement, and theirs states none.
        let settings = json!([{"parameterName": "SuspendTime", "parameterValue": "120"}]);
        let (status, updated) = call(
            &router,
            "UpdateComputeNodeGroup",
            &json!({
                "clusterIdentifier": &cluster,
                "computeNodeGroupIdentifier": &group,
                "slurmConfiguration": {"slurmCustomSettings": settings},
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case a cluster on {version} with no override: expected the update to be served, \
             got {status} with {updated}"
        );
        let (status, read) = read_group(&router, &cluster, &group).await;
        assert_eq!(status, 200, "case a cluster on {version}: got {read}");
        let slurm = read["computeNodeGroup"]["slurmConfiguration"].clone();
        assert_eq!(
            slurm["slurmCustomSettings"], settings,
            "case a cluster on {version}: expected the ungated member to be stored, got {read}"
        );
        assert!(
            slurm.get(SCALE_DOWN_IDLE_TIME_OVERRIDE_MEMBER).is_none(),
            "case a cluster on {version}: expected no override on a group that asked for \
             none, got {read}"
        );
    }
}

/// RULE, read against the constant the service publishes: the release this gate is held to is
/// the one the member's documentation states, so a test that spells the sentence out and the
/// service that builds it cannot disagree about which release that is.
#[test]
fn the_gate_names_the_release_the_member_documents() {
    assert_eq!(
        SCALE_DOWN_IDLE_TIME_OVERRIDE_SCHEDULER_VERSION, "25.11",
        "expected the release `ComputeNodeGroupSlurmConfiguration$scaleDownIdleTimeInSeconds` \
         documents, got {SCALE_DOWN_IDLE_TIME_OVERRIDE_SCHEDULER_VERSION:?}"
    );
    assert!(
        sentence().contains(SCALE_DOWN_IDLE_TIME_OVERRIDE_SCHEDULER_VERSION),
        "expected the sentence to state that release, got {:?}",
        sentence()
    );
}
