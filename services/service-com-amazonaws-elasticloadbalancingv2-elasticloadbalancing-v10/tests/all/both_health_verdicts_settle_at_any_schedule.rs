// SPDX-License-Identifier: CC0-1.0

//! That BOTH sides of a health-check differential reach a TERMINAL verdict, whatever
//! health-check schedule the target group carries — the negative one included.
//!
//! The RULE asserted here: **the health a load balancer reports for a registration is the
//! finding of the run of checks its target group's thresholds ask for
//! (`UnhealthyThresholdCount`, "the number of consecutive health check failures required
//! before considering a target unhealthy", and the successes `HealthyThresholdCount` asks for),
//! so every registration leaves the transient `initial` for a terminal verdict — `healthy` for
//! one whose workload answers on the port the check connects to, `unhealthy` with a reason and
//! its description for one whose workload answers on no such port — within the window a client
//! polling `DescribeTargetHealth` waits, at every cadence and threshold a target group may
//! carry; and that verdict STAYS, surviving the further checks the clock keeps owing the
//! registration.**
//!
//! Why it matters: a deployment gate, a blue/green cutover and a port-mismatch diagnosis all
//! read this one signal, and each of them needs BOTH answers — a verdict that never arrives on
//! the failing side is indistinguishable from a target that is merely slow to start, so a
//! client polling for it waits forever and no gate built on it can fire.
//!
//! The rows differ along what the rule generalises over: the cadence the group was created with
//! and the thresholds its verdict's run is counted to — the shortest cadence the member admits
//! ("the range is 5-300") at the fewest consecutive checks either threshold admits ("the range
//! is 2-10") and at the most either admits, which is the longest run of checks a verdict can
//! take, and a group created with neither member, whose checks come at the span this emulator
//! owes a transition of its own in. Each row is stood up twice — once checked on the
//! port its workload serves and once on a port it does not — so what a row varies against the
//! verdict is the schedule alone. The configuration a recording happens to show, a container
//! port of 80 health-checked on 8888, is one arm of one row. The SPACING a group of any cadence
//! stores, each published bound of the member among them, is tabled by
//! `health_check_schedule_window.rs` beside this one, which reads it rather than
//! waiting the minutes a run of checks at the longest cadence takes.
//!
//! WITHOUT any assertion on elapsed time: every wait polls its CONDITION — the state the
//! registration reaches, and then the checks the store reports as counted since — so machine
//! load decides when a leg finishes and never whether it passes.
//!
//! The registrations are made through the state seam another emulated service's scheduler
//! registers a workload through (`TargetGroupRecord::register_for`, what Amazon ECS calls for
//! the tasks its `loadBalancers` bind), because no operation of this service registers a
//! workload; everything asserted is read back over the wire through `DescribeTargetHealth`.
//! WHICH ports make a check answerable is tabled by `scheduled_target_health_check_port.rs`,
//! and the window the passing verdict lands in by `health_check_schedule_window.rs`; this suite
//! is about both verdicts being REACHED and holding, at every schedule.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state as elb;
use smithy_server_runtime::MultiServiceRouter;

use crate::listener_rules::{create_listener, create_load_balancer};
use crate::provisioning_loop::{
    account, action, call, emulator, first_text, health_block, members, p, REGION,
};

/// How long a leg waits for the condition it polls for, and how often it looks. Generous on
/// purpose — many times the longest run of checks a row below can take — because the deadline
/// is only here so a failure is a failure rather than a hang.
const DEADLINE: Duration = Duration::from_secs(120);
const POLL: Duration = Duration::from_millis(50);

/// The `TargetHealthStateEnum` values a verdict can be, and the transient state a registration
/// is reported in while the run of checks deciding it is being made
/// (`smithy_query(query="shape",shape="TargetHealthStateEnum")`).
const HEALTHY: &str = "healthy";
const UNHEALTHY: &str = "unhealthy";
const INITIAL: &str = "initial";

/// The `TargetHealthReasonEnum` values AWS reports a check that NOTHING answered under:
/// "`Target.Timeout` - The health check requests timed out" and "`Target.FailedHealthChecks` -
/// The load balancer received an error while establishing a connection to the target or the
/// target response was malformed" (`smithy_query(query="doc",shape="TargetHealth",member="Reason")`).
const UNANSWERED_REASONS: [&str; 2] = ["Target.Timeout", "Target.FailedHealthChecks"];

/// The network the target groups are created in. Only this service is mounted, so the account
/// holds no EC2 records for it and the only thing a check of these registrations can observe is
/// the port: the workload itself runs in this emulator.
const VPC: &str = "vpc-0abcdef0123456789";

/// The port every group takes its registration's traffic on, which is the port the workload
/// behind it listens on — the `containerPort` form of a workload reached at its own interface.
const TRAFFIC_PORT: i32 = 80;

/// A port no workload below listens on, which is what a health check pointed at it finds: the
/// port a recording happens to carry beside a container port of 80.
const UNSERVED_PORT: &str = "8888";

/// How many further checks a settled verdict must survive: more than the fewest either
/// threshold asks for, so a verdict that only held for the one check that reached it would not
/// pass.
const CHECKS_AFTER_THE_VERDICT: u32 = 3;

/// One row: the schedule its two target groups are created with.
struct Row {
    case: &'static str,
    /// What this row's resource names are suffixed with.
    slug: &'static str,
    /// `HealthCheckIntervalSeconds` as the create spells it, and `None` for a create that
    /// leaves it at its documented default.
    interval: Option<&'static str>,
    /// `(HealthyThresholdCount, UnhealthyThresholdCount)` as the create spells them, and `None`
    /// for a create that leaves both at their documented defaults.
    thresholds: Option<(&'static str, &'static str)>,
}

/// The rows: the ends of what the THRESHOLD members admit at the shortest cadence the cadence
/// member admits, and the schedule a create that names none of them leaves behind — whose checks
/// come at the span this emulator owes a transition of its own in, so every row's run of checks
/// is one the clock owes inside the deadline a leg polls under.
const ROWS: [Row; 3] = [
    Row {
        case: "the shortest cadence and the fewest consecutive checks either threshold admits",
        slug: "short",
        interval: Some("5"),
        thresholds: Some(("2", "2")),
    },
    Row {
        case: "a create naming neither member, so both stand at their documented defaults",
        slug: "default",
        interval: None,
        thresholds: None,
    },
    Row {
        case: "the shortest cadence at the most consecutive checks either threshold admits",
        slug: "long",
        interval: Some("5"),
        thresholds: Some(("10", "10")),
    },
];

/// One arm of a row: how its health check is pointed, and the verdict that implies.
struct Arm {
    /// What the arm is called in a failure message, and what its names are suffixed with.
    name: &'static str,
    /// `HealthCheckPort` as the create spells it, and `None` for a create that leaves the check
    /// on the port the traffic goes to.
    health_check_port: Option<&'static str>,
    /// The `TargetHealth$State` the registration must settle on.
    verdict: &'static str,
    /// The `HealthCheckPort` the description must report: the port the check connects to.
    reported_port: &'static str,
}

/// The two arms every row is stood up as: the control, whose check goes to the port its workload
/// listens on, and the mismatch, whose check goes to a port nothing listens on.
const ARMS: [Arm; 2] = [
    Arm {
        name: "control",
        health_check_port: None,
        verdict: HEALTHY,
        reported_port: "80",
    },
    Arm {
        name: "mismatch",
        health_check_port: Some(UNSERVED_PORT),
        verdict: UNHEALTHY,
        reported_port: UNSERVED_PORT,
    },
];

/// One registration as `DescribeTargetHealth` reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Reported {
    state: String,
    reason: String,
    description: String,
    health_check_port: String,
}

/// Everything one arm of one row needs standing up, so every arm's checks run on the one clock
/// instead of one arm waiting out the next arm's setup.
struct Deployed<'a> {
    arm: &'a Arm,
    /// What a failure message calls this arm: the row's case and the arm's name.
    case: String,
    target_group: String,
}

/// Create the `ip` target group one arm of one row describes and answer its ARN.
async fn target_group(router: &MultiServiceRouter, case: &str, row: &Row, arm: &Arm) -> String {
    let mut form = action("CreateTargetGroup");
    form.push(p("Name", &format!("settle-{}-{}", row.slug, arm.name)));
    form.push(p("Protocol", "HTTP"));
    form.push(p("Port", &TRAFFIC_PORT.to_string()));
    form.push(p("TargetType", "ip"));
    form.push(p("VpcId", VPC));
    if let Some(interval) = row.interval {
        form.push(p("HealthCheckIntervalSeconds", interval));
    }
    if let Some((healthy, unhealthy)) = row.thresholds {
        form.push(p("HealthyThresholdCount", healthy));
        form.push(p("UnhealthyThresholdCount", unhealthy));
    }
    if let Some(port) = arm.health_check_port {
        form.push(p("HealthCheckPort", port));
    }
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from CreateTargetGroup, got {} body {}",
        reply.status, reply.body
    );
    reply
        .text("TargetGroupArn")
        .unwrap_or_else(|| panic!("case {case:?}: no TargetGroupArn in {}", reply.body))
}

/// Register the workload of `index` as the target of `arn`, declaring [`TRAFFIC_PORT`] as the
/// one port it listens on — the seam another emulated service's scheduler registers a workload's
/// target through.
fn register_workload(engine: &Arc<engine::InMemoryEngine>, case: &str, arn: &str, index: usize) {
    let state = elb::service_state(&**engine).expect("the shared engine holds the ELBv2 store");
    let mut store = state.lock();
    let group = store
        .target_groups
        .get_mut(arn)
        .unwrap_or_else(|| panic!("case {case:?}: the store holds the target group"));
    let added = group.register_for(
        &elb::SchedulerRegistration {
            id: format!("10.90.1.{}", 10 + index),
            port: Some(TRAFFIC_PORT),
            availability_zone: None,
            workload: format!(
                "arn:aws:ecs:{REGION}:{}:task/verdict-settles/{index:016x}",
                account()
            ),
            serves_ports: Some(std::iter::once(TRAFFIC_PORT..=TRAFFIC_PORT).collect()),
            // This suite's rule is about the VERDICT being reached, so it declares no security
            // groups: the account's EC2 inventory holds none for this VPC either, so nothing can
            // be observed about whether a check of these registrations arrives.
            guarded_by: Vec::new().into(),
        },
        SystemTime::now(),
    );
    assert!(
        added,
        "case {case:?}: the scheduler's registration must be added"
    );
}

/// Every registration the target group `arn` holds, as a client reads it.
async fn health(router: &MultiServiceRouter, case: &str, arn: &str) -> Vec<Reported> {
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
            Reported {
                state: first_text(&health, "State").unwrap_or_default(),
                reason: first_text(&health, "Reason").unwrap_or_default(),
                description: first_text(&health, "Description").unwrap_or_default(),
                health_check_port: first_text(description, "HealthCheckPort").unwrap_or_default(),
            }
        })
        .collect()
}

/// Look at `arn` until its one registration reports `wanted`, and answer that registration beside
/// every state reported on the way there — so a leg can assert what was never reported.
async fn health_reaching(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
    wanted: &str,
) -> (Reported, Vec<String>) {
    let deadline = Instant::now() + DEADLINE;
    let mut seen: Vec<String> = Vec::new();
    loop {
        let found = health(router, case, arn).await;
        for report in &found {
            if seen.last() != Some(&report.state) {
                seen.push(report.state.clone());
            }
        }
        let settled = found
            .iter()
            .find(|report| report.state == wanted)
            .cloned()
            .filter(|_| found.len() == 1);
        if let Some(settled) = settled {
            return (settled, seen);
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the one registration to settle on {wanted}, got {found:?} \
             (states seen: {seen:?})"
        );
        ::tokio::time::sleep(POLL).await;
    }
}

/// `(the instant the next counted check of the one registration of `arn` is due, the spacing this
/// group's checks come at)`, read out of the store the handlers write.
fn checks(engine: &Arc<engine::InMemoryEngine>, case: &str, arn: &str) -> (SystemTime, Duration) {
    let state = elb::service_state(&**engine).expect("the shared engine holds the ELBv2 store");
    let store = state.lock();
    let group = store
        .target_groups
        .get(arn)
        .unwrap_or_else(|| panic!("case {case:?}: the store holds the target group"));
    let target = group
        .targets
        .values()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: the group holds the registration"));
    (target.checks_due_at, elb::health_check_interval(group))
}

/// Keep reading every arm until the store reports [`CHECKS_AFTER_THE_VERDICT`] further checks
/// counted past the verdict each settled on, asserting at every read that the verdict is still
/// the one it settled on: a terminal verdict is one the checks that keep coming do not take back.
///
/// Every arm is waited for in the ONE pass, because the checks of all of them are owed by the one
/// clock at the same time: waiting them out one after another would add up the runs instead of
/// overlapping them.
async fn the_verdicts_survive_further_checks(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    settled: &[(&str, &str, Reported)],
) {
    // The instant each arm's schedule has to have reached, taken before anything is waited for.
    let mut marks: Vec<(&str, &str, &Reported, SystemTime)> = Vec::new();
    for (case, arn, report) in settled {
        let (due_at, spacing) = checks(engine, case, arn);
        let past = due_at
            .checked_add(spacing * CHECKS_AFTER_THE_VERDICT)
            .expect("the clock represents the end of a run of checks");
        marks.push((case, arn, report, past));
    }
    let deadline = Instant::now() + DEADLINE;
    loop {
        let mut remaining: Vec<(&str, &str, &Reported, SystemTime)> = Vec::new();
        for (case, arn, report, past) in marks {
            let found = health(router, case, arn).await;
            assert_eq!(
                found.as_slice(),
                std::slice::from_ref(report),
                "case {case:?}: the verdict must survive the checks that keep coming, got \
                 {found:?}"
            );
            let (now_due_at, _) = checks(engine, case, arn);
            if now_due_at < past {
                remaining.push((case, arn, report, past));
            }
        }
        if remaining.is_empty() {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {:?}: expected {CHECKS_AFTER_THE_VERDICT} further checks to be counted past the \
             verdict, got the next one due at {:?} rather than {:?}",
            remaining[0].0,
            checks(engine, remaining[0].0, remaining[0].1).0,
            remaining[0].3
        );
        marks = remaining;
        ::tokio::time::sleep(POLL).await;
    }
}

/// RULE: every registration settles on the verdict its own checks decide — `healthy` where its
/// workload answers on the checked port and `unhealthy` where nothing does — whatever cadence and
/// thresholds its target group carries, and that verdict holds.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn both_the_served_and_the_unserved_port_settle_on_a_verdict_at_every_schedule() {
    let (router, engine) = emulator();
    let load_balancer = create_load_balancer(&router, "settle-verdicts-alb").await;

    // Every arm stood up and registered before anything is waited for, so their checks run on the
    // one clock rather than one arm waiting out the next arm's setup.
    let mut deployed: Vec<Deployed<'_>> = Vec::new();
    for row in &ROWS {
        for arm in &ARMS {
            let case = format!("{} ({})", row.case, arm.name);
            let index = deployed.len();
            let target_group = target_group(&router, &case, row, arm).await;
            // A listener forwarding to the group is what makes it one the load balancer checks.
            create_listener(
                &router,
                &load_balancer,
                &target_group,
                7000 + i32::try_from(index).expect("the arm count fits an i32"),
            )
            .await;
            register_workload(&engine, &case, &target_group, index);
            deployed.push(Deployed {
                arm,
                case,
                target_group,
            });
        }
    }

    let mut settled_arms: Vec<(&str, &str, Reported)> = Vec::new();
    for entry in &deployed {
        let case = entry.case.as_str();
        let (settled, seen) =
            health_reaching(&router, case, &entry.target_group, entry.arm.verdict).await;

        // The port the check connects to is the one the description reports.
        assert_eq!(
            settled.health_check_port, entry.arm.reported_port,
            "case {case:?}: expected the health check on port {}, got {settled:?}",
            entry.arm.reported_port
        );

        if entry.arm.verdict == HEALTHY {
            // "If the target state is healthy, a reason code is not provided", and neither is the
            // description one would be described by.
            assert_eq!(
                (settled.reason.as_str(), settled.description.as_str()),
                ("", ""),
                "case {case:?}: a healthy registration carries no reason and no description, got \
                 {settled:?}"
            );
        } else {
            assert!(
                UNANSWERED_REASONS.contains(&settled.reason.as_str()),
                "case {case:?}: expected one of {UNANSWERED_REASONS:?} for a check nothing \
                 answered, got {settled:?}"
            );
            assert!(
                !settled.description.is_empty(),
                "case {case:?}: a state reported with a reason carries its description, got \
                 {settled:?}"
            );
            // A registration nothing answers for is answered by nothing from its first check on,
            // so the only state it can have passed through on the way to the verdict is the
            // transient one.
            assert!(
                seen.iter()
                    .all(|state| state == INITIAL || state == UNHEALTHY),
                "case {case:?}: a registration whose checks fail must never be reported healthy, \
                 got the states {seen:?}"
            );
        }

        // And the verdict is TERMINAL: the checks the clock keeps owing the registration do not
        // take it back — waited out for every arm at once, below.
        settled_arms.push((case, entry.target_group.as_str(), settled));
    }

    the_verdicts_survive_further_checks(&router, &engine, &settled_arms).await;
}
