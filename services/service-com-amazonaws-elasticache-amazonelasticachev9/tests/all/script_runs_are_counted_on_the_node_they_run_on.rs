// SPDX-License-Identifier: CC0-1.0

//! WHOSE running scripts a session is told about when it asks the node it is connected to.
//!
//! The rule under test: a session is answered out of the state of the NODE it is on. What is
//! in execution is one of those facts, so the engine's `SCRIPT KILL` answers "No scripts in
//! execution right now" (`NOTBUSY`) for a node that is running none — whatever another cache
//! this emulator serves out of the same process is running at that instant — and reports a run
//! in flight only to a session on the node that is running it. A node's script cache, its slow
//! log and its runs are the NODE's, not the process's.
//!
//! The rows span what the rule generalises over: WHERE the session that asks is — on the node
//! that is running a script, and on another cache's node — and WHEN it asks: before any run,
//! while one is in flight, and once it has ended.
//!
//! The run the rows are asserted around is one with no exit, so it stays in flight for as long
//! as the budget this emulator gives a run allows, and the suite waits for the CONDITION it
//! needs — the node reporting the run — rather than for a fixed time. Every assertion goes
//! over the wire: the `awsQuery` router for the control plane, and a RESP session on each
//! cache's own published address for the data plane.

use std::time::Instant;

use crate::cache_data_plane::{cluster_endpoint, command, open_in_vpc, Resp, Session};
use crate::harness::{Emulator, LOOK_AGAIN_AFTER, SETTLE_DEADLINE};

/// The cache whose node runs the script, and the other cache of the same account, whose node
/// runs nothing throughout.
const RUNNING: &str = "script-runs-on-the-busy-node";
/// See [`RUNNING`].
const IDLE: &str = "script-runs-on-the-idle-node";

/// A body with no exit: it stays in flight until the work budget this emulator gives a run
/// stops it, which is what keeps ONE run observable while the rows are asserted.
const NEVER_ENDS: &str = "while true do end";

/// The engine's own code for "no scripts in execution right now".
const NOTBUSY: &str = "NOTBUSY";

/// Ask the node `session` is on whether anything is running, until its answer says the run is
/// in flight (`in_flight`) or says nothing is, and answer with that reply.
///
/// Looks again until the condition holds or [`SETTLE_DEADLINE`] passes, so what the rows
/// assert does not depend on how fast the host runs.
async fn until_the_node_reports(case: &str, session: &mut Session, in_flight: bool) -> Resp {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let answered = command(case, session, &["SCRIPT", "KILL"]).await;
        if (answered.error_code() != Some(NOTBUSY)) == in_flight {
            return answered;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the node never reported {}, the last SCRIPT KILL answered \
             {answered:?}",
            match in_flight {
                true => "a script in execution",
                false => "that nothing is in execution",
            }
        );
        ::tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

#[tokio::test]
async fn a_session_is_told_about_the_scripts_running_on_the_node_it_is_on() {
    let emulator = Emulator::new();
    let (running_address, running_port) =
        cluster_endpoint(&emulator, RUNNING, &[("Engine", "redis")]).await;
    let (idle_address, idle_port) = cluster_endpoint(&emulator, IDLE, &[("Engine", "redis")]).await;

    // Before any run, each node reports what it is: idle.
    for (case, address, port) in [
        ("the node that will run a script", &running_address, &running_port),
        ("the node that runs nothing", &idle_address, &idle_port),
    ] {
        let mut session = open_in_vpc(&emulator, case, address, port).await;
        let answered = command(case, &mut session, &["SCRIPT", "KILL"]).await;
        assert_eq!(
            answered.error_code(),
            Some(NOTBUSY),
            "case {case:?}: a node running nothing must answer {NOTBUSY}, got {answered:?}"
        );
    }

    // One run, in flight on one of the two nodes, on a session of its own.
    let mut runner = open_in_vpc(&emulator, RUNNING, &running_address, &running_port).await;
    let run = ::tokio::spawn(async move {
        command(
            "the run with no exit",
            &mut runner,
            &["EVAL", NEVER_ENDS, "0"],
        )
        .await
    });

    // The node it is running on reports it to a second session of that node: this is the
    // positive control, and what makes the row below about the node and not about a run that
    // had already ended.
    let mut watching = open_in_vpc(
        &emulator,
        "the node running a script",
        &running_address,
        &running_port,
    )
    .await;
    let in_flight = until_the_node_reports("the node running a script", &mut watching, true).await;
    assert!(
        matches!(&in_flight, Resp::Error(message) if !message.starts_with(NOTBUSY)),
        "case the node running a script: a session on it must be told about the run, got \
         {in_flight:?}"
    );

    // And the OTHER cache's node, asked while that run is in flight, is the idle node it is.
    let mut asking = open_in_vpc(
        &emulator,
        "the other cache's node",
        &idle_address,
        &idle_port,
    )
    .await;
    let idle = command("the other cache's node", &mut asking, &["SCRIPT", "KILL"]).await;
    assert_eq!(
        idle.error_code(),
        Some(NOTBUSY),
        "case the other cache's node: a node running nothing must answer {NOTBUSY} while \
         another cache of this emulator runs a script, got {idle:?}"
    );

    // Once the run has ended — stopped by the budget a body with no exit reaches — the node it
    // ran on is idle again, which is what counting a run for as long as it lasts means.
    let answered = run.await.expect("the run's session must answer");
    assert!(
        matches!(&answered, Resp::Error(_)),
        "case the run with no exit: a body that does not end must be stopped rather than \
         answered, got {answered:?}"
    );
    until_the_node_reports("the node that ran the script", &mut watching, false).await;
}
