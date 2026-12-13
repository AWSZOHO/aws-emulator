// SPDX-License-Identifier: CC0-1.0

//! A WORKLOAD OF ITS OWN deployed into a managed node's guest with Run Command: a program the
//! script writes, started by the init system, that binds a port and answers requests on it
//! itself.
//!
//! RULE under test: a unit whose command runs a program that BINDS A PORT leaves that program
//! listening on it, and what the machine answers on that port is what the program's own request
//! handler produced — the status it set, the media type it declared and the bytes it wrote,
//! computed out of the machine's storage as it stands when the request arrives. A port no
//! program of the machine bound answers nothing at all.
//!
//! This is the half of a deployment no catalog of packaged servers can serve: a workload that
//! answers a status of its own (a health endpoint that reports the workload DOWN), that branches
//! on the request's path, and whose answer follows a file of the machine, is deployed exactly
//! like this. A guest that ran such a program but answered its port out of a static reading of a
//! directory would report every one of those as a document it could not find, and a load
//! balancer in front of the instance would read the wrong verdict off it
//! (`service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10`'s
//! `tests/all/instance_target_health_check_port.rs` asserts what a target-health verdict is
//! decided by).
//!
//! Every case goes through the front door: `AmazonSSM.SendCommand` and
//! `AmazonSSM.GetCommandInvocation` over `awsJson1_1`, with the instance launched over EC2's
//! `ec2Query` wire and its role and instance profile created over IAM's `awsQuery` wire. Nothing
//! is seeded: the node is the managed node the launched instance became.
//!
//! The rows span what the rule generalises over: the PATH the handler branches on (the one it
//! serves, and one it answers a `404` for), the STATUS it chooses (its success and the `503` it
//! answers once the machine says the workload is down), the DOCUMENT it writes, the PORT it
//! bound as against one nothing bound, and the FILE of the machine its answer follows — written
//! by a LATER invocation, so the same server answers the new state.

use serde_json::Value;

use super::ec2_instance_managed_nodes::{
    launched_long_enough_ago, Emulator, Grant, AL2023_NAME_PATTERN, REGION, SSM_CORE_POLICY_ARN,
};
use super::run_command_in_the_guest::{finish_due, finished, send};

/// The port the deployed program binds, which is the one its unit file hands it — not the port
/// any packaged server of the guest listens on, so what answers there is the program itself.
const SERVED_PORT: i32 = 8080;

/// A port nothing of the machine bound, which a request from inside the machine is refused on.
const UNBOUND_PORT: i32 = 9999;

/// The unit the deployment installs, and the directory its program reads its own state out of.
const UNIT: &str = "healthz";
const STATE_ROOT: &str = "/srv/healthz";

/// The path the program's handler serves, and one it has no route for.
const SERVED_PATH: &str = "/health";
const UNSERVED_PATH: &str = "/not-a-route";

/// The WORKLOAD: a program that binds the port its unit file names and answers the health path
/// itself — with the status and the document its own handler decides, out of a file of the
/// machine's storage.
///
/// Carried literally, because a deployment's program is text the script writes onto the machine.
const PROGRAM: &str = r#"import os, sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PORT = int(sys.argv[1])
ROOT = sys.argv[2]


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path != "/health":
            self.send_response(404)
            self.end_headers()
            return
        stated = "up"
        named = ROOT + "/state"
        if os.path.exists(named):
            handle = open(named)
            stated = handle.read().strip()
            handle.close()
        body = (stated + "\n").encode("utf-8")
        self.send_response(503 if stated == "down" else 200)
        self.send_header("Content-Type", "text/plain")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, template, *arguments):
        return None


ThreadingHTTPServer(("0.0.0.0", PORT), Handler).serve_forever()
"#;

/// The unit file the deployment writes: a service whose command runs that program with the port
/// it serves on and the directory it reads its state out of.
fn unit_file() -> String {
    format!(
        "[Unit]\n\
         Description=the {UNIT} endpoint\n\
         After=network.target\n\
         [Service]\n\
         ExecStart=/usr/bin/python3 /opt/{UNIT}.py {SERVED_PORT} {STATE_ROOT}\n\
         Restart=always\n\
         [Install]\n\
         WantedBy=multi-user.target\n"
    )
}

/// The whole deployment script: write the program, write its unit file, make the init system
/// read it, start the unit, and report what the machine then answers on the port the program
/// bound.
fn deploy_script() -> Vec<String> {
    let mut lines = vec![
        "set -e".to_string(),
        format!("mkdir -p {STATE_ROOT}"),
        format!("cat > /opt/{UNIT}.py <<'PROGRAM'"),
    ];
    lines.extend(PROGRAM.lines().map(str::to_string));
    lines.push("PROGRAM".to_string());
    lines.push(format!("cat > /etc/systemd/system/{UNIT}.service <<'UNIT'"));
    lines.extend(unit_file().lines().map(str::to_string));
    lines.push("UNIT".to_string());
    lines.push("systemctl daemon-reload".to_string());
    lines.push(format!("systemctl enable --now {UNIT}"));
    lines.push(format!("echo UNIT=$(systemctl is-active {UNIT})"));
    lines.push(format!(
        "echo CODE=$(curl -s -o /dev/null -w '%{{http_code}}' \
         http://127.0.0.1:{SERVED_PORT}{SERVED_PATH})"
    ));
    lines.push(format!(
        "echo BODY=$(curl -s http://127.0.0.1:{SERVED_PORT}{SERVED_PATH})"
    ));
    lines.push(format!(
        "echo TYPE=$(curl -s -o /dev/null -w '%{{content_type}}' \
         http://127.0.0.1:{SERVED_PORT}{SERVED_PATH})"
    ));
    lines.push(format!(
        "echo MISSING=$(curl -s -o /dev/null -w '%{{http_code}}' \
         http://127.0.0.1:{SERVED_PORT}{UNSERVED_PATH})"
    ));
    lines.push(format!(
        "echo QUIET=$(curl -s -o /dev/null -w '%{{http_code}}' \
         http://127.0.0.1:{UNBOUND_PORT}{SERVED_PATH})"
    ));
    lines
}

/// The script a later invocation sends: it writes the file the program's handler reads and asks
/// the same endpoint again, so what the server answers is the machine's NEW state.
fn restate_script() -> Vec<String> {
    vec![
        format!("mkdir -p {STATE_ROOT}"),
        format!("echo down > {STATE_ROOT}/state"),
        format!(
            "echo CODE=$(curl -s -o /dev/null -w '%{{http_code}}' \
             http://127.0.0.1:{SERVED_PORT}{SERVED_PATH})"
        ),
        format!("echo BODY=$(curl -s http://127.0.0.1:{SERVED_PORT}{SERVED_PATH})"),
    ]
}

/// Launch an instance that becomes a managed node and answer its id.
async fn node(emulator: &Emulator, case: &str) -> String {
    let image = emulator.image(case, AL2023_NAME_PATTERN).await;
    let profile = emulator
        .profile(case, "served-program-role", &Grant::Attached(SSM_CORE_POLICY_ARN))
        .await;
    let instance = emulator.launch(case, &image, Some(&profile)).await;
    emulator.launched_ago(&instance, launched_long_enough_ago());
    let reported = emulator.nodes(case, REGION).await;
    assert!(
        reported.contains_key(&instance),
        "case {case:?}: the launched instance must become a managed node first, got {:?}",
        reported.keys().collect::<Vec<_>>()
    );
    instance
}

/// Send `commands` to `instance`'s guest and answer the invocation the node finished with.
async fn ran(emulator: &Emulator, case: &str, instance: &str, commands: &[String]) -> Value {
    let lines: Vec<&str> = commands.iter().map(String::as_str).collect();
    let command_id = send(emulator, case, instance, &lines).await;
    finish_due(emulator, &command_id);
    finished(emulator, case, &command_id, instance).await
}

/// The labelled lines an invocation's output carries, as a map: the universal way a script
/// reports what it found to the client that sent it.
fn labelled(answered: &Value) -> Vec<(String, String)> {
    answered["StandardOutputContent"]
        .as_str()
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.split_once('='))
        .map(|(label, value)| (label.to_string(), value.to_string()))
        .collect()
}

/// What `label` reported, or an empty string for a label the script never wrote.
fn reported(answered: &Value, label: &str) -> String {
    labelled(answered)
        .into_iter()
        .find(|(written, _)| written == label)
        .map(|(_, value)| value)
        .unwrap_or_default()
}

/// RULE: the unit's own program is what listens on the port it bound, and every request to that
/// port is answered by that program's handler — the status it chose, the media type it declared
/// and the document it wrote, out of the machine's storage as it stands.
#[tokio::test]
async fn a_unit_whose_program_serves_answers_with_what_its_handler_produced() {
    let emulator = Emulator::new();
    let case = "a deployed program that serves its own health endpoint";
    let instance = node(&emulator, case).await;

    let deployed = ran(&emulator, case, &instance, &deploy_script()).await;
    assert_eq!(
        deployed["Status"].as_str(),
        Some("Success"),
        "case {case:?}: the deployment script must run to success, got {deployed}"
    );
    assert_eq!(
        deployed["ResponseCode"].as_i64(),
        Some(0),
        "case {case:?}: expected the status the guest's shell ended on, got {deployed}"
    );

    // (what the row is about, the label the script reported it under, what it must report) —
    // the rows span the path the handler branches on, the status it chose, the document and the
    // media type it wrote, and a port no program of the machine bound.
    let rows: [(&str, &str, &str); 6] = [
        ("the unit the init system started", "UNIT", "active"),
        ("the status the handler set", "CODE", "200"),
        ("the document the handler wrote", "BODY", "up"),
        ("the media type it declared", "TYPE", "text/plain"),
        ("a path the handler has no route for", "MISSING", "404"),
        ("a port no program of the machine bound", "QUIET", "000"),
    ];
    for (about, label, expected) in rows {
        let actual = reported(&deployed, label);
        assert_eq!(
            actual, expected,
            "case {about:?}: expected {label}={expected:?}, got {actual:?} in {:?} (errors: \
             {})",
            deployed["StandardOutputContent"].as_str().unwrap_or_default(),
            deployed["StandardErrorContent"].as_str().unwrap_or_default()
        );
    }

    // ... and the answer FOLLOWS the machine: a later invocation writes the file the handler
    // reads, and the same server answers the state the machine now holds.
    let restated = ran(&emulator, case, &instance, &restate_script()).await;
    assert_eq!(
        restated["Status"].as_str(),
        Some("Success"),
        "case {case:?}: the later script must run to success, got {restated}"
    );
    for (about, label, expected) in [
        ("the status the handler chooses for a workload that is down", "CODE", "503"),
        ("the document it writes for it", "BODY", "down"),
    ] {
        let actual = reported(&restated, label);
        assert_eq!(
            actual, expected,
            "case {about:?}: expected {label}={expected:?}, got {actual:?} in {:?}",
            restated["StandardOutputContent"].as_str().unwrap_or_default()
        );
    }
}
