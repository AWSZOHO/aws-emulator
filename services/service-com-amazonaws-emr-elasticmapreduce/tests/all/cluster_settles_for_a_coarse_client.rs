// SPDX-License-Identifier: CC0-1.0

//! A cluster's WHOLE lifecycle happens on the clock, so a client that looks at Amazon EMR only
//! ONCE — on a cadence of its own, long after the launch answered — finds it already settled.
//!
//! THE RULE under test: a cluster carries its own queue to its end without an observer. "Amazon
//! EMR executes each step in the order listed. For a step to be considered complete, the main
//! function must exit with a zero exit code" (`AddJobFlowSteps` doc), and "if the
//! `JobFlowInstancesConfig` `KeepJobFlowAliveWhenNoSteps` parameter is set to TRUE, the cluster
//! transitions to the `WAITING` state rather than shutting down after the steps have completed"
//! (`RunJobFlow` doc) — while the files written under "the location in Amazon S3 to write the log
//! files of the job flow" (`RunJobFlow$LogUri` doc) are objects of the OBJECT STORE. So the work
//! does not wait for whoever is watching: a client whose first Amazon EMR read comes a whole poll
//! interval after `RunJobFlow` must see, on that FIRST read, the terminal `StepState` each step's
//! own work reached and the state the cluster settled in — never a step still in flight that only
//! the act of reading moves along — and the log objects must already be listable, and keep
//! answering the same listing once `TerminateJobFlows` has taken the cluster to `TERMINATED`.
//!
//! This is the property a command-line client depends on and no sibling suite pins: the suites
//! that drive the same lifecycle (`crate::cluster_log_persistence_after_termination`,
//! `crate::every_submitted_step_settles`) poll Amazon EMR tightly while they wait, so their own
//! reads are what carry the queue forward. Here the wait between the launch and the look is held
//! on AMAZON S3 ALONE: between `RunJobFlow` and the single look, this suite makes no Amazon EMR
//! call of any kind, so a queue advanced only by the next operation that reports it cannot pass.
//! `crate::node_logs_without_being_polled` pins the same independence for the files a cluster's
//! NODES leave; this one pins it for the STEP states, the cluster's own settled state and the
//! step log directories.
//!
//! The rows differ along what the rule generalises over: how the step's work ENDED (a clean exit
//! and a non-zero status), how many steps the launch carried (one, two), whether the cluster stays
//! up with no steps left (which decides the state it settles in), and the shape of the log
//! location (a prefix, a nested prefix, the bucket's own root).
//!
//! Nothing here waits a fixed time: every phase of a cluster, every step's span and the log push
//! are stored due instants, so each wait LOOKS AGAIN until the condition holds or the generous
//! [`DEADLINE`] passes, and no assertion reads elapsed time.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::spark_step_application::{emr_ok, emulator, keys_under, s3, BUCKET};

/// The roles a launch names.
const INSTANCE_PROFILE: &str = "EMR_EC2_DefaultRole";
const SERVICE_ROLE: &str = "EMR_DefaultRole";

/// The release every launch here names, and the instance type its capacity is stated in.
const RELEASE_LABEL: &str = "emr-6.15.0";
const INSTANCE_TYPE: &str = "m5.xlarge";

/// How long a wait for a condition the clock owes may take before a row gives up: both
/// provisioning phases of a cluster, its steps' spans, the log push and the shutdown that
/// follows, with room to spare on a loaded host.
const DEADLINE: Duration = Duration::from_secs(120);

/// How long one look-again cycle pauses before asking again.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The segment one cluster's step directories live under, and the files each directory holds —
/// spelled out here rather than imported from the service crate, so a wrong constant in the
/// implementation cannot make a row below pass.
const STEPS_SEGMENT: &str = "steps";
const STEP_LOG_FILES: [&str; 3] = ["controller.gz", "stderr.gz", "stdout.gz"];

/// The states a cluster reports while it is still coming up (`com.amazonaws.emr#ClusterState`):
/// the states the FIRST look must already be past.
const COMING_UP: [&str; 3] = ["STARTING", "BOOTSTRAPPING", "RUNNING"];

/// The states a cluster never leaves (`com.amazonaws.emr#ClusterState`).
const TERMINAL_CLUSTER: [&str; 2] = ["TERMINATED", "TERMINATED_WITH_ERRORS"];

/// What a row's completing step prints, which is the whole of its work.
const MARKER: &str = "emr-coarse-client-marker";

/// The status the command of a row's giving-up step exits with. CHOSEN: a status of the
/// command's OWN, so the step's failure cannot be read as the status a session gives a command
/// it could not run at all.
const GIVING_UP_STATUS: i32 = 5;

/// How many times a client re-reads the log location once the cluster is gone. CHOSEN: more than
/// one, so "the objects are still there" is a repeated answer rather than a single look.
const PERSISTENCE_REREADS: usize = 3;

/// One row: what the launch carried, where its logs go and what the single look must find.
struct Case {
    label: &'static str,
    /// Whether the launch asks the cluster to stay up with no steps left.
    keep_alive: bool,
    /// The key prefix the launch's `LogUri` names inside the suite's bucket, empty for a
    /// `LogUri` that points at the bucket's own root.
    log_prefix: &'static str,
    /// Each step the launch carries: the command it submits, and the terminal `StepState` that
    /// command's own exit status ends it in.
    steps: Vec<(&'static str, &'static str)>,
    /// The states this cluster may report on the single look, once its queue has run: a cluster
    /// asked to stay up rests, and one that was not is on its way down or already gone.
    settled: &'static [&'static str],
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            label: "a kept-alive cluster whose step exits zero",
            keep_alive: true,
            log_prefix: "logs/",
            steps: vec![("echo", "COMPLETED")],
            settled: &["WAITING"],
        },
        Case {
            label: "a kept-alive cluster whose step exits non-zero, logging under a nested prefix",
            keep_alive: true,
            log_prefix: "post-mortem/emr/",
            steps: vec![("exit", "FAILED")],
            settled: &["WAITING"],
        },
        Case {
            label: "a kept-alive cluster carrying two steps, logging at the bucket root",
            keep_alive: true,
            log_prefix: "",
            steps: vec![("echo", "COMPLETED"), ("exit", "FAILED")],
            settled: &["WAITING"],
        },
        Case {
            label: "a transient cluster that shuts itself down once its queue has run",
            keep_alive: false,
            log_prefix: "logs/",
            steps: vec![("echo", "COMPLETED")],
            // "After the steps complete, the cluster stops" (`RunJobFlow` doc): such a cluster
            // rests in nothing, so the look finds it going down or already gone.
            settled: &["TERMINATING", "TERMINATED", "TERMINATED_WITH_ERRORS"],
        },
    ]
}

/// The command line one row's step submits, in the `command-runner.jar` form a command-line
/// client uses to run a command on its cluster.
fn command_of(kind: &str, ordinal: usize) -> Vec<String> {
    let program = match kind {
        "echo" => format!("echo {MARKER}-{ordinal}"),
        _ => format!("exit {GIVING_UP_STATUS}"),
    };
    vec!["bash".to_string(), "-c".to_string(), program]
}

/// The `StepConfig` one of a row's steps submits.
fn step_config(case: &Case, kind: &str, ordinal: usize) -> Value {
    json!({
        "Name": format!("{} #{ordinal}", case.label),
        // "CONTINUE — Continues to the next step in the queue"
        // (`StepConfig$ActionOnFailure` doc): a step that fails neither cancels the queue behind
        // it nor takes the cluster down, so the rows differ in the step's own status alone.
        "ActionOnFailure": "CONTINUE",
        "HadoopJarStep": {
            "Jar": "command-runner.jar",
            "Args": command_of(kind, ordinal),
        },
    })
}

/// Launch one row's cluster, answering its id. This is the ONLY Amazon EMR call made before the
/// single look.
async fn launch(router: &MultiServiceRouter, case: &Case) -> String {
    let steps: Vec<Value> = case
        .steps
        .iter()
        .enumerate()
        .map(|(ordinal, (kind, _))| step_config(case, kind, ordinal))
        .collect();
    let launched = emr_ok(
        router,
        "RunJobFlow",
        json!({
            "Name": case.label,
            "ReleaseLabel": RELEASE_LABEL,
            "JobFlowRole": INSTANCE_PROFILE,
            "ServiceRole": SERVICE_ROLE,
            "Applications": [{ "Name": "Hadoop" }],
            "LogUri": format!("s3://{BUCKET}/{}", case.log_prefix),
            "Steps": steps,
            "StepConcurrencyLevel": 1,
            "Instances": {
                "InstanceCount": 1,
                "MasterInstanceType": INSTANCE_TYPE,
                "KeepJobFlowAliveWhenNoSteps": case.keep_alive,
            },
        }),
    )
    .await;
    launched["JobFlowId"]
        .as_str()
        .expect("RunJobFlow answers a JobFlowId")
        .to_string()
}

/// The keys the object store holds under `prefix`, as a set.
async fn listed(router: &MultiServiceRouter, case: &str, prefix: &str) -> BTreeSet<String> {
    keys_under(router, case, prefix).await.into_iter().collect()
}

/// Wait — on AMAZON S3 ALONE — until the log location of one cluster holds every file of every
/// step directory the row's queue produces, answering everything it then holds.
///
/// The condition is the whole SET of files: a step's directory holds [`STEP_LOG_FILES`] and the
/// row's queue holds `steps` of them, so a listing holding that many files under the cluster's
/// `steps/` segment is one whose queue has run and whose push has landed.
async fn awaited_step_directories(
    case: &str,
    router: &MultiServiceRouter,
    prefix: &str,
    steps: usize,
) -> BTreeSet<String> {
    let wanted = steps * STEP_LOG_FILES.len();
    let segment = format!("{prefix}{STEPS_SEGMENT}/");
    let deadline = Instant::now() + DEADLINE;
    loop {
        let keys = listed(router, case, prefix).await;
        let delivered = keys.iter().filter(|key| key.starts_with(&segment)).count();
        if delivered >= wanted {
            return keys;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {wanted} step log files under {prefix}, got {keys:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The state `DescribeCluster` reports for `cluster_id` right now.
async fn cluster_state(router: &MultiServiceRouter, cluster_id: &str) -> String {
    let described = emr_ok(router, "DescribeCluster", json!({ "ClusterId": cluster_id })).await;
    described["Cluster"]["Status"]["State"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Poll `DescribeCluster` until the cluster has reached a state it never leaves, answering it.
async fn awaited_terminal_cluster(
    case: &str,
    router: &MultiServiceRouter,
    cluster_id: &str,
) -> String {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let state = cluster_state(router, cluster_id).await;
        if TERMINAL_CLUSTER.contains(&state.as_str()) {
            return state;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the cluster to reach TERMINATED, got {state:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Every row: the launch is the only Amazon EMR call until the single look, and that look finds
/// the queue already settled, the cluster already past coming up and the log objects already
/// listable — and they stay listable once the cluster is gone.
#[tokio::test]
async fn a_cluster_settles_before_a_client_on_a_coarse_cadence_looks() {
    let router = emulator();
    let (status, answered) = s3(&router, "PUT", &format!("/{BUCKET}"), &[]).await;
    assert!(
        (200..300).contains(&status),
        "CreateBucket must succeed, got {status} {}",
        String::from_utf8_lossy(&answered)
    );

    // Every row's cluster is launched FIRST, so the spans the clock owes them all run together
    // rather than one row's wait standing in front of the next row's launch.
    let cases = cases();
    let mut launched: Vec<String> = Vec::new();
    for case in &cases {
        launched.push(launch(&router, case).await);
    }

    for (case, cluster_id) in cases.iter().zip(launched) {
        let label = case.label;
        let prefix = format!("{}{cluster_id}/", case.log_prefix);

        // (1) The wait is held on Amazon S3 alone: no Amazon EMR call is made between the launch
        // and the look below, so what carries the queue forward is the service's own clock.
        let delivered = awaited_step_directories(label, &router, &prefix, case.steps.len()).await;

        // (2) THE FIRST Amazon EMR read of this cluster: every step is already in the terminal
        // state its own command answered, in submission order.
        let listed_steps = emr_ok(&router, "ListSteps", json!({ "ClusterId": &cluster_id })).await;
        // "The list of steps for the cluster … in reverse order" (`ListSteps` doc): the
        // submission order is that listing read backwards.
        let mut steps: Vec<Value> = listed_steps["Steps"].as_array().cloned().unwrap_or_default();
        steps.reverse();
        assert_eq!(
            steps.len(),
            case.steps.len(),
            "case {label:?}: expected one step per submitted step back, got {steps:?}"
        );
        for ((kind, expected), step) in case.steps.iter().zip(&steps) {
            let actual = step["Status"]["State"].as_str().unwrap_or_default();
            assert_eq!(
                actual, *expected,
                "case {label:?}: the first look must find the {kind:?} step {expected}, got \
                 {actual:?} in {step}"
            );
        }

        // (3) …and the cluster is already past coming up, in the state its own queue and its
        // keep-alive intent settle it in.
        let state = cluster_state(&router, &cluster_id).await;
        assert!(
            !COMING_UP.contains(&state.as_str()),
            "case {label:?}: the first look must find the cluster settled, got {state:?}"
        );
        assert!(
            case.settled.contains(&state.as_str()),
            "case {label:?}: expected the cluster to settle in one of {:?}, got {state:?}",
            case.settled
        );

        // (4) Every step directory the queue produced holds the files a step's run leaves, under
        // the launch's own log location.
        let mut expected: BTreeSet<String> = BTreeSet::new();
        for step in &steps {
            let step_id = step["Id"].as_str().unwrap_or_default();
            for name in STEP_LOG_FILES {
                expected.insert(format!("{prefix}{STEPS_SEGMENT}/{step_id}/{name}"));
            }
        }
        assert!(
            expected.is_subset(&delivered),
            "case {label:?}: expected {expected:?} under {prefix}, got {delivered:?}"
        );

        // (5) The cluster goes down — by the caller's request where it was staying up, of its own
        // accord where it was not — and the objects outlive it: every re-read answers the same
        // set, with nothing reporting the cluster in between.
        if case.keep_alive {
            emr_ok(
                &router,
                "TerminateJobFlows",
                json!({ "JobFlowIds": [cluster_id.clone()] }),
            )
            .await;
        }
        let ended = awaited_terminal_cluster(label, &router, &cluster_id).await;
        assert_eq!(
            ended, "TERMINATED",
            "case {label:?}: expected the cluster to end TERMINATED, got {ended:?}"
        );
        let before = listed(&router, label, &prefix).await;
        assert!(
            expected.is_subset(&before),
            "case {label:?}: expected {expected:?} to outlive the cluster under {prefix}, got \
             {before:?}"
        );
        for round in 0..PERSISTENCE_REREADS {
            let after = listed(&router, label, &prefix).await;
            assert_eq!(
                after, before,
                "case {label:?}: re-read {round} after termination must answer the same objects, \
                 expected {before:?}, got {after:?}"
            );
        }
    }
}
