// SPDX-License-Identifier: CC0-1.0

//! WHAT a web ACL's injection detection found in a request it terminated, which the record
//! of that request reports.
//!
//! The rule under test: **a statement that detects a thing INSIDE a request component — the
//! SQL-injection and cross-site-scripting statements, which "inspect for malicious SQL
//! code" and for "cross-site scripting (XSS) attacks" rather than comparing a component as
//! a whole — reports, for the rule that TERMINATED the evaluation, what it detected: the
//! kind of injection, the component it was found in, the sensitivity level the inspection
//! ran at where it has one, and the text of the component that matched. Every other
//! statement kind reports none, because its own criterion already says what matched.**
//!
//! Why the report exists: it is the only machine-readable explanation of WHY a request was
//! terminated. The rule that decided is named by the record either way; what a byte match
//! over a header cannot be asked is which PART of the request carried the attack, and the
//! two injection statements can.
//!
//! The rows span what the rule generalises over: the two kinds of injection, the sensitivity
//! levels a SQL-injection statement inspects at (`HIGH`, `LOW` and the default it reports
//! when the statement names none), the request component inspected (the query string, one
//! header, the whole body, the path), the shape of the injected fragment (a signature of one
//! fragment and of several), and a terminating rule whose statement detects nothing in a
//! component at all. The recorded case — a query string tripping a SQL-injection statement
//! that blocks — is ONE row.
//!
//! The web ACLs are built over the wire through WAFv2's own control plane and the requests
//! are driven through the data plane's own entry point, on one shared engine: the decision
//! is read where the protected resource's own service reads it.

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::service::edge::{
    self, InspectedRequest, IN_PROCESS_CLIENT_IP, SQL_INJECTION_CONDITION, XSS_CONDITION,
};

use crate::web_acl_lifecycle::{base64_of, visibility, Waf, TEST_REGION};

/// The `Scope` every web ACL here lives in: the protected resource is REGIONAL.
const SCOPE: &str = "REGIONAL";

/// The rule that terminates every request a row drives, by blocking what it detects.
const BLOCKING_RULE: &str = "block-the-injection";

/// A stub protected resource: an API Gateway REST API stage, one of the ARN forms
/// `AssociateWebACLRequest$ResourceArn` documents. Each row binds its own, so no two web
/// ACLs decide one request.
fn stage_arn(row: &str) -> String {
    format!("arn:aws:apigateway:{TEST_REGION}::/restapis/{row}/stages/prod")
}

/// The header a row that inspects one header sends its value in.
const PROBE_HEADER: &str = "x-probe";

/// Which component of the request a row's statement inspects, and how a match in it is
/// reported.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Component {
    /// `FieldToMatch$QueryString`.
    QueryString,
    /// `FieldToMatch$SingleHeader`.
    SingleHeader,
    /// `FieldToMatch$Body`.
    Body,
    /// `FieldToMatch$UriPath`.
    UriPath,
}

impl Component {
    /// The `FieldToMatch` naming it.
    fn field(self) -> Value {
        match self {
            Self::QueryString => json!({ "QueryString": {} }),
            Self::SingleHeader => json!({ "SingleHeader": { "Name": PROBE_HEADER } }),
            Self::Body => json!({ "Body": { "OversizeHandling": "CONTINUE" } }),
            Self::UriPath => json!({ "UriPath": {} }),
        }
    }

    /// The `location` a match in it is reported under, in the spelling WAF names a match
    /// field by (`MatchFieldType` of the published match-field vocabulary: `ALL_QUERY_ARGS`,
    /// `BODY`, `HEADER`, `METHOD`, `QUERY_STRING`, `SINGLE_QUERY_ARG`, `URI`).
    fn location(self) -> &'static str {
        match self {
            Self::QueryString => "QUERY_STRING",
            Self::SingleHeader => "HEADER",
            Self::Body => "BODY",
            Self::UriPath => "URI",
        }
    }

    /// The request that carries `carried` in this component, with every other component
    /// benign.
    fn carrying(self, carried: &str) -> InspectedRequest {
        let headers: Vec<(String, String)> = match self {
            Self::SingleHeader => vec![(PROBE_HEADER.to_string(), carried.to_string())],
            _ => vec![("user-agent".to_string(), "probe".to_string())],
        };
        InspectedRequest::of_parts(
            "POST",
            match self {
                Self::UriPath => carried,
                _ => "/prod/orders",
            },
            match self {
                Self::QueryString => carried,
                _ => "id=7",
            },
            headers,
            match self {
                Self::Body => carried.as_bytes().to_vec(),
                _ => Vec::new(),
            },
            IN_PROCESS_CLIENT_IP,
        )
    }
}

/// What a row's terminating rule detects, as the record reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Detects {
    /// A `SqliMatchStatement` at the `SensitivityLevel` written out, or at the one it
    /// reports when the statement names none.
    Sqli(Option<&'static str>, &'static str),
    /// An `XssMatchStatement`, which has no sensitivity level to report.
    Xss,
    /// A `ByteMatchStatement`: a statement that compares the component as a whole and so
    /// reports no match details at all.
    Nothing,
}

/// One row: the statement the blocking rule carries, the component it inspects, the value
/// that component carries, and what the decision must report about the match.
struct Row {
    case: &'static str,
    detects: Detects,
    component: Component,
    /// What the inspected component carries.
    carried: &'static str,
    /// The text of the component the detection must report as matched, lower-cased as the
    /// detection reads it.
    matched_data: &'static [&'static str],
}

const ROWS: &[Row] = &[
    Row {
        case: "a query string tripping SQL injection at the default sensitivity",
        detects: Detects::Sqli(None, "HIGH"),
        component: Component::QueryString,
        carried: "id=1' or '1'='1",
        matched_data: &["'", "or", "'"],
    },
    Row {
        case: "the same query string with the sensitivity written out as HIGH",
        detects: Detects::Sqli(Some("HIGH"), "HIGH"),
        component: Component::QueryString,
        carried: "id=1' or '1'='1",
        matched_data: &["'", "or", "'"],
    },
    Row {
        case: "an unambiguous fragment at the LOW sensitivity",
        detects: Detects::Sqli(Some("LOW"), "LOW"),
        component: Component::QueryString,
        carried: "id=1 union select password",
        matched_data: &["union", "select"],
    },
    Row {
        case: "a one-fragment signature in a single header",
        detects: Detects::Sqli(None, "HIGH"),
        component: Component::SingleHeader,
        carried: "x' AND (SELECT 1 FROM information_schema.tables)='1",
        matched_data: &["information_schema"],
    },
    Row {
        case: "SQL injection in the body",
        detects: Detects::Sqli(Some("LOW"), "LOW"),
        component: Component::Body,
        carried: "name=admin'--",
        matched_data: &["'", "--"],
    },
    Row {
        case: "SQL injection in the path",
        detects: Detects::Sqli(None, "HIGH"),
        component: Component::UriPath,
        carried: "/orders/1;drop table users",
        matched_data: &[";", "drop"],
    },
    Row {
        case: "script injected into the query string",
        detects: Detects::Xss,
        component: Component::QueryString,
        carried: "q=<script>alert(1)</script>",
        matched_data: &["<script"],
    },
    Row {
        case: "script injected into a single header",
        detects: Detects::Xss,
        component: Component::SingleHeader,
        carried: "<IMG SRC=x onerror=alert(1)>",
        matched_data: &["onerror="],
    },
    Row {
        case: "a rule that compares the component as a whole reports no match details",
        detects: Detects::Nothing,
        component: Component::QueryString,
        carried: "id=1' or '1'='1",
        matched_data: &[],
    },
];

impl Row {
    /// The `Statement` the blocking rule carries.
    fn statement(&self) -> Value {
        let field = self.component.field();
        let transformations = json!([{ "Priority": 0, "Type": "NONE" }]);
        match self.detects {
            Detects::Sqli(level, _) => {
                let mut statement = json!({
                    "FieldToMatch": field,
                    "TextTransformations": transformations,
                });
                if let Some(level) = level {
                    statement["SensitivityLevel"] = json!(level);
                }
                json!({ "SqliMatchStatement": statement })
            }
            Detects::Xss => json!({
                "XssMatchStatement": {
                    "FieldToMatch": field,
                    "TextTransformations": transformations,
                }
            }),
            Detects::Nothing => json!({
                "ByteMatchStatement": {
                    "SearchString": base64_of(self.carried),
                    "FieldToMatch": field,
                    "TextTransformations": transformations,
                    "PositionalConstraint": "EXACTLY",
                }
            }),
        }
    }

    /// What the decision must report as the match details of the rule that terminated it:
    /// one entry for a detection, and none at all for a statement that detects nothing in a
    /// component.
    fn reported(&self) -> Vec<(&'static str, Option<&'static str>, &'static str, Vec<String>)> {
        let data: Vec<String> = self
            .matched_data
            .iter()
            .map(|one| (*one).to_string())
            .collect();
        match self.detects {
            Detects::Sqli(_, reported) => vec![(
                SQL_INJECTION_CONDITION,
                Some(reported),
                self.component.location(),
                data,
            )],
            Detects::Xss => vec![(XSS_CONDITION, None, self.component.location(), data)],
            Detects::Nothing => Vec::new(),
        }
    }
}

/// RULE: see the module docs — the rule that terminated the evaluation reports what its
/// injection detection found in the request, and a rule that detects nothing in a component
/// reports nothing.
#[tokio::test]
async fn a_terminating_injection_detection_reports_what_it_found() {
    let (waf, engine) = Waf::sharing_engine();
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let name = format!("injection-{index}");
        let created = waf
            .ok(
                "CreateWebACL",
                json!({
                    "Name": &name,
                    "Scope": SCOPE,
                    "DefaultAction": { "Allow": {} },
                    "VisibilityConfig": visibility(&name),
                    "Rules": [{
                        "Name": BLOCKING_RULE,
                        "Priority": 0,
                        "Statement": row.statement(),
                        "Action": { "Block": {} },
                        "VisibilityConfig": visibility(BLOCKING_RULE),
                    }],
                }),
            )
            .await;
        let web_acl = created["Summary"]["ARN"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: CreateWebACL must answer Summary.ARN"))
            .to_string();
        let stage = stage_arn(&name);
        waf.ok(
            "AssociateWebACL",
            json!({ "WebACLArn": &web_acl, "ResourceArn": &stage }),
        )
        .await;

        let request = row.component.carrying(row.carried);
        let decision = edge::decide(&*engine, &stage, &request).unwrap_or_else(|| {
            panic!("case {case:?}: the associated web ACL must decide the request")
        });
        // Every row's rule terminates the request, so the details reported are that rule's.
        assert_eq!(
            decision.rule_name.as_deref(),
            Some(BLOCKING_RULE),
            "case {case:?}: expected the rule to terminate the evaluation, got {decision:?}"
        );
        let reported: Vec<(&str, Option<&str>, &str, Vec<String>)> = decision
            .terminating_match_details
            .iter()
            .map(|detail| {
                (
                    detail.condition_type,
                    detail.sensitivity_level.as_deref(),
                    detail.location,
                    detail.matched_data.clone(),
                )
            })
            .collect();
        let expected: Vec<(&str, Option<&str>, &str, Vec<String>)> = row.reported();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the match details {expected:?}, got {reported:?}"
        );
        // The matched data is text OF the component the match was found in, so a reader can
        // find it there.
        for detail in &decision.terminating_match_details {
            let component = row.carried.to_ascii_lowercase();
            for matched in &detail.matched_data {
                assert!(
                    component.contains(matched.as_str()),
                    "case {case:?}: expected the matched data {matched:?} to be text of the \
                     component {component:?}"
                );
            }
        }
    }
}
