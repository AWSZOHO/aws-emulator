// SPDX-License-Identifier: CC0-1.0

//! A listener ONE invocation leaves running in a node's guest, probed by a LATER invocation of
//! the same node — the shape every client that uses a managed node as an observation point of
//! its own network has, driven with Systems Manager, Amazon EC2, IAM and AWS STS on one engine
//! ([`super::ec2_instance_managed_nodes`]).
//!
//! RULE under test: what an `aws:runShellScript` invocation leaves RUNNING on the machine is
//! the machine's, so a server one invocation started answers a probe a later invocation makes
//! to the machine's own loopback address — and `StandardOutputContent` carries what the
//! probe's own program wrote to standard output, which for the universal in-guest probe is one
//! line of JSON.
//!
//! It is the precondition every in-guest network probe of a client's own is written on: the
//! probe starts a server in one invocation, reads it back in the next, and parses the one line
//! its program printed. A node whose listener answered nothing, or whose invocation carried no
//! output, would leave such a client parsing nothing at all.

use serde_json::Value;

use super::ec2_instance_managed_nodes::Emulator;
use super::guest_instance_profile_identity::read_in_guest;
use super::guest_program_machine_files::{last_line, node};

/// The document the listener the first invocation starts serves.
const NONCE: &str = "sim2real-listener-4f21";

/// The port it serves on.
const PORT: u16 = 8080;

/// RULE: a server one invocation leaves running in the guest answers a probe a LATER invocation
/// of the same node makes to the machine's own loopback address, and the program that reports
/// what it read reports it on standard output.
#[tokio::test]
async fn a_listener_one_invocation_starts_answers_a_later_invocation() {
    let case = "a listener started by an earlier invocation";
    let emulator = Emulator::new();
    let instance = node(&emulator, case, "guest-listener-probe-role").await;

    let started = read_in_guest(
        &emulator,
        case,
        &instance,
        &[
            "set -e".to_string(),
            "mkdir -p /srv/pages".to_string(),
            format!("echo {NONCE} > /srv/pages/probe.txt"),
            format!("python3 -m http.server {PORT} --directory /srv/pages &"),
            "echo STARTED".to_string(),
        ],
    )
    .await;
    assert!(
        started.contains("STARTED"),
        "case {case:?}: the first invocation must report it started the listener, got {started:?}"
    );

    let read = read_in_guest(
        &emulator,
        case,
        &instance,
        &[
            "set -e".to_string(),
            format!("OUT=$(curl -s http://127.0.0.1:{PORT}/probe.txt)"),
            "export OUT".to_string(),
            "python3 - <<'PY'".to_string(),
            "import json, os".to_string(),
            "print(json.dumps({\"local\": os.environ.get(\"OUT\", \"\").strip()}))".to_string(),
            "PY".to_string(),
        ],
    )
    .await;
    let document: Value = serde_json::from_str(last_line(&read)).unwrap_or_else(|error| {
        panic!("case {case:?}: the probe must print one JSON line ({error}): {read:?}")
    });
    assert_eq!(
        document["local"].as_str(),
        Some(NONCE),
        "case {case:?}: expected the probe to read the document the listener serves, got {read:?}"
    );
}
