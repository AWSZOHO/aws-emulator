// SPDX-License-Identifier: CC0-1.0

//! The WHOLE log-streaming scenario a client drives against an environment it has
//! been running: dial the address the environment publishes, turn instance log
//! streaming on for it, make the application write lines to its own standard
//! output while answering requests, and read those lines back out of CloudWatch
//! Logs.
//!
//! The rule under test: the address an environment publishes is answered by the
//! application the deployed bundle's start command runs, and — for an environment
//! whose `aws:elasticbeanstalk:cloudwatch:logs` configuration turns `StreamLogs`
//! on, whichever call accepted that configuration — every line that application
//! writes to standard output while answering a request is delivered as an event
//! into the group derived from the environment's NAME and the on-instance path of
//! the file that output goes to, and into no other group.
//!
//! What this suite is about, which the suites beside it do not cover, is streaming
//! turned on by an UPDATE of an environment that is ALREADY SERVING: the groups are
//! published from the call that turns the log on, and the requests served after it
//! deliver their output into them. The same rule under a launch that turns
//! streaming on is pinned by `procfile_started_application.rs`
//! (`a_programs_output_reaches_the_group_of_the_file_it_goes_to` and
//! `the_output_one_request_produces_reaches_the_same_group`), so no row here pays
//! for a second run of that leg.
//!
//! The table spans what the rule generalises over: the LINE each request makes the
//! application write (several forms, each addressed by its own request), the state
//! of the environment before the configuration was accepted (nothing streamed at
//! all), and the file the output is attributed to (the group of another file the
//! same environment streams carries none of it).
//!
//! The harness (the router, the upload, the launch, the unsigned GET of the
//! published address and the CloudWatch Logs reader) is the one
//! `procfile_started_application.rs` owns in this same test binary.

use crate::deployed_application::logs;
use crate::lifecycle::{wait_for_status, Emulator};
use crate::procfile_started_application::{
    answered, launched, log_groups, once_carrying, PROPERTY_VALUE,
};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The environment this suite launches, which is also its CNAME prefix — and what
/// the groups its output is delivered into are derived from.
const ENVIRONMENT: &str = "streamed-by-update-2";

/// The `RetentionInDays` the update states for the groups it publishes.
const RETENTION: &str = "30";

/// The `Procfile` web command the bundle carries.
const PROCFILE: &[u8] = b"web: python3 -u server.py\n";

/// The program that command runs: a server of the standard library's own
/// connection interface that answers its root from the environment property the
/// launch configured, and WRITES A LINE TO ITS OWN STANDARD OUTPUT while answering
/// a request under `/log/`, echoing that same line back as the body — so a client
/// can tell the line it reads out of CloudWatch Logs is the one its own request
/// made the application write.
const LOGGING_SERVER_PROGRAM: &[u8] = br#"
import os
import socketserver


class Handler(socketserver.StreamRequestHandler):
    def handle(self):
        requested = self.rfile.readline().decode("iso-8859-1").split(" ")
        while True:
            header = self.rfile.readline()
            if header in (b"\r\n", b"\n", b""):
                break
        target = requested[1] if len(requested) > 1 else "/"
        path, _, _query = target.partition("?")
        status = "200 OK"
        if path == "/":
            body = ("ready %s" % os.environ.get("GREETING", "")).encode("utf-8")
        elif path.startswith("/log/"):
            line = "APPLICATION-LOG-LINE %s" % path[len("/log/"):]
            print(line, flush=True)
            body = line.encode("utf-8")
        else:
            status = "404 Not Found"
            body = ("no such path: %s" % path).encode("utf-8")
        self.wfile.write(("HTTP/1.1 %s\r\n" % status).encode("iso-8859-1"))
        self.wfile.write(b"Content-Type: text/plain; charset=utf-8\r\n")
        self.wfile.write(("Content-Length: %d\r\n\r\n" % len(body)).encode("iso-8859-1"))
        self.wfile.write(body)


socketserver.TCPServer(("", int(os.environ.get("PORT", "8000"))), Handler).serve_forever()
"#;

/// The last path segment each request addresses, which the application writes into
/// the line it logs: one row per form that segment takes, so what is asserted is
/// the line the request produced rather than one line the application could have
/// written anyway.
const LOGGED_TOKENS: &[&str] = &["first", "second-9f2c", "3.141"];

/// The line the application writes, and echoes, for the request addressing
/// `token`.
fn logged_line(token: &str) -> String {
    format!("APPLICATION-LOG-LINE {token}")
}

/// Turn instance log streaming on for the environment through the operation that
/// takes a running environment's option settings, and wait until it serves again.
async fn streaming_turned_on_by_update(emulator: &Emulator, case: &str) {
    let answer = emulator
        .call(
            "UpdateEnvironment",
            &[
                ("EnvironmentName", ENVIRONMENT),
                (
                    "OptionSettings.member.1.Namespace",
                    eb::state::NAMESPACE_CLOUDWATCH_LOGS,
                ),
                (
                    "OptionSettings.member.1.OptionName",
                    eb::state::OPTION_STREAM_LOGS,
                ),
                ("OptionSettings.member.1.Value", "true"),
                (
                    "OptionSettings.member.2.Namespace",
                    eb::state::NAMESPACE_CLOUDWATCH_LOGS,
                ),
                (
                    "OptionSettings.member.2.OptionName",
                    eb::state::OPTION_RETENTION_IN_DAYS,
                ),
                ("OptionSettings.member.2.Value", RETENTION),
            ],
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200 from UpdateEnvironment, got {} and body {}",
        answer.status, answer.body
    );
    // The update the clock owes is waited for by LOOKING AGAIN until the
    // environment reports it is serving again.
    wait_for_status(emulator, case, ENVIRONMENT, eb::state::STATUS_READY).await;
}

/// Every message the log group `log_group` carries RIGHT NOW, read through
/// CloudWatch Logs' own reader of a group: what a group expected to carry nothing
/// is asserted on, where waiting for an event would only wait out a deadline.
async fn carried_now(emulator: &Emulator, case: &str, log_group: &str) -> Vec<String> {
    let answered = logs(
        emulator,
        case,
        "FilterLogEvents",
        serde_json::json!({ "logGroupName": log_group }),
    )
    .await;
    answered
        .get("events")
        .and_then(serde_json::Value::as_array)
        .map(|events| {
            events
                .iter()
                .filter_map(|event| Some(event.get("message")?.as_str()?.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

/// RULE: an environment that is already serving publishes the groups its
/// `StreamLogs` configuration calls for from the UPDATE that turns streaming on,
/// derived from its own name and the on-instance path of each file its platform
/// streams and kept for the retention that configuration states — and every line
/// the application writes to standard output while answering a request afterwards
/// is delivered as an event into the group of the file that output goes to, and
/// into no other group of the same environment.
#[tokio::test]
async fn a_requests_output_reaches_the_derived_group_after_an_update() {
    let case = "streaming turned on by an update of a serving environment";
    let emulator = Emulator::with_object_storage_and_logs();
    launched(
        &emulator,
        case,
        ENVIRONMENT,
        PROCFILE,
        &[("server.py", LOGGING_SERVER_PROGRAM)],
        eb::state::PLATFORM_CATEGORY_PYTHON,
        // Nothing of the log-streaming namespace: the environment is launched
        // streaming nothing, the way one a client later decides to look inside was.
        &[],
    )
    .await;

    // The address the environment PUBLISHES is one the application answers: the
    // body is the one the program computed from the environment property the launch
    // configured, so it is the application's own rather than this plane's.
    let ready = answered(&emulator, case, ENVIRONMENT, "/").await;
    assert_eq!(
        ready.status, 200,
        "case {case:?}: expected 200 from the published address, got {} and body {}",
        ready.status, ready.body
    );
    let expected_body = format!("ready {PROPERTY_VALUE}");
    assert_eq!(
        ready.body, expected_body,
        "case {case:?}: expected the application's own answer {expected_body:?}, got {:?}",
        ready.body
    );

    // Nothing is streamed before the configuration turns streaming on.
    let prefix = format!("/aws/elasticbeanstalk/{ENVIRONMENT}");
    let before = log_groups(&emulator, case, &prefix).await;
    assert!(
        before.is_empty(),
        "case {case:?}: expected no group under {prefix:?} before streaming was turned on, \
         got {before:?}"
    );
    streaming_turned_on_by_update(&emulator, case).await;

    // Every file this environment's platform streams has a group DERIVED from the
    // environment's own name and that file's path, kept for the stated retention.
    let held = log_groups(&emulator, case, &prefix).await;
    let kept_for = RETENTION.parse::<i64>().expect("a count of days");
    for path in eb::state::streamed_log_paths(Some(eb::state::PLATFORM_CATEGORY_PYTHON)) {
        let group = eb::state::log_group_name(ENVIRONMENT, path);
        assert!(
            group.starts_with(&format!("{prefix}/")),
            "case {case:?}: expected the group of {path:?} to be derived from {ENVIRONMENT:?}, \
             got {group:?}"
        );
        let retention = held.iter().find(|(name, _)| *name == group).map(|(_, days)| *days);
        assert_eq!(
            retention,
            Some(Some(kept_for)),
            "case {case:?}: expected {group:?} published and kept for {kept_for} days, \
             got {retention:?}"
        );
    }

    // Each request makes the application write a line of its own, and each of those
    // lines is what a reader of the standard-output group reads.
    let group = eb::state::log_group_name(ENVIRONMENT, eb::state::APPLICATION_STDOUT_LOG);
    for token in LOGGED_TOKENS {
        let line = logged_line(token);
        let served = answered(&emulator, case, ENVIRONMENT, &format!("/log/{token}")).await;
        assert_eq!(
            served.status, 200,
            "case {token:?}: expected 200 from the logging path, got {} and body {}",
            served.status, served.body
        );
        assert_eq!(
            served.body, line,
            "case {token:?}: expected the application to echo {line:?}, got {:?}",
            served.body
        );
        let carried = once_carrying(&emulator, case, &group, &line).await;
        assert!(
            carried.contains(&line),
            "case {token:?}: expected {line:?} among the events of {group:?}, got {carried:?}"
        );
    }

    // The application's output goes into the group of the FILE it goes to on the
    // instance and into no other: the group of a file the same environment streams
    // for its own deployment engine carries none of the lines the application wrote.
    let engine_log = eb::state::log_group_name(ENVIRONMENT, "/var/log/eb-engine.log");
    let elsewhere = carried_now(&emulator, case, &engine_log).await;
    for token in LOGGED_TOKENS {
        let line = logged_line(token);
        assert!(
            !elsewhere.contains(&line),
            "case {token:?}: expected {line:?} in no group but {group:?}, got {elsewhere:?} in \
             {engine_log:?}"
        );
    }
}
