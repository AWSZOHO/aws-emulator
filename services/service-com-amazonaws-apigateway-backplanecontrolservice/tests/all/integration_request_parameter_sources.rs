// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the SOURCE an integration request parameter is mapped from:
//! `PutIntegration`'s `requestParameters` and `UpdateIntegration`'s patch of them.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The emulator, the request builder, the method and
//! integration helpers and the PATCH wrapper are this crate's existing harness, reused from
//! `rest_api_lifecycle`, `method_integration` and `update_integration`.
//!
//! The RULE under test: "the key is an integration request parameter name and the value is a
//! method request parameter value or static value … The method request parameter value must
//! match the pattern of `method.request.{location}.{name}` … and name must be a valid and
//! unique method request parameter name" (`Integration$requestParameters`), so each mapping
//! names a parameter of the INTEGRATION request —
//! `integration.request.{location}.{name}` over the three locations a request parameter
//! travels in — and a mapping whose SOURCE is a method request parameter maps FROM a
//! parameter of that method. A key that names no integration request parameter, and a source
//! the method has no parameter for, are each refused 400 `BadRequestException` with the
//! mapping validator's own sentence naming the expression, and nothing is stored. A method
//! has a parameter when its own `requestParameters` declare it, or when it is a PATH
//! parameter of the resource's own path template, which every method on that resource carries
//! by construction. A value that is no method request parameter expression at all — a static
//! value in single quotes, a context value, a stage variable — names nothing of the method
//! and is mapped as written.
//!
//! The rows differ along what the rule generalises over: the LOCATION of the source and of
//! the destination (querystring, path, header), whether the method declares the source, how
//! it is declared (by the method, by the resource's path), the kind of value (a mapping
//! expression, a static value, a context value, a stage variable), and which operation wrote
//! the mapping (the put and the patch).

use serde_json::{json, Value};
use service_com_amazonaws_apigateway_backplanecontrolservice::ops::put_method::{
    invalid_mapping_expression, invalid_mapping_expression_parameter,
};

use crate::method_integration::{get_integration, put_integration, resource_with_a_method};
use crate::rest_api_lifecycle::{assert_failure, create_api, Gateway};
use crate::update_integration::update_integration;

/// The code every refusal below carries.
const BAD_REQUEST: &str = "BadRequestException";

/// The integration request parameter every row maps a value ONTO: what a row varies is the
/// SOURCE, so the destination is the same header throughout.
const DESTINATION: &str = "integration.request.header.X-Mapped";

/// The verb the method under test is put under.
const VERB: &str = "GET";

/// The path part of the resource the method hangs off: a path TEMPLATE, so one row can map
/// from the path parameter it declares by construction.
const PATH_PART: &str = "{id}";

/// The path parameter that template declares, as a mapping expression names it.
const PATH_SOURCE: &str = "method.request.path.id";

/// The query-string parameter the method itself declares, as a mapping expression names it.
const DECLARED_QUERY: &str = "method.request.querystring.declared";

/// The header the method itself declares, as a mapping expression names it.
const DECLARED_HEADER: &str = "method.request.header.X-Declared";

/// One row: the source a mapping is written with, and whether the service admits it.
struct Row {
    case: &'static str,
    source: &'static str,
    accepted: bool,
}

/// Every source the rule is asserted over, accepted and refused rows alternating so a
/// refused one is always checked against a mapping an accepted one really stored.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a static value in single quotes",
            source: "'mapped'",
            accepted: true,
        },
        Row {
            case: "a query-string parameter the method declares",
            source: DECLARED_QUERY,
            accepted: true,
        },
        Row {
            case: "a query-string parameter the method does not declare",
            source: "method.request.querystring.notdeclared",
            accepted: false,
        },
        Row {
            case: "a header the method declares",
            source: DECLARED_HEADER,
            accepted: true,
        },
        Row {
            case: "a header the method does not declare",
            source: "method.request.header.X-Undeclared",
            accepted: false,
        },
        Row {
            case: "a path parameter the resource's own template declares",
            source: PATH_SOURCE,
            accepted: true,
        },
        Row {
            case: "a path parameter neither the template nor the method declares",
            source: "method.request.path.other",
            accepted: false,
        },
        Row {
            case: "a context value",
            source: "context.requestId",
            accepted: true,
        },
        Row {
            // A stage variable is a value of the STAGE rather than of the method, so the
            // method's own parameters say nothing about it.
            case: "a stage variable",
            source: "stageVariables.backend",
            accepted: true,
        },
    ]
}

/// The method under test: one `GET` on a resource whose path is a template, declaring one
/// query-string parameter and one header.
async fn method_under_test(gateway: &Gateway, api: &str, root: &str) -> String {
    resource_with_a_method(
        gateway,
        api,
        root,
        PATH_PART,
        VERB,
        json!({ DECLARED_QUERY: true, DECLARED_HEADER: false }),
    )
    .await
}

/// The value `GetIntegration` reports at [`DESTINATION`] now, or `None` when the stored
/// integration carries no such mapping.
async fn mapped_source(gateway: &Gateway, api: &str, resource: &str, case: &str) -> Option<String> {
    let read = get_integration(gateway, api, resource, VERB).await;
    assert_eq!(
        read.status, 200,
        "case {case}: expected 200 from GetIntegration, got {} with {:?}",
        read.status, read.body
    );
    read.body["requestParameters"][DESTINATION]
        .as_str()
        .map(str::to_string)
}

/// The `PutIntegration` body mapping `source` onto [`DESTINATION`].
fn integration_mapping(source: &str) -> Value {
    integration_mapping_to(DESTINATION, source)
}

/// The `PutIntegration` body mapping `source` onto `destination`.
fn integration_mapping_to(destination: &str, source: &str) -> Value {
    json!({
        "type": "HTTP",
        "httpMethod": VERB,
        "uri": "https://example.com/mapped",
        "requestParameters": { destination: source },
    })
}

/// Every destination a mapping is written to, and whether it names a parameter of the
/// integration request: the three locations one travels in, then keys that name no
/// parameter of it — another location, a location with no name, the location alone, a bare
/// header name, and the METHOD side's own expression, which names the source rather than a
/// destination.
fn destinations() -> Vec<(&'static str, bool)> {
    vec![
        ("integration.request.header.X-Mapped", true),
        ("integration.request.querystring.mapped", true),
        ("integration.request.path.id", true),
        ("integration.request.bogus.X", false),
        ("integration.request.body.who", false),
        ("integration.request.header.", false),
        ("integration.request.header", false),
        ("X-Mapped", false),
        ("method.request.header.X-Declared", false),
    ]
}

#[tokio::test]
async fn a_mapping_names_a_parameter_of_the_integration_request() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "mapping-destinations").await;
    let resource = method_under_test(&gateway, &api, &root).await;
    // The source is the same static value throughout, so what each row varies is the KEY.
    let mut stored: Option<String> = None;

    for (destination, accepted) in destinations() {
        let case = format!("a mapping onto {destination:?}");
        let answer = put_integration(
            &gateway,
            &api,
            &resource,
            VERB,
            integration_mapping_to(destination, "'mapped'"),
        )
        .await;

        if accepted {
            assert_eq!(
                answer.status, 201,
                "case {case}: expected 201 from PutIntegration, got {} with {:?}",
                answer.status, answer.body
            );
            stored = Some(destination.to_string());
        } else {
            assert_failure(&answer, 400, BAD_REQUEST, &case);
            let expected = invalid_mapping_expression(destination);
            assert_eq!(
                answer.body["message"].as_str(),
                Some(expected.as_str()),
                "case {case}: expected the message {expected:?}, got {:?}",
                answer.body["message"]
            );
        }

        // The stored record carries exactly the mapping the last accepted row wrote: a
        // refused one leaves the integration as it was.
        let read = get_integration(&gateway, &api, &resource, VERB).await;
        let reported: Option<String> = read.body["requestParameters"]
            .as_object()
            .and_then(|parameters| parameters.keys().next().cloned());
        assert_eq!(
            reported, stored,
            "case {case}: expected the stored mapping key {stored:?}, got {reported:?}"
        );
    }
}

#[tokio::test]
async fn a_put_maps_only_from_a_request_parameter_the_method_has() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "mapping-sources").await;
    let resource = method_under_test(&gateway, &api, &root).await;
    // What the stored integration maps as each row starts: the source the LAST accepted row
    // wrote, so a refused row proves the record was left exactly as it was.
    let mut stored: Option<String> = None;

    for row in rows() {
        let case = row.case;
        let answer = put_integration(
            &gateway,
            &api,
            &resource,
            VERB,
            integration_mapping(row.source),
        )
        .await;

        if row.accepted {
            assert_eq!(
                answer.status, 201,
                "case {case}: expected 201 from PutIntegration, got {} with {:?}",
                answer.status, answer.body
            );
            stored = Some(row.source.to_string());
        } else {
            assert_failure(&answer, 400, BAD_REQUEST, case);
            let expected = invalid_mapping_expression_parameter(row.source);
            assert_eq!(
                answer.body["message"].as_str(),
                Some(expected.as_str()),
                "case {case}: expected the message {expected:?}, got {:?}",
                answer.body["message"]
            );
        }

        let reported = mapped_source(&gateway, &api, &resource, case).await;
        assert_eq!(
            reported, stored,
            "case {case}: expected the stored mapping {stored:?}, got {reported:?}"
        );
    }
}

#[tokio::test]
async fn a_patch_cannot_map_from_a_request_parameter_the_method_has_not() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "patched-mapping-sources").await;
    let resource = method_under_test(&gateway, &api, &root).await;
    let created = put_integration(
        &gateway,
        &api,
        &resource,
        VERB,
        integration_mapping(DECLARED_QUERY),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case PutIntegration(seed): expected 201, got {} with {:?}",
        created.status, created.body
    );

    // The patch path writes the same member under the same rule, over the same set of
    // sources: an accepted one is applied and read back, a refused one leaves the mapping
    // the seed stored.
    let mut stored = DECLARED_QUERY.to_string();
    for row in rows() {
        let case = format!("replace the mapping with {}", row.case);
        let answer = update_integration(
            &gateway,
            &api,
            &resource,
            VERB,
            vec![json!({
                "op": "replace",
                "path": format!("/requestParameters/{DESTINATION}"),
                "value": row.source,
            })],
        )
        .await;

        if row.accepted {
            assert_eq!(
                answer.status, 200,
                "case {case}: expected the modelled 200, got {} with {:?}",
                answer.status, answer.body
            );
            stored = row.source.to_string();
        } else {
            assert_failure(&answer, 400, BAD_REQUEST, &case);
            let expected = invalid_mapping_expression_parameter(row.source);
            assert_eq!(
                answer.body["message"].as_str(),
                Some(expected.as_str()),
                "case {case}: expected the message {expected:?}, got {:?}",
                answer.body["message"]
            );
        }

        let reported = mapped_source(&gateway, &api, &resource, &case).await;
        assert_eq!(
            reported.as_deref(),
            Some(stored.as_str()),
            "case {case}: expected the stored mapping {stored:?}, got {reported:?}"
        );
    }
}
