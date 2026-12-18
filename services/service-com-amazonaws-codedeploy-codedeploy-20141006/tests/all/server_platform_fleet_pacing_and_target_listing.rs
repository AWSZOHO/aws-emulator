// SPDX-License-Identifier: CC0-1.0

//! How a `Server` deployment PACES the fleet its group selects, and what the readers
//! of that fleet answer at every instant of it.
//!
//! RULE (the fleet): a `Server` deployment's targets are the RUNNING Amazon EC2
//! instances its deployment group's EC2 selectors identify — reported under their
//! instance ids, each carrying Amazon EC2's own instance ARN — and an instance the
//! selectors do not identify, or that is not running, is no target of it.
//!
//! RULE (the pacing): `minimumHealthyHosts` is "the minimum number or percentage of
//! instances that should be healthy at any time during a deployment"
//! (`smithy_query(query="doc",shape="DeploymentConfigInfo",member="minimumHealthyHosts")`),
//! so a deployment over a fleet of N targets under a bound of H healthy hosts takes
//! at most N - H of them out of service at one instant — never fewer than one — and
//! works through the fleet in waves of that size: its `deploymentOverview` counts
//! partition the fleet at every instant, no target moves backwards, and a deployment
//! that has to pace its fleet is held open longer (`createTime` to `completeTime`, as
//! the service itself reports them) than one that takes the whole fleet at once. The
//! model states the arithmetic itself: "In an example of nine instances, if a
//! HOST_COUNT of six is specified, deploy to up to three instances at a time".
//!
//! RULE (the listing): `ListDeploymentTargets` answers the ids of the targets the
//! deployment resolved and the same set at every instant from its start onwards,
//! narrowed only by the `targetFilters` the request names
//! (`smithy_query(query="doc",shape="ListDeploymentTargetsInput",member="targetFilters")`:
//! "TargetStatus - A TargetStatus filter string can be Failed, InProgress, Pending,
//! Ready, Skipped, Succeeded, or Unknown"); `DeploymentNotStartedException` covers
//! ONLY the window before the deployment starts, so a caller that polls through it is
//! answered rather than refused forever, and a `TargetStatus` filter no target
//! satisfies is an empty page rather than a refusal.
//!
//! The fleet belongs to ANOTHER service: every host below is launched through Amazon
//! EC2's own `RunInstances` on the SAME engine that serves CodeDeploy, so the ids
//! these readers report are ids EC2 handed out. That is what the harness this suite
//! drives — [`super::server_platform_instance_deployments`]'s [`Fleet`], which mounts
//! Amazon EC2 and Amazon S3 beside CodeDeploy on one engine — already stands up, so
//! the cases here are new and the harness is not written twice.
//!
//! Every wait here polls for the CONDITION it is waiting on; nothing asserts how long
//! anything took on this host.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::server_platform_instance_deployments::{app_spec, bundle, param, Fleet};

/// The Region the harness signs every request for, which is the Region whose fleet is
/// resolved and whose instance ARNs the targets carry.
const REGION: &str = "us-east-1";

/// The tag key the fleet carries, and the value that identifies the hosts a
/// deployment group here selects.
const FLEET_KEY: &str = "Fleet";
/// See [`FLEET_KEY`].
const FLEET_VALUE: &str = "deployable";

/// A second tag key, so a tag SET can name two groups that have to be satisfied
/// together.
const ROLE_KEY: &str = "Role";
/// See [`ROLE_KEY`].
const ROLE_VALUE: &str = "web";

/// The built-in EC2/on-premises configurations named below, from the catalogue
/// CodeDeploy ships: `minimumHealthyHosts` HOST_COUNT 0 for the first (every host at
/// once) and FLEET_PERCENT 99 for the second (one host at a time), which is also the
/// configuration a deployment group that names none runs under.
const ALL_AT_ONCE: &str = "CodeDeployDefault.AllAtOnce";
/// See [`ALL_AT_ONCE`].
const ONE_AT_A_TIME: &str = "CodeDeployDefault.OneAtATime";

/// How long a poll waits for a condition the clock owes — an instance reaching a
/// state, a deployment reaching an outcome. Generous by design: it is a deadline, not
/// a measurement.
const BUDGET: Duration = Duration::from_secs(90);

/// How long one look-again cycle pauses before polling again. Fine enough that the
/// window each wave of targets is out of service for is sampled many times over.
const POLL: Duration = Duration::from_millis(25);

/// The six counts `deploymentOverview` partitions a deployment's targets into
/// (`smithy_query(query="shape",shape="DeploymentOverview")`).
const OVERVIEW_COUNTS: &[&str] = &[
    "Pending",
    "InProgress",
    "Succeeded",
    "Failed",
    "Skipped",
    "Ready",
];

/// The statuses a target of an in-place deployment that is running and succeeding
/// passes through, which together have to name the whole fleet at every instant. All
/// three are members of `TargetStatus`
/// (`smithy_query(query="shape",shape="TargetStatus")`: Pending | InProgress |
/// Succeeded | Failed | Skipped | Unknown | Ready).
const IN_FLIGHT_STATUSES: &[&str] = &["Pending", "InProgress", "Succeeded"];

/// A `TargetStatus` no target of a deployment that succeeds over its whole fleet ever
/// holds, so a filter naming it selects nothing. Also a member of `TargetStatus`.
const UNHELD_STATUS: &[&str] = &["Failed"];

/// The revision every deployment below deploys: an AppSpec declaring no file and no
/// hook, so what these cases are about is the FLEET and the pacing rather than
/// anything the agent does on a host.
const REVISION_KEY: &str = "fleet-pacing.zip";

/// Upload that revision through Amazon S3's own API, the way a client uploads one.
async fn given_revision(fleet: &Fleet, case: &str) {
    fleet
        .upload(
            case,
            REVISION_KEY,
            &bundle(&[("appspec.yml", &app_spec(&[], &[]))]),
        )
        .await;
}

/// Launch `hosts` instances carrying both tags and wait until EC2 reports each
/// running, answering their ids in launch order.
async fn given_running_fleet(fleet: &Fleet, case: &str, hosts: usize) -> Vec<String> {
    let mut ids = Vec::with_capacity(hosts);
    for _ in 0..hosts {
        ids.push(
            fleet
                .launch(case, &[(FLEET_KEY, FLEET_VALUE), (ROLE_KEY, ROLE_VALUE)], None)
                .await,
        );
    }
    for id in &ids {
        fleet.wait_until_running(case, id).await;
    }
    ids
}

/// The `ec2TagFilters` selector that takes in the launched fleet.
fn by_tag_filter() -> Value {
    json!({
        "ec2TagFilters": [
            {"Key": FLEET_KEY, "Value": FLEET_VALUE, "Type": "KEY_AND_VALUE"},
        ],
    })
}

/// Create a deployment configuration of `name` stating `minimum_healthy_hosts`, for a
/// row that does not name a built-in.
async fn given_config(fleet: &Fleet, case: &str, name: &str, bound: (&str, i32)) {
    let (kind, value) = bound;
    fleet
        .ok(
            case,
            "CreateDeploymentConfig",
            json!({
                "deploymentConfigName": name,
                "computePlatform": "Server",
                "minimumHealthyHosts": {"type": kind, "value": value},
            }),
        )
        .await;
}

/// An application and a deployment group selecting the fleet, under the deployment
/// configuration `config` names when a row names one.
async fn given_group(
    fleet: &Fleet,
    case: &str,
    name: &str,
    selector: &Value,
    config: Option<&str>,
) -> (String, String) {
    let mut selectors = selector.clone();
    if let Some(config) = config {
        selectors["deploymentConfigName"] = json!(config);
    }
    fleet.group(case, name, selectors).await
}

/// The stored `deploymentInfo` of `deployment_id`.
async fn deployment_info(fleet: &Fleet, case: &str, deployment_id: &str) -> Value {
    fleet
        .ok(case, "GetDeployment", json!({"deploymentId": deployment_id}))
        .await["deploymentInfo"]
        .clone()
}

/// Call `ListDeploymentTargets` for `deployment_id`, narrowed by a `TargetStatus`
/// filter over `statuses` when the case names any, answering the HTTP status and the
/// body.
async fn list_targets(
    fleet: &Fleet,
    deployment_id: &str,
    statuses: Option<&[&str]>,
) -> (u16, Value) {
    let mut request = json!({"deploymentId": deployment_id});
    if let Some(statuses) = statuses {
        request["targetFilters"] = json!({"TargetStatus": statuses});
    }
    fleet.call("ListDeploymentTargets", request).await
}

/// One listing that must have been ANSWERED, as a set of ids.
async fn listed(
    fleet: &Fleet,
    case: &str,
    deployment_id: &str,
    statuses: Option<&[&str]>,
) -> BTreeSet<String> {
    let (status, body) = list_targets(fleet, deployment_id, statuses).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the targets of a started deployment to be listable with the \
         filter {statuses:?}, got {status} with {body}"
    );
    body["targetIds"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|id| {
            id.as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected each target id as a string, got {body}")
                })
                .to_string()
        })
        .collect()
}

/// Poll `ListDeploymentTargets` until the deployment has started, answering the FIRST
/// set of ids it reports.
///
/// Every answer before that has to be the one refusal the model gives this operation
/// for a deployment that has not started yet — never an empty page, which would tell a
/// caller waiting for the fleet that there is none — and it has to name the deployment
/// the request asked about. That the refusal ends at all is the condition this wait is
/// on.
async fn targets_once_started(
    fleet: &Fleet,
    case: &str,
    deployment_id: &str,
) -> BTreeSet<String> {
    let deadline = Instant::now() + BUDGET;
    loop {
        let (status, body) = list_targets(fleet, deployment_id, None).await;
        if status == 200 {
            return listed(fleet, case, deployment_id, None).await;
        }
        let code = body["__type"]
            .as_str()
            .unwrap_or_default()
            .rsplit(['#', '.'])
            .next()
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            (status, code.as_str()),
            (400, "DeploymentNotStartedException"),
            "case {case:?}: expected the only refusal a deployment that has not started \
             answers, got {status} with {body}"
        );
        let message = body["message"].as_str().unwrap_or_default();
        assert!(
            message.contains(deployment_id),
            "case {case:?}: expected the refusal to name {deployment_id:?}, got {message:?}"
        );
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the deployment to start and report its targets within \
             {BUDGET:?}, last {body}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// The counts `deploymentOverview` reports, as (status, count) pairs, asserting that
/// each is a number and that together they partition `hosts`.
fn assert_partitions(case: &str, overview: &Value, hosts: usize) -> Vec<(String, i64)> {
    let mut counted = Vec::with_capacity(OVERVIEW_COUNTS.len());
    let mut total = 0;
    for name in OVERVIEW_COUNTS {
        let count = overview[*name].as_i64().unwrap_or_else(|| {
            panic!("case {case:?}: expected deploymentOverview.{name} as a number, got {overview}")
        });
        total += count;
        counted.push(((*name).to_string(), count));
    }
    assert_eq!(
        usize::try_from(total).unwrap_or_default(),
        hosts,
        "case {case:?}: expected the summary to partition the fleet of {hosts}, got {overview}"
    );
    counted
}

/// How far along `status` is, so a sample can be checked for a target moving
/// BACKWARDS.
fn progress_of(case: &str, status: &str) -> usize {
    match status {
        "Pending" => 0,
        "InProgress" => 1,
        "Succeeded" => 2,
        other => panic!("case {case:?}: expected a paced target's status, got {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// The fleet a group's selectors resolve
// ---------------------------------------------------------------------------

/// RULE: a `Server` deployment's targets are the RUNNING Amazon EC2 instances the
/// group's EC2 selectors identify — reported under their instance ids, with EC2's own
/// instance ARN — and an instance the selectors do not identify or that is not running
/// is no target of it.
#[tokio::test]
async fn an_ec2_deployment_targets_the_running_instances_its_group_selects() {
    let fleet = Fleet::new();
    given_revision(&fleet, "setup").await;
    // The fleet: two hosts carrying both tags, one carrying only the fleet tag, one
    // decoy carrying the key with another value, one carrying no tag at all, and one
    // carrying both tags that EC2 is then asked to STOP.
    let both_tags = given_running_fleet(&fleet, "setup", 2).await;
    let fleet_tag_only = fleet
        .launch("setup", &[(FLEET_KEY, FLEET_VALUE)], None)
        .await;
    let other_value = fleet.launch("setup", &[(FLEET_KEY, "retired")], None).await;
    let untagged = fleet.launch("setup", &[], None).await;
    let stopped = given_running_fleet(&fleet, "setup", 1).await[0].clone();
    for id in [&fleet_tag_only, &other_value, &untagged] {
        fleet.wait_until_running("setup", id).await;
    }
    fleet
        .ec2("setup", "StopInstances", &[param("InstanceId.1", &stopped)])
        .await;
    let deadline = Instant::now() + BUDGET;
    loop {
        let described = fleet
            .ec2(
                "setup",
                "DescribeInstances",
                &[param("InstanceId.1", &stopped)],
            )
            .await;
        if described.contains("<name>stopped</name>") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "setup: expected EC2 to report {stopped} stopped, got {described}"
        );
        tokio::time::sleep(POLL).await;
    }

    // Rows differ along the selector form: a filter list, which takes in an instance
    // carrying ANY of its filters, and a tag set, which takes in one carrying a filter
    // from EVERY group.
    let by_tag_set = json!({
        "ec2TagSet": {
            "ec2TagSetList": [
                [{"Key": FLEET_KEY, "Value": FLEET_VALUE, "Type": "KEY_AND_VALUE"}],
                [{"Key": ROLE_KEY, "Value": ROLE_VALUE, "Type": "KEY_AND_VALUE"}],
            ],
        },
    });
    let mut with_fleet_tag = both_tags.clone();
    with_fleet_tag.push(fleet_tag_only.clone());
    with_fleet_tag.sort();
    let mut with_both_tags = both_tags.clone();
    with_both_tags.sort();
    let cases: &[(&str, Value, &Vec<String>)] = &[
        (
            "a filter list on the fleet tag",
            by_tag_filter(),
            &with_fleet_tag,
        ),
        ("a tag set naming two groups", by_tag_set, &with_both_tags),
    ];

    for (index, (case, selector, expected)) in cases.iter().enumerate() {
        let name = format!("ec2-fleet-{index:02}");
        let (application, group) =
            given_group(&fleet, case, &name, selector, Some(ALL_AT_ONCE)).await;
        let deployment_id = fleet
            .deploy(case, &application, &group, REVISION_KEY, json!({}))
            .await;
        let info = fleet.terminal(case, &deployment_id).await;
        assert_eq!(
            info["status"].as_str(),
            Some("Succeeded"),
            "case {case:?}: expected the deployment over a fleet it resolved to succeed, got \
             {info}"
        );

        let mut listed_ids = fleet.target_ids(case, &deployment_id).await;
        listed_ids.sort();
        assert_eq!(
            &listed_ids, *expected,
            "case {case:?}: expected the targets {expected:?}, got {listed_ids:?}"
        );
        // Neither the decoys nor the stopped host is a target of it.
        for outsider in [&other_value, &untagged, &stopped] {
            assert!(
                !listed_ids.contains(outsider),
                "case {case:?}: expected {outsider:?} not to be a target, got {listed_ids:?}"
            );
        }

        // Each target reads back as an instance target of the instance EC2 holds: the
        // id it was launched under, EC2's own instance ARN for it, and the status the
        // finished deployment gave it.
        let read = fleet
            .ok(
                case,
                "BatchGetDeploymentTargets",
                json!({"deploymentId": deployment_id, "targetIds": listed_ids.clone()}),
            )
            .await;
        let targets = read["deploymentTargets"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            targets.len(),
            listed_ids.len(),
            "case {case:?}: expected one record per target, got {read}"
        );
        for target in &targets {
            let instance = &target["instanceTarget"];
            let target_id = instance["targetId"].as_str().unwrap_or_default();
            let expected_arn = format!(
                "arn:aws:ec2:{REGION}:{}:instance/{target_id}",
                engine::emulator_account_id()
            );
            assert_eq!(
                (
                    target["deploymentTargetType"].as_str(),
                    instance["status"].as_str(),
                    instance["targetArn"].as_str(),
                ),
                (
                    Some("InstanceTarget"),
                    Some("Succeeded"),
                    Some(expected_arn.as_str()),
                ),
                "case {case:?}: expected the instance target of {target_id:?} to report EC2's \
                 own instance, got {target}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// The waves the bound paces the fleet in
// ---------------------------------------------------------------------------

/// One row of the pacing table.
struct Paced {
    /// What the row is about.
    case: &'static str,
    /// The `minimumHealthyHosts` a configuration created for this row states, or
    /// `None` to name a built-in (or no configuration at all) instead.
    minimum_healthy_hosts: Option<(&'static str, i32)>,
    /// The built-in the group names, for a row that creates no configuration of its
    /// own; `None` leaves the group without one, which runs it under the service's own
    /// default.
    builtin: Option<&'static str>,
    /// How many of the fleet the bound leaves deployable at one instant.
    concurrency: usize,
}

/// RULE: the deployment has at most `concurrency` of its targets InProgress at any
/// instant, its summary partitions the fleet at every instant, no target moves
/// backwards, and every target ends `Succeeded`. Answers the window the service
/// reported for it: `completeTime` - `createTime`.
async fn run_paced_deployment(
    fleet: &Fleet,
    case: &str,
    application: &str,
    group: &str,
    hosts: &[String],
    concurrency: usize,
) -> f64 {
    let deployment_id = fleet
        .deploy(case, application, group, REVISION_KEY, json!({}))
        .await;
    let deadline = Instant::now() + BUDGET;
    let mut most_in_progress = 0_usize;
    let mut furthest: Vec<usize> = vec![0; hosts.len()];
    loop {
        let info = deployment_info(fleet, case, &deployment_id).await;
        let status = info["status"].as_str().unwrap_or_default().to_string();
        let overview = assert_partitions(case, &info["deploymentOverview"], hosts.len());
        let in_progress = overview
            .iter()
            .find(|(name, _)| name == "InProgress")
            .map_or(0, |(_, count)| usize::try_from(*count).unwrap_or_default());
        assert!(
            in_progress <= concurrency,
            "case {case:?}: expected at most {concurrency} target(s) out of service at once, got \
             {in_progress} in {info}"
        );
        most_in_progress = most_in_progress.max(in_progress);

        // The per-target records a client samples, which have to agree with that
        // summary: a deployment that has not started holds no readable target, which
        // is the window the not-started refusal covers.
        if status != "Created" {
            let (code, read) = fleet
                .call(
                    "BatchGetDeploymentTargets",
                    json!({"deploymentId": deployment_id, "targetIds": hosts.to_vec()}),
                )
                .await;
            assert_eq!(
                code, 200,
                "case {case:?}: expected the started deployment's targets to be readable, got \
                 {code} with {read}"
            );
            let mut sampled = 0;
            for target in read["deploymentTargets"].as_array().unwrap_or(&Vec::new()) {
                let instance = &target["instanceTarget"];
                let target_id = instance["targetId"].as_str().unwrap_or_default();
                let reported = instance["status"].as_str().unwrap_or_default();
                let position = hosts
                    .iter()
                    .position(|id| id == target_id)
                    .unwrap_or_else(|| panic!("case {case:?}: unknown target {target_id:?}"));
                let reached = progress_of(case, reported);
                assert!(
                    reached >= furthest[position],
                    "case {case:?}: expected {target_id:?} not to move backwards, it was at {} \
                     and now reports {reported:?}",
                    furthest[position]
                );
                furthest[position] = reached;
                if reached == 1 {
                    sampled += 1;
                }
            }
            assert!(
                sampled <= concurrency,
                "case {case:?}: expected at most {concurrency} target(s) reported InProgress, \
                 got {sampled} in {read}"
            );
        }

        if matches!(status.as_str(), "Succeeded" | "Failed" | "Stopped") {
            assert_eq!(
                status, "Succeeded",
                "case {case:?}: expected the deployment over its resolved fleet to succeed, got \
                 {info}"
            );
            assert_eq!(
                most_in_progress, concurrency,
                "case {case:?}: expected a wave of {concurrency} target(s) to have been out of \
                 service at once, the most seen was {most_in_progress}"
            );
            let create_time = info["createTime"]
                .as_f64()
                .unwrap_or_else(|| panic!("case {case:?}: expected a createTime, got {info}"));
            let complete_time = info["completeTime"]
                .as_f64()
                .unwrap_or_else(|| panic!("case {case:?}: expected a completeTime, got {info}"));
            return complete_time - create_time;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the deployment to reach an outcome within {BUDGET:?}, last \
             {info}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// RULE: `minimumHealthyHosts` bounds how many of a deployment's targets are out of
/// service at one instant, and a deployment that has to pace its fleet is held open
/// longer than one that takes the whole fleet at once.
///
/// Rows differ along how the bound is stated: the two built-ins, no configuration at
/// all (the service's own default), and client-created `HOST_COUNT` and
/// `FLEET_PERCENT` configurations — including a percentage that rounds up to a whole
/// host and one that keeps no host back.
#[tokio::test]
async fn minimum_healthy_hosts_bounds_the_targets_out_of_service_at_once() {
    let fleet = Fleet::new();
    given_revision(&fleet, "setup").await;
    // Three hosts, so a percentage that rounds up and a count that leaves two
    // deployable are both distinguishable from "all at once" and from "one at a time".
    let hosts = given_running_fleet(&fleet, "setup", 3).await;

    let cases: &[Paced] = &[
        Paced {
            case: "the built-in that takes the whole fleet at once",
            minimum_healthy_hosts: None,
            builtin: Some(ALL_AT_ONCE),
            concurrency: 3,
        },
        Paced {
            case: "the built-in that takes one host at a time",
            minimum_healthy_hosts: None,
            builtin: Some(ONE_AT_A_TIME),
            concurrency: 1,
        },
        Paced {
            case: "no configuration on the group, which is the service's own default",
            minimum_healthy_hosts: None,
            builtin: None,
            concurrency: 1,
        },
        Paced {
            case: "a HOST_COUNT of one, which leaves two of three deployable",
            minimum_healthy_hosts: Some(("HOST_COUNT", 1)),
            builtin: None,
            concurrency: 2,
        },
        Paced {
            case: "a HOST_COUNT of two, which leaves one of three deployable",
            minimum_healthy_hosts: Some(("HOST_COUNT", 2)),
            builtin: None,
            concurrency: 1,
        },
        Paced {
            case: "a FLEET_PERCENT of 50, rounded up to two healthy of three",
            minimum_healthy_hosts: Some(("FLEET_PERCENT", 50)),
            builtin: None,
            concurrency: 1,
        },
        Paced {
            case: "a FLEET_PERCENT of 0, which keeps no host back",
            minimum_healthy_hosts: Some(("FLEET_PERCENT", 0)),
            builtin: None,
            concurrency: 3,
        },
    ];

    // The window of the row that takes the whole fleet at once, which every paced
    // row's window is compared against: one wave is the fewest a deployment can run.
    let mut all_at_once_window: Option<f64> = None;
    for (index, case) in cases.iter().enumerate() {
        let name = format!("paced-{index:02}");
        let config_name = format!("config-{name}");
        if let Some(bound) = case.minimum_healthy_hosts {
            given_config(&fleet, case.case, &config_name, bound).await;
        }
        let named = case
            .minimum_healthy_hosts
            .map(|_| config_name.as_str())
            .or(case.builtin);
        let (application, group) =
            given_group(&fleet, case.case, &name, &by_tag_filter(), named).await;

        let window = run_paced_deployment(
            &fleet,
            case.case,
            &application,
            &group,
            &hosts,
            case.concurrency,
        )
        .await;
        if case.concurrency >= hosts.len() {
            all_at_once_window = Some(window);
        } else {
            let unpaced = all_at_once_window.unwrap_or_else(|| {
                panic!(
                    "case {:?}: the unpaced row runs first, so its window is known",
                    case.case
                )
            });
            assert!(
                window > unpaced,
                "case {:?}: expected the deployment to be held open longer than the unpaced \
                 {unpaced} seconds the service reported, got {window}",
                case.case
            );
        }
    }
}

// ---------------------------------------------------------------------------
// What the listing answers at every instant
// ---------------------------------------------------------------------------

/// One row of the listing table: a fleet of `hosts`, the bound the deployment runs
/// under, and how many of that fleet the bound leaves deployable at one instant.
struct Listed {
    /// What the row is about.
    case: &'static str,
    /// How many running, tagged hosts the group's selectors identify.
    hosts: usize,
    /// The `minimumHealthyHosts` a configuration created for this row states, or
    /// `None` to name a built-in instead.
    minimum_healthy_hosts: Option<(&'static str, i32)>,
    /// The built-in the group names, for a row that creates no configuration of its
    /// own.
    builtin: Option<&'static str>,
    /// How many of the fleet the bound leaves deployable at one instant.
    concurrency: usize,
}

/// RULE: the listing is the resolved fleet at every instant from the deployment's
/// start onwards, the pre-start refusal is transient, and the `TargetStatus` narrowing
/// partitions that fleet under the bound the configuration states.
///
/// Rows differ along what the rule generalises over: how many hosts the selectors
/// identify (one, two, three), and the bound the resolved configuration states — a
/// built-in that keeps no host back, a built-in that keeps all but one back, and
/// client-created `HOST_COUNT` and `FLEET_PERCENT` bounds, over fleets they leave one
/// and two hosts deployable out of.
#[tokio::test]
async fn list_deployment_targets_reports_the_fleet_a_server_deployment_resolved() {
    let cases: &[Listed] = &[
        Listed {
            case: "one host, taken out of service at once",
            hosts: 1,
            minimum_healthy_hosts: None,
            builtin: Some(ALL_AT_ONCE),
            concurrency: 1,
        },
        Listed {
            case: "two hosts, both taken out of service at once",
            hosts: 2,
            minimum_healthy_hosts: None,
            builtin: Some(ALL_AT_ONCE),
            concurrency: 2,
        },
        Listed {
            case: "two hosts under a HOST_COUNT of one, which leaves one deployable",
            hosts: 2,
            minimum_healthy_hosts: Some(("HOST_COUNT", 1)),
            builtin: None,
            concurrency: 1,
        },
        Listed {
            case: "three hosts under a HOST_COUNT of one, which leaves two deployable",
            hosts: 3,
            minimum_healthy_hosts: Some(("HOST_COUNT", 1)),
            builtin: None,
            concurrency: 2,
        },
        Listed {
            case: "three hosts under a FLEET_PERCENT of ten, rounded up to one healthy",
            hosts: 3,
            minimum_healthy_hosts: Some(("FLEET_PERCENT", 10)),
            builtin: None,
            concurrency: 2,
        },
        Listed {
            case: "three hosts, one at a time",
            hosts: 3,
            minimum_healthy_hosts: None,
            builtin: Some(ONE_AT_A_TIME),
            concurrency: 1,
        },
    ];

    for (index, case) in cases.iter().enumerate() {
        // One emulator per row, so each row's fleet is the whole account's and the
        // ids the listing reports are exactly the hosts this row launched.
        let fleet = Fleet::new();
        given_revision(&fleet, case.case).await;
        let launched: BTreeSet<String> = given_running_fleet(&fleet, case.case, case.hosts)
            .await
            .into_iter()
            .collect();
        assert_eq!(
            launched.len(),
            case.hosts,
            "case {:?}: expected EC2 to have launched {} distinct host(s), got {launched:?}",
            case.case,
            case.hosts
        );

        let name = format!("listed-{index:02}");
        let config_name = format!("config-{name}");
        if let Some(bound) = case.minimum_healthy_hosts {
            given_config(&fleet, case.case, &config_name, bound).await;
        }
        let named = case
            .minimum_healthy_hosts
            .map(|_| config_name.as_str())
            .or(case.builtin);
        let (application, group) =
            given_group(&fleet, case.case, &name, &by_tag_filter(), named).await;
        let deployment_id = fleet
            .deploy(case.case, &application, &group, REVISION_KEY, json!({}))
            .await;

        // The pre-start refusal is a WINDOW, not the answer: the listing becomes the
        // fleet.
        let first = targets_once_started(&fleet, case.case, &deployment_id).await;
        assert_eq!(
            first, launched,
            "case {:?}: expected the first listing to report the fleet {launched:?}, got \
             {first:?}",
            case.case
        );

        // And from there on, at every instant until the deployment reaches an outcome.
        let deadline = Instant::now() + BUDGET;
        let mut most_in_progress = 0_usize;
        let outcome = loop {
            let info = deployment_info(&fleet, case.case, &deployment_id).await;
            let status = info["status"].as_str().unwrap_or_default().to_string();

            let all = listed(&fleet, case.case, &deployment_id, None).await;
            assert_eq!(
                all, launched,
                "case {:?}: expected the listing to stay the fleet {launched:?} while the \
                 deployment is {status:?}, got {all:?}",
                case.case
            );

            // One SNAPSHOT of the narrowing: the statuses an in-flight target can hold
            // name the whole fleet together, so each target is in exactly one of them.
            let partitioned =
                listed(&fleet, case.case, &deployment_id, Some(IN_FLIGHT_STATUSES)).await;
            assert_eq!(
                partitioned, launched,
                "case {:?}: expected {IN_FLIGHT_STATUSES:?} to name the whole fleet \
                 {launched:?} while the deployment is {status:?}, got {partitioned:?}",
                case.case
            );

            let in_progress =
                listed(&fleet, case.case, &deployment_id, Some(&["InProgress"])).await;
            assert!(
                in_progress.len() <= case.concurrency,
                "case {:?}: expected at most {} target(s) out of service at once, got \
                 {in_progress:?}",
                case.case,
                case.concurrency
            );
            assert!(
                in_progress.is_subset(&launched),
                "case {:?}: expected the out-of-service targets to be hosts of the fleet \
                 {launched:?}, got {in_progress:?}",
                case.case
            );
            most_in_progress = most_in_progress.max(in_progress.len());

            // A filter naming a status no target holds is an empty PAGE, not a refusal.
            let unheld = listed(&fleet, case.case, &deployment_id, Some(UNHELD_STATUS)).await;
            assert!(
                unheld.is_empty(),
                "case {:?}: expected {UNHELD_STATUS:?} to name no target of a deployment that \
                 is succeeding, got {unheld:?}",
                case.case
            );

            if matches!(status.as_str(), "Succeeded" | "Failed" | "Stopped") {
                break status;
            }
            assert!(
                Instant::now() < deadline,
                "case {:?}: expected the deployment to reach an outcome within {BUDGET:?}, last \
                 {info}",
                case.case
            );
            tokio::time::sleep(POLL).await;
        };
        assert_eq!(
            outcome, "Succeeded",
            "case {:?}: expected the deployment over the fleet it resolved to succeed, got \
             {outcome:?}",
            case.case
        );
        assert_eq!(
            most_in_progress, case.concurrency,
            "case {:?}: expected a wave of {} target(s) to have been out of service at once, \
             the most listed was {most_in_progress}",
            case.case, case.concurrency
        );

        // After the outcome the listing is unchanged, every target of it is Succeeded,
        // and reading it again changes none of that: twice over, so a read that
        // consumed something would show.
        for read in 0..2 {
            let all = listed(&fleet, case.case, &deployment_id, None).await;
            assert_eq!(
                all, launched,
                "case {:?}: expected read {read} of the finished deployment to still report \
                 the fleet {launched:?}, got {all:?}",
                case.case
            );
            let succeeded =
                listed(&fleet, case.case, &deployment_id, Some(&["Succeeded"])).await;
            assert_eq!(
                succeeded, launched,
                "case {:?}: expected read {read} to report every host of {launched:?} \
                 Succeeded, got {succeeded:?}",
                case.case
            );
            for gone in [["Pending"], ["InProgress"]] {
                let still = listed(&fleet, case.case, &deployment_id, Some(&gone)).await;
                assert!(
                    still.is_empty(),
                    "case {:?}: expected read {read} to report no target {gone:?}, got \
                     {still:?}",
                    case.case
                );
            }
        }
    }
}
