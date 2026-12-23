// SPDX-License-Identifier: CC0-1.0

//! The two refusals `AttachInstances` states about WHAT an instance a request named already is:
//! an instance in a state an attach cannot be made from, and one that is already an instance of
//! an Auto Scaling group.
//!
//! The rules under test, each one sentence of fixed text whose variable parts come from the
//! request and from what this service and Amazon EC2 hold:
//!
//! * an instance that is not `running` is refused with Amazon EC2's OWN `(Code, Name)` state
//!   tuple for that instance beside its id, so the refusal carries the state the service that
//!   owns the instance reports it in — whatever state that is, not only the one a stop leaves
//!   behind;
//! * an instance an Auto Scaling group already holds is refused naming that instance and the
//!   group holding it, which may be the group the request itself named.
//!
//! The first table's rows differ along the STATE Amazon EC2 holds the instance in, and each
//! expects the code and the name read from Amazon EC2's own report of that very instance rather
//! than written out here — so the tuple is asserted against the owning service's answer. The
//! second table's rows differ along WHICH group holds the instance: another group of the
//! account, and the group the request named. Both tables carry a row the service must ACCEPT,
//! so neither can pass by refusing everything, and both close by reading the groups back:
//! nothing a refusal named was attached.
//!
//! Every row is driven over the wire — awsQuery for Auto Scaling, ec2Query for Amazon EC2 —
//! against the services on ONE engine. Nothing here waits for a span: every wait looks AGAIN
//! until the condition the clock owes holds, or a generous deadline turns it into a failure.

use std::time::{Duration, Instant};

use smithy_server_runtime::MultiServiceRouter;

use crate::support::{
    borrowed, create_launch_template, ec2_query, emulator, p, query, seed_subnets, tag_value,
    tag_values, xml_unescape, SeededSubnet,
};

/// How long a case here waits for a condition the clock owes before calling it a failure.
///
/// A BACKSTOP, not a wait: every helper below looks again until the condition holds, so this
/// only turns a state that never arrives into a failure instead of a hang.
const DEADLINE: Duration = Duration::from_secs(60);

/// How long one look waits before looking again.
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// The AMI a standalone instance of this suite is launched from: one of the public images the
/// account can already see.
const IMAGE_ID: &str = "ami-00000000000000001";

/// The launch template every group of this suite launches from.
const TEMPLATE: &str = "lt-attach-state-wording";

/// The wire code every refusal here carries.
const VALIDATION_ERROR: &str = "ValidationError";

/// The `LifecycleState` of an instance that is in service.
const IN_SERVICE: &str = "InService";

/// The wire code and the unescaped message of one refusal.
fn refusal(body: &str) -> (String, String) {
    (
        tag_value(body, "Code"),
        xml_unescape(&tag_value(body, "Message")),
    )
}

/// Create one Auto Scaling group over the wire, placed in `subnet`, and assert the create
/// succeeded.
async fn create_group(
    router: &MultiServiceRouter,
    name: &str,
    max_size: i32,
    desired_capacity: i32,
    subnet: &SeededSubnet,
) {
    let params = vec![
        p("AutoScalingGroupName", name),
        p("LaunchTemplate.LaunchTemplateName", TEMPLATE),
        p("MinSize", "0"),
        p("MaxSize", max_size.to_string()),
        p("DesiredCapacity", desired_capacity.to_string()),
        p("VPCZoneIdentifier", subnet.id.clone()),
    ];
    let (status, body) = query(router, "CreateAutoScalingGroup", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "creating {name:?}: expected HTTP 200, got {status} with {body:?}"
    );
}

/// What Amazon EC2 reports for one instance: the `(state code, state name)` tuple of its own
/// `instanceState`, read from a `DescribeInstances` that named exactly that instance.
async fn ec2_state(router: &MultiServiceRouter, instance_id: &str) -> (String, String) {
    let (status, body) =
        ec2_query(router, "DescribeInstances", &[p("InstanceId.1", instance_id)]).await;
    assert_eq!(
        status, 200,
        "DescribeInstances for {instance_id} expected HTTP 200, got {status} with {body:?}"
    );
    let state = tag_value(&body, "instanceState");
    (tag_value(&state, "code"), tag_value(&state, "name"))
}

/// Look again until Amazon EC2 reports `instance_id` in the state `expected` names.
async fn wait_for_ec2_state(router: &MultiServiceRouter, instance_id: &str, expected: &str) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (_, name) = ec2_state(router, instance_id).await;
        if name == expected {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "expected Amazon EC2 to report {instance_id} {expected}, got {name:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Launch one standalone Amazon EC2 instance into `subnet_id` over Amazon EC2's own wire and
/// answer its id, once Amazon EC2 reports it `running`.
async fn run_instance(router: &MultiServiceRouter, subnet_id: &str) -> String {
    let (status, body) = ec2_query(
        router,
        "RunInstances",
        &[
            p("ImageId", IMAGE_ID),
            p("MinCount", "1"),
            p("MaxCount", "1"),
            p("SubnetId", subnet_id),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "RunInstances expected HTTP 200, got {status} with {body:?}"
    );
    let instance_id = tag_value(&body, "instanceId");
    assert!(
        !instance_id.is_empty(),
        "RunInstances must report its instance, got {body}"
    );
    wait_for_ec2_state(router, &instance_id, "running").await;
    instance_id
}

/// Attach the instances `ids` names to `name` over the wire.
async fn attach(router: &MultiServiceRouter, name: &str, ids: &[String]) -> (u16, String) {
    let mut params = vec![p("AutoScalingGroupName", name)];
    for (index, id) in ids.iter().enumerate() {
        params.push(p(&format!("InstanceIds.member.{}", index + 1), id.clone()));
    }
    query(router, "AttachInstances", &borrowed(&params)).await
}

/// The instance ids one group reports, sorted.
async fn group_instance_ids(router: &MultiServiceRouter, name: &str) -> Vec<String> {
    let (status, body) = query(
        router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "DescribeAutoScalingGroups for {name} expected HTTP 200, got {status} with {body:?}"
    );
    let mut ids = tag_values(&body, "InstanceId");
    ids.sort();
    ids
}

/// Look again until the group reports exactly `wanted` instances, every one of them in service,
/// and answer their ids.
async fn settled_instances(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    wanted: usize,
) -> Vec<String> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (status, body) = query(
            router,
            "DescribeAutoScalingGroups",
            &[("AutoScalingGroupNames.member.1", name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeAutoScalingGroups for {name} expected HTTP 200, got {status}"
        );
        let ids = tag_values(&body, "InstanceId");
        let states = tag_values(&body, "LifecycleState");
        if ids.len() == wanted && states.iter().all(|state| state == IN_SERVICE) {
            return ids;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: group {name} never reported {wanted} instance(s) in service; last \
             read {ids:?} in {states:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// How an instance of a row is brought out of the `running` state.
#[derive(Debug, Clone, Copy)]
enum Move {
    /// `StopInstances`, which settles the instance in `stopped`.
    Stop,
    /// `TerminateInstances`, which settles it in `terminated`.
    Terminate,
}

impl Move {
    /// The Amazon EC2 action that makes this move.
    fn action(self) -> &'static str {
        match self {
            Self::Stop => "StopInstances",
            Self::Terminate => "TerminateInstances",
        }
    }

    /// The `InstanceStateName` Amazon EC2 settles the instance in after it.
    fn settles_in(self) -> &'static str {
        match self {
            Self::Stop => "stopped",
            Self::Terminate => "terminated",
        }
    }
}

/// An attach of an instance that is NOT running is refused naming Amazon EC2's own state tuple
/// for it, whatever state the instance is in — and nothing is attached.
#[tokio::test]
async fn attaching_an_instance_that_is_not_running_states_its_ec2_state_tuple() {
    // (case, how the instance is taken out of `running`)
    let rows = [
        ("an instance a stop settled", Move::Stop),
        ("an instance a termination settled", Move::Terminate),
    ];

    let (router, engine) = emulator();
    let subnet = seed_subnets(&engine, 1)
        .first()
        .expect("one seeded subnet")
        .clone();
    create_launch_template(&router, TEMPLATE).await;
    let name = "asg-attach-state";
    create_group(&router, name, 4, 0, &subnet).await;

    // The row the service must ACCEPT: an instance Amazon EC2 reports `running` attaches, so no
    // row below can pass by refusing everything.
    let running = run_instance(&router, &subnet.id).await;
    let (status, body) = attach(&router, name, std::slice::from_ref(&running)).await;
    assert_eq!(
        status, 200,
        "an attach of a running instance must be served, got {status} with {body:?}"
    );
    let held = settled_instances(&router, "the accepted attach settles", name, 1).await;
    assert_eq!(
        held,
        vec![running.clone()],
        "the accepted attach leaves the group holding the instance it took"
    );

    for (case, taken) in rows {
        let instance_id = run_instance(&router, &subnet.id).await;
        let (status, body) = ec2_query(
            &router,
            taken.action(),
            &[p("InstanceId.1", instance_id.clone())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: {} expected HTTP 200, got {status} with {body:?}",
            taken.action()
        );
        wait_for_ec2_state(&router, &instance_id, taken.settles_in()).await;

        // The tuple the refusal must carry is read from Amazon EC2's own report of this very
        // instance, never written out here.
        let (code, state_name) = ec2_state(&router, &instance_id).await;
        assert_eq!(
            state_name,
            taken.settles_in(),
            "case {case:?}: Amazon EC2 must report the instance {}, got {state_name:?}",
            taken.settles_in()
        );
        let expected = format!(
            "Instance {instance_id} [{{Code: {code},Name: {state_name}}}] is not in correct \
             state. Instance(s) must be in 'running' state."
        );

        let (status, body) = attach(&router, name, std::slice::from_ref(&instance_id)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {body:?}"
        );
        assert_eq!(
            refusal(&body),
            (VALIDATION_ERROR.to_string(), expected.clone()),
            "case {case:?}: expected the refusal {expected:?}, got {body}"
        );
        assert_eq!(
            group_instance_ids(&router, name).await,
            vec![running.clone()],
            "case {case:?}: a refused attach leaves the group exactly as it was"
        );
    }
}

/// An attach of an instance an Auto Scaling group already holds is refused naming that instance
/// and the group holding it — whether that is another group of the account or the group the
/// request itself named.
#[tokio::test]
async fn attaching_an_instance_a_group_already_holds_names_that_group() {
    let (router, engine) = emulator();
    let subnet = seed_subnets(&engine, 1)
        .first()
        .expect("one seeded subnet")
        .clone();
    create_launch_template(&router, TEMPLATE).await;

    // One group that launched a member of its own, and one with room to attach.
    let owner = "asg-attach-owner";
    let other = "asg-attach-other";
    create_group(&router, owner, 2, 1, &subnet).await;
    create_group(&router, other, 2, 0, &subnet).await;
    let owned = settled_instances(&router, "the owning group settles", owner, 1).await;
    let owned = owned.first().expect("the owning group launched one member").clone();

    // The row the service must ACCEPT: a free instance attaches to the second group, which then
    // holds a member of its own for the second row to name.
    let free = run_instance(&router, &subnet.id).await;
    let (status, body) = attach(&router, other, std::slice::from_ref(&free)).await;
    assert_eq!(
        status, 200,
        "an attach of a free instance must be served, got {status} with {body:?}"
    );
    settled_instances(&router, "the accepted attach settles", other, 1).await;

    // (case, the group the request names, the instance it names, the group that holds it)
    let rows = [
        (
            "an instance another group of the account holds",
            other,
            owned.clone(),
            owner,
        ),
        (
            "an instance the group the request named already holds",
            other,
            free.clone(),
            other,
        ),
    ];

    for (case, group, instance_id, holder) in rows {
        let expected =
            format!("[The Instance: {instance_id} is already part of AutoScalingGroup:{holder}]");
        let (status, body) = attach(&router, group, std::slice::from_ref(&instance_id)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {body:?}"
        );
        assert_eq!(
            refusal(&body),
            (VALIDATION_ERROR.to_string(), expected.clone()),
            "case {case:?}: expected the refusal {expected:?}, got {body}"
        );
        assert_eq!(
            group_instance_ids(&router, other).await,
            vec![free.clone()],
            "case {case:?}: a refused attach leaves {other} exactly as it was"
        );
        assert_eq!(
            group_instance_ids(&router, owner).await,
            vec![owned.clone()],
            "case {case:?}: a refused attach leaves {owner} exactly as it was"
        );
    }
}
