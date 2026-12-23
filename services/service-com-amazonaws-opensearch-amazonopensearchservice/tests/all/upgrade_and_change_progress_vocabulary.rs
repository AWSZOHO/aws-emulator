// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHAT the upgrade and change-progress surface reports: the change
//! handle an `UpgradeDomain` call answers with, the vocabulary a run and a deployment are
//! named in, and the per-step progress and issue list a history entry carries.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees. The harness comes from [`super::domain_lifecycle`], the `UpgradeDomain` /
//! `GetUpgradeHistory` calls from [`super::upgrade_history`], the `GetUpgradeStatus` call
//! from [`super::upgrade_status`] and the change-progress read from
//! [`super::change_progress`]; this suite adds no second copy of any of them.
//!
//! The rules under test, each over a SET of inputs rather than one call:
//!
//! 1. every accepted `UpgradeDomain` answers with the domain's own change-progress
//!    summary — `ChangeProgressDetails`, "information about a configuration change
//!    happening on a domain": the change an upgrade started, and — for an eligibility
//!    check, which "does not actually perform the upgrade" and so starts none — the change
//!    the domain already holds, rather than no change at all;
//! 2. `UpgradeName` names a run after WHAT it performs: the pre-upgrade check for an
//!    eligibility check and the upgrade for an upgrade, followed by the versions it went
//!    between — the same sentence wherever the run is reported;
//! 3. a step's `ProgressPercent` is the share of the UPGRADE it carried out, so the steps
//!    of a run that performs no upgrade report none of it, and its `Issues` list is
//!    carried only where the step encountered something — absent, not empty, otherwise;
//! 4. the stages a configuration change publishes are the phases of the deployment
//!    applying it, which follow from WHERE it is applied: a change confined to the
//!    domain's endpoint configuration is applied at that endpoint, one the service needs
//!    no blue/green deployment for is applied on the cluster the domain already runs, and
//!    one that reshapes the cluster is applied by deploying it anew — with
//!    `TotalNumberOfStages` counting the list the change actually goes through.
//!
//! The rows differ along what the rules generalise over: the kind of run (check and
//! upgrade), a single-minor hop, a two-digit minor, a crossing from the Elasticsearch line
//! to the OpenSearch one, and — for the stages — an endpoint-only change through two
//! different members of that container, a change that reshapes the cluster, two settings on
//! the running cluster, and two kinds asked for together in one call.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    UPGRADE_CHECK_NAMED, UPGRADE_NAMED, UPGRADE_STEP_PRE_UPGRADE_CHECK, UPGRADE_STEP_SNAPSHOT,
    UPGRADE_STEP_UPGRADE,
};

use super::change_progress::progress_status;
use super::domain_lifecycle::{poll_until, settled_domain, string_member, Emulator};
use super::upgrade_history::{entries, history, upgrade};
use super::upgrade_status::status;

/// One run every upgrade case below is asserted over: the version the domain starts on,
/// the version the run names and whether it only checks eligibility.
struct Run {
    case: &'static str,
    source: &'static str,
    target: &'static str,
    check_only: bool,
}

/// The runs the cases are asserted over.
///
/// Every target is one `GetCompatibleVersions` offers for the row's source — the relation
/// `state::compatible_target_versions` publishes — so each call is one the service accepts
/// rather than one it refuses.
const RUNS: [Run; 5] = [
    Run {
        case: "a check, several versions along the OpenSearch line",
        source: "OpenSearch_2.11",
        target: "OpenSearch_2.19",
        check_only: true,
    },
    Run {
        case: "a check, a single-minor hop",
        source: "OpenSearch_1.0",
        target: "OpenSearch_1.3",
        check_only: true,
    },
    Run {
        case: "a check, across the engine line crossing",
        source: "Elasticsearch_7.10",
        target: "OpenSearch_1.0",
        check_only: true,
    },
    Run {
        case: "an upgrade along the OpenSearch line",
        source: "OpenSearch_2.11",
        target: "OpenSearch_2.17",
        check_only: false,
    },
    Run {
        case: "an upgrade to a two-digit minor on the Elasticsearch line",
        source: "Elasticsearch_7.9",
        target: "Elasticsearch_7.10",
        check_only: false,
    },
];

/// `InitiatedBy`'s value for a change a customer's own call started.
const INITIATED_BY_CUSTOMER: &str = "CUSTOMER";

/// `ConfigChangeStatus` for a change that has been applied in full.
const CONFIG_CHANGE_COMPLETED: &str = "Completed";

/// `ConfigChangeStatus` for a change the service is applying right now.
const CONFIG_CHANGE_APPLYING: &str = "ApplyingChanges";

/// Create `name` on `engine_version` and wait until it reports itself provisioned with
/// nothing in flight — the condition a client polls for, rather than a span slept through.
async fn settled_on(emulator: &Emulator, name: &str, engine_version: &str) {
    let created = emulator
        .create(json!({ "DomainName": name, "EngineVersion": engine_version }))
        .await;
    assert_eq!(
        created.status, 200,
        "case CreateDomain({name:?}, {engine_version:?}): expected HTTP 200, got {} with {:?}",
        created.status, created.body
    );
    settled_domain(emulator, name).await;
}

/// Perform every row of [`RUNS`] on a domain of its own, and answer each row beside that
/// domain's name, the `UpgradeDomain` body it was answered and the `ChangeId` the domain
/// reported BEFORE the run — the change it already held.
///
/// The domains are created and settled FIRST, so one wait settles all of them: a domain
/// still being provisioned has work in flight, which an upgrade is refused for.
async fn performed_runs(emulator: &Emulator) -> Vec<(&'static Run, String, Value, String)> {
    let names: Vec<String> = (0..RUNS.len())
        .map(|index| format!("upgrade-vocab-{index}"))
        .collect();
    for (row, name) in RUNS.iter().zip(&names) {
        let created = emulator
            .create(json!({ "DomainName": name, "EngineVersion": row.source }))
            .await;
        assert_eq!(
            created.status, 200,
            "case {}: expected HTTP 200 from CreateDomain, got {} with {:?}",
            row.case, created.status, created.body
        );
    }
    for name in &names {
        settled_domain(emulator, name).await;
    }
    let mut performed = Vec::new();
    for (row, name) in RUNS.iter().zip(names) {
        let before = string_member(
            &progress_status(emulator, &name, None).await,
            "ChangeId",
            row.case,
        );
        let answer = upgrade(emulator, &name, row.target, row.check_only).await;
        assert_eq!(
            answer.status, 200,
            "case {}: expected HTTP 200 from UpgradeDomain, got {} with {:?}",
            row.case, answer.status, answer.body
        );
        performed.push((row, name, answer.body, before));
    }
    performed
}

/// RULE 1: an accepted `UpgradeDomain` answers with the domain's change-progress summary
/// — the change an upgrade starts, and the change the domain already holds for a check,
/// which starts none — and that handle is one the progress read resolves.
#[tokio::test]
async fn an_upgrade_call_answers_the_change_happening_on_the_domain() {
    let emulator = Emulator::new();

    for (row, name, body, before) in performed_runs(&emulator).await {
        let case = row.case;
        let details = &body["ChangeProgressDetails"];
        let change_id = string_member(details, "ChangeId", case);
        assert!(
            !change_id.is_empty(),
            "case {case}: expected the change happening on the domain, got {body:?}"
        );
        // A check starts no configuration change, so the change it reports is the one the
        // domain already held; an upgrade IS a configuration change, so it reports the one
        // it just started.
        if row.check_only {
            assert_eq!(
                change_id, before,
                "case {case}: a check starts no change, so it reports the one on record, \
                 got {details:?}"
            );
        } else {
            assert_ne!(
                change_id, before,
                "case {case}: an upgrade starts a change of its own, got {details:?}"
            );
        }
        assert_eq!(
            details["InitiatedBy"].as_str(),
            Some(INITIATED_BY_CUSTOMER),
            "case {case}: expected the change initiated by the caller, got {details:?}"
        );
        // The change a check reports has been applied in full; the one an upgrade starts
        // is being applied for as long as the deployment it started runs.
        let expected_status = if row.check_only {
            CONFIG_CHANGE_COMPLETED
        } else {
            CONFIG_CHANGE_APPLYING
        };
        assert_eq!(
            details["ConfigChangeStatus"].as_str(),
            Some(expected_status),
            "case {case}: expected ConfigChangeStatus {expected_status:?}, got {details:?}"
        );
        // "A message corresponding to the status of the configuration change": the
        // service publishes none, and the status itself is reported above.
        assert!(
            details.get("Message").is_none_or(Value::is_null),
            "case {case}: expected no message beside the status, got {details:?}"
        );
        let start_time = details["StartTime"].as_f64().unwrap_or_else(|| {
            panic!("case {case}: expected a StartTime on the change, got {details:?}")
        });
        let last_updated = details["LastUpdatedTime"].as_f64().unwrap_or_else(|| {
            panic!("case {case}: expected a LastUpdatedTime on the change, got {details:?}")
        });
        assert!(
            last_updated >= start_time,
            "case {case}: a change's status moves forward from its start, got {details:?}"
        );

        // The handle is REAL: the progress read follows the call by it and reports the
        // same change.
        let reported = progress_status(&emulator, &name, Some(&change_id)).await;
        assert_eq!(
            reported["ChangeId"].as_str(),
            Some(change_id.as_str()),
            "case {case}: expected the progress read to resolve {change_id:?}, got {reported:?}"
        );
        assert_eq!(
            reported["InitiatedBy"].as_str(),
            details["InitiatedBy"].as_str(),
            "case {case}: expected one change reported two ways, got {reported:?} after \
             {details:?}"
        );
    }
}

/// RULE 2: a run is named for what it performs, and the status and the history name it the
/// same way.
#[tokio::test]
async fn a_run_is_named_for_what_it_performs() {
    let emulator = Emulator::new();

    for (row, name, _, _) in performed_runs(&emulator).await {
        let case = row.case;
        let what = if row.check_only {
            UPGRADE_CHECK_NAMED
        } else {
            UPGRADE_NAMED
        };
        let expected = format!("{what} from {} to {}", row.source, row.target);
        let reported = status(&emulator, &name).await;
        assert_eq!(
            string_member(&reported.body, "UpgradeName", case),
            expected,
            "case {case}: expected the run named {expected:?}, got {:?}",
            reported.body
        );
        let listed = entries(&history(&emulator, &name, "").await, case);
        let newest = listed
            .first()
            .unwrap_or_else(|| panic!("case {case}: expected the run recorded, got {listed:?}"));
        assert_eq!(
            string_member(newest, "UpgradeName", case),
            expected,
            "case {case}: expected the history to name the run the same way, got {newest:?}"
        );
    }
}

/// RULE 3: each step of a finished run reports the share of the UPGRADE it carried out —
/// none, for a run that performs no upgrade — and carries no issue list where it
/// encountered nothing.
#[tokio::test]
async fn a_step_reports_the_upgrade_progress_it_carried_out_and_no_empty_issue_list() {
    let emulator = Emulator::new();

    for (row, name, _, _) in performed_runs(&emulator).await {
        let case = row.case;
        // The clock, not the reader, finishes the run — so the condition is waited for
        // rather than a span slept through.
        poll_until(case, || async {
            status(&emulator, &name).await.body["StepStatus"].as_str() == Some("SUCCEEDED")
        })
        .await;

        let listed = entries(&history(&emulator, &name, "").await, case);
        let newest = listed
            .first()
            .unwrap_or_else(|| panic!("case {case}: expected the run recorded, got {listed:?}"))
            .clone();
        let steps = newest["StepsList"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case}: expected a StepsList, got {newest:?}"))
            .clone();
        // An eligibility check performs the pre-upgrade check alone; an upgrade performs
        // all three steps of one.
        let expected_steps: Vec<&str> = if row.check_only {
            vec![UPGRADE_STEP_PRE_UPGRADE_CHECK]
        } else {
            vec![
                UPGRADE_STEP_PRE_UPGRADE_CHECK,
                UPGRADE_STEP_SNAPSHOT,
                UPGRADE_STEP_UPGRADE,
            ]
        };
        assert_eq!(
            steps
                .iter()
                .map(|step| string_member(step, "UpgradeStep", case))
                .collect::<Vec<_>>(),
            expected_steps,
            "case {case}: expected the steps this kind of run performs, got {steps:?}"
        );
        // A run that performs no upgrade has carried none of it out, whatever its steps
        // got through; a finished upgrade has carried out all of it.
        let expected_progress = if row.check_only { 0.0 } else { 100.0 };
        for step in &steps {
            assert!(
                step.get("Issues").is_none_or(Value::is_null),
                "case {case}: a step that encountered nothing carries no issue list, got \
                 {step:?}"
            );
            let progress = step["ProgressPercent"].as_f64().unwrap_or_else(|| {
                panic!("case {case}: expected a ProgressPercent, got {step:?}")
            });
            assert!(
                (progress - expected_progress).abs() < f64::EPSILON,
                "case {case}: expected a progress of {expected_progress}, got {progress} in \
                 {step:?}"
            );
        }
    }
}

/// The stages the service publishes for a change applied at the domain's ENDPOINT: the
/// fixed name and description of the validation and of the endpoint application, in the
/// order they are performed.
const ENDPOINT_STAGES: [(&str, &str); 2] = [
    ("Validation", "Validation Succeeded."),
    (
        "Applying endpoint related changes",
        "Successfully applied endpoint related changes.",
    ),
];

/// The stages the service publishes for a change applied TO THE RUNNING CLUSTER — the
/// deployment `DryRunResults$DeploymentType` calls `DynamicUpdate`, "no blue/green
/// deployment required": the validation and the application, and no phase of provisioning
/// an environment nothing provisions.
const DYNAMIC_STAGES: [(&str, &str); 2] = [
    (
        "Validating",
        "Validating the configuration change against the domain.",
    ),
    (
        "Applying changes",
        "Applying the configuration change to the cluster the domain runs.",
    ),
];

/// The stages the service publishes for a change applied by DEPLOYING the domain's
/// cluster anew, in the order it performs them: the phases of that deployment, spelled out
/// here rather than read off the implementation's own catalog so a case fails when the
/// catalog moves.
const CLUSTER_STAGES: [(&str, &str); 4] = [
    (
        "Validating",
        "Validating the configuration change against the domain.",
    ),
    (
        "Creating a new environment",
        "Provisioning the nodes of the new environment the change is applied on.",
    ),
    (
        "Copying data",
        "Copying the domain's shards onto the new environment.",
    ),
    (
        "Switching over",
        "Switching the domain over to the new environment and releasing the old one.",
    ),
];

/// Where the service applies one change, which is what decides the stages it publishes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AppliedAt {
    /// At the domain's endpoint ([`ENDPOINT_STAGES`]).
    Endpoint,
    /// On the cluster the domain already runs ([`DYNAMIC_STAGES`]).
    RunningCluster,
    /// On a cluster deployed anew for it ([`CLUSTER_STAGES`]).
    NewCluster,
}

/// One change every stage case is asserted over: the body to send and where the service
/// applies it.
fn stage_rows() -> Vec<(&'static str, Value, AppliedAt)> {
    vec![
        (
            "a TLS policy change, applied at the endpoint",
            json!({ "DomainEndpointOptions": { "TLSSecurityPolicy": "Policy-Min-TLS-1-2-PFS-2023-10" } }),
            AppliedAt::Endpoint,
        ),
        (
            "an HTTPS requirement, applied at the endpoint",
            json!({ "DomainEndpointOptions": { "EnforceHTTPS": true } }),
            AppliedAt::Endpoint,
        ),
        (
            "a cluster reshaped, applied by deploying it anew",
            json!({ "ClusterConfig": { "InstanceType": "r6g.xlarge.search", "InstanceCount": 4 } }),
            AppliedAt::NewCluster,
        ),
        (
            "a setting on the running cluster",
            json!({ "SnapshotOptions": { "AutomatedSnapshotStartHour": 3 } }),
            AppliedAt::RunningCluster,
        ),
        (
            "a policy change, applied on the running cluster",
            json!({ "AccessPolicies": "{\"Version\":\"2012-10-17\",\"Statement\":[]}" }),
            AppliedAt::RunningCluster,
        ),
        (
            "an endpoint change and a cluster change in one call",
            json!({
                "DomainEndpointOptions": { "EnforceHTTPS": true },
                "ClusterConfig": { "InstanceType": "r6g.xlarge.search", "InstanceCount": 4 },
            }),
            AppliedAt::NewCluster,
        ),
    ]
}

/// The `(Name, Description)` of every stage a `ChangeProgressStatusDetails` publishes, in
/// the order it publishes them, with `TotalNumberOfStages` checked against the list.
fn published_stages(status: &Value, case: &str) -> Vec<(String, String)> {
    let listed = status["ChangeProgressStages"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: expected a ChangeProgressStages list, got {status:?}"))
        .clone();
    let total = status["TotalNumberOfStages"].as_i64().unwrap_or_else(|| {
        panic!("case {case}: expected a TotalNumberOfStages count, got {status:?}")
    });
    assert_eq!(
        total,
        i64::try_from(listed.len()).unwrap_or(i64::MAX),
        "case {case}: expected the stages the change goes through counted, got {total} against \
         {} published",
        listed.len()
    );
    listed
        .iter()
        .map(|entry| {
            (
                string_member(entry, "Name", case),
                string_member(entry, "Description", case),
            )
        })
        .collect()
}

/// RULE 4: the stages a change publishes follow from where the service applies it — the
/// endpoint application for a change confined to the domain's endpoint configuration, the
/// application on the running cluster for a change that needs no blue/green deployment, and
/// the cluster deployment for a change that can only be applied on a new cluster.
#[tokio::test]
async fn the_stages_a_change_publishes_follow_from_where_it_is_applied() {
    let emulator = Emulator::new();
    let rows = stage_rows();
    // One domain per row, created first so ONE wait settles every one of them.
    for index in 0..rows.len() {
        settled_on(&emulator, &format!("stage-kind-{index}"), "OpenSearch_2.11").await;
    }

    // The stages the cluster deployment goes through, as the service names its phases.
    let named = |stages: &[(&str, &str)]| -> Vec<(String, String)> {
        stages
            .iter()
            .map(|(name, description)| ((*name).to_string(), (*description).to_string()))
            .collect()
    };
    let cluster_stages = named(&CLUSTER_STAGES);
    let endpoint_stages = named(&ENDPOINT_STAGES);
    let dynamic_stages = named(&DYNAMIC_STAGES);

    for (index, (case, body, applied_at)) in rows.into_iter().enumerate() {
        let name = format!("stage-kind-{index}");
        let updated = emulator.update_config(&name, body.clone()).await;
        assert_eq!(
            updated.status, 200,
            "case {case}: expected HTTP 200 from UpdateDomainConfig({body:?}), got {} with {:?}",
            updated.status, updated.body
        );

        let in_flight = progress_status(&emulator, &name, None).await;
        let expected = match applied_at {
            AppliedAt::Endpoint => &endpoint_stages,
            AppliedAt::RunningCluster => &dynamic_stages,
            AppliedAt::NewCluster => &cluster_stages,
        };
        assert_eq!(
            &published_stages(&in_flight, case),
            expected,
            "case {case}: expected the stages of the deployment applying the change, got {in_flight:?}"
        );

        // And the same list once the change has landed: where a change is applied does
        // not move with the clock.
        poll_until(case, || async {
            progress_status(&emulator, &name, None).await["ConfigChangeStatus"].as_str()
                == Some(CONFIG_CHANGE_COMPLETED)
        })
        .await;
        let settled = progress_status(&emulator, &name, None).await;
        assert_eq!(
            &published_stages(&settled, case),
            expected,
            "case {case}: expected the stages unchanged once the change landed, got {settled:?}"
        );
        for stage in settled["ChangeProgressStages"]
            .as_array()
            .unwrap_or(&Vec::new())
        {
            assert_eq!(
                stage["Status"].as_str(),
                Some("COMPLETED"),
                "case {case}: every stage of a change that has landed has completed, got {stage:?}"
            );
        }
    }
}
