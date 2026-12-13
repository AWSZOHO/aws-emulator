// SPDX-License-Identifier: CC0-1.0

//! The NEGATIVE control of [`super::guest_listener_probed_by_a_later_invocation`]: a probe an
//! invocation makes to a port nothing of the machine is listening on, driven with Systems
//! Manager, Amazon EC2, IAM and AWS STS on one engine
//! ([`super::ec2_instance_managed_nodes`]).
//!
//! RULE under test: an invocation whose probe reached nothing is still an invocation that RAN —
//! it reports the status its script ended on and what its program wrote — so a client reading
//! `StandardOutputContent` can tell "nothing is listening there" (the client's own non-zero
//! status and an empty read) from "the node answered nothing at all" (no output). Without that
//! difference an in-guest network probe cannot report a closed port as a result.

use serde_json::Value;

use super::ec2_instance_managed_nodes::Emulator;
use super::guest_instance_profile_identity::settled_invocation;
use super::guest_program_machine_files::{last_line, node};

/// A port nothing of the machine is listening on.
const CLOSED_PORT: u16 = 9191;

/// The status `curl` exits with when it could not connect to the address at all, read from the
/// one definition of that client's statuses this workspace holds rather than written here.
const COULD_NOT_CONNECT: i64 =
    ::service_common::instance_metadata_service::COULD_NOT_CONNECT as i64;

/// RULE: a probe to a port nothing of the machine listens on is reported as the client's own
/// failure and an empty read, by an invocation that succeeded.
#[tokio::test]
async fn a_probe_to_a_closed_port_of_the_machine_is_reported_as_one() {
    let case = "a probe to a port nothing of the machine listens on";
    let emulator = Emulator::new();
    let instance = node(&emulator, case, "guest-closed-port-probe-role").await;

    let invocation = settled_invocation(
        &emulator,
        case,
        &instance,
        &[
            format!("OUT=$(curl -s http://127.0.0.1:{CLOSED_PORT}/probe.txt)"),
            "RC=$?".to_string(),
            "export OUT RC".to_string(),
            "python3 - <<'PY'".to_string(),
            "import json, os".to_string(),
            "print(json.dumps({\"local\": os.environ.get(\"OUT\", \"\"), \
             \"rc\": int(os.environ.get(\"RC\", \"-1\"))}))"
                .to_string(),
            "PY".to_string(),
        ],
    )
    .await;
    assert_eq!(
        invocation["Status"].as_str(),
        Some("Success"),
        "case {case:?}: the invocation itself ran, so it must report success, got {invocation}"
    );
    let written = invocation["StandardOutputContent"]
        .as_str()
        .unwrap_or_default();
    let document: Value = serde_json::from_str(last_line(written)).unwrap_or_else(|error| {
        panic!("case {case:?}: the probe must print one JSON line ({error}): {written:?}")
    });
    assert_eq!(
        document["local"].as_str(),
        Some(""),
        "case {case:?}: a probe that reached nothing read nothing, got {written:?}"
    );
    assert_eq!(
        document["rc"].as_i64(),
        Some(COULD_NOT_CONNECT),
        "case {case:?}: expected the client's own could-not-connect status, got {written:?}"
    );
}
