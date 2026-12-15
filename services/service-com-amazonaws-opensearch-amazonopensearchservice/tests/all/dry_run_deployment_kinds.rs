// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a pre-update dry run REPORTS of a change: the kind of
//! deployment applying it would be, and the message that corresponds to that kind.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees. The harness and the baseline domain come from [`super::domain_lifecycle`]; this
//! suite adds no second copy of either.
//!
//! RULE: a change is a blue/green deployment only where the service cannot put it in
//! place on the cluster the domain already runs — so the kind is decided by the
//! PROPERTIES the change moves, not by the option container it names: changing what the
//! cluster is made of (the kind of node a tier runs on, whether a tier runs at all, the
//! zones it is spread across, the volumes the data is held on) replaces it, while
//! changing how much of it there is (the number of nodes in a tier, the size and
//! performance of the volumes already attached) and every setting applied to the running
//! cluster does not. A request that names a property at the value the domain already
//! holds asks for nothing, and one that names no option at all changes nothing. Whichever
//! kind it is, the dry run reports the message that corresponds to it, and a check that
//! recorded no validation failure reports no failures at all rather than an empty list.
//!
//! `DryRunResults$DeploymentType` documents the four values
//! (`smithy_query(query="doc",shape="DryRunResults",member="DeploymentType")`); the
//! assertions below span a TABLE of changes covering each of them, and assert the same
//! answer from the update that performs the analysis and from the read that reports the
//! run afterwards.

use serde_json::{json, Value};

use super::domain_lifecycle::{
    create_baseline, provisioning_in_flight, settled_domain, Emulator, PREFIX,
};

/// `DryRunResults$DeploymentType` and the `DryRunResults$Message` that corresponds to it.
type Reported = (&'static str, &'static str);

/// "Blue/Green - The update requires a blue/green deployment."
const BLUE_GREEN: Reported = (
    "Blue/Green",
    "This change will require a blue/green deployment.",
);

/// "DynamicUpdate - No blue/green deployment required."
const DYNAMIC_UPDATE: Reported = (
    "DynamicUpdate",
    "This change will be applied dynamically and will not require a blue/green deployment.",
);

/// "Undetermined - The domain is in the middle of an update and can't predict the
/// deployment type."
const UNDETERMINED: Reported = (
    "Undetermined",
    "The domain is in the middle of an update and can't predict the deployment type. Try again \
     after the update is complete.",
);

/// "None - The request doesn't include any configuration changes."
const NO_CHANGE: Reported = ("None", "The request doesn't include any configuration changes.");

/// The instance type the baseline domain's data nodes run on, and the volume it holds its
/// data on ([`super::domain_lifecycle::create_baseline`]).
const BASELINE_INSTANCE_TYPE: &str = "r6g.large.search";

/// One change to dry-run: what makes it differ from its siblings, the request body's
/// option containers, and what the dry run reports for it.
struct Row {
    case: &'static str,
    change: Value,
    reported: Reported,
}

/// One row per class of change the rule distinguishes, in both directions: what the
/// cluster is MADE OF against how much of it there is, named values that differ against
/// named values the domain already holds, and a request that names no option at all.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the number of data nodes alone",
            change: json!({ "ClusterConfig": { "InstanceCount": 4 } }),
            reported: DYNAMIC_UPDATE,
        },
        Row {
            case: "a node count beside the instance type the cluster already runs on",
            change: json!({
                "ClusterConfig": {
                    "InstanceType": BASELINE_INSTANCE_TYPE,
                    "InstanceCount": 5,
                },
            }),
            reported: DYNAMIC_UPDATE,
        },
        Row {
            case: "a toggle named at the setting the cluster already runs with",
            change: json!({
                "ClusterConfig": {
                    "InstanceType": BASELINE_INSTANCE_TYPE,
                    "InstanceCount": 2,
                    "DedicatedMasterEnabled": false,
                },
            }),
            reported: DYNAMIC_UPDATE,
        },
        Row {
            case: "the instance type the data nodes run on",
            change: json!({
                "ClusterConfig": { "InstanceType": "r6g.xlarge.search", "InstanceCount": 2 },
            }),
            reported: BLUE_GREEN,
        },
        Row {
            case: "a tier the cluster does not run, switched on",
            change: json!({
                "ClusterConfig": {
                    "InstanceType": BASELINE_INSTANCE_TYPE,
                    "InstanceCount": 2,
                    "DedicatedMasterEnabled": true,
                    "DedicatedMasterType": BASELINE_INSTANCE_TYPE,
                    "DedicatedMasterCount": 3,
                },
            }),
            reported: BLUE_GREEN,
        },
        Row {
            case: "the volumes the data is held on, resized",
            change: json!({
                "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 40 },
            }),
            reported: DYNAMIC_UPDATE,
        },
        Row {
            case: "the kind of volume the data is held on",
            change: json!({
                "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp2", "VolumeSize": 20 },
            }),
            reported: BLUE_GREEN,
        },
        Row {
            case: "a setting applied to the running cluster",
            change: json!({ "SnapshotOptions": { "AutomatedSnapshotStartHour": 3 } }),
            reported: DYNAMIC_UPDATE,
        },
        Row {
            case: "the network the domain is reached over",
            change: json!({ "IPAddressType": "dualstack" }),
            reported: BLUE_GREEN,
        },
        Row {
            case: "a request that names no option at all",
            change: json!({}),
            reported: NO_CHANGE,
        },
    ]
}

/// `DescribeDryRunProgress`: `GET /opensearch/domain/{DomainName}/dryRun`.
async fn dry_run_progress(emulator: &Emulator, name: &str, dry_run_id: &str) -> Value {
    let answer = emulator
        .call(
            "GET",
            &format!("{PREFIX}/opensearch/domain/{name}/dryRun?dryRunId={dry_run_id}"),
            None,
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case DescribeDryRunProgress({name:?}, {dry_run_id:?}): expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body
}

/// Assert `body` reports `reported` under `DryRunResults`.
fn assert_results(body: &Value, reported: Reported, case: &str) {
    let (deployment, message) = reported;
    assert_eq!(
        (
            body["DryRunResults"]["DeploymentType"].as_str(),
            body["DryRunResults"]["Message"].as_str(),
        ),
        (Some(deployment), Some(message)),
        "case {case}: expected the dry run to report {deployment:?} with its own message, got {:?}",
        body["DryRunResults"]
    );
}

#[tokio::test]
async fn a_dry_run_reports_the_deployment_the_change_needs_and_the_message_for_it() {
    let emulator = Emulator::new();

    for (index, row) in rows().into_iter().enumerate() {
        let name = format!("deployment-{index}");
        create_baseline(&emulator, &name).await;
        // A verbose dry run "runs an additional check to validate the changes you're
        // making", which is run against the live domain: the domain is settled first, so
        // the kind reported is the one the change itself needs.
        settled_domain(&emulator, &name).await;

        let mut body = row.change.clone();
        body["DryRun"] = json!(true);
        body["DryRunMode"] = json!("Verbose");
        let answer = emulator.update_config(&name, body.clone()).await;
        assert_eq!(
            answer.status, 200,
            "case {}: expected UpdateDomainConfig({body:?}) to answer 200, got {} with {:?}",
            row.case, answer.status, answer.body
        );
        assert_results(&answer.body, row.reported, row.case);

        // "The validation failures that occurred as a result of the dry run": this check
        // recorded none, so none are reported.
        let status = &answer.body["DryRunProgressStatus"];
        assert!(
            status["ValidationFailures"].is_null(),
            "case {}: a check that recorded no failure reports no failures at all, got {status:?}",
            row.case
        );

        // The read that reports the recorded run answers from the same analysis, so the
        // two cannot disagree about what applying the change would be.
        let dry_run_id = status["DryRunId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {}: expected a DryRunId, got {status:?}", row.case))
            .to_string();
        let progress = dry_run_progress(&emulator, &name, &dry_run_id).await;
        assert_results(&progress, row.reported, row.case);
        assert!(
            progress["DryRunProgressStatus"]["ValidationFailures"].is_null(),
            "case {}: the read reports the same absence of failures, got {:?}",
            row.case,
            progress["DryRunProgressStatus"]
        );
    }
}

#[tokio::test]
async fn a_dry_run_of_a_domain_in_the_middle_of_a_change_cannot_predict_the_deployment() {
    let emulator = Emulator::new();
    let name = "deployment-unsettled";
    create_baseline(&emulator, name).await;
    // The provisioning the create started is held in flight, so the case reads the record
    // while the domain really is in the middle of a change rather than waiting on how
    // fast the host runs.
    provisioning_in_flight(&emulator, name);

    // A `Basic` dry run "only returns the type of deployment", so it needs no check
    // against the live domain and is answered while the domain is busy.
    let answer = emulator
        .update_config(
            name,
            json!({
                "ClusterConfig": { "InstanceCount": 4 },
                "DryRun": true,
                "DryRunMode": "Basic",
            }),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case UpdateDomainConfig(while provisioning, Basic dry run): expected 200, got {} with \
         {:?}",
        answer.status, answer.body
    );
    assert_results(
        &answer.body,
        UNDETERMINED,
        "UpdateDomainConfig(while provisioning, Basic dry run)",
    );
}
