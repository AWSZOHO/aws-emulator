// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the REQUEST HEADER LINES a deployed stage delivers to the
//! integration: the map `$input.params().header` names them under.
//!
//! RULE: every header line a request carried is visible to a mapping template of the call,
//! keyed by the name of that line — `$input.params()` "returns a map of all request
//! parameters", and a header is one of the three sources it carries. The transport this
//! emulator is reached over folds field names to lower case before a request gets here (an
//! HTTP field name compares case-insensitively), so the spelling the map carries is the
//! CANONICAL one for the name — each `-`-separated token capitalized, the form a field name is
//! written in on the wire — while every LOOKUP by name stays case-insensitive.
//!
//! Every case drives the real wire path — an HTTP request through the multi-service router
//! into the mounted service, on the api's own invoke host — with the control plane driven
//! through the same emulator ([`Gateway`]), so what is asserted is what a client of the
//! published invoke URL reads.
//!
//! The rows span what the rule generalises over: HOW MANY lines the request sent and in WHICH
//! spelling it sent each (a canonical name, the same name in lower case, the same name in
//! upper case), and the SPELLING a template then looks one up by.

use serde_json::json;

use crate::execute_api_data_plane::{
    deploy, integration_response, invoke, json_template, method_response, put_integration,
    put_method,
};
use crate::rest_api_lifecycle::{create_api, resource_under, Gateway};

/// The stage every case deploys to.
const STAGE: &str = "live";

/// The resource the method sits on.
const RESOURCE: &str = "pads";

/// The response template every case renders: the NAMES the map carries, joined as the
/// language renders a collection, and the value one case-insensitive lookup of a pad line
/// resolves.
const HEADER_TEMPLATE: &str = concat!(
    r#"{"names":"$input.params().header.keySet()","#,
    r#""lower":"$input.params('x-pad-1')","#,
    r#""upper":"$input.params('X-PAD-1')","#,
    r#""canonical":"$input.params().header.get('X-Pad-1')"}"#,
);

/// One row: the header lines the request sends, and the names the template must then report.
struct Row {
    case: &'static str,
    /// The header lines sent, as `(name, value)`.
    sent: &'static [(&'static str, &'static str)],
    /// Every pad name the map must carry, in the order the rendered collection holds them
    /// (sorted, as the map is).
    reported: &'static [&'static str],
}

#[tokio::test]
async fn every_request_header_line_reaches_the_integration_under_its_canonical_name() {
    let rows = [
        Row {
            case: "one line sent in the canonical spelling",
            sent: &[("X-Pad-1", "one")],
            reported: &["X-Pad-1"],
        },
        Row {
            case: "the same line sent in lower case",
            sent: &[("x-pad-1", "one")],
            reported: &["X-Pad-1"],
        },
        Row {
            case: "the same line sent in upper case",
            sent: &[("X-PAD-1", "one")],
            reported: &["X-Pad-1"],
        },
        Row {
            case: "several lines, one of them the looked-up one",
            sent: &[("X-Pad-1", "one"), ("x-pad-2", "two"), ("X-PAD-3", "three")],
            reported: &["X-Pad-1", "X-Pad-2", "X-Pad-3"],
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let gateway = Gateway::new();
        let (api, root) = create_api(&gateway, &format!("header-lines-{index}")).await;
        let resource = resource_under(&gateway, &api, &root, RESOURCE).await;
        put_method(
            &gateway,
            &api,
            &resource,
            "GET",
            json!({ "authorizationType": "NONE" }),
        )
        .await;
        put_integration(
            &gateway,
            &api,
            &resource,
            "GET",
            json!({
                "type": "MOCK",
                "requestTemplates": { "application/json": r#"{"statusCode": 200}"# },
            }),
        )
        .await;
        method_response(&gateway, &api, &resource, "GET", "200", json!({})).await;
        integration_response(
            &gateway,
            &api,
            &resource,
            "GET",
            "200",
            json!({ "responseTemplates": json_template(HEADER_TEMPLATE) }),
        )
        .await;
        deploy(&gateway, &api, STAGE).await;

        let answered = invoke(
            &gateway,
            &api,
            "GET",
            &format!("/{STAGE}/{RESOURCE}"),
            row.sent,
        )
        .await;
        assert_eq!(
            answered.status, 200,
            "case {:?}: expected the integration's own 200, got {} with {:?}",
            row.case, answered.status, answered.body
        );
        let served: serde_json::Value = serde_json::from_str(&answered.body).unwrap_or_else(|_| {
            panic!(
                "case {:?}: expected a JSON body, got {:?}",
                row.case, answered.body
            )
        });
        let names = served["names"].as_str().unwrap_or_default();
        for reported in row.reported {
            assert!(
                names.contains(reported),
                "case {:?}: expected the header map to carry {reported:?}, got {names:?}",
                row.case
            );
        }
        // The value of the looked-up line, reached in three spellings: a header name is
        // case-insensitive, so each resolves the one value the request sent.
        for member in ["lower", "upper", "canonical"] {
            assert_eq!(
                served[member],
                json!("one"),
                "case {:?}: expected the {member} spelling to resolve the value sent, got {:?}",
                row.case,
                answered.body
            );
        }
    }
}
