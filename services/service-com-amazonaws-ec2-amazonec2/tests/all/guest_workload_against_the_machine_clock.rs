// SPDX-License-Identifier: CC0-1.0

//! HOW LONG A PROGRAM DELIVERED TO AN INSTANCE'S GUEST STATES IT TOOK — driven through the
//! operations that own the instance (`ec2Query`, the crate's shared [`super::ec2_query`] harness)
//! and the one seam a program of a guest runs through (`run_in_instance_guest`, which is what the
//! agent inside a guest delivers a script to).
//!
//! THE RULE: a guest's program is performed in process and spends none of THIS host's clock, so
//! the time it takes in the machine is the time it STATES it took — the waits it asked for, summed
//! — and that is the figure the caller whose API reports a duration honours (Run Command reports
//! an invocation "In Progress" until the run has ended). A script that waits is therefore not a
//! script that has gone away: every command after the wait is performed, and what it wrote is
//! reported whole.
//!
//! Why it matters: a client that drives a machine through a script which waits for something — a
//! device to settle, a service to come up — reads back how long its command took, and a run that
//! stated nothing for its waits reports work that looks instant and converges nothing.
//!
//! The rows differ along what the rule generalises over: how long the script waits, in how many
//! waits, and whether it waits at all.
//!
//! Nothing here waits a fixed time or asserts on this host's own clock: a launch owes its guest's
//! boot at a stored instant, so the suite LOOKS AGAIN until the guest can run a program or
//! [`POLL_DEADLINE`] passes, and the only span asserted is the one the RUN stated.

use std::time::{Duration, Instant};

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, emulator};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The image the launch names: an id of the form EC2 issues that the account holds no image for,
/// so the launch runs under the facts of the image this crate publishes.
const AMI: &str = "ami-0123456789abcdef0";

/// The instance type the launch names.
const INSTANCE_TYPE: &str = "t3.micro";

/// How long the suite keeps asking for the guest to come up, and how often it looks. Generous on
/// purpose — many times the span a launch owes its boot — so no case depends on how fast the host
/// runs.
const POLL_DEADLINE: Duration = Duration::from_secs(120);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The status a shell answers for a program whose last command succeeded.
const SUCCEEDED: i32 = 0;

/// A `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// Launch one instance and answer its id.
async fn launch(case: &str, router: &MultiServiceRouter) -> String {
    let (status, body) = call(
        router,
        REGION,
        "RunInstances",
        &[
            p("ImageId", AMI),
            p("InstanceType", INSTANCE_TYPE),
            p("MinCount", "1"),
            p("MaxCount", "1"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: RunInstances must be served, got {status} with {body}"
    );
    element(&body, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: RunInstances reported no instance: {body}"))
}

/// Look again until the guest of `instance_id` can run a program at all.
async fn until_the_guest_is_up(engine: &engine::InMemoryEngine, case: &str, instance_id: &str) {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let up = {
            let state = ec2::state::service_state(engine).expect("the EC2 store");
            let mut store = state.lock();
            store.materialize_due_transitions();
            store.instance_guest_is_up(instance_id)
        };
        if up {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the guest of {instance_id} never came up"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// What one run of a program in a guest came to.
struct Ran {
    status: i32,
    output: Vec<String>,
    errors: Vec<String>,
    took: Duration,
}

/// Run `script` in the guest of `instance_id`.
fn in_guest(engine: &engine::InMemoryEngine, case: &str, instance_id: &str, script: &str) -> Ran {
    let state = ec2::state::service_state(engine).expect("the EC2 store");
    let mut store = state.lock();
    let run = store
        .run_in_instance_guest(instance_id, &[script.to_string()])
        .unwrap_or_else(|| panic!("case {case:?}: the guest of {instance_id} must run a program"));
    Ran {
        status: run.status,
        output: run.output,
        errors: run.errors,
        took: run.took,
    }
}

/// THE RULE, over the table of waits a delivered script can be written with.
#[tokio::test]
async fn a_delivered_script_states_the_time_its_own_waits_took() {
    let case = "a booted guest running a script that waits";
    let (router, engine) = emulator();
    let instance_id = launch(case, &router).await;
    until_the_guest_is_up(&engine, case, &instance_id).await;

    // (the case, the script, the seconds it must state it took)
    let rows: [(&str, &str, u64); 5] = [
        ("a script that waits for nothing", "echo done", 0),
        ("a script that waits a second", "sleep 1\necho done", 1),
        ("a script that waits several", "sleep 4\necho done", 4),
        (
            "a script that waits twice",
            "sleep 2\necho half\nsleep 3\necho done",
            5,
        ),
        (
            "a script whose wait is between its work",
            "echo first\nsleep 30\necho done",
            30,
        ),
    ];

    for (row, script, stated) in rows {
        let ran = in_guest(&engine, row, &instance_id, script);
        assert!(
            ran.errors.is_empty(),
            "case {row:?}: a script whose commands all run reports nothing it could not do, got \
             {:?} with {:?}",
            ran.errors,
            ran.output
        );
        assert_eq!(
            ran.took,
            Duration::from_secs(stated),
            "case {row:?}: expected the run to state the {stated} second(s) its waits asked for, \
             got {:?} with {:?}",
            ran.took,
            ran.output
        );
        // ... and the wait did not end the script: the commands written after it ran, and the
        // last of them is the one the script's own status comes from.
        assert_eq!(
            ran.output.last().map(String::as_str),
            Some("done"),
            "case {row:?}: expected every command after the wait to be performed, got {:?} with \
             {:?}",
            ran.output,
            ran.errors
        );
        assert_eq!(
            ran.status, SUCCEEDED,
            "case {row:?}: expected the script to end on its last command, got {} with {:?}",
            ran.status, ran.output
        );
    }
}
