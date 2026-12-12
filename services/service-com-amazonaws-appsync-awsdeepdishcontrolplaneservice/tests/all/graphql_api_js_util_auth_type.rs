// SPDX-License-Identifier: CC0-1.0

//! `util.authType()` as an APPSYNC_JS resolver reaches it, driven over the address the API
//! publishes.
//!
//! The rule these cases assert, one level above the recorded request pair it came from:
//!
//! > A resolver asking which authorization mode admitted the request it is resolving is
//! > answered the NAME of that mode — the mode the API's own authorization decided for the
//! > material the call presented, named as AppSync names it — whatever else the API set up and
//! > whichever of its modes the call was of. The field resolves and the response reports no
//! > error for it.
//!
//! The rows span what the rule generalises over: the material the call presented and the mode
//! it therefore resolved to (an API key and SigV4 material), and whether the API set up ONE
//! mode or more than one. The names of the modes no end-to-end row can present material for
//! here — a user pool token, an OpenID Connect token and a Lambda authorizer's decision — are
//! pinned beside them in the service's own catalog
//! (`service::graphql_api::field_auth::authorization_name`).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_api::LOOPBACK_HOST;
use crate::event_api_data_plane::appsync;
use crate::graphql_api_mapping_template_resolvers::{
    emulator, install_schema, try_post_answer, GRAPHQL_PATH, REGION,
};

/// The `runtime` the resolver of this suite names. Source: `AppSyncRuntime`'s own values
/// (`smithy_query(query="shape",shape="AppSyncRuntime,RuntimeName")`).
const RUNTIME: (&str, &str) = ("APPSYNC_JS", "1.0.0");

/// The local data source the resolver resolves against: `NONE` is "There is no data source",
/// so the request half's own payload is the result.
const DATA_SOURCE: &str = "local";

/// The two authorization modes the APIs of this suite set up. Source: `AuthenticationType`'s
/// own values (`smithy_query(query="shape",shape="AuthenticationType")`).
const API_KEY_MODE: &str = "API_KEY";
const IAM_MODE: &str = "AWS_IAM";

/// The names AppSync answers a resolver asking which mode admitted the call. Source: the
/// AppSync resolver-utility reference for `util.authType`, "a String describing the
/// multi-auth type being used by a request".
const API_KEY_NAME: &str = "API Key Authorization";
const IAM_NAME: &str = "IAM Authorization";

/// The field the answer is read under.
const MODE_FIELD: &str = "mode";

/// The schema an API of this suite serves: one field, reachable by either mode the multi-mode
/// API set up.
const SCHEMA: &str = "schema { query: Query }\n\
                      \n\
                      type Query {\n  mode: String @aws_api_key @aws_iam\n}\n";

/// The resolver attached to that field: its response half answers the mode that admitted the
/// request, and nothing of the request itself.
const RESOLVER: &str = "import { util } from '@aws-appsync/utils';\n\
                        export function request(ctx) { return {payload: null}; }\n\
                        export function response(ctx) { return util.authType(); }\n";

/// One created GraphQL API: the address its GraphQL endpoint is served on, and a live key.
struct ModeApi {
    graphql: String,
    api_key: String,
}

#[tokio::test]
async fn a_resolver_reads_the_authorization_mode_that_admitted_the_request() {
    let router = emulator();
    // One API that set up MORE THAN ONE mode, and one that set up a single mode: the rule does
    // not read how many an API has.
    let multi = create_api(&router, "multi", true).await;
    let single = create_api(&router, "single", false).await;

    /// One row: the API the call is made against, the material it presents, and the name the
    /// field must answer.
    struct Row<'a> {
        case: &'static str,
        api: &'a ModeApi,
        mode: &'static str,
        expected: &'static str,
    }
    let rows: Vec<Row> = vec![
        Row {
            case: "an api-key call on an API of two modes",
            api: &multi,
            mode: API_KEY_MODE,
            expected: API_KEY_NAME,
        },
        Row {
            case: "a sigv4-signed call on the same API",
            api: &multi,
            mode: IAM_MODE,
            expected: IAM_NAME,
        },
        Row {
            case: "an api-key call on an API whose only mode is the key",
            api: &single,
            mode: API_KEY_MODE,
            expected: API_KEY_NAME,
        },
    ];

    for row in &rows {
        let case = row.case;
        let (status, answered) = post(
            case,
            row.api,
            row.mode,
            &json!({"query": format!("query {{ {MODE_FIELD} }}")}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a call the API admits is answered 200, got {status} and {answered}"
        );
        assert_eq!(
            answered["data"][MODE_FIELD],
            json!(row.expected),
            "case {case:?}: expected {:?} under data.{MODE_FIELD}, got {answered}",
            row.expected
        );
        // The field RESOLVED: nothing of the call is reported as an error, which is what a
        // helper the runtime does not publish would have earned.
        assert_eq!(
            answered["errors"].as_array().cloned().unwrap_or_default(),
            Vec::<Value>::new(),
            "case {case:?}: expected no error at all, got {answered}"
        );
    }

    // The two modes of the multi-mode API answer DIFFERENT names, so the answer follows the
    // call's own material rather than the API's configuration.
    assert_ne!(
        API_KEY_NAME, IAM_NAME,
        "case \"the two modes\": the names of two modes must differ"
    );
}

/// Create one API — with `AWS_IAM` as an additional provider when `multi_mode` — install
/// [`SCHEMA`] and the local data source on it, attach [`RESOLVER`] and mint a key.
async fn create_api(router: &MultiServiceRouter, name: &str, multi_mode: bool) -> ModeApi {
    let mut request = json!({
        "name": format!("auth-type-{name}"),
        "authenticationType": API_KEY_MODE,
    });
    if multi_mode {
        request["additionalAuthenticationProviders"] =
            json!([{"authenticationType": IAM_MODE}]);
    }
    let (status, created) = appsync(router, "POST", "/v1/apis", Some(request)).await;
    assert_eq!(status, 200, "CreateGraphqlApi must answer 200, got {created}");
    let api_id = created["graphqlApi"]["apiId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let graphql = crate::graphql_api_endpoint_dns_records::published_authority(
        &created["graphqlApi"],
        "GRAPHQL",
    );
    assert!(
        graphql.starts_with(&format!("{LOOPBACK_HOST}:")),
        "uris.GRAPHQL must be published on an address this emulator serves, got {graphql:?}"
    );
    let (status, key) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/apikeys"),
        Some(json!({"description": "the suite's key"})),
    )
    .await;
    assert_eq!(status, 200, "CreateApiKey must answer 200, got {key}");
    install_schema(router, &api_id, SCHEMA).await;
    let (status, source) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/datasources"),
        Some(json!({"name": DATA_SOURCE, "type": "NONE"})),
    )
    .await;
    assert_eq!(status, 200, "CreateDataSource must answer 200, got {source}");
    let (status, attached) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/types/Query/resolvers"),
        Some(json!({
            "fieldName": MODE_FIELD,
            "kind": "UNIT",
            "dataSourceName": DATA_SOURCE,
            "code": RESOLVER,
            "runtime": {"name": RUNTIME.0, "runtimeVersion": RUNTIME.1},
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateResolver for Query.{MODE_FIELD} must answer 200, got {attached}"
    );
    ModeApi {
        graphql,
        api_key: key["apiKey"]["id"].as_str().unwrap_or_default().to_string(),
    }
}

/// POST one document to the API's published endpoint as a call of `mode`: the API's own key
/// for `API_KEY`, and SigV4 material for `AWS_IAM`.
async fn post(case: &str, api: &ModeApi, mode: &str, body: &Value) -> (u16, Value) {
    let signature = format!(
        "AWS4-HMAC-SHA256 Credential=AKIAEMULATOR/20260101/{REGION}/appsync/aws4_request, \
         SignedHeaders=host, Signature=0000"
    );
    let fields: Vec<(&str, &str)> = match mode {
        IAM_MODE => vec![("authorization", signature.as_str())],
        _ => vec![("x-api-key", api.api_key.as_str())],
    };
    let (status, _fields, document) =
        try_post_answer(case, &api.graphql, GRAPHQL_PATH, "POST", body, &fields)
            .await
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the published GraphQL endpoint {:?} must answer this request",
                    api.graphql
                )
            });
    (status, document)
}
