// SPDX-License-Identifier: CC0-1.0

//! What a DAEMON ROLLOUT and the revisions it moves a daemon between report about
//! themselves, over tables that span each rule rather than the one request that exposed it.
//!
//! The rules under test, all read back over the shared wire harness in [`crate::ecs_wire`]:
//!
//! * `DaemonDeployment$circuitBreaker` is "the circuit breaker configuration that determines
//!   when a daemon deployment has failed", and EVERY daemon rollout is watched by one: no
//!   member of `DaemonDeploymentConfiguration` turns one on or off
//!   (`smithy_query(query="shape", shape="DaemonDeploymentConfiguration")`) while
//!   `CreateDaemonRequest$critical` states that it counts — "Daemon task launch failures
//!   during a deployment are still counted by the deployment circuit breaker. The circuit
//!   breaker can roll back an unstable target revision." So the breaker is MONITORING while
//!   the rollout is under way and its watch is complete once the rollout has ended, its
//!   `failureCount` is read off the daemon tasks that failed to launch, and its `threshold`
//!   is the one a deployment circuit breaker of this API computes — `ThresholdType`'s
//!   `BOUNDED_PERCENT`, which "calculates the failure threshold by multiplying `value` by
//!   the latest service desired count, then clamping the result to a minimum of `3` and a
//!   maximum of `200`", over the one task per container instance a daemon wants;
//! * `DaemonDeployment$deploymentConfiguration` is "the deployment configuration used for
//!   this daemon deployment": the one the call that started the rollout stated, with every
//!   member it left out resolved to the default that member documents — so a read reports
//!   the configuration the rollout is PACED BY rather than the half of it a request spelled;
//! * `DaemonDeployment$sourceDaemonRevisions` is "the currently deployed daemon revisions
//!   that are being replaced": the revisions the rollout found deployed, and — once it has
//!   REACHED its target — the revision it put in place, which is the deployed one from then
//!   on;
//! * `DaemonRevision$fargateTaskSizeStrategy` is carried by every revision a daemon's
//!   rollouts capture, so a client that reads a revision back is told how its tasks' Fargate
//!   size is settled (recorded behavior: the snapshot declares neither the member nor an
//!   input that sets it, and the recorded reads of a revision report the strategy the daemon
//!   runs).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::daemon_scheduling::{
    create_daemon, create_managed_provider, describe_daemon, describe_deployment,
    describe_revision, register_daemon_definition, IMAGE,
};
use crate::ecs_wire::{count, create_cluster, list, ok, poll_until, register_instance, service, string};

/// `DaemonDeploymentRollbackMonitorsStatus` of a monitor that is watching a rollout still
/// under way, and of one whose watch is over because that rollout has ended.
const MONITORING: &str = "MONITORING";
const MONITORING_COMPLETE: &str = "MONITORING_COMPLETE";

/// The `DaemonDeploymentStatus` a rollout that reached its target ends in.
const SUCCESSFUL: &str = "SUCCESSFUL";

/// The lowest threshold a `BOUNDED_PERCENT` deployment circuit breaker computes, from that
/// value's own doc: the product is clamped "to a minimum of `3` and a maximum of `200`" — so
/// every daemon of fewer than six container instances is watched to this threshold.
const MIN_THRESHOLD: i64 = 3;

/// The `drainPercent` a daemon rollout runs at when the call that started it stated none,
/// as the recorded rollouts of this API report it.
const DEFAULT_DRAIN_PERCENT: f64 = 25.0;

/// The `DaemonRevision$fargateTaskSizeStrategy` every revision of a daemon carries, as the
/// recorded reads of one report it.
const TASK_SIZE_STRATEGY: &str = "UPSIZE";

/// One cluster with `instances` container instances registered, a managed-instances capacity
/// provider over it and one daemon task-definition revision, named after `slug` so two rows
/// never share a resource. Answers `(cluster, provider, definition)`.
async fn capacity(
    router: &MultiServiceRouter,
    slug: &str,
    instances: usize,
    case: &str,
) -> (String, String, String) {
    let cluster = format!("daemon-monitors-{slug}");
    create_cluster(router, &cluster, case).await;
    for ordinal in 0..instances {
        register_instance(router, &cluster, &format!("i-0{slug}{ordinal:04}"), case).await;
    }
    let provider = create_managed_provider(router, &cluster, &format!("mi-{slug}"), case).await;
    let definition = register_daemon_definition(router, &format!("daemonmon{slug}"), IMAGE, case)
        .await;
    (cluster, provider, definition)
}

/// `UpdateDaemon` onto `definition` over `provider`, stating `configuration` when it carries
/// one; answers the ARN of the rollout it started.
async fn update_daemon(
    router: &MultiServiceRouter,
    daemon_arn: &str,
    definition: &str,
    provider: &str,
    configuration: &Value,
    case: &str,
) -> String {
    let mut request = json!({
        "daemonArn": daemon_arn,
        "daemonTaskDefinitionArn": definition,
        "capacityProviderArns": [provider],
    });
    if !configuration.is_null() {
        request["deploymentConfiguration"] = configuration.clone();
    }
    let body = ok(router, "UpdateDaemon", request, case).await;
    string(&body, "deploymentArn", case)
}

/// The rollout `deployment_arn` once it reports `status`: where a rollout is left is the
/// CLOCK's, so a case about where it ends waits for the status rather than for a span.
async fn poll_deployment(
    router: &MultiServiceRouter,
    deployment_arn: &str,
    status: &str,
    case: &str,
) -> Value {
    poll_until(
        case,
        &format!("the rollout to reach {status:?}"),
        || describe_deployment(router, deployment_arn, case),
        |deployment| deployment["status"] == json!(status),
    )
    .await
}

#[tokio::test]
async fn every_rollout_is_watched_by_the_circuit_breaker_to_the_threshold_it_computes() {
    let router = service();
    const CASE: &str = "setup";

    // The rows differ along what the rule generalises over: how many container instances the
    // daemon deploys onto, which is the count the threshold is computed from — none, one and
    // two, each of them so far below the documented clamp's minimum that the threshold the
    // breaker watches to is that minimum.
    for instances in [0_usize, 1, 2] {
        let case = &format!("a daemon over {instances} container instance(s)");
        let slug = format!("breaker{instances}");
        let (cluster, provider, definition) =
            capacity(&router, &slug, instances, CASE).await;
        let (_, rollout) = create_daemon(
            &router,
            &cluster,
            "agents",
            std::slice::from_ref(&provider),
            &definition,
            case,
        )
        .await;

        // While the rollout is still under way the breaker is WATCHING it, and the threshold
        // is already the one it will fail the rollout at.
        let reported = describe_deployment(&router, &rollout, case).await;
        let breaker = &reported["circuitBreaker"];
        assert_eq!(
            string(breaker, "status", case),
            MONITORING,
            "case {case:?}: expected the breaker to be watching the rollout, got {reported}"
        );
        assert_eq!(
            count(breaker, "threshold", case),
            MIN_THRESHOLD,
            "case {case:?}: expected the clamped minimum threshold, got {reported}"
        );
        assert_eq!(
            count(breaker, "failureCount", case),
            0,
            "case {case:?}: no daemon task of this rollout failed to launch, got {reported}"
        );

        // And once the rollout has ENDED there is nothing left to watch, while the threshold
        // it was watched to is still reported.
        let settled = poll_deployment(&router, &rollout, SUCCESSFUL, case).await;
        let breaker = &settled["circuitBreaker"];
        assert_eq!(
            (
                string(breaker, "status", case),
                count(breaker, "threshold", case),
                count(breaker, "failureCount", case),
            ),
            (MONITORING_COMPLETE.to_string(), MIN_THRESHOLD, 0),
            "case {case:?}: expected the breaker's watch of an ended rollout to be complete, \
             got {settled}"
        );
    }
}

/// One row of the configuration table: what the call that starts the rollout states, and the
/// `drainPercent` and `bakeTimeInMinutes` the rollout then RUNS under.
struct ConfigurationRow {
    case: &'static str,
    /// The `deploymentConfiguration` the call carries, or `Value::Null` for a call that
    /// carries none.
    stated: Value,
    expected_drain: f64,
    expected_bake: i64,
}

#[tokio::test]
async fn a_rollout_reports_the_deployment_configuration_it_runs_under() {
    let router = service();
    const CASE: &str = "setup";
    let (cluster, provider, definition) = capacity(&router, "config", 1, CASE).await;
    let second_definition =
        register_daemon_definition(&router, "daemonmonconfig", IMAGE, CASE).await;

    // The rows differ along WHICH members the configuration states: none at all, each of the
    // two paces on its own, both, and one that also turns the alarm check on — so the
    // resolution of a member the request left out is read on every combination.
    let rows: [ConfigurationRow; 5] = [
        ConfigurationRow {
            case: "a call that states no configuration at all",
            stated: Value::Null,
            expected_drain: DEFAULT_DRAIN_PERCENT,
            expected_bake: 0,
        },
        ConfigurationRow {
            case: "a configuration that states only a drain percent",
            stated: json!({ "drainPercent": 10.0 }),
            expected_drain: 10.0,
            expected_bake: 0,
        },
        ConfigurationRow {
            case: "a configuration that states only a bake time",
            stated: json!({ "bakeTimeInMinutes": 7 }),
            expected_drain: DEFAULT_DRAIN_PERCENT,
            expected_bake: 7,
        },
        ConfigurationRow {
            case: "a configuration that states both, draining every instance at once",
            stated: json!({ "drainPercent": 100.0, "bakeTimeInMinutes": 0 }),
            expected_drain: 100.0,
            expected_bake: 0,
        },
        ConfigurationRow {
            case: "a configuration that also turns the alarm check on",
            stated: json!({
                "drainPercent": 0.0,
                "alarms": { "alarmNames": ["daemon-errors"], "enable": true },
            }),
            expected_drain: 0.0,
            expected_bake: 0,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let name = format!("agents-config{index}");
        // The CREATE's own rollout, and then the rollout an UPDATE starts stating the same
        // configuration: both run under what their own call stated, so a configuration
        // rendered off one of the two paths cannot pass.
        let mut request = json!({
            "clusterArn": cluster.clone(),
            "daemonName": name,
            "daemonTaskDefinitionArn": definition.clone(),
            "capacityProviderArns": [provider.clone()],
        });
        if !row.stated.is_null() {
            request["deploymentConfiguration"] = row.stated.clone();
        }
        let created = ok(&router, "CreateDaemon", request, case).await;
        let daemon_arn = string(&created, "daemonArn", case);
        let mut rollouts = vec![(
            "the rollout the create started",
            string(&created, "deploymentArn", case),
        )];
        rollouts.push((
            "the rollout an update started",
            update_daemon(
                &router,
                &daemon_arn,
                &second_definition,
                &provider,
                &row.stated,
                case,
            )
            .await,
        ));

        for (source, rollout) in rollouts {
            let reported = describe_deployment(&router, &rollout, case).await;
            let configuration = &reported["deploymentConfiguration"];
            assert_eq!(
                configuration["drainPercent"].as_f64(),
                Some(row.expected_drain),
                "case {case:?}: expected {source} to run at a drain percent of {}, got \
                 {reported}",
                row.expected_drain
            );
            assert_eq!(
                count(configuration, "bakeTimeInMinutes", case),
                row.expected_bake,
                "case {case:?}: expected {source} to bake for {} minute(s), got {reported}",
                row.expected_bake
            );
        }
    }
}

#[tokio::test]
async fn a_rollout_that_reached_its_target_reports_the_revision_it_put_in_place() {
    let router = service();
    const CASE: &str = "setup";
    let (cluster, provider, definition) = capacity(&router, "sources", 1, CASE).await;
    let second_definition =
        register_daemon_definition(&router, "daemonmonsources", IMAGE, CASE).await;
    let (daemon_arn, first_rollout) = create_daemon(
        &router,
        &cluster,
        "agents",
        std::slice::from_ref(&provider),
        &definition,
        CASE,
    )
    .await;

    // A rollout still under way replaces what it FOUND deployed, which for a daemon's first
    // rollout is nothing at all.
    let case = "a daemon's first rollout, still under way";
    let reported = describe_deployment(&router, &first_rollout, case).await;
    assert!(
        list(&reported, "sourceDaemonRevisions", case).is_empty(),
        "case {case:?}: a first rollout found no revision deployed, got {reported}"
    );

    // Once it has REACHED its target, the revision it put in place is the deployed one, with
    // the instance counts its tasks add up to counted off the records that exist.
    let case = "the same rollout once it reached its target";
    let settled = poll_deployment(&router, &first_rollout, SUCCESSFUL, case).await;
    let first_revision = string(&settled["targetDaemonRevision"], "arn", case);
    let sources = list(&settled, "sourceDaemonRevisions", case);
    assert_eq!(
        sources
            .iter()
            .map(|source| string(source, "arn", case))
            .collect::<Vec<String>>(),
        vec![first_revision.clone()],
        "case {case:?}: expected the revision it put in place, got {settled}"
    );
    let providers = list(&sources[0], "capacityProviders", case);
    assert_eq!(
        providers
            .iter()
            .map(|entry| string(entry, "arn", case))
            .collect::<Vec<String>>(),
        vec![provider.clone()],
        "case {case:?}: expected the provider the daemon deploys onto, got {settled}"
    );
    assert_eq!(
        (
            count(&sources[0], "totalRunningInstanceCount", case),
            count(&sources[0], "totalWithoutDaemonInstanceCount", case),
            count(&sources[0], "totalDrainingInstanceCount", case),
        ),
        (1, 0, 0),
        "case {case:?}: expected the one instance of the cluster counted as running the \
         revision, got {settled}"
    );

    // The rollout an UPDATE starts replaces the revision it found deployed, while the
    // rollout it supersedes — which had already REACHED its target — goes on reporting the
    // revision it put in place.
    let case = "the rollout an update started";
    let second_rollout = update_daemon(
        &router,
        &daemon_arn,
        &second_definition,
        &provider,
        &Value::Null,
        case,
    )
    .await;
    let reported = describe_deployment(&router, &second_rollout, case).await;
    assert_eq!(
        list(&reported, "sourceDaemonRevisions", case)
            .iter()
            .map(|source| string(source, "arn", case))
            .collect::<Vec<String>>(),
        vec![first_revision.clone()],
        "case {case:?}: expected the revision the daemon was running, got {reported}"
    );
    let case = "the rollout the update replaced";
    let superseded = describe_deployment(&router, &first_rollout, case).await;
    assert_eq!(
        list(&superseded, "sourceDaemonRevisions", case)
            .iter()
            .map(|source| string(source, "arn", case))
            .collect::<Vec<String>>(),
        vec![first_revision],
        "case {case:?}: a rollout that reached its target goes on reporting the revision it \
         put in place, got {superseded}"
    );
}

#[tokio::test]
async fn every_read_of_a_daemon_revision_reports_the_task_size_strategy_it_carries() {
    let router = service();
    const CASE: &str = "setup";
    let (cluster, provider, definition) = capacity(&router, "strategy", 1, CASE).await;
    let second_definition =
        register_daemon_definition(&router, "daemonmonstrategy", IMAGE, CASE).await;
    let (daemon_arn, _) = create_daemon(
        &router,
        &cluster,
        "agents",
        std::slice::from_ref(&provider),
        &definition,
        CASE,
    )
    .await;
    let case = "the revision the create captured";
    let first_revision = string(
        &list(&describe_daemon(&router, &daemon_arn, case).await, "currentRevisions", case)[0],
        "arn",
        case,
    );
    update_daemon(
        &router,
        &daemon_arn,
        &second_definition,
        &provider,
        &Value::Null,
        CASE,
    )
    .await;
    let case = "the revision the update captured";
    let second_revision = string(
        &list(&describe_daemon(&router, &daemon_arn, case).await, "currentRevisions", case)[0],
        "arn",
        case,
    );
    assert_ne!(
        first_revision, second_revision,
        "an update captures a NEW revision, got {first_revision} twice"
    );

    // Every revision of the daemon carries the strategy, read one at a time and in the one
    // batch a client asks for both in — so a value rendered for one read and not stored on
    // the revision cannot pass.
    for (case, revision) in [
        ("the revision the create captured", &first_revision),
        ("the revision the update captured", &second_revision),
    ] {
        let reported = describe_revision(&router, revision, case).await;
        assert_eq!(
            string(&reported, "fargateTaskSizeStrategy", case),
            TASK_SIZE_STRATEGY,
            "case {case:?}: expected the task-size strategy of the daemon it belongs to, got \
             {reported}"
        );
    }
    let case = "both revisions in one batch read";
    let body = ok(
        &router,
        "DescribeDaemonRevisions",
        json!({ "daemonRevisionArns": [first_revision, second_revision] }),
        case,
    )
    .await;
    let reported: Vec<String> = list(&body, "daemonRevisions", case)
        .iter()
        .map(|revision| string(revision, "fargateTaskSizeStrategy", case))
        .collect();
    assert_eq!(
        reported,
        vec![TASK_SIZE_STRATEGY.to_string(), TASK_SIZE_STRATEGY.to_string()],
        "case {case:?}: expected every revision of the batch to report its strategy, got \
         {body}"
    );
}
