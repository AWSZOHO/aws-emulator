// SPDX-License-Identifier: CC0-1.0

//! The health reported for a registration follows the health-check port the target group
//! carries NOW, so re-pointing that port moves the verdict.
//!
//! The rule asserted here: **a target's `TargetHealth$State` is the outcome of the checks the
//! load balancer makes against the group's effective health-check port — `HealthCheckPort`
//! when it names one, and the port the target receives traffic on when it names
//! `traffic-port` or nothing — read off the group as it stands when each check is made. So a
//! `ModifyTargetGroup` that re-points the check onto a port the workload does not listen on
//! takes a `healthy` registration to `unhealthy`, with the reason the failing checks found and
//! a description, once the group's `UnhealthyThresholdCount` of them have failed; one that
//! re-points it back onto a port the workload does listen on returns the registration to
//! `healthy` with no reason code and no description once `HealthyThresholdCount` have passed;
//! and one that moves it between two ports the workload serves moves no verdict at all.**
//!
//! The rows differ along what the rule generalises over: which way the re-point goes (onto a
//! port nothing serves, and back off one), how the port it lands on is spelled (a number, the
//! `traffic-port` the member defaults to), and whether the move crosses the line between a
//! served and an unserved port at all. The configuration a recording happens to show — a
//! container serving port 80 with the check pointed at 8888 — is a single row's starting
//! point.
//!
//! What a target group reports for `HealthCheckPort` on each description is asserted beside
//! the state, because that is the port the check connected to: a verdict and the port it was
//! reached on cannot drift apart.
//!
//! The registrations are made through the state seam another emulated service's scheduler
//! registers a workload through (`TargetGroupRecord::register_for`, what Amazon ECS calls for
//! the tasks its `loadBalancers` bind), because no operation of this service registers a
//! workload; everything asserted is driven and read over the wire through `ModifyTargetGroup`
//! and `DescribeTargetHealth`. The verdicts a group reaches from its CREATE are pinned by
//! `tests/all/scheduled_target_health_check_port.rs`, and the end-to-end path from an ECS
//! service by `core/router/tests/all/ecs_service_target_group_health_check_port.rs`.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state as elb;
use smithy_server_runtime::MultiServiceRouter;

use crate::listener_rules::{create_listener, create_load_balancer};
use crate::provisioning_loop::{action, call, emulator, first_text, health_block, members, p, REGION};

/// How long a phase waits for the verdict the group's own health-check cadence reaches, and
/// how often it looks. Many times the cadence below, because the deadline is only here so a
/// failure is a failure rather than a hang.
const DEADLINE: Duration = Duration::from_secs(45);
const POLL: Duration = Duration::from_millis(50);

/// The health-check cadence and thresholds every target group below is created with: a verdict
/// takes a threshold of consecutive checks, each one interval after the last, so a suite that
/// waits for two verdicts in a row asks for the shortest interval
/// `HealthCheckIntervalSeconds` admits ("the range is 5-300") and the fewest consecutive
/// checks either threshold admits a verdict on.
const INTERVAL_SECONDS: &str = "5";
const THRESHOLD_COUNT: &str = "2";

/// The VPC the target groups below are created in. The account's EC2 inventory holds nothing
/// for it, so the only thing a check of these registrations can observe is the port: the
/// workload itself runs in this emulator.
const VPC: &str = "vpc-0c0un70000000004";

/// The address each registration is made at, and the port it receives traffic on.
const ADDRESS: &str = "10.90.1.10";
const TRAFFIC_PORT: i32 = 80;

/// The two `TargetHealthReasonEnum` values AWS gives for a check that reached nothing:
/// `Target.Timeout` ("the health check requests timed out") and `Target.FailedHealthChecks`
/// ("the load balancer received an error while establishing a connection to the target or the
/// target response was malformed"), which is what a target group reports its `unhealthy`
/// verdict with depending on the family of load balancer checking it
/// (`smithy_query(query="shape",shape="TargetHealthReasonEnum")`).
const UNREACHED_REASONS: &[&str] = &["Target.Timeout", "Target.FailedHealthChecks"];

/// One row: how the group's health check starts out, where a `ModifyTargetGroup` then points
/// it, and the verdict each of those two configurations implies.
struct Row {
    case: &'static str,
    /// The target group's name.
    name: &'static str,
    /// The ports the workload behind the registration declares it listens on, as inclusive
    /// ranges.
    serves: &'static [(i32, i32)],
    /// `HealthCheckPort` as the CREATE spells it, or `None` for a create that leaves it out.
    health_check_port: Option<&'static str>,
    /// The state the registration reaches under the created configuration, the reasons that
    /// state may be reported with (empty for a state reported without one), and the port that
    /// check connects to.
    state: &'static str,
    reasons: &'static [&'static str],
    reported_port: &'static str,
    /// `HealthCheckPort` as the `ModifyTargetGroup` spells it.
    repointed_to: &'static str,
    /// The state the registration must reach once the check is re-pointed, the reason that
    /// state is reported with (empty for a state reported without one), and the port the
    /// re-pointed check connects to.
    repointed_state: &'static str,
    repointed_reasons: &'static [&'static str],
    repointed_port: &'static str,
}

/// The rows, in creation order. Each gets its own target group and its own listener, one port
/// apart from the first.
const ROWS: [Row; 4] = [
    Row {
        case: "a check at the traffic port, re-pointed onto a port the workload does not \
               serve",
        name: "repoint-onto-unserved",
        serves: &[(80, 80)],
        health_check_port: None,
        state: "healthy",
        reasons: &[],
        reported_port: "80",
        repointed_to: "8888",
        repointed_state: "unhealthy",
        repointed_reasons: UNREACHED_REASONS,
        repointed_port: "8888",
    },
    Row {
        case: "the recorded configuration, re-pointed back to the traffic port by the name \
               the member defaults to",
        name: "repoint-to-traffic-port",
        serves: &[(80, 80)],
        health_check_port: Some("8888"),
        state: "unhealthy",
        reasons: UNREACHED_REASONS,
        reported_port: "8888",
        repointed_to: "traffic-port",
        repointed_state: "healthy",
        repointed_reasons: &[],
        repointed_port: "80",
    },
    Row {
        case: "a check at a port the workload does not serve, re-pointed back to the traffic \
               port as a number",
        name: "repoint-to-the-number",
        serves: &[(80, 80)],
        health_check_port: Some("9999"),
        state: "unhealthy",
        reasons: UNREACHED_REASONS,
        reported_port: "9999",
        repointed_to: "80",
        repointed_state: "healthy",
        repointed_reasons: &[],
        repointed_port: "80",
    },
    Row {
        case: "a check moved between two ports the workload serves",
        name: "repoint-between-served",
        serves: &[(80, 80), (8080, 8080)],
        health_check_port: None,
        state: "healthy",
        reasons: &[],
        reported_port: "80",
        repointed_to: "8080",
        repointed_state: "healthy",
        repointed_reasons: &[],
        repointed_port: "8080",
    },
];

/// Create the `ip` target group one row describes and answer its ARN.
async fn target_group(router: &MultiServiceRouter, row: &Row) -> String {
    let mut form = action("CreateTargetGroup");
    form.push(p("Name", row.name));
    form.push(p("Protocol", "HTTP"));
    form.push(p("Port", &TRAFFIC_PORT.to_string()));
    form.push(p("TargetType", "ip"));
    form.push(p("VpcId", VPC));
    form.push(p("HealthCheckIntervalSeconds", INTERVAL_SECONDS));
    form.push(p("HealthyThresholdCount", THRESHOLD_COUNT));
    form.push(p("UnhealthyThresholdCount", THRESHOLD_COUNT));
    if let Some(port) = row.health_check_port {
        form.push(p("HealthCheckPort", port));
    }
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {:?}: expected 200 from CreateTargetGroup, got {} body {}",
        row.case, reply.status, reply.body
    );
    reply
        .text("TargetGroupArn")
        .unwrap_or_else(|| panic!("case {:?}: no TargetGroupArn in {}", row.case, reply.body))
}

/// Re-point `arn`'s health check at `port`, over the wire.
async fn repoint(router: &MultiServiceRouter, row: &Row, arn: &str) {
    let mut form = action("ModifyTargetGroup");
    form.push(p("TargetGroupArn", arn));
    form.push(p("HealthCheckPort", row.repointed_to));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {:?}: expected 200 from ModifyTargetGroup, got {} body {}",
        row.case, reply.status, reply.body
    );
    assert_eq!(
        first_text(&reply.body, "HealthCheckPort").as_deref(),
        Some(row.repointed_to),
        "case {:?}: the modify answers the port it stored, got {}",
        row.case,
        reply.body
    );
}

/// The workload identifier a scheduler registers its target for: the form an Amazon ECS task
/// ARN takes, which is what tells one scheduler's registrations from another's.
fn workload(index: usize) -> String {
    format!(
        "arn:aws:ecs:{REGION}:{}:task/health-check-repoint/{index:016x}",
        crate::provisioning_loop::account()
    )
}

/// Register [`ADDRESS`] with `arn` as the target of `workload`, declaring the ports that
/// workload listens on — the seam another emulated service's scheduler registers a workload's
/// target through.
fn register_workload(engine: &Arc<engine::InMemoryEngine>, row: &Row, arn: &str, index: usize) {
    let state = elb::service_state(&**engine).expect("the shared engine holds the ELBv2 store");
    let mut store = state.lock();
    let group = store
        .target_groups
        .get_mut(arn)
        .unwrap_or_else(|| panic!("case {:?}: the store holds the target group", row.case));
    let added = group.register_for(
        &elb::SchedulerRegistration {
            id: ADDRESS.to_string(),
            port: Some(TRAFFIC_PORT),
            availability_zone: None,
            workload: workload(index),
            // A scheduler that holds its workload's own servers declares the whole set those
            // servers are listening on; every row here declares one, so none of them is the
            // silence a registration nothing declared ports for is.
            serves_ports: Some(
                row.serves
                    .iter()
                    .map(|(first, last)| *first..=*last)
                    .collect(),
            ),
            // This suite's rule is about the PORT, so it declares no security groups: the
            // account's EC2 inventory holds none for this VPC either, so nothing can be
            // observed about whether a check of these registrations arrives.
            guarded_by: Vec::new().into(),
        },
        SystemTime::now(),
    );
    assert!(
        added,
        "case {:?}: the scheduler's registration must be added",
        row.case
    );
}

/// `(state, reason, description, health-check port)` for every registration the group reports.
async fn health(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
) -> Vec<(String, String, String, String)> {
    let mut form = action("DescribeTargetHealth");
    form.push(p("TargetGroupArn", arn));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from DescribeTargetHealth, got {} body {}",
        reply.status, reply.body
    );
    members(&reply.body, "TargetHealthDescriptions")
        .iter()
        .map(|description| {
            // The health's own element, because the override beside it carries members of the
            // same names ([`health_block`]).
            let health = health_block(description);
            (
                first_text(&health, "State").unwrap_or_default(),
                first_text(&health, "Reason").unwrap_or_default(),
                first_text(&health, "Description").unwrap_or_default(),
                first_text(description, "HealthCheckPort").unwrap_or_default(),
            )
        })
        .collect()
}

/// The health of `arn`'s one registration, once it reports `wanted` — and every state it
/// reported on the way there, so a row can assert what it must never have reported.
///
/// Waits for the CONDITION, looking again until it holds or [`DEADLINE`] has passed.
async fn health_reaching(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
    wanted: &str,
) -> (Vec<(String, String, String, String)>, Vec<String>) {
    let deadline = Instant::now() + DEADLINE;
    let mut seen: Vec<String> = Vec::new();
    loop {
        let reported = health(router, case, arn).await;
        for (state, _, _, _) in &reported {
            if seen.last().map(String::as_str) != Some(state.as_str()) {
                seen.push(state.clone());
            }
        }
        let settled = !reported.is_empty() && reported.iter().all(|(state, ..)| state == wanted);
        if settled || Instant::now() >= deadline {
            assert!(
                settled,
                "case {case:?}: expected the registration to reach {wanted}, got {reported:?}"
            );
            return (reported, seen);
        }
        ::tokio::time::sleep(POLL).await;
    }
}

/// Assert the one description `arn` reports carries `state`, one of `reasons` (and a
/// description with it, or neither when the state is reported without a reason), and `port` as
/// the port the check connects to.
fn assert_reported(
    row: &Row,
    phase: &str,
    reported: &[(String, String, String, String)],
    state: &str,
    reasons: &[&str],
    port: &str,
) {
    assert_eq!(
        reported.len(),
        1,
        "case {:?} {phase}: expected one description per registration, got {reported:?}",
        row.case
    );
    for (reported_state, reason, description, reported_port) in reported {
        assert_eq!(
            reported_state, state,
            "case {:?} {phase}: expected {state}, got {reported_state}/{reason}/{description:?}",
            row.case
        );
        if reasons.is_empty() {
            // "If the target state is healthy, a reason code is not provided", and neither is
            // a description.
            assert!(
                reason.is_empty() && description.is_empty(),
                "case {:?} {phase}: expected no reason code and no description, got \
                 {reason:?}/{description:?}",
                row.case
            );
        } else {
            assert!(
                reasons.contains(&reason.as_str()),
                "case {:?} {phase}: expected one of {reasons:?}, got {reason:?}",
                row.case
            );
            assert!(
                !description.is_empty(),
                "case {:?} {phase}: a state reported with a reason carries a description, got \
                 {reported_state}/{reason}",
                row.case
            );
        }
        assert_eq!(
            reported_port, port,
            "case {:?} {phase}: expected the health check on port {port}, got {reported_port:?}",
            row.case
        );
    }
}

#[tokio::test]
async fn re_pointing_the_health_check_port_moves_the_verdict_it_decides() {
    let (router, engine) = emulator();
    let load_balancer = create_load_balancer(&router, "repoint-alb").await;

    let mut groups: Vec<String> = Vec::new();
    for (index, row) in ROWS.iter().enumerate() {
        let group = target_group(&router, row).await;
        // A listener forwarding to the group is what makes it one the load balancer checks.
        create_listener(
            &router,
            &load_balancer,
            &group,
            TRAFFIC_PORT + i32::try_from(index).expect("the row count fits an i32"),
        )
        .await;
        register_workload(&engine, row, &group, index);
        groups.push(group);
    }

    // What the CREATED configuration decides, which is where each re-point starts from.
    for (group, row) in groups.iter().zip(&ROWS) {
        let (reported, _) = health_reaching(&router, row.case, group, row.state).await;
        assert_reported(
            row,
            "as created",
            &reported,
            row.state,
            row.reasons,
            row.reported_port,
        );
    }

    for (group, row) in groups.iter().zip(&ROWS) {
        repoint(&router, row, group).await;
    }

    // And what the RE-POINTED one decides: the verdict follows the port the group carries now.
    for (group, row) in groups.iter().zip(&ROWS) {
        let (reported, seen) =
            health_reaching(&router, row.case, group, row.repointed_state).await;
        assert_reported(
            row,
            "once re-pointed",
            &reported,
            row.repointed_state,
            row.repointed_reasons,
            row.repointed_port,
        );
        if row.state == row.repointed_state {
            // A re-point between two ports the workload serves moves no verdict: the
            // registration is never reported anything else on the way.
            assert!(
                seen.iter().all(|state| state == row.repointed_state),
                "case {:?}: a check moved between two served ports must not move the verdict, \
                 got the states {seen:?}",
                row.case
            );
        }
    }
}
