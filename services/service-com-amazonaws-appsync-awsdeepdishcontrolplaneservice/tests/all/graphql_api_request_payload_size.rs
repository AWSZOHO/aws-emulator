// SPDX-License-Identifier: CC0-1.0

//! How LARGE a request a GraphQL API's published endpoint reads, driven over the socket that
//! endpoint is served on.
//!
//! The rule these cases assert, one level above the recorded case (one mutation whose variable
//! carries a few hundred kilobytes, which has to be executed):
//!
//! > The only size ceiling the GraphQL endpoint applies to a request is AppSync's own MAXIMUM
//! > REQUEST PAYLOAD, 1 MB. A body up to it is EXECUTED — the document and every variable of it
//! > reaching the resolver whole — and only a body past it is refused at the transport, as the
//! > `413` this endpoint states for a request it did not read. No smaller bound of another plane
//! > of this service gates it, and no size rule of what a resolver then does with the body is
//! > settled here: a write a resolver makes is held to the CALLED service's own limit and
//! > reported as a GraphQL error of the field.
//!
//! The rows span what the rule generalises over: the SIZE of the request body, from a few hundred
//! bytes up to and past the maximum — one sized just past the ceiling a message on this service's
//! event plane is held to, one at the per-item limit of the service a resolver routinely writes
//! through, one exactly AT the maximum payload, and one a single byte past it.
//!
//! What each executed row proves is that the whole body reached the resolver: the field answers
//! the LENGTH of the variable, read inside the resolver's own code, so a body the endpoint
//! truncated or refused cannot pass. The maximum itself is the endpoint's own constant
//! (`service::graphql_api::query::MAX_REQUEST_BYTES`), so the boundary rows cannot drift from
//! what the endpoint enforces.

use serde_json::{json, Value};
use service_com_amazonaws_appsync_awsdeepdishcontrolplaneservice::service::graphql_api::query::MAX_REQUEST_BYTES;
use smithy_server_runtime::MultiServiceRouter;

use crate::event_api::LOOPBACK_HOST;
use crate::event_api_data_plane::appsync;
use crate::graphql_api_mapping_template_resolvers::{
    emulator, install_schema, post_graphql, GraphqlApi,
};

/// The ceiling a message on this service's EVENT plane is held to, which is no bound of this
/// endpoint at all: a row is sized just past it, because a body of that size is well inside the
/// maximum above and has to be executed.
const EVENT_MESSAGE_BYTES: usize = 128 * 1024;

/// The per-item limit of the service a resolver routinely writes a variable through ("the maximum
/// item size in DynamoDB is 400 KB", that service's own quota): a body carrying a variable that
/// large is inside the maximum payload and has to be executed.
const CALLED_SERVICE_ITEM_BYTES: usize = 400 * 1024;

/// The `errorType` and the sentence this endpoint refuses a request it did NOT READ with, beside
/// the status it answers such a request under.
const TOO_LARGE_ERROR_TYPE: &str = "BadRequestException";
const TOO_LARGE_MESSAGE: &str = "This request is larger than this endpoint accepts.";
const TOO_LARGE_STATUS: u16 = 413;

/// The name of the local data source the resolver resolves against: `NONE` is "there is no data
/// source", so the request half's own payload is the result and nothing but this endpoint's own
/// reading of the request is under test.
const DATA_SOURCE: &str = "local";

/// The field every case drives, and the variable it carries the payload in.
const FIELD: &str = "measured";
const VARIABLE: &str = "blob";

/// The schema the API is created with: the field answers how long the variable it was given is.
const SCHEMA: &str = "schema { query: Query }\n\
     \n\
     type Query {\n  measured(blob: String!): Int\n}\n";

/// The resolver's request half: the payload it builds carries the LENGTH of the variable, read
/// inside the resolver's own code, so what the field answers is what reached the resolver.
const CODE: &str = "export function request(ctx) {\n  \
     return { payload: { n: ctx.args.blob.length } };\n}\n\
     \n\
     export function response(ctx) {\n  \
     return ctx.result.n;\n}\n";

/// The `runtime` that resolver is defined under. Source: `AppSyncRuntime`'s own values
/// (`smithy_query(query="shape",shape="AppSyncRuntime,RuntimeName")`).
const RUNTIME: (&str, &str) = ("APPSYNC_JS", "1.0.0");

/// RULE: a body up to AppSync's maximum request payload is executed whole; one past it is refused
/// at the transport.
#[tokio::test]
async fn the_endpoint_reads_a_request_up_to_the_maximum_request_payload() {
    let router = emulator();
    let api = create_api(&router).await;

    /// One case: what it is called and how many bytes the whole request body is.
    struct Row<'a> {
        case: &'a str,
        body_bytes: usize,
    }
    // Every row is sized by its DISTANCE from a published bound, so what each case states is the
    // rule's own term rather than a number of one run.
    let rows = [
        Row {
            case: "a small request",
            body_bytes: 512,
        },
        Row {
            case: "just past the ceiling a message on the event plane is held to",
            body_bytes: EVENT_MESSAGE_BYTES + 1,
        },
        Row {
            case: "the per-item limit of the service a resolver writes through",
            body_bytes: CALLED_SERVICE_ITEM_BYTES,
        },
        Row {
            case: "exactly the maximum request payload",
            body_bytes: MAX_REQUEST_BYTES,
        },
        Row {
            case: "one byte past the maximum request payload",
            body_bytes: MAX_REQUEST_BYTES + 1,
        },
    ];

    for row in &rows {
        let Row { case, body_bytes } = row;
        let (body, carried) = sized_request(*body_bytes);
        assert_eq!(
            body.to_string().len(),
            *body_bytes,
            "case {case:?}: the case must drive a body of exactly the size it states"
        );
        let (status, answered) = post_graphql(
            case,
            &api,
            &body,
            &[("x-api-key", api.api_key.as_str())],
        )
        .await;
        if *body_bytes > MAX_REQUEST_BYTES {
            assert_eq!(
                (status, answered["errors"][0]["errorType"].as_str()),
                (TOO_LARGE_STATUS, Some(TOO_LARGE_ERROR_TYPE)),
                "case {case:?}: a body past the maximum payload is refused at the transport, \
                 got {status} and {answered}"
            );
            assert_eq!(
                answered["errors"][0]["message"].as_str(),
                Some(TOO_LARGE_MESSAGE),
                "case {case:?}: expected the endpoint's own sentence, got {answered}"
            );
            continue;
        }
        assert_eq!(
            (status, answered.get("errors")),
            (200, None),
            "case {case:?}: a body of {body_bytes} bytes is inside the maximum payload and must \
             be executed, got {status} and {answered}"
        );
        assert_eq!(
            answered["data"][FIELD].as_u64(),
            Some(carried as u64),
            "case {case:?}: the resolver must be handed the whole variable, got {answered}"
        );
    }
}

/// One request body of exactly `body_bytes` bytes, and how long the variable it carries is: the
/// document and the envelope are fixed, so the variable takes up whatever is left.
///
/// The filler is one ASCII character, which JSON writes as one byte, so the body's length is the
/// envelope's plus the variable's.
fn sized_request(body_bytes: usize) -> (Value, usize) {
    let document =
        format!("query M(${VARIABLE}: String!) {{ {FIELD}({VARIABLE}: ${VARIABLE}) }}");
    let envelope = json!({"query": &document, "variables": {VARIABLE: ""}})
        .to_string()
        .len();
    let carried = body_bytes.saturating_sub(envelope);
    (
        json!({"query": &document, "variables": {VARIABLE: "q".repeat(carried)}}),
        carried,
    )
}

/// Create the `API_KEY` API with [`SCHEMA`], the `NONE` data source and the one resolver every
/// case drives, and answer what a case drives it through.
async fn create_api(router: &MultiServiceRouter) -> GraphqlApi {
    let (status, created) = appsync(
        router,
        "POST",
        "/v1/apis",
        Some(json!({"name": "payloads", "authenticationType": "API_KEY"})),
    )
    .await;
    assert_eq!(status, 200, "CreateGraphqlApi must answer 200, got {created}");
    let api = &created["graphqlApi"];
    let api_id = api["apiId"].as_str().unwrap_or_default().to_string();
    let graphql = crate::graphql_api_endpoint_dns_records::published_authority(api, "GRAPHQL");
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
    let (status, resolver) = appsync(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/types/Query/resolvers"),
        Some(json!({
            "fieldName": FIELD,
            "kind": "UNIT",
            "dataSourceName": DATA_SOURCE,
            "code": CODE,
            "runtime": {"name": RUNTIME.0, "runtimeVersion": RUNTIME.1},
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateResolver for Query.{FIELD} must answer 200, got {resolver}"
    );
    GraphqlApi {
        api_id,
        graphql,
        api_key: key["apiKey"]["id"].as_str().unwrap_or_default().to_string(),
    }
}
