// SPDX-License-Identifier: CC0-1.0

//! The `COGNITO_USER_POOLS` `Authorizer` an imported definition's SECURITY SCHEME declares, and
//! the method it then guards.
//!
//! The RULE the rows assert, one level above the recorded case:
//!
//! > A security scheme carrying `x-amazon-apigateway-authorizer` whose `type` names an Amazon
//! > Cognito user pool authorizer CREATES that authorizer on the imported api, under the
//! > SCHEME's own name: `type` `COGNITO_USER_POOLS`, `providerARNs` the pool ARNs the extension
//! > lists — "a list of the Amazon Cognito user pool ARNs for the `COGNITO_USER_POOLS`
//! > authorizer" — and `identitySource` the extension's own where it states one and otherwise
//! > the request-header mapping expression of the header the scheme itself names, which is what
//! > `Authorizer$identitySource` requires of that type. Every method whose security requirement
//! > names such a scheme is imported under `authorizationType` `COGNITO_USER_POOLS` naming that
//! > record's id, with the requirement's own list as its `authorizationScopes`. A declaration the
//! > member rules would not admit as a record creates nothing, is reported in the import's
//! > warnings, and leaves the method that named it open. The rule is the DEFINITION READER's, so
//! > it holds for both operations that import one.
//!
//! The rows span what that rule generalises over: how the scheme set is spelled (Swagger 2.0's
//! `securityDefinitions`, OpenAPI 3's `components.securitySchemes`), the scheme's own type
//! (`apiKey`, `oauth2`), the case the extension writes its `type` in, where the identity source
//! comes from (the header the scheme names, the extension's own member), how many pools the
//! extension lists, where the security requirement is declared (on the operation, across the
//! document) and whether it lists scopes, the verb and path the method is declared on, and two
//! declarations no `Authorizer` can be made of (an entry naming no user pool, and no pool at
//! all).
//!
//! Why it matters: importing a definition is how an api is provisioned from a template, so an
//! import that drops the pool authorizer deploys every route the document guards open to
//! anonymous callers while reporting success.

use serde_json::{json, Value};
use service_com_amazonaws_apigateway_backplanecontrolservice::state::DEFAULT_AUTHORIZER_RESULT_TTL_SECONDS;

use crate::authorizer_lifecycle::user_pool_arn;
use crate::rest_api_lifecycle::{create_api, page_items, string_member, Gateway};

/// The `Method$authorizationType` of a method an Amazon Cognito user pool authorizer guards, and
/// the one of a method nothing guards.
const COGNITO_USER_POOLS: &str = "COGNITO_USER_POOLS";
const OPEN: &str = "NONE";

/// The `authType` label API Gateway names this KIND of authorization by, which is both the
/// scheme's own `x-amazon-apigateway-authtype` and the record's `authType`.
const AUTHTYPE_COGNITO: &str = "cognito_user_pools";

/// A `providerARNs` entry that names no user pool at all, as a template typo leaves one.
const NOT_A_POOL: &str = "not-an-arn";

/// Where a row declares the security requirement its method is imported under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Declared {
    /// On the operation itself.
    OnTheOperation,
    /// Across the document, which every operation stating none of its own is imported under.
    AcrossTheDocument,
}

/// One row: the definition an import is given, and what the api must hold afterwards.
struct Row {
    case: &'static str,
    /// Swagger 2.0 (`securityDefinitions`) when true, OpenAPI 3
    /// (`components.securitySchemes`) when false.
    swagger: bool,
    /// The name the scheme is declared under, which is the created authorizer's name.
    scheme_name: &'static str,
    /// The scheme's own `type`.
    scheme_type: &'static str,
    /// The header the SCHEME names (`"name": …, "in": "header"`), if any.
    scheme_header: Option<&'static str>,
    /// The `type` the extension states, spelled as the document writes it.
    declared_type: &'static str,
    /// The user pools the extension lists, by pool id.
    pools: &'static [&'static str],
    /// A `providerARNs` entry the extension lists that names no pool.
    stray_pool_arn: Option<&'static str>,
    /// The identity source the extension states itself, if any.
    identity_source: Option<&'static str>,
    /// The scopes the security requirement lists beside the scheme.
    scopes: &'static [&'static str],
    declared: Declared,
    path: &'static str,
    verb: &'static str,
    /// The `identitySource` the created authorizer must carry, or `None` for a declaration no
    /// authorizer is created from — which is also a method imported open.
    expected_identity_source: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        case: "a swagger securityDefinitions scheme naming the Authorization header",
        swagger: true,
        scheme_name: "pool",
        scheme_type: "apiKey",
        scheme_header: Some("Authorization"),
        declared_type: "cognito_user_pools",
        pools: &["us-east-1_first"],
        stray_pool_arn: None,
        identity_source: None,
        scopes: &[],
        declared: Declared::OnTheOperation,
        path: "/me",
        verb: "GET",
        expected_identity_source: Some("method.request.header.Authorization"),
    },
    Row {
        case: "an openapi scheme listing two pools, with the type in upper case and the \
               requirement across the document",
        swagger: false,
        scheme_name: "two-pools",
        scheme_type: "apiKey",
        scheme_header: Some("X-Pool-Token"),
        declared_type: "COGNITO_USER_POOLS",
        pools: &["us-east-1_first", "us-east-1_second"],
        stray_pool_arn: None,
        identity_source: None,
        scopes: &[],
        declared: Declared::AcrossTheDocument,
        path: "/orders",
        verb: "POST",
        expected_identity_source: Some("method.request.header.X-Pool-Token"),
    },
    Row {
        case: "an oauth2 scheme whose extension names its own identity source, required with \
               scopes",
        swagger: false,
        scheme_name: "scoped-pool",
        scheme_type: "oauth2",
        scheme_header: None,
        declared_type: "cognito_user_pools",
        pools: &["us-east-1_scoped"],
        stray_pool_arn: None,
        identity_source: Some("method.request.header.Auth"),
        scopes: &["things/read", "things/write"],
        declared: Declared::OnTheOperation,
        path: "/things/{id}",
        verb: "PUT",
        expected_identity_source: Some("method.request.header.Auth"),
    },
    Row {
        case: "an entry of providerARNs that names no user pool",
        swagger: true,
        scheme_name: "stray-arn",
        scheme_type: "apiKey",
        scheme_header: Some("Authorization"),
        declared_type: "cognito_user_pools",
        pools: &["us-east-1_first"],
        stray_pool_arn: Some(NOT_A_POOL),
        identity_source: None,
        scopes: &[],
        declared: Declared::OnTheOperation,
        path: "/stray",
        verb: "GET",
        expected_identity_source: None,
    },
    Row {
        case: "an extension listing no pool at all",
        swagger: false,
        scheme_name: "no-pools",
        scheme_type: "apiKey",
        scheme_header: Some("Authorization"),
        declared_type: "cognito_user_pools",
        pools: &[],
        stray_pool_arn: None,
        identity_source: None,
        scopes: &[],
        declared: Declared::OnTheOperation,
        path: "/unpooled",
        verb: "DELETE",
        expected_identity_source: None,
    },
];

/// The `providerARNs` a row's extension lists, in the order it writes them.
fn provider_arns(row: &Row) -> Vec<String> {
    let mut listed: Vec<String> = row.pools.iter().map(|pool| user_pool_arn(pool)).collect();
    if let Some(stray) = row.stray_pool_arn {
        listed.push(stray.to_string());
    }
    listed
}

/// The security scheme a row declares, with the authorizer extension it carries.
fn scheme(row: &Row) -> Value {
    let mut declared = json!({
        "type": row.scheme_type,
        "x-amazon-apigateway-authtype": AUTHTYPE_COGNITO,
    });
    let members = declared
        .as_object_mut()
        .expect("the scheme is written as an object");
    if let Some(header) = row.scheme_header {
        members.insert("name".to_string(), json!(header));
        members.insert("in".to_string(), json!("header"));
    }
    let mut extension = json!({
        "type": row.declared_type,
        "providerARNs": provider_arns(row),
    });
    if let (Some(source), Some(stated)) = (row.identity_source, extension.as_object_mut()) {
        stated.insert("identitySource".to_string(), json!(source));
    }
    members.insert(
        "x-amazon-apigateway-authorizer".to_string(),
        extension,
    );
    declared
}

/// The definition document a row is imported from.
fn definition(row: &Row) -> String {
    let requirement = json!([{ row.scheme_name: row.scopes }]);
    let mut operation = json!({ "responses": { "200": { "description": "ok" } } });
    if row.declared == Declared::OnTheOperation {
        operation["security"] = requirement.clone();
    }
    let mut document = if row.swagger {
        json!({
            "swagger": "2.0",
            "info": { "title": row.case, "version": "2026-12-09" },
            "securityDefinitions": { row.scheme_name: scheme(row) },
        })
    } else {
        json!({
            "openapi": "3.0.1",
            "info": { "title": row.case, "version": "2026-12-09" },
            "components": { "securitySchemes": { row.scheme_name: scheme(row) } },
        })
    };
    if row.declared == Declared::AcrossTheDocument {
        document["security"] = requirement;
    }
    // An OpenAPI path item keys each operation by the lower-case verb it is declared for.
    let operation_key = row.verb.to_lowercase();
    document["paths"] = json!({ row.path: { operation_key: operation } });
    document.to_string()
}

/// The authorizers `api` holds, through that service's own read.
async fn authorizers(gateway: &Gateway, api: &str, case: &str) -> Vec<Value> {
    let answer = gateway
        .call("GET", &format!("/restapis/{api}/authorizers"), None)
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: GetAuthorizers expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    // An EMPTY collection carries no `item` member at all, which is the same claim as an empty
    // list: the api holds no authorizer.
    answer.body["item"].as_array().cloned().unwrap_or_default()
}

/// The method `verb` of the resource at `path` of `api`, read back through that service's own
/// read.
async fn imported_method(gateway: &Gateway, api: &str, path: &str, verb: &str, case: &str) -> Value {
    let listed = gateway
        .call("GET", &format!("/restapis/{api}/resources"), None)
        .await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: GetResources expected 200, got {} with {:?}",
        listed.status, listed.body
    );
    let item = page_items(&listed.body, case)
        .into_iter()
        .find(|item| item["path"].as_str() == Some(path))
        .unwrap_or_else(|| panic!("case {case:?}: expected an imported resource at {path:?}"));
    let resource = string_member(&item, "id", case);
    let read = gateway
        .call(
            "GET",
            &format!("/restapis/{api}/resources/{resource}/methods/{verb}"),
            None,
        )
        .await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: GetMethod({verb}) expected 200, got {} with {:?}",
        read.status, read.body
    );
    read.body
}

/// The warnings an answered import reports; an absent member is no warnings.
fn warnings(body: &Value) -> Vec<String> {
    body["warnings"]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry.as_str().map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Assert the api holds exactly what `row` declares, and that its method is wired to it.
async fn assert_imported(gateway: &Gateway, api: &str, row: &Row, reported: &[String]) {
    let case = row.case;
    let held = authorizers(gateway, api, case).await;
    let method = imported_method(gateway, api, row.path, row.verb, case).await;
    let Some(identity_source) = row.expected_identity_source else {
        // A declaration no record can be made of creates nothing, is reported naming the scheme
        // it is about, and leaves the method that required it open.
        assert!(
            held.is_empty(),
            "case {case:?}: expected no authorizer to be created, got {held:?}"
        );
        assert!(
            reported.iter().any(|warning| warning.contains(row.scheme_name)),
            "case {case:?}: expected the import to report the scheme it could not carry over, \
             got {reported:?}"
        );
        assert_eq!(
            method["authorizationType"].as_str(),
            Some(OPEN),
            "case {case:?}: expected the method imported open, got {method}"
        );
        assert!(
            method["authorizerId"].is_null(),
            "case {case:?}: expected the method to name no authorizer, got {method}"
        );
        return;
    };

    assert_eq!(
        held.len(),
        1,
        "case {case:?}: expected the one authorizer the scheme declares, got {held:?}"
    );
    let entry = &held[0];
    for (member, expected) in [
        ("name", row.scheme_name.to_string()),
        ("type", COGNITO_USER_POOLS.to_string()),
        ("identitySource", identity_source.to_string()),
        ("authType", AUTHTYPE_COGNITO.to_string()),
    ] {
        assert_eq!(
            entry[member].as_str(),
            Some(expected.as_str()),
            "case {case:?}: expected {member} {expected:?}, got {entry}"
        );
    }
    let pools: Vec<String> = entry["providerARNs"]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .filter_map(|arn| arn.as_str().map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        pools,
        provider_arns(row),
        "case {case:?}: expected the pools the extension lists, got {entry}"
    );
    // "If this field is not set, the default value is 300" — the extension states none, so the
    // record carries the documented default, as a created authorizer does.
    assert_eq!(
        entry["authorizerResultTtlInSeconds"].as_i64(),
        Some(i64::from(DEFAULT_AUTHORIZER_RESULT_TTL_SECONDS)),
        "case {case:?}: expected the documented default TTL, got {entry}"
    );
    // ...and the method that required the scheme is guarded BY that record.
    let id = string_member(entry, "id", case);
    assert_eq!(
        method["authorizationType"].as_str(),
        Some(COGNITO_USER_POOLS),
        "case {case:?}: expected the method guarded by the pool authorizer, got {method}"
    );
    assert_eq!(
        method["authorizerId"].as_str(),
        Some(id.as_str()),
        "case {case:?}: expected authorizerId {id:?}, got {method}"
    );
    let scopes: Vec<String> = method["authorizationScopes"]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .filter_map(|scope| scope.as_str().map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default();
    let required: Vec<String> = row.scopes.iter().map(|scope| (*scope).to_string()).collect();
    assert_eq!(
        scopes, required,
        "case {case:?}: expected the requirement's scopes {required:?}, got {method}"
    );
    // Nothing the import could not carry over: a scheme it DID create an authorizer from is not
    // reported, and neither is the method it guards left unsecured.
    assert!(
        !reported
            .iter()
            .any(|warning| warning.contains(row.scheme_name)),
        "case {case:?}: expected no warning about the scheme, got {reported:?}"
    );
}

#[tokio::test]
async fn an_imported_scheme_creates_the_user_pool_authorizer_it_declares() {
    let gateway = Gateway::new();
    for row in ROWS {
        let answer = gateway
            .call_raw("POST", "/restapis?mode=import", &definition(row))
            .await;
        assert_eq!(
            answer.status, 201,
            "case {:?}: ImportRestApi expected 201, got {} with {:?}",
            row.case, answer.status, answer.body
        );
        let api = string_member(&answer.body, "id", row.case);
        assert_imported(&gateway, &api, row, &warnings(&answer.body)).await;
    }
}

#[tokio::test]
async fn the_same_document_put_on_an_api_imports_the_same_authorizer() {
    // `PutRestApi` reads the definition through the same reader as `ImportRestApi`, so what a
    // scheme declares cannot differ between the two.
    let gateway = Gateway::new();
    for row in ROWS {
        let (api, _root) = create_api(&gateway, row.case).await;
        let answer = gateway
            .call_raw(
                "PUT",
                &format!("/restapis/{api}?mode=overwrite"),
                &definition(row),
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "case {:?}: PutRestApi expected 200, got {} with {:?}",
            row.case, answer.status, answer.body
        );
        assert_imported(&gateway, &api, row, &warnings(&answer.body)).await;
    }
}
