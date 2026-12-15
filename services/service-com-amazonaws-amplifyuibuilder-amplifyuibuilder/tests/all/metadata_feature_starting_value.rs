// SPDX-License-Identifier: CC0-1.0

//! What `GetMetadata` reports for a UI-builder feature flag nothing has written.
//!
//! `FeaturesMap` is an open `String -> String` map naming no feature and
//! `GetMetadataResponse$features` is `@required`
//! (`smithy_query(query="shape",shape="FeaturesMap")`), so the model publishes no default:
//! the value an unwritten flag reports is a fact about the service, and it is the FLAG'S
//! OWN rather than one the catalogue shares. The two rules under test are:
//!
//! 1. a feature no write has touched reports its own starting value, for every feature of
//!    the catalogue the service holds and for every app environment, whatever else has been
//!    written in that environment;
//! 2. only the feature a write names moves: through a write-and-overwrite sequence the
//!    written feature reports what the last write carried while every other feature of the
//!    catalogue still reports its own starting value.
//!
//! `tests/all/metadata_flags.rs` drives the write/read pair itself; this suite pins what
//! the unwritten side of that map reports.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_amplifyuibuilder_amplifyuibuilder::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service: it is what routes a request here.
const SIGNED_FOR_AMPLIFYUIBUILDER: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/amplifyuibuilder/aws4_request, \
     SignedHeaders=host, Signature=abc";

const ENVIRONMENT: &str = "staging";

/// Every UI-builder feature flag with the value an app environment reports for it until a
/// `PutMetadataFlag` writes one — written out here rather than read from the crate, so this
/// suite PINS the values instead of restating whatever the crate currently holds.
///
/// The flags are the catalogue `GetMetadata` reports and `PutMetadataFlag` accepts; the
/// values are what the service reports for an app environment nothing has written: form
/// generation and the GraphQL data source are offered out of the box, view generation is
/// the legacy counterpart of form generation and is not, and relationship and non-model
/// support are declared per code generation job instead
/// (`smithy_query(query="shape",shape="CodegenFeatureFlags")`), so the metadata of an app
/// environment claims neither until something writes it.
const STARTING_VALUES: [(&str, &str); 5] = [
    ("autoGenerateForms", "true"),
    ("autoGenerateViews", "false"),
    ("isRelationshipSupported", "false"),
    ("isNonModelSupported", "false"),
    ("isGraphQLEnabled", "true"),
];

/// The value this suite expects `feature` to report before anything writes it.
fn starting_value(feature: &str) -> &'static str {
    STARTING_VALUES
        .iter()
        .find(|(name, _)| *name == feature)
        .map(|(_, value)| *value)
        .unwrap_or_else(|| panic!("{feature:?} is outside the catalogue this suite pins"))
}

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "amplifyuibuilder.eu-west-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_AMPLIFYUIBUILDER);
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, body)
}

/// Write one feature flag of an app environment, and answer the status the write got.
async fn write_flag(
    router: &MultiServiceRouter,
    app_id: &str,
    environment: &str,
    feature: &str,
    new_value: &str,
) -> u16 {
    let uri = format!("/app/{app_id}/environment/{environment}/metadata/features/{feature}");
    call(router, "PUT", &uri, Some(json!({"newValue": new_value})))
        .await
        .0
}

/// Write one feature flag, asserting the write was taken.
async fn put_flag(
    router: &MultiServiceRouter,
    case: &str,
    app_id: &str,
    environment: &str,
    feature: &str,
    new_value: &str,
) {
    let status = write_flag(router, app_id, environment, feature, new_value).await;
    assert_eq!(
        status, 204,
        "case {case:?}: writing {feature:?}={new_value:?} must be taken (HTTP 204), got {status}"
    );
}

/// The `features` map one `GetMetadata` answer reports.
async fn reported_features(
    router: &MultiServiceRouter,
    case: &str,
    app_id: &str,
    environment: &str,
) -> Value {
    let uri = format!("/app/{app_id}/environment/{environment}/metadata");
    let (status, body) = call(router, "GET", &uri, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetMetadata must answer HTTP 200, got {status} with {body:?}"
    );
    body["features"].clone()
}

/// Rule 1: every feature of the catalogue nothing has written reports its own starting
/// value, whatever app environment is read and whatever else has been written in it.
#[tokio::test]
async fn an_unwritten_feature_flag_reports_its_own_starting_value() {
    let router = emulator();

    // Rows differ in WHAT the app environment has seen before the read: nothing at all,
    // another environment of an app written elsewhere, an environment named like no other,
    // an environment one flag was written in (the read then covers the four it was not
    // written for), and one a refused write was aimed at.
    let first = STARTING_VALUES[0].0;
    let last = STARTING_VALUES[STARTING_VALUES.len() - 1].0;
    put_flag(&router, "setup", "d1written00", ENVIRONMENT, first, "written").await;
    put_flag(&router, "setup", "d2sibling00", "production", last, "written").await;
    let refused = write_flag(
        &router,
        "d3refused00",
        ENVIRONMENT,
        "someUnknownFeature",
        "true",
    )
    .await;
    assert_eq!(
        refused, 400,
        "setup: a feature outside the catalogue must be refused with HTTP 400, got {refused}"
    );

    let rows: [(&str, &str, &str, &[&str]); 5] = [
        (
            "an app environment nothing has touched",
            "d0fresh0000",
            ENVIRONMENT,
            &[],
        ),
        (
            "an environment of an app written elsewhere",
            "d2sibling00",
            ENVIRONMENT,
            &[],
        ),
        (
            "an environment named like no other",
            "d0fresh0000",
            "my-own-environment",
            &[],
        ),
        (
            "the environment one flag was written in",
            "d1written00",
            ENVIRONMENT,
            &[first],
        ),
        (
            "an app environment a refused write named",
            "d3refused00",
            ENVIRONMENT,
            &[],
        ),
    ];

    for (case, app_id, environment, written) in rows {
        let features = reported_features(&router, case, app_id, environment).await;
        for (feature, expected) in STARTING_VALUES {
            if written.contains(&feature) {
                continue;
            }
            assert_eq!(
                features[feature],
                json!(expected),
                "case {case:?}: the unwritten feature {feature:?} must report {expected:?}, got \
                 {features:?}"
            );
        }
        assert_eq!(
            features.as_object().map(serde_json::Map::len),
            Some(STARTING_VALUES.len()),
            "case {case:?}: GetMetadata must report exactly the catalogue, got {features:?}"
        );
        if written.is_empty() {
            // Nothing was written here, so the whole answer is the starting table: the
            // flags it names and no others, each at its own value.
            let whole: Value = STARTING_VALUES
                .iter()
                .map(|(feature, value)| ((*feature).to_string(), json!(value)))
                .collect::<serde_json::Map<String, Value>>()
                .into();
            assert_eq!(
                features, whole,
                "case {case:?}: an app environment nothing has written reports {whole:?}, got \
                 {features:?}"
            );
        }
    }
}

/// Rule 2: a write-and-overwrite sequence moves only the feature each write names — every
/// other feature of the catalogue still reports its own starting value at every read of the
/// sequence, including the reads after the flag is overwritten.
#[tokio::test]
async fn an_overwrite_sequence_leaves_the_other_flags_at_their_starting_values() {
    // The values one flag is driven through, in order: the two flag spellings either way
    // round (so each flag is driven both off its own starting value and back onto it) and
    // two further forms a caller may write, because `PutMetadataFlagBody$newValue` is a
    // plain `@required` String, not an enum.
    let sequence = ["false", "true", "", "not-a-boolean"];

    let router = emulator();
    for (index, (written_feature, _)) in STARTING_VALUES.iter().enumerate() {
        // Each row writes in its own app environment, so no row writes over another.
        let app_id = format!("d4seq{index}");
        for value in sequence {
            let case = format!("{written_feature} driven to {value:?}");
            put_flag(&router, &case, &app_id, ENVIRONMENT, written_feature, value).await;

            let features = reported_features(&router, &case, &app_id, ENVIRONMENT).await;
            assert_eq!(
                features[*written_feature],
                json!(value),
                "case {case:?}: the written feature must report {value:?}, got {features:?}"
            );
            for (feature, _) in STARTING_VALUES {
                if feature == *written_feature {
                    continue;
                }
                let expected = starting_value(feature);
                assert_eq!(
                    features[feature],
                    json!(expected),
                    "case {case:?}: the unwritten feature {feature:?} must still report \
                     {expected:?}, got {features:?}"
                );
            }
        }
    }
}
