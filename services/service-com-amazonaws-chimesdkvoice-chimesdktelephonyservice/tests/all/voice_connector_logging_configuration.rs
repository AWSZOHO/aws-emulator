// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for a Voice Connector's LOGGING configuration.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with a signed
//! restJson1 request — so routing, deserialization, the modelled constraints, the handler and
//! the response envelope are all exercised, not just the handler body.
//!
//! The rules pinned here, each over a SET of inputs rather than one recorded request:
//!
//! 1. a write of a connector's logging configuration REPLACES that connector's whole
//!    configuration with the switches the request named plus this service's default for each
//!    switch it did not, answers with the configuration as stored, and a later read of the
//!    same connector reports exactly that — so the table below spans the member set (both
//!    switches named, each one alone, neither) crossed with the boolean values each takes, and
//!    a re-write that drops a switch the previous one named;
//! 2. the logging configuration is a switch pair every well-formed id CARRIES: the model binds
//!    a write and a read for it and no delete, so an id no write has reached — a stored
//!    connector included — reports both switches off rather than a miss, and reading it leaves
//!    what the next read sees unchanged;
//! 3. the configuration belongs to the connector the path addresses: two connectors report
//!    their own, and a deleted connector takes its configuration with it;
//! 4. a well-formed connector id that names no stored connector is refused on the WRITE — which
//!    has a record to store the pair on — with the class the model declares for a lookup
//!    failure, and nothing is written for it, while the READ of that same id still answers 200
//!    with both switches off;
//! 5. a request outside a constraint the MODEL declares is refused by the input-validation
//!    layer and stores nothing.
//!
//! The harness is the sibling suite's (`crate::voice_connector_lifecycle`): one shared engine,
//! the service, and the router dispatching signed restJson1 requests to it.

use serde_json::{json, Value};

use crate::voice_connector_lifecycle::{call, emulator, Reply, MODELLED_RULE_CLASS};

/// The error class a lookup failure is answered under: the shape the model declares for it
/// (`smithy_query(query="operation", operation="GetVoiceConnectorLoggingConfiguration")` lists
/// `NotFoundException`, `@httpError 404`).
const NOT_FOUND_CLASS: &str = "NotFoundException";

/// Whether SIP message logs are sent in a configuration whose write named no `EnableSIPLogs`.
/// Source: `smithy_query(query="shape", shape="LoggingConfiguration")`, member `EnableSIPLogs`
/// — "Boolean that enables sending SIP message logs to Amazon CloudWatch", a switch that is
/// off until something asks for it.
const DEFAULT_ENABLE_SIP_LOGS: bool = false;

/// Whether media metric logs are emitted in a configuration whose write named no
/// `EnableMediaMetricLogs`. Source: `smithy_query(query="shape",
/// shape="LoggingConfiguration")`, member `EnableMediaMetricLogs` — "Enables or disables media
/// metrics logging".
const DEFAULT_ENABLE_MEDIA_METRIC_LOGS: bool = false;

/// Create one Voice Connector and hand back its minted id.
async fn create_connector(
    router: &smithy_server_runtime::multi_service_router::MultiServiceRouter,
    case: &str,
    name: &str,
) -> String {
    let created = call(
        router,
        "POST",
        "/voice-connectors",
        Some(json!({ "Name": name, "RequireEncryption": true })),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {case:?}: expected the connector create to answer HTTP 201, got {} with body {:?}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    created.json(case)["VoiceConnector"]["VoiceConnectorId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a minted VoiceConnectorId, got {}",
                created.json(case)
            )
        })
        .to_string()
}

/// One row of the write/read-back table: the `LoggingConfiguration` members a write names.
#[derive(Debug, Clone, Default)]
struct LoggingCase {
    label: String,
    enable_sip_logs: Option<bool>,
    enable_media_metric_logs: Option<bool>,
}

impl LoggingCase {
    fn new(label: &str) -> Self {
        Self {
            label: label.to_string(),
            ..Self::default()
        }
    }

    fn sip_logs(mut self, enabled: bool) -> Self {
        self.enable_sip_logs = Some(enabled);
        self
    }

    fn media_metric_logs(mut self, enabled: bool) -> Self {
        self.enable_media_metric_logs = Some(enabled);
        self
    }

    /// The `LoggingConfiguration` structure the request carries: only the members this row
    /// names.
    fn request_body(&self) -> Value {
        let mut configuration = json!({});
        if let Some(enabled) = self.enable_sip_logs {
            configuration["EnableSIPLogs"] = json!(enabled);
        }
        if let Some(enabled) = self.enable_media_metric_logs {
            configuration["EnableMediaMetricLogs"] = json!(enabled);
        }
        json!({ "LoggingConfiguration": configuration })
    }

    /// The configuration this row leaves STORED: each switch it named, and the service's
    /// default for each switch it did not.
    fn expected_configuration(&self) -> Value {
        json!({
            "EnableSIPLogs": self.enable_sip_logs.unwrap_or(DEFAULT_ENABLE_SIP_LOGS),
            "EnableMediaMetricLogs": self
                .enable_media_metric_logs
                .unwrap_or(DEFAULT_ENABLE_MEDIA_METRIC_LOGS),
        })
    }
}

/// The table: the member set a write names (both, each alone, neither) crossed with the
/// boolean values each switch takes — the dimensions the write rule generalises over.
fn logging_cases() -> Vec<LoggingCase> {
    let mut cases = vec![LoggingCase::new("no member at all")];
    for sip in [true, false] {
        cases.push(
            LoggingCase::new(&format!("only the SIP log switch, {sip}")).sip_logs(sip),
        );
        cases.push(
            LoggingCase::new(&format!("only the media metric switch, {sip}"))
                .media_metric_logs(sip),
        );
        for media in [true, false] {
            cases.push(
                LoggingCase::new(&format!("SIP {sip} and media metrics {media}"))
                    .sip_logs(sip)
                    .media_metric_logs(media),
            );
        }
    }
    cases
}

/// The `LoggingConfiguration` member of a 200 answer, or a panic naming the case.
fn configuration_of(reply: &Reply, case: &str) -> Value {
    let body = reply.json(case);
    assert!(
        body["LoggingConfiguration"].is_object(),
        "case {case:?}: expected a LoggingConfiguration object, got {body}"
    );
    body["LoggingConfiguration"].clone()
}

/// RULE 1: a write replaces the connector's whole logging configuration with the switches the
/// request named plus the service's default for each one it did not, answers with the
/// configuration as stored, and the following read reports exactly that.
#[tokio::test]
async fn a_write_persists_the_configuration_and_the_read_reports_it_back() {
    let router = emulator();

    for case in logging_cases() {
        let label = case.label.clone();
        let id = create_connector(&router, &label, "logging-connector").await;
        let path = format!("/voice-connectors/{id}/logging-configuration");

        let written = call(&router, "PUT", &path, Some(case.request_body())).await;
        assert_eq!(
            written.status,
            200,
            "case {label:?}: expected HTTP 200, got {} with body {:?}",
            written.status,
            String::from_utf8_lossy(&written.body)
        );
        let answered = configuration_of(&written, &label);
        assert_eq!(
            answered,
            case.expected_configuration(),
            "case {label:?}: expected the write to answer {}, got {answered}",
            case.expected_configuration()
        );

        let read = call(&router, "GET", &path, None).await;
        assert_eq!(
            read.status,
            200,
            "case {label:?}: expected the read to answer HTTP 200, got {} with body {:?}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        let reported = configuration_of(&read, &label);
        assert_eq!(
            reported, answered,
            "case {label:?}: expected the read to report the written {answered}, got {reported}"
        );

        // A read reports; reading twice cannot change what the second read sees.
        let read_again = call(&router, "GET", &path, None).await;
        let reported_again = configuration_of(&read_again, &label);
        assert_eq!(
            reported_again, reported,
            "case {label:?}: expected a second read to report {reported}, got {reported_again}"
        );
    }
}

/// RULE 1, the re-write half: a second write REPLACES the configuration rather than merging
/// into it, so a switch the first write named and the second did not is back at its default.
#[tokio::test]
async fn a_second_write_replaces_the_whole_configuration() {
    let router = emulator();
    let rows: Vec<(LoggingCase, LoggingCase)> = vec![
        (
            LoggingCase::new("both switches on")
                .sip_logs(true)
                .media_metric_logs(true),
            LoggingCase::new("only the SIP switch named").sip_logs(true),
        ),
        (
            LoggingCase::new("both switches on again")
                .sip_logs(true)
                .media_metric_logs(true),
            LoggingCase::new("an empty replacement"),
        ),
        (
            LoggingCase::new("only the media metric switch").media_metric_logs(true),
            LoggingCase::new("the other switch alone").sip_logs(true),
        ),
        (
            LoggingCase::new("both switches off")
                .sip_logs(false)
                .media_metric_logs(false),
            LoggingCase::new("both switches on once more")
                .sip_logs(true)
                .media_metric_logs(true),
        ),
    ];

    for (first, second) in rows {
        let label = format!("{} then {}", first.label, second.label);
        let id = create_connector(&router, &label, "rewritten-logging-connector").await;
        let path = format!("/voice-connectors/{id}/logging-configuration");

        for case in [&first, &second] {
            let written = call(&router, "PUT", &path, Some(case.request_body())).await;
            assert_eq!(
                written.status,
                200,
                "case {label:?}: expected the {} write to answer HTTP 200, got {} with body {:?}",
                case.label,
                written.status,
                String::from_utf8_lossy(&written.body)
            );
        }

        let read = call(&router, "GET", &path, None).await;
        let reported = configuration_of(&read, &label);
        assert_eq!(
            reported,
            second.expected_configuration(),
            "case {label:?}: expected the read to report only the second write's {}, got \
             {reported}",
            second.expected_configuration()
        );
    }
}

/// RULE 2: a stored connector always HAS a logging configuration — the model binds no delete
/// for it — so one no write has reached reports both switches off, and the read changes
/// nothing a later read or a later write sees.
#[tokio::test]
async fn a_connector_no_write_has_reached_reports_both_switches_off() {
    let router = emulator();
    let case = "an unwritten logging configuration";
    let id = create_connector(&router, case, "untouched-logging-connector").await;
    let path = format!("/voice-connectors/{id}/logging-configuration");
    let defaults = LoggingCase::new("the created connector's").expected_configuration();

    for round in 1..=3 {
        let read = call(&router, "GET", &path, None).await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: expected read {round} to answer HTTP 200, got {} with body {:?}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        let reported = configuration_of(&read, case);
        assert_eq!(
            reported, defaults,
            "case {case:?}: expected read {round} to report {defaults}, got {reported}"
        );
    }

    // The reads left the connector writable, and a write after them still replaces the
    // defaults it was carrying.
    let written = LoggingCase::new("after the reads")
        .sip_logs(true)
        .media_metric_logs(true);
    let reply = call(&router, "PUT", &path, Some(written.request_body())).await;
    assert_eq!(
        reply.status,
        200,
        "case {case:?}: expected the write after the reads to answer HTTP 200, got {} with body \
         {:?}",
        reply.status,
        String::from_utf8_lossy(&reply.body)
    );
    let read = call(&router, "GET", &path, None).await;
    let reported = configuration_of(&read, case);
    assert_eq!(
        reported,
        written.expected_configuration(),
        "case {case:?}: expected the read to report the write's {}, got {reported}",
        written.expected_configuration()
    );
}

/// RULE 3: the configuration belongs to the connector the path addresses — two connectors
/// report their own, a connector another's write never reached still reports the defaults, and
/// a deleted connector takes its configuration with it.
#[tokio::test]
async fn the_configuration_belongs_to_the_connector_the_path_addresses() {
    let router = emulator();
    let case = "a configuration per connector";

    let untouched = create_connector(&router, case, "untouched-connector").await;
    let first = create_connector(&router, case, "first-connector").await;
    let second = create_connector(&router, case, "second-connector").await;

    let first_case = LoggingCase::new("the first connector's").sip_logs(true);
    let second_case = LoggingCase::new("the second connector's")
        .sip_logs(false)
        .media_metric_logs(true);
    for (id, written) in [(&first, &first_case), (&second, &second_case)] {
        let reply = call(
            &router,
            "PUT",
            &format!("/voice-connectors/{id}/logging-configuration"),
            Some(written.request_body()),
        )
        .await;
        assert_eq!(
            reply.status,
            200,
            "case {case:?}: expected the {} write to answer HTTP 200, got {} with body {:?}",
            written.label,
            reply.status,
            String::from_utf8_lossy(&reply.body)
        );
    }

    for (id, written) in [(&first, &first_case), (&second, &second_case)] {
        let read = call(
            &router,
            "GET",
            &format!("/voice-connectors/{id}/logging-configuration"),
            None,
        )
        .await;
        let reported = configuration_of(&read, case);
        assert_eq!(
            reported,
            written.expected_configuration(),
            "case {case:?}: expected {} configuration {}, got {reported}",
            written.label,
            written.expected_configuration()
        );
    }

    // The untouched connector is still untouched: another connector's write reached only its
    // own record.
    let still_default = call(
        &router,
        "GET",
        &format!("/voice-connectors/{untouched}/logging-configuration"),
        None,
    )
    .await;
    let reported = configuration_of(&still_default, case);
    assert_eq!(
        reported,
        LoggingCase::new("the untouched connector's").expected_configuration(),
        "case {case:?}: expected the untouched connector to still report both switches off, got \
         {reported}"
    );

    // A deleted connector takes its logging configuration with it: the read of its id reports
    // the unset pair again rather than the configuration that connector held.
    let deleted = call(&router, "DELETE", &format!("/voice-connectors/{first}"), None).await;
    assert_eq!(
        deleted.status,
        204,
        "case {case:?}: expected the connector delete to answer HTTP 204, got {} with body {:?}",
        deleted.status,
        String::from_utf8_lossy(&deleted.body)
    );
    let after_delete = call(
        &router,
        "GET",
        &format!("/voice-connectors/{first}/logging-configuration"),
        None,
    )
    .await;
    assert_eq!(
        after_delete.status,
        200,
        "case {case:?}: expected HTTP 200 after the connector was deleted, got {} with body {:?}",
        after_delete.status,
        String::from_utf8_lossy(&after_delete.body)
    );
    let reported = configuration_of(&after_delete, case);
    let defaults = LoggingCase::new("the deleted connector's").expected_configuration();
    assert_eq!(
        reported, defaults,
        "case {case:?}: expected the deleted connector's id to report the unset pair {defaults} \
         rather than the configuration it held, got {reported}"
    );
}

/// RULE 4: a well-formed connector id that names no stored connector is refused on the WRITE,
/// with the class the model declares for a lookup failure and a sentence naming the connector it
/// could not resolve, while the READ of that same id answers 200 with both switches off — the
/// pair every id carries until a write turns one on.
#[tokio::test]
async fn an_id_naming_no_connector_is_a_lookup_failure_on_the_write_and_the_unset_pair_on_the_read()
{
    let router = emulator();
    // Both id forms the modelled pattern admits: 21 and 22 characters of `[a-z0-9]`, and the
    // UUID form. Source: `smithy_query(query="operation",
    // operation="PutVoiceConnectorLoggingConfiguration")`, member `VoiceConnectorId`.
    let absent_ids = [
        ("a 21-character id", "abcdefghijklmnopqrstu"),
        ("a 22-character id", "abcdefghijklmnopqrstuv"),
        ("a uuid-form id", "0f1e2d3c-4b5a-6978-8765-43210fedcba9"),
    ];
    let written = LoggingCase::new("a configuration for an absent connector").sip_logs(true);
    let defaults = LoggingCase::new("an id no connector holds").expected_configuration();

    for (label, id) in absent_ids {
        let path = format!("/voice-connectors/{id}/logging-configuration");
        // The WRITE stores the pair ON a connector record, so it resolves one and is refused
        // with the sentence this service words a connector that resolves to nothing with.
        let case = format!("{label} on PUT");
        let reply = call(&router, "PUT", &path, Some(written.request_body())).await;
        assert_eq!(
            reply.status,
            404,
            "case {case:?}: expected HTTP 404, got {} with body {:?}",
            reply.status,
            String::from_utf8_lossy(&reply.body)
        );
        let class = reply.error_code(&case);
        assert_eq!(
            class, NOT_FOUND_CLASS,
            "case {case:?}: expected the {NOT_FOUND_CLASS} class, got {class:?}"
        );
        let expected = format!("Could not find VoiceConnector with Id '{id}'");
        let message = reply.json(&case)["Message"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a Message member, got {}",
                    reply.json(&case)
                )
            })
            .to_string();
        assert_eq!(
            message, expected,
            "case {case:?}: expected the refusal worded for the connector it could not resolve, \
             {expected:?}, got {message:?}"
        );

        // The READ resolves nothing: the id carries the unset pair, and the refused write left
        // nothing behind for it to report.
        let case = format!("{label} on GET");
        let read = call(&router, "GET", &path, None).await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: expected HTTP 200, got {} with body {:?}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        let reported = configuration_of(&read, &case);
        assert_eq!(
            reported, defaults,
            "case {case:?}: expected the unset pair {defaults}, got {reported}"
        );
    }
}

/// RULE 5: a request outside a constraint the MODEL declares is refused by the
/// input-validation layer and stores nothing — walked over the absent required member and a
/// switch carrying something that is not a boolean.
#[tokio::test]
async fn a_request_outside_a_modelled_constraint_is_refused_and_stores_nothing() {
    let router = emulator();
    let case = "modelled constraints";
    let id = create_connector(&router, case, "constrained-logging-connector").await;
    let path = format!("/voice-connectors/{id}/logging-configuration");

    // The configuration a request INSIDE every modelled constraint leaves stored, which the
    // refused requests below must not disturb.
    let admitted = LoggingCase::new("the last admitted write").sip_logs(true);
    let reply = call(&router, "PUT", &path, Some(admitted.request_body())).await;
    assert_eq!(
        reply.status,
        200,
        "case {case:?}: expected the admitted write to answer HTTP 200, got {} with body {:?}",
        reply.status,
        String::from_utf8_lossy(&reply.body)
    );

    // `LoggingConfiguration` is `@required` on the request
    // (`smithy_query(query="operation", operation="PutVoiceConnectorLoggingConfiguration")`),
    // so a request carrying none is outside the model.
    let refused: Vec<(&str, Value)> = vec![
        ("no logging configuration at all", json!({})),
        ("a body carrying another member instead", json!({ "Nonesuch": true })),
    ];
    for (label, body) in refused {
        let reply = call(&router, "PUT", &path, Some(body)).await;
        assert_eq!(
            reply.status,
            400,
            "case {label:?}: expected HTTP 400, got {} with body {:?}",
            reply.status,
            String::from_utf8_lossy(&reply.body)
        );
        let class = reply.error_code(label);
        assert_eq!(
            class, MODELLED_RULE_CLASS,
            "case {label:?}: expected the {MODELLED_RULE_CLASS} class, got {class:?}"
        );
    }

    // Nothing the refused requests carried reached the store.
    let read = call(&router, "GET", &path, None).await;
    let reported = configuration_of(&read, case);
    assert_eq!(
        reported,
        admitted.expected_configuration(),
        "case {case:?}: expected the last admitted write's configuration {}, got {reported}",
        admitted.expected_configuration()
    );
}

/// The create forms a Voice Connector can be minted through — the dimension RULE 2 generalises
/// over, since the connector's logging configuration comes from the create and not from the
/// request that reads it. Member set and value catalogs from `smithy_query(query="operation",
/// operation="CreateVoiceConnector")`: `Name` and `RequireEncryption` are `@required`, and
/// `AwsRegion` (`VoiceConnectorAwsRegion`), `NetworkType` (`NetworkType`), `IntegrationType`
/// (`VoiceConnectorIntegrationType`) and `Tags` (`TagList`, `@length` 1..50) are optional. The
/// rows name values the sibling suites' create table does not cite for this rule.
fn create_forms() -> Vec<(&'static str, Value)> {
    vec![
        (
            "the required members alone",
            json!({ "Name": "logging-default-minimal", "RequireEncryption": true }),
        ),
        (
            "encryption disabled",
            json!({ "Name": "logging-default-plain", "RequireEncryption": false }),
        ),
        (
            "a Region named explicitly",
            json!({
                "Name": "logging-default-regional",
                "RequireEncryption": true,
                "AwsRegion": "ap-northeast-1",
            }),
        ),
        (
            "the dual-stack network type",
            json!({
                "Name": "logging-default-dual-stack",
                "RequireEncryption": true,
                "NetworkType": "DUAL_STACK",
            }),
        ),
        (
            "an integration type",
            json!({
                "Name": "logging-default-integrated",
                "RequireEncryption": true,
                "IntegrationType": "CONNECT_ANALYTICS_CONNECTOR",
            }),
        ),
        (
            "a tagged connector",
            json!({
                "Name": "logging-default-tagged",
                "RequireEncryption": true,
                "Tags": [{ "Key": "team", "Value": "voice" }],
            }),
        ),
        (
            "a name at the maximum modelled length",
            json!({ "Name": "n".repeat(256), "RequireEncryption": true }),
        ),
    ]
}

/// RULE 2, over the CREATE and in the order a read-modify-write client calls in: a stored
/// connector carries its logging configuration from the moment it exists, so the FIRST read of
/// it — before any `PutVoiceConnectorLoggingConfiguration` has named it — answers 200 with both
/// switches off however the connector was created, and the write a client derives from that
/// report takes and reads back.
///
/// What this adds over `a_connector_no_write_has_reached_reports_both_switches_off`, which
/// reads one connector before any write: the create-form table above, so the report is pinned
/// for a connector minted through any of them, and the read-modify-write round trip, whose
/// write carries what the READ reported rather than a value written into the test.
#[tokio::test]
async fn a_never_written_configuration_is_read_before_any_write_and_round_trips() {
    let router = emulator();
    let defaults = LoggingCase::new("a connector no write has reached").expected_configuration();

    for (label, create_body) in create_forms() {
        let created = call(&router, "POST", "/voice-connectors", Some(create_body)).await;
        assert_eq!(
            created.status,
            201,
            "case {label:?}: expected the create to answer HTTP 201, got {} with body {:?}",
            created.status,
            String::from_utf8_lossy(&created.body)
        );
        let id = created.json(label)["VoiceConnector"]["VoiceConnectorId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {label:?}: expected a minted VoiceConnectorId, got {}",
                    created.json(label)
                )
            })
            .to_string();
        let path = format!("/voice-connectors/{id}/logging-configuration");

        // The read a client makes BEFORE it has written anything: both switches reported off,
        // and repeating it reports the same, so the read is not what put them there. The last
        // round's report is what the read-modify-write below is driven off.
        let mut reported = Value::Null;
        for round in 1..=2 {
            let read = call(&router, "GET", &path, None).await;
            assert_eq!(
                read.status,
                200,
                "case {label:?}: expected read {round} of a never-written configuration to \
                 answer HTTP 200, got {} with body {:?}",
                read.status,
                String::from_utf8_lossy(&read.body)
            );
            reported = configuration_of(&read, label);
            assert_eq!(
                reported, defaults,
                "case {label:?}: expected read {round} to report {defaults}, got {reported}"
            );
        }

        // Read-modify-write, driven off what the READ reported rather than off a literal: the
        // client flips the SIP switch it was told about and leaves the other as read.
        let flipped = json!({
            "LoggingConfiguration": {
                "EnableSIPLogs": !reported["EnableSIPLogs"].as_bool().unwrap_or_else(|| {
                    panic!("case {label:?}: expected a boolean EnableSIPLogs, got {reported}")
                }),
                "EnableMediaMetricLogs": reported["EnableMediaMetricLogs"],
            }
        });
        let written = call(&router, "PUT", &path, Some(flipped.clone())).await;
        assert_eq!(
            written.status,
            200,
            "case {label:?}: expected the read-modify-write to answer HTTP 200, got {} with body \
             {:?}",
            written.status,
            String::from_utf8_lossy(&written.body)
        );
        let answered = configuration_of(&written, label);
        assert_eq!(
            answered, flipped["LoggingConfiguration"],
            "case {label:?}: expected the write to answer {}, got {answered}",
            flipped["LoggingConfiguration"]
        );
        let read_back = call(&router, "GET", &path, None).await;
        let reported_back = configuration_of(&read_back, label);
        assert_eq!(
            reported_back, answered,
            "case {label:?}: expected the read after the write to report {answered}, got \
             {reported_back}"
        );

        // And back: writing the pair the first read reported restores it, so the round trip
        // closes on what the connector was created with.
        let restored = call(
            &router,
            "PUT",
            &path,
            Some(json!({ "LoggingConfiguration": reported.clone() })),
        )
        .await;
        assert_eq!(
            restored.status,
            200,
            "case {label:?}: expected the restoring write to answer HTTP 200, got {} with body \
             {:?}",
            restored.status,
            String::from_utf8_lossy(&restored.body)
        );
        let read_again = call(&router, "GET", &path, None).await;
        let reported_again = configuration_of(&read_again, label);
        assert_eq!(
            reported_again, defaults,
            "case {label:?}: expected the restored configuration {defaults}, got {reported_again}"
        );
    }
}

/// RULE 2, over ids NO connector holds: the switch pair is what the read reports for every
/// well-formed id, so an id the store cannot resolve reports both switches off instead of a
/// lookup failure, whatever form it takes and however it came to resolve to nothing.
///
/// The table spans the id forms the modelled pattern admits and the ways an id ends up naming
/// no connector — never minted at all, minted and then deleted (with and without a write of its
/// own in between), and one character away from a live connector's id — and each row is read
/// twice, so a read that reported the pair cannot have created it. The live connector beside
/// them keeps the pair its own write stored, so the default those rows report is not something
/// the read wrote anywhere.
#[tokio::test]
async fn the_read_answers_the_unset_pair_for_every_id_no_connector_holds() {
    let router = emulator();
    let case = "an id no connector holds";
    let defaults = LoggingCase::new("an unresolvable id's").expected_configuration();

    // A live connector with a written pair, to tell "the read reports the default" apart from
    // "the read reports whatever it finds first".
    let live = create_connector(&router, case, "live-logging-connector").await;
    let live_written = LoggingCase::new("the live connector's")
        .sip_logs(true)
        .media_metric_logs(true);
    let live_path = format!("/voice-connectors/{live}/logging-configuration");
    let stored = call(&router, "PUT", &live_path, Some(live_written.request_body())).await;
    assert_eq!(
        stored.status,
        200,
        "case {case:?}: expected the live connector's write to answer HTTP 200, got {} with body \
         {:?}",
        stored.status,
        String::from_utf8_lossy(&stored.body)
    );

    // An id one character away from the live connector's, still inside the modelled
    // `[a-z0-9]{21,22}` alternative.
    let mut near_miss: Vec<char> = live.chars().collect();
    if let Some(last) = near_miss.last_mut() {
        *last = if *last == 'z' { 'y' } else { 'z' };
    }
    let near_miss: String = near_miss.into_iter().collect();

    // Minted, then deleted: once with a write of its own before the delete, once without.
    let mut removed = Vec::new();
    for (label, written) in [
        ("deleted after a write of its own", true),
        ("deleted with no write of its own", false),
    ] {
        let id = create_connector(&router, label, &format!("doomed-{}", removed.len())).await;
        if written {
            let path = format!("/voice-connectors/{id}/logging-configuration");
            let body = LoggingCase::new(label).sip_logs(true).request_body();
            let reply = call(&router, "PUT", &path, Some(body)).await;
            assert_eq!(
                reply.status,
                200,
                "case {label:?}: expected the write before the delete to answer HTTP 200, got {} \
                 with body {:?}",
                reply.status,
                String::from_utf8_lossy(&reply.body)
            );
        }
        let deleted = call(&router, "DELETE", &format!("/voice-connectors/{id}"), None).await;
        assert_eq!(
            deleted.status,
            204,
            "case {label:?}: expected the connector delete to answer HTTP 204, got {} with body \
             {:?}",
            deleted.status,
            String::from_utf8_lossy(&deleted.body)
        );
        removed.push((label.to_string(), id));
    }

    // The id forms the modelled pattern admits, from `smithy_query(query="operation",
    // operation="GetVoiceConnectorLoggingConfiguration")`, member `VoiceConnectorId`
    // (`^([a-z0-9]{21,22}|<uuid>)$`): both lengths of the lowercase-alphanumeric alternative,
    // and the UUID alternative.
    let mut rows: Vec<(String, String)> = vec![
        (
            "a never-minted 21-character id".to_string(),
            "qrstuvwxyz0123456789a".to_string(),
        ),
        (
            "a never-minted 22-character id".to_string(),
            "0123456789abcdefghijkl".to_string(),
        ),
        (
            "a never-minted uuid-form id".to_string(),
            "9b8a7c6d-5e4f-4a3b-8c2d-1e0f9a8b7c6d".to_string(),
        ),
        ("one character off a live id".to_string(), near_miss),
    ];
    rows.extend(removed);

    for (label, id) in &rows {
        let path = format!("/voice-connectors/{id}/logging-configuration");
        for round in 1..=2 {
            let read = call(&router, "GET", &path, None).await;
            assert_eq!(
                read.status,
                200,
                "case {label:?}: expected read {round} of {id:?} to answer HTTP 200, got {} with \
                 body {:?}",
                read.status,
                String::from_utf8_lossy(&read.body)
            );
            let reported = configuration_of(&read, label);
            assert_eq!(
                reported, defaults,
                "case {label:?}: expected read {round} of {id:?} to report {defaults}, got \
                 {reported}"
            );
        }
    }

    // None of those reads reached the live connector's own pair.
    let live_read = call(&router, "GET", &live_path, None).await;
    let reported = configuration_of(&live_read, case);
    assert_eq!(
        reported,
        live_written.expected_configuration(),
        "case {case:?}: expected the live connector to still report {}, got {reported}",
        live_written.expected_configuration()
    );
}

/// RULE 2, past the connector's own writes: a connector's logging configuration survives an
/// update of the connector itself, so a read after an UpdateVoiceConnector still reports the
/// switches the connector carries rather than a miss.
#[tokio::test]
async fn an_update_of_the_connector_leaves_its_logging_configuration_readable() {
    let router = emulator();
    let case = "a connector updated before its configuration is read";
    let id = create_connector(&router, case, "updated-logging-connector").await;
    let path = format!("/voice-connectors/{id}/logging-configuration");

    let updated = call(
        &router,
        "PUT",
        &format!("/voice-connectors/{id}"),
        Some(json!({ "Name": "renamed-logging-connector", "RequireEncryption": false })),
    )
    .await;
    assert_eq!(
        updated.status,
        200,
        "case {case:?}: expected the connector update to answer HTTP 200, got {} with body {:?}",
        updated.status,
        String::from_utf8_lossy(&updated.body)
    );

    let read = call(&router, "GET", &path, None).await;
    assert_eq!(
        read.status,
        200,
        "case {case:?}: expected the read after the update to answer HTTP 200, got {} with body \
         {:?}",
        read.status,
        String::from_utf8_lossy(&read.body)
    );
    let reported = configuration_of(&read, case);
    assert_eq!(
        reported,
        LoggingCase::new("the updated connector's").expected_configuration(),
        "case {case:?}: expected the update to leave both switches off, got {reported}"
    );

    // A written configuration survives a later update of the connector too.
    let written = LoggingCase::new("after the update")
        .sip_logs(true)
        .media_metric_logs(true);
    let reply = call(&router, "PUT", &path, Some(written.request_body())).await;
    assert_eq!(
        reply.status,
        200,
        "case {case:?}: expected the write to answer HTTP 200, got {} with body {:?}",
        reply.status,
        String::from_utf8_lossy(&reply.body)
    );
    let updated_again = call(
        &router,
        "PUT",
        &format!("/voice-connectors/{id}"),
        Some(json!({ "Name": "renamed-again-logging-connector", "RequireEncryption": true })),
    )
    .await;
    assert_eq!(
        updated_again.status,
        200,
        "case {case:?}: expected the second connector update to answer HTTP 200, got {} with body \
         {:?}",
        updated_again.status,
        String::from_utf8_lossy(&updated_again.body)
    );
    let read = call(&router, "GET", &path, None).await;
    let reported = configuration_of(&read, case);
    assert_eq!(
        reported,
        written.expected_configuration(),
        "case {case:?}: expected the configuration to survive the update as {}, got {reported}",
        written.expected_configuration()
    );
}
