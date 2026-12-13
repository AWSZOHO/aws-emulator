// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH REQUESTS a deployed stage's response cache answers: the methods
//! whose responses a cluster holds, and the values its key tells apart.
//!
//! RULES, each over a table of inputs rather than one recorded call:
//!
//! * only a CACHEABLE request is answered from the stage's cluster. A cache answers a later
//!   request with an earlier one's response, which is only right where the request does not
//!   change what it addresses: the safe methods (`GET`, `HEAD`) are the ones whose responses
//!   are cacheable, while a `POST`, `PUT`, `PATCH` or `DELETE` acts, so its response says what
//!   that act did and reaching its integration every time is the only correct answer. The
//!   decision is about the verb the CLIENT sent, so one `ANY` method serving both is cached
//!   for one and not the other;
//! * a cache key tells two values of a `cacheKeyParameters` entry apart EXACTLY: the values
//!   `?tag=Blue` and `?tag=blue` are two entries, because a query-string value is the
//!   caller's data and nothing about it compares case-insensitively.
//!
//! What makes a cache hit OBSERVABLE: the method's `MOCK` integration ANSWERS its own rendered
//! request, so rewriting that answer through `UpdateIntegration` and redeploying changes what a
//! request the INTEGRATION serves reads while leaving whatever the cluster already holds
//! untouched. A request answered from the cluster therefore reads the first answer and one the
//! integration serves reads the rewritten one — told apart by what the client reads, not by
//! anything the test knows about the store.
//!
//! Every case drives the real wire path — an HTTP request through the multi-service router
//! into the mounted service, on the api's own invoke host — with the control plane driven
//! through the same emulator ([`Gateway`]).

use serde_json::{json, Value};

use crate::execute_api_data_plane::{
    deploy, integration_response, invoke, json_template, method_response, put_integration,
    put_method,
};
use crate::rest_api_lifecycle::{create_api, resource_under, Gateway};
use crate::stage_response_cache::settled_cluster;

/// The stage every case deploys to, which carries the cache cluster: "a cache cluster must be
/// enabled on the stage for responses to be cached" (`MethodSetting$cachingEnabled`).
const STAGE: &str = "cached";

/// The resource the cached method sits on.
const RESOURCE: &str = "items";

/// The verb the one method is PUT ON: the catch-all, so one deployed method serves every verb
/// a row sends and the rows differ only in the verb the CLIENT sent.
const ANY_METHOD: &str = "ANY";

/// The query-string parameter the integration names as its one cache key parameter.
const TAG_PARAMETER: &str = "method.request.querystring.tag";

/// The serial the integration answers while the cluster is being filled, and the serial it
/// answers once that answer has been rewritten.
const FIRST: &str = "first";
const SECOND: &str = "second";

/// The response template the method carries: it renders the serial the INTEGRATION answered,
/// so what a client reads says which answer was mapped.
const ECHO_TEMPLATE: &str = r#"{"serial":"$input.path('$.serial')"}"#;

/// The body [`ECHO_TEMPLATE`] renders for `serial`.
fn body_of(serial: &str) -> String {
    format!("{{\"serial\":\"{serial}\"}}")
}

/// The `requestTemplates` of a `MOCK` whose answer carries `serial`: a `MOCK` is "for testing
/// without actually invoking the backend" (`IntegrationType`), so its rendered integration
/// REQUEST is what it answers.
fn answers(serial: &str) -> Value {
    json!({ "application/json": format!("{{\"statusCode\":200,\"serial\":\"{serial}\"}}") })
}

/// One api carrying `ANY /items` on a `MOCK` answering [`FIRST`], deployed to [`STAGE`] with a
/// settled cache cluster and caching turned on for every method of the stage; answers the api
/// id and the resource the method sits on.
async fn cached_api(gateway: &Gateway, name: &str, key_parameters: bool) -> (String, String) {
    let (api, root) = create_api(gateway, name).await;
    let resource = resource_under(gateway, &api, &root, RESOURCE).await;
    put_method(
        gateway,
        &api,
        &resource,
        ANY_METHOD,
        json!({
            "authorizationType": "NONE",
            "requestParameters": { TAG_PARAMETER: false },
        }),
    )
    .await;
    let mut integration = json!({ "type": "MOCK", "requestTemplates": answers(FIRST) });
    if key_parameters {
        integration["cacheKeyParameters"] = json!([TAG_PARAMETER]);
    }
    put_integration(gateway, &api, &resource, ANY_METHOD, integration).await;
    method_response(gateway, &api, &resource, ANY_METHOD, "200", json!({})).await;
    integration_response(
        gateway,
        &api,
        &resource,
        ANY_METHOD,
        "200",
        json!({ "responseTemplates": json_template(ECHO_TEMPLATE) }),
    )
    .await;
    let deployed = gateway
        .call(
            "POST",
            &format!("/restapis/{api}/deployments"),
            Some(json!({
                "stageName": STAGE,
                "cacheClusterEnabled": true,
                "cacheClusterSize": "0.5"
            })),
        )
        .await;
    assert_eq!(
        deployed.status, 201,
        "case CreateDeployment({name}): expected 201, got {} with {:?}",
        deployed.status, deployed.body
    );
    settled_cluster(gateway, &api, STAGE, name).await;
    // Caching on for every method of the stage, at the documented default TTL — long enough
    // that nothing here waits for an entry to expire.
    let patched = gateway
        .call(
            "PATCH",
            &format!("/restapis/{api}/stages/{STAGE}"),
            Some(json!({
                "patchOperations": [
                    { "op": "replace", "path": "/*/*/caching/enabled", "value": "true" },
                    { "op": "replace", "path": "/*/*/caching/ttlInSeconds", "value": "300" },
                ]
            })),
        )
        .await;
    assert_eq!(
        patched.status, 200,
        "case UpdateStage({name}): expected 200, got {} with {:?}",
        patched.status, patched.body
    );
    (api, resource)
}

/// Rewrite what the method's integration ANSWERS to `serial` and redeploy, so a request the
/// INTEGRATION serves from now on reads that answer.
async fn rewrite_answer(gateway: &Gateway, api: &str, resource: &str, case: &str, serial: &str) {
    let patched = gateway
        .call(
            "PATCH",
            &format!("/restapis/{api}/resources/{resource}/methods/{ANY_METHOD}/integration"),
            Some(json!({
                "patchOperations": [{
                    "op": "replace",
                    "path": "/requestTemplates/application~1json",
                    "value": answers(serial)["application/json"]
                }]
            })),
        )
        .await;
    assert_eq!(
        patched.status, 200,
        "case {case}: expected 200 from UpdateIntegration, got {} with {:?}",
        patched.status, patched.body
    );
    deploy(gateway, api, STAGE).await;
}

#[tokio::test]
async fn only_a_cacheable_request_is_answered_from_the_stages_cluster() {
    // Rows differ along the verb the CLIENT sent: the two safe methods, whose responses a
    // cluster may hold, and each method that ACTS, whose response it may not.
    let rows: &[(&str, &str, bool)] = &[
        ("a GET, the cacheable method", "GET", true),
        ("a HEAD, which is a GET without the body", "HEAD", true),
        ("a POST, which acts", "POST", false),
        ("a PUT, which acts", "PUT", false),
        ("a PATCH, which acts", "PATCH", false),
        ("a DELETE, which acts", "DELETE", false),
    ];

    for (index, (case, verb, cached)) in rows.iter().enumerate() {
        let gateway = Gateway::new();
        let (api, resource) = cached_api(&gateway, &format!("cacheable-{index}"), false).await;
        let path = format!("/{STAGE}/{RESOURCE}");

        let filled = invoke(&gateway, &api, verb, &path, &[]).await;
        assert_eq!(
            filled.body,
            body_of(FIRST),
            "case {case}: expected the integration's own body first, got {:?}",
            filled.body
        );
        rewrite_answer(&gateway, &api, &resource, case, SECOND).await;

        let again = invoke(&gateway, &api, verb, &path, &[]).await;
        let expected = if *cached { FIRST } else { SECOND };
        assert_eq!(
            again.body,
            body_of(expected),
            "case {case}: expected the {} answer, got {:?}",
            if *cached { "held" } else { "integration's fresh" },
            again.body
        );
    }
}

#[tokio::test]
async fn a_cache_key_tells_two_query_values_apart_exactly() {
    // Rows differ along the value the second request sends for the one cache key parameter:
    // the same value, the same letters in another case, another value, and no value at all.
    let rows: &[(&str, Option<&str>, bool)] = &[
        ("the same value", Some("Blue"), true),
        ("the same letters in another case", Some("blue"), false),
        ("the same letters in upper case", Some("BLUE"), false),
        ("another value", Some("Green"), false),
        ("no value for the parameter at all", None, false),
    ];

    for (index, (case, second, held)) in rows.iter().enumerate() {
        let gateway = Gateway::new();
        let (api, resource) = cached_api(&gateway, &format!("cache-key-{index}"), true).await;
        let path = format!("/{STAGE}/{RESOURCE}");

        let filled = invoke(&gateway, &api, "GET", &format!("{path}?tag=Blue"), &[]).await;
        assert_eq!(
            filled.body,
            body_of(FIRST),
            "case {case}: expected the integration's own body first, got {:?}",
            filled.body
        );
        rewrite_answer(&gateway, &api, &resource, case, SECOND).await;

        let target = match second {
            Some(value) => format!("{path}?tag={value}"),
            None => path.clone(),
        };
        let again = invoke(&gateway, &api, "GET", &target, &[]).await;
        let expected = if *held { FIRST } else { SECOND };
        assert_eq!(
            again.body,
            body_of(expected),
            "case {case}: expected the {} answer for {target:?}, got {:?}",
            if *held { "held" } else { "integration's fresh" },
            again.body
        );
        // ... and the entry the first value filled is still the first value's: the second
        // request neither read it nor replaced it.
        let original = invoke(&gateway, &api, "GET", &format!("{path}?tag=Blue"), &[]).await;
        assert_eq!(
            original.body,
            body_of(FIRST),
            "case {case}: expected the entry ?tag=Blue filled to be held still, got {:?}",
            original.body
        );
    }
}
