// SPDX-License-Identifier: CC0-1.0

//! What the WAF log record of a request an Application Load Balancer took says about THE
//! REQUEST THE CLIENT SENT, and about what the edge found in it.
//!
//! Two rules, each asserted over a table.
//!
//! 1. **A record's `httpRequest.headers` reproduce the headers the CLIENT sent: the `host`
//!    header holds the authority the request was addressed to, whatever addressing carried
//!    the request to this plane, and no header of this emulator's own forwarding travels
//!    with it.** A load balancer's own socket hands the request to this plane re-addressed
//!    to this service's endpoint, carrying the host the client dialled beside it, because
//!    the plane resolves which load balancer must answer out of a reserved path; that
//!    re-addressing is how the request got here and is no part of the request, so what WAF
//!    inspects and logs is the request as it was sent.
//!
//! 2. **A rule whose statement DETECTS an injection — SQL injection or cross-site scripting
//!    — and terminates the evaluation has the record report what it detected: the condition,
//!    the component it was found in and the text of that component which matched.** A
//!    terminating rule that compares a component as a whole reports no such details, its own
//!    criterion being what matched.
//!
//! Both are about the record the destination HOLDS, so both read it back through CloudWatch
//! Logs' own reader, with WAFv2 (the binding, the evaluation and the record) and CloudWatch
//! Logs (the destination) mounted beside this service on one engine.
//!
//! The rows span what the rules generalise over: for the first, the ADDRESSING a request
//! arrived by (a connection dialled at the published address, where the load balancer's own
//! socket re-addresses the leg, and the router's front door carrying the published value as
//! its `Host`) and the headers the client sent beside it; for the second, the kind of
//! injection, the component carrying it, and a terminating rule that detects nothing in a
//! component at all. The recorded case — a SQL injection in a query string, blocked and
//! logged — is one row of the second table.
//!
//! The harness, the WAF and CloudWatch Logs resources and the reader of a destination come
//! from `web_acl_log_records_per_request`; the dial comes from
//! `alb_desync_mitigation_and_forwarded_for` and the move to `active` from
//! `alb_data_plane`. Nothing here restates them.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::alb_data_plane::{create_load_balancer, send, settle};
use crate::alb_desync_mitigation_and_forwarded_for::raw_exchange;
use crate::web_acl_enforcement::{byte_match, BLOCK_STATUS};
use crate::web_acl_log_records_per_request::{
    create_listener, emulator_with_waf_and_logs, log_destination, log_to, record_for, records_in,
    web_acl_in_front, WAF_LOGS_PREFIX,
};

/// The prefix of every header a hop in front of a resource adds to say where a request came
/// from — this emulator's own forwarding leg carries the host a client dialled under one
/// (`service::data_plane::FORWARDED_HOST_HEADER`) and the address a connection came from is
/// forwarded to WAF under another. A client that sent none must have none in its record.
const FORWARDING_HEADER_PREFIX: &str = "x-forwarded-";

/// A `VisibilityConfig`, which every web ACL and rule needs.
fn visibility(metric: &str) -> Value {
    json!({
        "SampledRequestsEnabled": true,
        "CloudWatchMetricsEnabled": true,
        "MetricName": metric,
    })
}

/// One rule at priority 0 that BLOCKS what `statement` matches.
fn blocking(name: &str, statement: Value) -> Value {
    json!({
        "Name": name,
        "Priority": 0,
        "Statement": statement,
        "Action": { "Block": {} },
        "VisibilityConfig": visibility(name),
    })
}

/// The value of a record's header `name`, for every entry the record carries under it.
fn headers_shown(record: &Value, name: &str) -> Vec<String> {
    record["httpRequest"]["headers"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter(|entry| {
            entry["name"]
                .as_str()
                .is_some_and(|written| written.eq_ignore_ascii_case(name))
        })
        .filter_map(|entry| entry["value"].as_str().map(str::to_string))
        .collect()
}

/// How a request reached this plane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Addressing {
    /// Over a connection DIALLED at the address the load balancer published, which the load
    /// balancer's own socket accepted and handed to this plane re-addressed.
    Dialled,
    /// Through the router's front door, carrying the published value as its `Host`.
    FrontDoor,
}

/// One row of the first table: how the request arrived, the path it asks for (which is what
/// its own record is found by) and the headers the client sends beside the `Host`.
struct Sent {
    case: &'static str,
    addressing: Addressing,
    path: &'static str,
    headers: &'static [(&'static str, &'static str)],
}

const SENT: &[Sent] = &[
    Sent {
        case: "a dialled request carrying one header of its own",
        addressing: Addressing::Dialled,
        path: "/as-sent/dialled",
        headers: &[("x-client", "one")],
    },
    Sent {
        case: "a dialled request carrying several headers of its own",
        addressing: Addressing::Dialled,
        path: "/as-sent/dialled-many",
        headers: &[
            ("x-client", "one"),
            ("x-amzn-trace-id", "Root=1-00000000-000000000000000000000000"),
            ("accept", "*/*"),
        ],
    },
    Sent {
        case: "a dialled request carrying none of its own",
        addressing: Addressing::Dialled,
        path: "/as-sent/dialled-bare",
        headers: &[],
    },
    Sent {
        case: "a request through the front door carrying the published value as its host",
        addressing: Addressing::FrontDoor,
        path: "/as-sent/front-door",
        headers: &[("x-client", "two")],
    },
    Sent {
        case: "a dialled request whose client sent a forwarding header of its OWN, which is \
               a header as sent like any other",
        addressing: Addressing::Dialled,
        path: "/as-sent/claimed-chain",
        headers: &[("x-forwarded-for", "203.0.113.9")],
    },
];

impl Sent {
    /// Send this row's request to `published`, which every row addresses as the value it was
    /// handed.
    async fn drive(&self, router: &MultiServiceRouter, published: &str) {
        match self.addressing {
            Addressing::Dialled => {
                let written: String = self
                    .headers
                    .iter()
                    .map(|(name, value)| format!("{name}: {value}\r\n"))
                    .collect();
                let request = format!(
                    "GET {} HTTP/1.1\r\nHost: {published}\r\n{written}Connection: close\r\n\r\n",
                    self.path
                );
                raw_exchange(self.case, published, &request).await;
            }
            Addressing::FrontDoor => {
                send(router, "GET", published, self.path, self.headers).await;
            }
        }
    }
}

/// RULE: see the module docs — a record reproduces the headers the client sent, its `host`
/// holding the authority the request was addressed to and nothing of this emulator's own
/// forwarding travelling with it.
#[tokio::test]
async fn a_record_shows_the_headers_the_client_sent_and_the_host_it_addressed() {
    let (router, engine) = emulator_with_waf_and_logs();
    let name = "waf-log-as-sent";
    let (lb_arn, published) = create_load_balancer(&router, name).await;
    create_listener(&router, &lb_arn).await;
    settle(&engine, &lb_arn, SystemTime::now() - Duration::from_secs(1));
    // Nothing is blocked: every row's request is allowed by the default action and logged,
    // because a record is of every request the web ACL evaluated.
    let web_acl = web_acl_in_front(&router, name, json!([]), &lb_arn).await;
    let group = format!("{WAF_LOGS_PREFIX}{name}");
    let destination = log_destination(&router, &group).await;
    log_to(&router, &web_acl, &destination).await;

    for (index, row) in SENT.iter().enumerate() {
        let case = row.case;
        row.drive(&router, &published).await;
        let records = records_in(&router, case, &group, index + 1).await;
        let record = record_for(case, &records, row.path);

        let hosts = headers_shown(record, "host");
        assert_eq!(
            hosts,
            vec![published.clone()],
            "case {case:?}: expected the record to show the host the request was addressed \
             to, got {hosts:?} in {record}"
        );
        for (name, value) in row.headers {
            let shown = headers_shown(record, name);
            assert_eq!(
                shown,
                vec![(*value).to_string()],
                "case {case:?}: expected the header {name:?} as the client sent it, got \
                 {shown:?} in {record}"
            );
        }
        // Only what the client sent: a forwarding header a row's client wrote itself is a
        // header as sent like any other, and one it did not write must not be there.
        let sent_names: Vec<String> = row
            .headers
            .iter()
            .map(|(name, _)| name.to_ascii_lowercase())
            .collect();
        let forwarded: Vec<String> = record["httpRequest"]["headers"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|entry| entry["name"].as_str().map(str::to_ascii_lowercase))
            .filter(|name| {
                name.starts_with(FORWARDING_HEADER_PREFIX) && !sent_names.contains(name)
            })
            .collect();
        assert!(
            forwarded.is_empty(),
            "case {case:?}: expected no forwarding header the client never sent in the \
             record, got {forwarded:?} in {record}"
        );
    }
}

/// What one row of the second table has the edge detect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Detects {
    /// A `SqliMatchStatement`, reporting the `SensitivityLevel` it ran at.
    Sqli(&'static str),
    /// An `XssMatchStatement`, which has no sensitivity level to report.
    Xss,
    /// A `ByteMatchStatement`: it compares the component as a whole and reports no details.
    Nothing,
}

/// One row of the second table: the statement the blocking rule carries, the request that
/// trips it, and what the record must report about the match.
struct Detected {
    case: &'static str,
    detects: Detects,
    /// The path the request asks for, which is what its record is found by.
    path: &'static str,
    /// The query string it sends, without its leading `?`.
    query: &'static str,
    /// The `location` the entry must name.
    location: &'static str,
    /// The text of the inspected component the entry must report as matched.
    matched_data: &'static [&'static str],
}

const DETECTED: &[Detected] = &[
    Detected {
        case: "a SQL injection in the query string, at the default sensitivity",
        detects: Detects::Sqli("HIGH"),
        path: "/detected/sqli",
        query: "id=1%27%20or%20%271%27=%271",
        location: "QUERY_STRING",
        matched_data: &["'", "or", "'"],
    },
    Detected {
        case: "a SQL injection in the query string at the LOW sensitivity",
        detects: Detects::Sqli("LOW"),
        path: "/detected/sqli-low",
        query: "id=1%20union%20select%20password",
        location: "QUERY_STRING",
        matched_data: &["union", "select"],
    },
    Detected {
        case: "script injected into the query string",
        detects: Detects::Xss,
        path: "/detected/xss",
        query: "q=%3Cscript%3Ealert(1)%3C/script%3E",
        location: "QUERY_STRING",
        matched_data: &["<script"],
    },
    Detected {
        case: "a rule comparing the query string as a whole reports no match details",
        detects: Detects::Nothing,
        path: "/detected/byte-match",
        query: "id=blocked",
        location: "",
        matched_data: &[],
    },
];

impl Detected {
    /// The rule the web ACL in front of the load balancer carries for this row.
    fn rule(&self, name: &str) -> Value {
        let field = json!({ "QueryString": {} });
        let transformations = json!([{ "Priority": 0, "Type": "URL_DECODE" }]);
        let statement = match self.detects {
            Detects::Sqli(level) => json!({
                "SqliMatchStatement": {
                    "FieldToMatch": field,
                    "TextTransformations": transformations,
                    "SensitivityLevel": level,
                }
            }),
            Detects::Xss => json!({
                "XssMatchStatement": {
                    "FieldToMatch": field,
                    "TextTransformations": transformations,
                }
            }),
            Detects::Nothing => byte_match(field, self.query, "EXACTLY"),
        };
        blocking(name, statement)
    }

    /// What the record's `terminatingRuleMatchDetails` must hold: one entry for a detection,
    /// and no member at all for a statement that detects nothing in a component.
    fn expected(&self) -> Value {
        let matched: Vec<Value> = self
            .matched_data
            .iter()
            .map(|one| json!(one))
            .collect();
        match self.detects {
            Detects::Sqli(level) => json!([{
                "conditionType": "SQL_INJECTION",
                "sensitivityLevel": level,
                "location": self.location,
                "matchedData": matched,
            }]),
            Detects::Xss => json!([{
                "conditionType": "XSS",
                "location": self.location,
                "matchedData": matched,
            }]),
            Detects::Nothing => Value::Null,
        }
    }
}

/// RULE: see the module docs — the record of a request an injection-detection rule
/// terminated reports what that detection found in the request.
#[tokio::test]
async fn a_blocked_injection_is_logged_with_the_match_details_of_the_detection() {
    for (index, row) in DETECTED.iter().enumerate() {
        let case = row.case;
        let (router, engine) = emulator_with_waf_and_logs();
        let name = format!("waf-log-detected-{index}");
        let (lb_arn, published) = create_load_balancer(&router, &name).await;
        create_listener(&router, &lb_arn).await;
        settle(&engine, &lb_arn, SystemTime::now() - Duration::from_secs(1));
        let rule_name = format!("block-{index}");
        let web_acl =
            web_acl_in_front(&router, &name, json!([row.rule(&rule_name)]), &lb_arn).await;
        let group = format!("{WAF_LOGS_PREFIX}{name}");
        let destination = log_destination(&router, &group).await;
        log_to(&router, &web_acl, &destination).await;

        let target = format!("{}?{}", row.path, row.query);
        let answered = send(&router, "GET", &published, &target, &[]).await;
        assert_eq!(
            answered.status, BLOCK_STATUS,
            "case {case:?}: expected the edge to refuse the request, got {} with {:?}",
            answered.status, answered.body
        );

        let records = records_in(&router, case, &group, 1).await;
        let record = record_for(case, &records, row.path);
        assert_eq!(
            record["terminatingRuleId"],
            json!(rule_name),
            "case {case:?}: expected the rule that detected it to be named, got {record}"
        );
        let details = record
            .get("terminatingRuleMatchDetails")
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            details,
            row.expected(),
            "case {case:?}: expected the match details {}, got {record}",
            row.expected()
        );
    }
}
