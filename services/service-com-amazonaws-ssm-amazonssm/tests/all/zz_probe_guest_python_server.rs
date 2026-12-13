// SPDX-License-Identifier: CC0-1.0

//! What the serving layer under a managed node's Python programs leaves ALONE: a program that
//! does not serve, and one that builds a server and never accepts on it.
//!
//! The layer that lets a program of a guest SERVE ([`super::served_program_in_the_guest`], which
//! asserts what such a server answers) sits under every program the node's interpreter runs. So
//! the rule it must not break is this one:
//!
//! RULE under test: a program that does not hand its socket to an accept loop leaves the machine
//! listening on nothing — the port a program only BOUND is a port nothing of the machine answers
//! on — and such a program runs to its end and reports what it wrote and the status it ended on,
//! exactly as it did before anything could serve.
//!
//! Both rows go through the front door: `AmazonSSM.SendCommand` and
//! `AmazonSSM.GetCommandInvocation` over `awsJson1_1`, on the managed node a launched instance
//! became.

use super::ec2_instance_managed_nodes::{
    launched_long_enough_ago, Emulator, Grant, AL2023_NAME_PATTERN, REGION, SSM_CORE_POLICY_ARN,
};
use super::run_command_in_the_guest::{finish_due, finished, send};

/// The port the program below BINDS and never accepts on.
const BOUND_PORT: i32 = 8081;

/// The program that builds a server and never serves with it: it binds the port, reports that it
/// did, and ends — the shape a deployment script's own check has.
const BUILT_NOT_SERVED: &str = r#"from http.server import BaseHTTPRequestHandler, HTTPServer
import sys


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.end_headers()


held = HTTPServer(("0.0.0.0", int(sys.argv[1])), Handler)
print("BUILT=" + str(held.server_address[1]))
"#;

/// RULE: a program that never accepts leaves the machine listening on nothing, and still reports
/// what it computed.
#[tokio::test]
async fn a_program_that_does_not_accept_leaves_the_machine_listening_on_nothing() {
    let emulator = Emulator::new();
    let case = "a program that builds a server and never serves with it";
    let image = emulator.image(case, AL2023_NAME_PATTERN).await;
    let profile = emulator
        .profile(case, "built-not-served-role", &Grant::Attached(SSM_CORE_POLICY_ARN))
        .await;
    let instance = emulator.launch(case, &image, Some(&profile)).await;
    emulator.launched_ago(&instance, launched_long_enough_ago());
    let reported = emulator.nodes(case, REGION).await;
    assert!(
        reported.contains_key(&instance),
        "case {case:?}: the launched instance must become a managed node first, got {:?}",
        reported.keys().collect::<Vec<_>>()
    );

    let mut script = vec!["cat > /opt/built.py <<'PROGRAM'".to_string()];
    script.extend(BUILT_NOT_SERVED.lines().map(str::to_string));
    script.push("PROGRAM".to_string());
    script.push(format!("python3 /opt/built.py {BOUND_PORT}"));
    script.push(format!(
        "echo QUIET=$(curl -s -o /dev/null -w '%{{http_code}}' \
         http://127.0.0.1:{BOUND_PORT}/health)"
    ));
    let lines: Vec<&str> = script.iter().map(String::as_str).collect();
    let command_id = send(&emulator, case, &instance, &lines).await;
    finish_due(&emulator, &command_id);
    let answered = finished(&emulator, case, &command_id, &instance).await;
    assert_eq!(
        answered["Status"].as_str(),
        Some("Success"),
        "case {case:?}: the script must run to success, got {answered}"
    );
    let written = answered["StandardOutputContent"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    // (what the row is about, the line the script reported) — the program ran to its end and
    // reported the port it had bound, and nothing of the machine answers on that port.
    for (about, expected) in [
        (
            "the program's own output",
            format!("BUILT={BOUND_PORT}"),
        ),
        ("a port only bound, never served", "QUIET=000".to_string()),
    ] {
        assert!(
            written.contains(&expected),
            "case {about:?}: expected {expected:?} in what the script wrote, got {written:?} \
             (errors: {})",
            answered["StandardErrorContent"].as_str().unwrap_or_default()
        );
    }
}
