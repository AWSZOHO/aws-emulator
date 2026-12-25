// SPDX-License-Identifier: CC0-1.0

//! That the verdict a registration's health checks reach LANDS — inside one span of this
//! emulator's own — at every cadence a target group may be created with, read over the wire.
//!
//! RULE under test: **the spacing a registration's health checks are MADE at is the span this
//! emulator owes a transition of its own in, held down to the cadence the group carries, so the
//! state `DescribeTargetHealth` reports leaves the transient `initial` for the finding of those
//! checks within that span times the threshold's run of them — whatever cadence the group
//! REPORTS.** `HealthCheckIntervalSeconds` is "the approximate amount of time, in seconds,
//! between health checks of an individual target" and `HealthyThresholdCount` "the number of
//! consecutive health checks successes required before considering an unhealthy target
//! healthy": the member states the spacing of a real service's own checking, which goes on for
//! as long as the registration does, while what a client of this emulator does with a
//! registration is POLL the state those checks reach — gating a deployment on it, watching a
//! cutover, waiting for a scheduler to count a task towards its service's healthy total. That
//! verdict is therefore a transition this emulator owes that client and comes on its own span;
//! the cadence a read of the group answers is untouched by it, which is the other half of the
//! rule and is asserted here beside the verdict.
//!
//! Why it matters: at the schedules the member admits — up to 300 seconds between two checks,
//! up to ten consecutive ones to a verdict — a real service's own run is tens of minutes long.
//! A client that polls `DescribeTargetHealth` for such a group cannot tell a verdict that is
//! merely a schedule away from a target that will never come up, and every chain built on the
//! signal (an Amazon ECS rollout waiting on it most of all) spends its whole budget in one wait.
//!
//! The rows differ along what the rule generalises over: the cadence the create carries — both
//! published bounds of the member ("the range is 5-300"), one in between that no recording of
//! this emulator cites, and a create naming none at all — beside the threshold the verdict's
//! run is counted to, including the most the member admits ("the range is 2-10"). Nothing here
//! asserts on elapsed time: each row POLLS for its verdict until it holds or a generous deadline
//! passes, so what a row asserts is that the verdict ARRIVES, never how fast this host ran.

use std::sync::Arc;
use std::time::{Duration, Instant};

use service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state as elb;
use smithy_server_runtime::MultiServiceRouter;

use crate::listener_rules::{create_listener, create_load_balancer};
use crate::provisioning_loop::{action, call, emulator, first_text, health_block, members, p};

/// How long a verdict is waited for, and how often it is looked for. Generous on purpose — many
/// times the longest run of checks a row below can take — because the deadline is only here so a
/// step that never settles FAILS the row instead of hanging it.
const DEADLINE: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(50);

/// The `TargetHealthStateEnum` value the checks of these registrations reach, and the transient
/// one they leave (`smithy_query(query="shape", shape="TargetHealthStateEnum")`).
const HEALTHY: &str = "healthy";
const INITIAL: &str = "initial";

/// The network every group below is created in, and the instance each registers. Only this
/// service is mounted, so the account holds no Amazon EC2 record contradicting the registration
/// and the checks pass — which is what makes the `healthy` each row polls for the finding of
/// checks that were really made.
const VPC: &str = "vpc-0cadence00000008";
const TARGET: &str = "i-0aaaaaaaaaaaaaae1";

/// One row: the case, the `HealthCheckIntervalSeconds` the create carries (`None` for a create
/// that names none) and the `HealthyThresholdCount` its verdict's run is counted to.
struct Row {
    case: &'static str,
    slug: &'static str,
    interval: Option<&'static str>,
    threshold: &'static str,
}

/// The rows: both published bounds of the cadence member, a cadence in between that no recording
/// cites, a create that names no cadence at all, and the longest run of checks either threshold
/// admits at the longest cadence — the schedule a real service would take fifty minutes over.
const ROWS: [Row; 5] = [
    Row {
        case: "the shortest cadence the member admits",
        slug: "low",
        interval: Some("5"),
        threshold: "2",
    },
    Row {
        case: "a cadence between the bounds",
        slug: "mid",
        interval: Some("42"),
        threshold: "2",
    },
    Row {
        case: "the longest cadence the member admits",
        slug: "high",
        interval: Some("300"),
        threshold: "2",
    },
    Row {
        case: "no cadence asked for at all",
        slug: "none",
        interval: None,
        threshold: "2",
    },
    Row {
        case: "the longest cadence at the most consecutive checks the threshold admits",
        slug: "run",
        interval: Some("300"),
        threshold: "10",
    },
];

/// Create one row's HTTP target group and answer `(its ARN, the cadence a read reports for it)`.
async fn target_group(router: &MultiServiceRouter, row: &Row) -> (String, String) {
    let mut form = action("CreateTargetGroup");
    form.push(p("Name", &format!("verdict-span-{}-tg", row.slug)));
    form.push(p("Protocol", "HTTP"));
    form.push(p("Port", "80"));
    form.push(p("TargetType", "instance"));
    form.push(p("VpcId", VPC));
    if let Some(interval) = row.interval {
        form.push(p("HealthCheckIntervalSeconds", interval));
    }
    form.push(p("HealthCheckTimeoutSeconds", "2"));
    form.push(p("HealthyThresholdCount", row.threshold));
    form.push(p("UnhealthyThresholdCount", row.threshold));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {:?}: expected 200 from CreateTargetGroup, got {} body {}",
        row.case, reply.status, reply.body
    );
    let arn = reply
        .text("TargetGroupArn")
        .unwrap_or_else(|| panic!("case {:?}: no TargetGroupArn in {}", row.case, reply.body));
    let reported = first_text(&reply.body, "HealthCheckIntervalSeconds").unwrap_or_else(|| {
        panic!(
            "case {:?}: no HealthCheckIntervalSeconds in {}",
            row.case, reply.body
        )
    });
    (arn, reported)
}

/// Put a load balancer in front of `group` — which is what starts the checks of its
/// registrations — and register [`TARGET`] with it.
async fn attach_and_register(router: &MultiServiceRouter, row: &Row, group: &str) {
    let balancer = create_load_balancer(router, &format!("verdict-span-{}-alb", row.slug)).await;
    create_listener(router, &balancer, group, 80).await;
    let mut form = action("RegisterTargets");
    form.push(p("TargetGroupArn", group));
    form.push(p("Targets.member.1.Id", TARGET));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {:?}: expected 200 from RegisterTargets, got {} body {}",
        row.case, reply.status, reply.body
    );
}

/// The `TargetHealth$State` of every registration of `group`, as a client reads it.
async fn states(router: &MultiServiceRouter, case: &str, group: &str) -> Vec<String> {
    let mut form = action("DescribeTargetHealth");
    form.push(p("TargetGroupArn", group));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from DescribeTargetHealth, got {} body {}",
        reply.status, reply.body
    );
    members(&reply.body, "TargetHealthDescriptions")
        .iter()
        .map(|description| first_text(&health_block(description), "State").unwrap_or_default())
        .collect()
}

/// RULE: a registration reaches the verdict its checks make within one span of this emulator's
/// own times the run those checks take, at every cadence a target group may carry — and the
/// cadence a read of the group reports is the one its create asked for either way.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_registration_reaches_its_verdict_inside_this_emulators_own_span() {
    let (router, engine) = emulator();

    // Every group is stood up and registered before any verdict is waited for, so their checks
    // run on the one clock rather than one row waiting out the next row's setup.
    let mut groups: Vec<(&Row, String, String)> = Vec::new();
    for row in &ROWS {
        let (group, reported) = target_group(&router, row).await;
        attach_and_register(&router, row, &group).await;
        groups.push((row, group, reported));
    }

    for (row, group, reported) in &groups {
        let case = row.case;
        // What a READ answers for the member is the value the create asked for, and the
        // documented default for a create that asked for none: the spacing below changes
        // nothing a client reads back.
        if let Some(interval) = row.interval {
            assert_eq!(
                reported, interval,
                "case {case:?}: expected the group to report the cadence its create asked for"
            );
        }
        // And the spacing its checks are MADE at is this emulator's own span, never longer than
        // the cadence the group carries — the crate's own reading of it, so nothing here
        // restates the handler's arithmetic.
        let spacing = {
            let state =
                elb::service_state(&*engine).expect("the shared engine holds the ELBv2 store");
            let store = state.lock();
            let held = store
                .target_groups
                .get(group)
                .unwrap_or_else(|| panic!("case {case:?}: the store holds the target group"));
            elb::health_check_interval(held)
        };
        assert!(
            spacing <= elb::SETTLE_AFTER,
            "case {case:?}: expected the checks no further apart than this emulator's own span \
             ({:?}), got {spacing:?}",
            elb::SETTLE_AFTER
        );

        // THE CONDITION: the verdict those checks reach is really reached, inside the deadline
        // this suite polls under rather than inside the schedule the member reports.
        let deadline = Instant::now() + DEADLINE;
        loop {
            let found = states(&router, case, group).await;
            let settled = found.iter().any(|state| state == HEALTHY);
            if settled || Instant::now() >= deadline {
                assert!(
                    settled,
                    "case {case:?}: expected the registration to leave {INITIAL} for the verdict \
                     its run of checks makes, got {found:?}"
                );
                break;
            }
            ::tokio::time::sleep(POLL).await;
        }
    }

    // Nothing above depends on the engine outliving the router; naming it keeps the store the
    // spacing was read from alive for the whole run.
    drop::<Arc<engine::InMemoryEngine>>(engine);
}
