// SPDX-License-Identifier: CC0-1.0

//! The `Authorizer` records an imported API definition's SECURITY SCHEMES declare, and the
//! methods they then guard.
//!
//! THE RULE UNDER TEST: **a definition whose security schemes carry
//! `x-amazon-apigateway-authorizer` CREATES those authorizers, under the scheme's own name and
//! with the members the extension declares, and every method whose security requirement names
//! such a scheme is imported under the authorization it serves — `CUSTOM` for a Lambda
//! authorizer — naming that record's id; a scheme whose declaration names no authorizer this
//! service can create is reported as a warning and the method that named it is imported
//! open.** The extension is the inverse of what `GetExport` writes for an authorizer of the
//! api, so an imported authorizer is the same record `CreateAuthorizer` writes: `GetAuthorizers`
//! lists it, and the deployed stage then guards the methods that name it — a caller presenting
//! no identity source gets the gateway's `401` `{"message":"Unauthorized"}` without the
//! function being called at all, a caller the authorizer's policy denies gets `403`, and one it
//! allows reaches the method's integration.
//!
//! The rows span what the rule generalises over: the KIND of authorizer the extension declares
//! (`token`, `request`), where its `identitySource` comes from (the extension's own member, and
//! the header the SCHEME itself names), a declaration that cannot become an authorizer at all
//! (one naming no `authorizerUri`) and one naming a kind no `Authorizer` of a REST api has
//! (so the method stays open and the import reports it), and the two operations that import a
//! definition (`ImportRestApi` creating the api, `PutRestApi` restating it over the same api).
//!
//! Why it matters: an api imported from a definition is served with the authorizers that
//! definition declares. Without them every route the document guards is open — the import
//! reports success and the api answers callers it was written to refuse.
//!
//! Only a suite that mounts both services can pin the serving half: the authorizer's function
//! and the run that returns its policy are AWS Lambda's, and the import, the authorizer records
//! and the deployed stage are API Gateway's.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::proxy_event_call_facts::{
    apigw, created_function, emulator, grant, invocation_uri, invoke, member, ECHO_HANDLER, STAGE,
};

/// The function every imported authorizer of this suite names.
const FUNCTION: &str = "imported-authorizer";

/// The schemes the document declares, as the import creates (or reports) them.
const TOKEN_SCHEME: &str = "token-scheme";
const REQUEST_SCHEME: &str = "request-scheme";
const NO_URI_SCHEME: &str = "no-uri-scheme";
const UNSUPPORTED_SCHEME: &str = "unsupported-scheme";

/// The headers those schemes name: the `TOKEN` authorizer reads the one its SCHEME names, and
/// the `REQUEST` authorizer the one its own `identitySource` names.
const TOKEN_HEADER: &str = "Authorization";
const REQUEST_HEADER: &str = "X-Caller";

/// The identity the authorizer's policy allows, and the one it denies.
const ALLOWING: &str = "allow";
const DENYING: &str = "deny";

/// The body the `MOCK` integration behind every imported method answers an admitted call
/// with, so what proves a call reached the method is the integration's own body.
const ADMITTED_BODY: &str = r#"{"served":"by the integration"}"#;

/// The `Method$authorizationType` a method a Lambda authorizer guards carries, and the one a
/// method nothing guards carries.
const CUSTOM: &str = "CUSTOM";
const OPEN: &str = "NONE";

/// The gateway's own answer to a call that presented NO identity source for the authorizer the
/// method names: the function is not called at all.
const UNAUTHORIZED: (u16, &str) = (401, "Unauthorized");

/// The status a call the authorizer's returned policy does not admit is refused at.
const REFUSED_STATUS: u16 = 403;

/// The authorizer's function. It serves both kinds: a `TOKEN` authorizer is handed the single
/// token as `authorizationToken`, and a `REQUEST` one the whole request, so the identity is
/// read from either — and a header name is matched without case, as an HTTP field name
/// compares. Each resource is built from the event's own `methodArn`.
const AUTHORIZER_SOURCE: &str = r#"
def lambda_handler(event, context):
    presented = event.get("authorizationToken") or ""
    for name, value in (event.get("headers") or {}).items():
        if name.lower() in ("authorization", "x-caller") and value:
            presented = value
    arn = event["methodArn"]
    effect = "Allow" if presented == "allow" else "Deny"
    return {
        "principalId": "principal-" + presented,
        "policyDocument": {
            "Version": "2012-10-17",
            "Statement": [
                {"Action": "execute-api:Invoke", "Effect": effect, "Resource": arn}
            ],
        },
    }
"#;

/// The `MOCK` integration every imported operation carries, as API Gateway's own integration
/// extension writes one: what an ADMITTED call is answered with is the api's own records, so
/// the rows vary the authorization and nothing else.
fn mock_integration() -> Value {
    json!({
        "type": "mock",
        "requestTemplates": { "application/json": r#"{"statusCode": 200}"# },
        "responses": {
            "default": {
                "statusCode": "200",
                "responseTemplates": { "application/json": ADMITTED_BODY },
            }
        },
    })
}

/// One operation of the document, guarded by the scheme `scheme`.
fn operation(scheme: &str) -> Value {
    json!({
        "security": [{ scheme: [] }],
        "responses": { "200": { "description": "the admitted answer" } },
        "x-amazon-apigateway-integration": mock_integration(),
    })
}

/// The definition both import operations are given: three guarded paths and the four security
/// schemes behind them.
fn definition(function: &str) -> Value {
    json!({
        "openapi": "3.0.1",
        "info": { "title": "imported-authorizer-extension", "version": "2026-12-09" },
        "paths": {
            "/token": { "get": operation(TOKEN_SCHEME) },
            "/request": { "get": operation(REQUEST_SCHEME) },
            "/open": { "get": operation(NO_URI_SCHEME) },
        },
        "components": {
            "securitySchemes": {
                // A `TOKEN` authorizer, whose identity source is the header the SCHEME names.
                TOKEN_SCHEME: {
                    "type": "apiKey",
                    "name": TOKEN_HEADER,
                    "in": "header",
                    "x-amazon-apigateway-authtype": "custom",
                    "x-amazon-apigateway-authorizer": {
                        "type": "token",
                        "authorizerUri": invocation_uri(function),
                        "authorizerResultTtlInSeconds": 0,
                    },
                },
                // A `REQUEST` authorizer, whose identity source the extension names itself.
                REQUEST_SCHEME: {
                    "type": "apiKey",
                    "name": TOKEN_HEADER,
                    "in": "header",
                    "x-amazon-apigateway-authtype": "custom",
                    "x-amazon-apigateway-authorizer": {
                        "type": "request",
                        "authorizerUri": invocation_uri(function),
                        "identitySource": format!("method.request.header.{REQUEST_HEADER}"),
                        "authorizerResultTtlInSeconds": 0,
                    },
                },
                // A declaration that cannot become an authorizer: a Lambda authorizer with no
                // function to call.
                NO_URI_SCHEME: {
                    "type": "apiKey",
                    "name": TOKEN_HEADER,
                    "in": "header",
                    "x-amazon-apigateway-authtype": "custom",
                    "x-amazon-apigateway-authorizer": { "type": "token" },
                },
                // ...and one naming a kind no authorizer of a REST api is.
                UNSUPPORTED_SCHEME: {
                    "type": "apiKey",
                    "name": TOKEN_HEADER,
                    "in": "header",
                    "x-amazon-apigateway-authtype": "custom",
                    "x-amazon-apigateway-authorizer": { "type": "jwt" },
                },
            }
        },
    })
}

/// The authorizers the api holds, by name.
async fn authorizers(router: &MultiServiceRouter, api: &str) -> Vec<Value> {
    let listed = apigw(
        router,
        "GetAuthorizers",
        "GET",
        &format!("/restapis/{api}/authorizers"),
        None,
        200,
    )
    .await;
    listed
        .get("item")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The `Method` the api holds on `path`'s resource for `GET`.
async fn method_on(router: &MultiServiceRouter, api: &str, path: &str) -> Value {
    let resources = apigw(
        router,
        "GetResources",
        "GET",
        &format!("/restapis/{api}/resources"),
        None,
        200,
    )
    .await;
    let resource = resources
        .get("item")
        .and_then(Value::as_array)
        .and_then(|items| {
            items
                .iter()
                .find(|item| item.get("path").and_then(Value::as_str) == Some(path))
                .cloned()
        })
        .unwrap_or_else(|| panic!("the imported api holds no resource at {path}"));
    let resource = member("GetResources", &resource, "id");
    apigw(
        router,
        "GetMethod",
        "GET",
        &format!("/restapis/{api}/resources/{resource}/methods/GET"),
        None,
        200,
    )
    .await
}

/// One expected authorizer record: the scheme's name, the `Authorizer$type` it carries and the
/// identity source it reads.
struct Expected {
    name: &'static str,
    kind: &'static str,
    identity_source: String,
}

/// RULE: the authorizers a definition's security schemes declare are created, read back, and
/// guard the methods that name them — while a declaration that names no authorizer this service
/// can create leaves its method open and is reported.
#[tokio::test]
async fn an_imported_security_scheme_creates_the_authorizer_it_declares() {
    let router = emulator();
    let function = created_function(&router, FUNCTION, ECHO_HANDLER, AUTHORIZER_SOURCE).await;
    // The grant names no `SourceArn`, so it admits the invocation from every authorizer of
    // every api: WHICH method may obtain a decision is not what this suite varies.
    grant(&router, "the authorizer", FUNCTION, "apigateway-invoke", &[]).await;

    let imported = apigw(
        &router,
        "ImportRestApi",
        "POST",
        "/restapis?mode=import",
        Some(definition(&function)),
        201,
    )
    .await;
    let api = member("ImportRestApi", &imported, "id");

    // What the import could NOT carry over is reported, naming the scheme it is about: one for
    // the declaration with no function to call, one for the kind no authorizer is.
    let warnings = imported
        .get("warnings")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for scheme in [NO_URI_SCHEME, UNSUPPORTED_SCHEME] {
        assert!(
            warnings
                .iter()
                .filter_map(Value::as_str)
                .any(|warning| warning.contains(scheme)),
            "case {scheme:?}: expected the import to report the scheme it could not carry \
             over, got {warnings:?}"
        );
    }

    let expected = [
        Expected {
            name: TOKEN_SCHEME,
            kind: "TOKEN",
            identity_source: format!("method.request.header.{TOKEN_HEADER}"),
        },
        Expected {
            name: REQUEST_SCHEME,
            kind: "REQUEST",
            identity_source: format!("method.request.header.{REQUEST_HEADER}"),
        },
    ];
    let listed = authorizers(&router, &api).await;
    let names: Vec<String> = listed
        .iter()
        .map(|entry| member("GetAuthorizers", entry, "name"))
        .collect();
    let wanted: Vec<String> = expected
        .iter()
        .map(|one| one.name.to_string())
        .collect();
    assert_eq!(
        names, wanted,
        "expected the authorizers the schemes declare, got {names:?}"
    );
    for one in &expected {
        let entry = listed
            .iter()
            .find(|entry| member("GetAuthorizers", entry, "name") == one.name)
            .unwrap_or_else(|| panic!("case {:?}: no authorizer of that name", one.name));
        for (field, want) in [
            ("type", one.kind.to_string()),
            ("identitySource", one.identity_source.clone()),
            ("authorizerUri", invocation_uri(&function)),
            // The label the scheme's own `x-amazon-apigateway-authtype` declares.
            ("authType", "custom".to_string()),
        ] {
            let read = entry.get(field).and_then(Value::as_str).unwrap_or_default();
            assert_eq!(
                read, want,
                "case {:?}: expected {field} {want:?}, got {entry}",
                one.name
            );
        }
        let ttl = entry
            .get("authorizerResultTtlInSeconds")
            .and_then(Value::as_i64);
        assert_eq!(
            ttl,
            Some(0),
            "case {:?}: expected the declared TTL, got {entry}",
            one.name
        );
    }

    // ...and the methods that NAME them are guarded by them, while the one whose scheme
    // declared no authorizer this service could create is open.
    for (path, scheme) in [
        ("/token", Some(TOKEN_SCHEME)),
        ("/request", Some(REQUEST_SCHEME)),
        ("/open", None),
    ] {
        let method = method_on(&router, &api, path).await;
        let authorization = method
            .get("authorizationType")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let named = method.get("authorizerId").and_then(Value::as_str);
        match scheme {
            Some(scheme) => {
                let id = listed
                    .iter()
                    .find(|entry| member("GetAuthorizers", entry, "name") == scheme)
                    .map(|entry| member("GetAuthorizers", entry, "id"))
                    .unwrap_or_default();
                assert_eq!(
                    authorization, CUSTOM,
                    "case {path:?}: expected the method guarded by the authorizer, got {method}"
                );
                assert_eq!(
                    named,
                    Some(id.as_str()),
                    "case {path:?}: expected authorizerId {id:?}, got {method}"
                );
            }
            None => {
                assert_eq!(
                    authorization, OPEN,
                    "case {path:?}: expected the method imported open, got {method}"
                );
                assert_eq!(
                    named, None,
                    "case {path:?}: expected the method to name no authorizer, got {method}"
                );
            }
        }
    }

    // RE-importing the same document over the same api restates what each scheme's name means
    // rather than leaving a second record behind: `PutRestApi` shares the reading, so the
    // authorizers keep their ids.
    let before: Vec<(String, String)> = listed
        .iter()
        .map(|entry| {
            (
                member("GetAuthorizers", entry, "name"),
                member("GetAuthorizers", entry, "id"),
            )
        })
        .collect();
    apigw(
        &router,
        "PutRestApi",
        "PUT",
        &format!("/restapis/{api}?mode=overwrite"),
        Some(definition(&function)),
        200,
    )
    .await;
    let after: Vec<(String, String)> = authorizers(&router, &api)
        .await
        .iter()
        .map(|entry| {
            (
                member("GetAuthorizers", entry, "name"),
                member("GetAuthorizers", entry, "id"),
            )
        })
        .collect();
    assert_eq!(
        after, before,
        "expected the re-imported schemes to restate the same authorizers, got {after:?}"
    );

    // And the deployed stage serves what those records say: the function decides every call,
    // and a call that presents no identity source at all is refused before it is called.
    apigw(
        &router,
        "CreateDeployment",
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "stageName": STAGE })),
        201,
    )
    .await;

    // (case, the path called, the identity header it presents, the status, the body)
    type Row = (&'static str, &'static str, Option<(&'static str, &'static str)>, u16, Option<&'static str>);
    let rows: &[Row] = &[
        (
            "the token authorizer admitting the caller",
            "/token",
            Some((TOKEN_HEADER, ALLOWING)),
            200,
            Some(ADMITTED_BODY),
        ),
        (
            "the token authorizer denying the caller",
            "/token",
            Some((TOKEN_HEADER, DENYING)),
            REFUSED_STATUS,
            None,
        ),
        (
            "no token at all for the method the token authorizer guards",
            "/token",
            None,
            UNAUTHORIZED.0,
            None,
        ),
        (
            "the request authorizer admitting the caller",
            "/request",
            Some((REQUEST_HEADER, ALLOWING)),
            200,
            Some(ADMITTED_BODY),
        ),
        (
            "the request authorizer denying the caller",
            "/request",
            Some((REQUEST_HEADER, DENYING)),
            REFUSED_STATUS,
            None,
        ),
        (
            "no identity source at all for the method the request authorizer guards",
            "/request",
            None,
            UNAUTHORIZED.0,
            None,
        ),
        (
            "the method whose scheme declared no authorizer, which is open",
            "/open",
            None,
            200,
            Some(ADMITTED_BODY),
        ),
    ];
    for (case, path, presented, status, body) in rows {
        let headers: Vec<(&str, &str)> = presented.map(|pair| vec![pair]).unwrap_or_default();
        let answered = invoke(&router, &api, "GET", path, &headers, Bytes::new()).await;
        assert_eq!(
            answered.status,
            *status,
            "case {case:?}: expected HTTP {status}, got {} with {:?}",
            answered.status,
            answered.text()
        );
        match body {
            Some(expected) => assert_eq!(
                answered.text(),
                *expected,
                "case {case:?}: expected the body {expected:?}, got {:?}",
                answered.text()
            ),
            None => {
                let stated = answered.json();
                let message = ["Message", "message"]
                    .iter()
                    .find_map(|name| stated.get(*name).and_then(Value::as_str))
                    .unwrap_or_default()
                    .to_string();
                assert!(
                    !message.is_empty() && answered.text() != ADMITTED_BODY,
                    "case {case:?}: expected the gateway's own refusal, got {:?}",
                    answered.text()
                );
                if *status == UNAUTHORIZED.0 {
                    assert_eq!(
                        message, UNAUTHORIZED.1,
                        "case {case:?}: expected the sentence {:?}, got {:?}",
                        UNAUTHORIZED.1, message
                    );
                }
            }
        }
    }
}
