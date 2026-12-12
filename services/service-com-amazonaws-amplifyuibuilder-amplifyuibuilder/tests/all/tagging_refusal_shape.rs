// SPDX-License-Identifier: CC0-1.0

//! How a refusal of an ARN-addressed TAGGING call is shaped, and how it differs from a
//! refusal of one of this service's own app-environment resource calls.
//!
//! The RULE under test: the three operations the model binds to `/tags/{resourceArn}`
//! (`smithy_query(query="operation",operation="ListTagsForResource,TagResource,UntagResource")`)
//! are served by the tagging layer AWS fronts every service's tag API with, so a refusal of
//! one of them
//!
//! * NAMES a shape in the `x-amzn-errortype` header — the header restJson1 resolves an error
//!   shape from — and that shape is the one THAT layer declares for the class, which for an
//!   absent resource is its own `NotFoundException` rather than the
//!   `ResourceNotFoundException` this service's model declares; the body carries the
//!   exception's own members alone, with no `__type` / `code` / `Code` discriminator; and
//! * answers an ARN whose id names no resource of its collection with the ONE fixed sentence
//!   that layer states for an absent resource, which interpolates nothing from the request
//!   (no ARN, no app id, no resource id).
//!
//! A refusal of one of this service's own resource calls is unchanged: it names no shape in
//! either place, so a client classifies it by status, and it keeps that class's own literal.
//!
//! The rows span what the rule generalises over: the OPERATION (the tag reader, the write
//! and the removal), the resource KIND the ARN addresses (every collection this service
//! names a tagged record under), the FORM of an id that resolves nowhere (a uuid nothing
//! created, an id that is no uuid, the id of a resource that was deleted, and an ARN that
//! names no collection of this service at all), and the CLASS of the refusal (absent, 404;
//! the wrong scope, 400).
//!
//! Each suite in this crate carries its own request harness, so this one does too — this one
//! reads the response HEADERS, which the tagging suite's harness does not.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_amplifyuibuilder_amplifyuibuilder::state::{
    ITEM_NOT_FOUND_MESSAGE, ITEM_TO_DELETE_NOT_FOUND_MESSAGE, TAGGED_RESOURCE_NOT_FOUND_MESSAGE,
    WRONG_SCOPE_MESSAGE,
};
use service_com_amazonaws_amplifyuibuilder_amplifyuibuilder::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service: it is what routes a request here.
const SIGNED_FOR_AMPLIFYUIBUILDER: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/amplifyuibuilder/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The app and backend environment a case addresses unless it is about addressing another
/// one.
const APP_ID: &str = "d1234abcd";
const ENVIRONMENT: &str = "staging";

/// The region and account elements the ARNs built here carry.
const REGION: &str = "eu-west-1";
const ACCOUNT: &str = "000000000000";

/// The response header restJson1 resolves an error shape from.
const ERROR_TYPE_HEADER: &str = "x-amzn-errortype";

/// The members a JSON error body can carry an error-type discriminator in.
const DISCRIMINATOR_MEMBERS: [&str; 3] = ["__type", "code", "Code"];

/// The collection element of each resource kind's documented ARN form — one per kind of this
/// service whose record holds a tag set (`Component$tags`, `Form$tags`, `Theme$tags`,
/// `CodegenJob$tags`).
const COLLECTIONS: [&str; 4] = ["components", "forms", "themes", "codegen-jobs"];

/// The shapes a refusal of a tagging call names on the wire.
///
/// `NotFoundException` is the not-found shape AWS's shared tagging layer declares, which this
/// service's model does not: recorded behaviour of that layer, which answers an ARN naming no
/// live resource with it (the handler raises the model's own `ResourceNotFoundException`, 404,
/// to pick the status and the message of the class). The wrong-scope refusal keeps the shape
/// the model declares for an invalid input value
/// (`smithy_query(query="operation",operation="ListTagsForResource,TagResource,UntagResource")`:
/// `InvalidParameterException`, 400) — nothing recorded shows that layer naming it
/// differently.
const NOT_FOUND_SHAPE: &str = "NotFoundException";
const INVALID_PARAMETER_SHAPE: &str = "InvalidParameterException";

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the status, the JSON body and the error-type header.
struct Answer {
    status: u16,
    body: Value,
    error_type_header: Option<String>,
}

impl Answer {
    /// The resource id the answer carries, or the empty string.
    fn id(&self) -> String {
        self.body["id"].as_str().unwrap_or_default().to_string()
    }

    /// The `message` the answer carries, in either spelling a JSON error body uses.
    fn message(&self) -> &str {
        ["message", "Message"]
            .iter()
            .find_map(|member| self.body[*member].as_str())
            .unwrap_or_default()
    }

    /// The error-type discriminator the BODY names, or the empty string.
    fn body_error_code(&self) -> &str {
        DISCRIMINATOR_MEMBERS
            .iter()
            .find_map(|member| self.body[*member].as_str())
            .unwrap_or_default()
    }

    /// The bare error SHAPE this answer names in the header — the text an SDK resolves the
    /// shape from, which is what sits before the locator — or the empty string when it names
    /// none.
    fn header_shape(&self) -> &str {
        self.error_type_header
            .as_deref()
            .map(::service_common::error_type_locator::header_shape_named)
            .unwrap_or_default()
    }
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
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
    let error_type_header = response
        .headers()
        .get(ERROR_TYPE_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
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
    Answer {
        status,
        body,
        error_type_header,
    }
}

/// Percent-encode one value the way an SDK encodes a non-greedy `@httpLabel`, so a whole ARN
/// is ONE path segment.
fn encoded(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (byte as char).to_string()
            }
            other => format!("%{other:02X}"),
        })
        .collect()
}

/// The ARN of one resource as the emulator's own account and region name it.
fn arn(collection: &str, app_id: &str, environment: &str, id: &str) -> String {
    format!(
        "arn:aws:amplifyuibuilder:{REGION}:{ACCOUNT}:app/{app_id}/environment/\
         {environment}/{collection}/{id}"
    )
}

/// The collection URI of one resource kind in one app environment.
fn collection_uri(collection: &str, app_id: &str, environment: &str) -> String {
    format!("/app/{app_id}/environment/{environment}/{collection}")
}

/// The create payload of one resource kind, carrying only the members that kind's
/// `Create…Data` requires.
fn create_payload(collection: &str, name: &str) -> Value {
    match collection {
        "components" => json!({
            "name": name,
            "componentType": "View",
            "properties": {},
            "variants": [],
            "overrides": {},
            "bindingProperties": {},
        }),
        "forms" => json!({
            "name": name,
            "formActionType": "create",
            "dataType": {"dataSourceType": "DataStore", "dataTypeName": "Post"},
            "fields": {},
            "style": {},
            "sectionalElements": {},
            "schemaVersion": "1.0",
        }),
        "themes" => json!({"name": name, "values": []}),
        // A codegen job carries no name; `StartCodegenJobData` requires its render config.
        "codegen-jobs" => json!({"renderConfig": {"react": {}}}),
        other => panic!("no create payload is written for {other:?}"),
    }
}

async fn create(router: &MultiServiceRouter, collection: &str, name: &str) -> Answer {
    call(
        router,
        "POST",
        &collection_uri(collection, APP_ID, ENVIRONMENT),
        Some(create_payload(collection, name)),
    )
    .await
}

/// One operation of the tagging surface, as the wire reaches it.
#[derive(Debug, Clone, Copy)]
enum TaggingOperation {
    ListTags,
    Tag,
    Untag,
}

impl TaggingOperation {
    /// Every operation the model binds to `/tags/{resourceArn}`.
    const ALL: [Self; 3] = [Self::ListTags, Self::Tag, Self::Untag];

    /// Call this operation for one ARN. The write and the removal name a key, so a refusal
    /// that wrongly succeeded would show as a changed tag set rather than only as a status.
    async fn address(self, router: &MultiServiceRouter, resource_arn: &str) -> Answer {
        let encoded_arn = encoded(resource_arn);
        match self {
            Self::ListTags => call(router, "GET", &format!("/tags/{encoded_arn}"), None).await,
            Self::Tag => {
                call(
                    router,
                    "POST",
                    &format!("/tags/{encoded_arn}"),
                    Some(json!({"tags": {"owner": "platform"}})),
                )
                .await
            }
            Self::Untag => {
                call(
                    router,
                    "DELETE",
                    &format!("/tags/{encoded_arn}?tagKeys=owner"),
                    None,
                )
                .await
            }
        }
    }
}

/// Assert one refusal the tagging layer answered: the status, the sentence, the shape it
/// names in the header, and that the body names no shape of its own.
fn assert_tagging_refusal(case: &str, answer: &Answer, status: u16, message: &str, shape: &str) {
    assert_eq!(
        answer.status, status,
        "case {case:?}: expected HTTP {status}, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.message(),
        message,
        "case {case:?}: expected the message {message:?}, got {:?}",
        answer.message()
    );
    assert_eq!(
        answer.header_shape(),
        shape,
        "case {case:?}: the refusal must name {shape:?} in {ERROR_TYPE_HEADER}, got {:?}",
        answer.error_type_header
    );
    assert!(
        answer.body_error_code().is_empty(),
        "case {case:?}: the body must name no error shape of its own, got {:?}",
        answer.body
    );
}

/// An ARN whose id names no resource of its collection is refused on every tagging
/// operation with the tagging layer's own sentence, naming the modelled not-found shape in
/// the header — over every collection and every form such an id arrives in.
#[tokio::test]
async fn an_absent_resource_is_refused_with_the_tagging_layers_sentence_and_shape() {
    let router = emulator();

    for collection in COLLECTIONS {
        // A resource of this collection exists and is then deleted, so one row addresses an
        // id that WAS live and the rows beside it ids that never were.
        let created = create(&router, collection, "Owned").await;
        assert_eq!(
            created.status, 200,
            "the {collection} create must succeed, got {} with {:?}",
            created.status, created.body
        );
        let live = created.id();

        for (row, id) in [
            ("a uuid nothing created", "33333333-3333-4333-8333-333333333333"),
            ("an id that is no uuid at all", "no-such-resource"),
            ("an id of another collection", "components"),
        ] {
            for operation in TaggingOperation::ALL {
                let case = format!("{row} on {operation:?} of a {collection} resource");
                let answer = operation
                    .address(&router, &arn(collection, APP_ID, ENVIRONMENT, id))
                    .await;
                assert_tagging_refusal(
                    &case,
                    &answer,
                    404,
                    TAGGED_RESOURCE_NOT_FOUND_MESSAGE,
                    NOT_FOUND_SHAPE,
                );
            }
        }

        // The live resource's own ARN reads, so the rows above are refused for their id and
        // not for the ARN's form.
        let listed = TaggingOperation::ListTags
            .address(&router, &arn(collection, APP_ID, ENVIRONMENT, &live))
            .await;
        assert_eq!(
            listed.status, 200,
            "case the owned {collection} resource: its tag set must read, got {} with {:?}",
            listed.status, listed.body
        );
        assert_eq!(
            listed.error_type_header, None,
            "case the owned {collection} resource: a success names no error shape, got {:?}",
            listed.error_type_header
        );
    }

    // An ARN naming no collection of this service at all, and a string that is no ARN: both
    // name no resource, so both are the absent class on every operation.
    for (row, resource_arn) in [
        (
            "a collection this service names no resource kind with",
            arn("widgets", APP_ID, ENVIRONMENT, "33333333-3333-4333-8333-333333333333"),
        ),
        (
            "another service's ARN",
            format!("arn:aws:amplify:{REGION}:{ACCOUNT}:apps/{APP_ID}"),
        ),
        ("a string that is no ARN at all", "not-an-arn".to_string()),
    ] {
        for operation in TaggingOperation::ALL {
            let case = format!("{row} on {operation:?}");
            let answer = operation.address(&router, &resource_arn).await;
            assert_tagging_refusal(
                &case,
                &answer,
                404,
                TAGGED_RESOURCE_NOT_FOUND_MESSAGE,
                NOT_FOUND_SHAPE,
            );
        }
    }
}

/// An ARN whose id names a resource ANOTHER app environment owns is the wrong scope, not an
/// absent resource: the modelled invalid-parameter shape at 400, with this service's one
/// wrong-scope sentence — and the tagging layer names that shape in the header too.
#[tokio::test]
async fn a_wrong_scope_tagging_call_names_the_invalid_parameter_shape() {
    let router = emulator();

    for collection in COLLECTIONS {
        let created = create(&router, collection, "Owned").await;
        assert_eq!(
            created.status, 200,
            "the {collection} create must succeed, got {} with {:?}",
            created.status, created.body
        );
        let id = created.id();

        for (row, app_id, environment) in [
            ("another app, the same environment", "d9999zzzz", ENVIRONMENT),
            ("the same app, another environment", APP_ID, "production"),
        ] {
            for operation in TaggingOperation::ALL {
                let case = format!("{row} on {operation:?} of a {collection} resource");
                let answer = operation
                    .address(&router, &arn(collection, app_id, environment, &id))
                    .await;
                assert_tagging_refusal(
                    &case,
                    &answer,
                    400,
                    WRONG_SCOPE_MESSAGE,
                    INVALID_PARAMETER_SHAPE,
                );
            }
        }
    }
}

/// A refusal of one of this service's OWN app-environment resource calls is not the tagging
/// layer's: it names no shape in either place a client reads one, and keeps that class's own
/// literal. One row per reading and deleting call of each collection that has one.
#[tokio::test]
async fn a_resource_call_of_this_service_still_names_no_shape() {
    let router = emulator();
    let absent = "33333333-3333-4333-8333-333333333333";

    // (case, method, the literal that class answers) — the reads of every collection, and
    // the deletes of the collections the model declares one for.
    for collection in COLLECTIONS {
        for (method, message) in [
            ("GET", ITEM_NOT_FOUND_MESSAGE),
            ("DELETE", ITEM_TO_DELETE_NOT_FOUND_MESSAGE),
        ] {
            // A codegen job has a reader but no delete.
            if collection == "codegen-jobs" && method == "DELETE" {
                continue;
            }
            let case = format!("{method} of an absent {collection} resource");
            let answer = call(
                &router,
                method,
                &format!(
                    "{}/{absent}",
                    collection_uri(collection, APP_ID, ENVIRONMENT)
                ),
                None,
            )
            .await;
            assert_eq!(
                answer.status, 404,
                "case {case:?}: expected HTTP 404, got {} with {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.message(),
                message,
                "case {case:?}: expected the message {message:?}, got {:?}",
                answer.message()
            );
            assert_eq!(
                answer.error_type_header, None,
                "case {case:?}: a resource call of this service names no error shape, got {:?}",
                answer.error_type_header
            );
            assert!(
                answer.body_error_code().is_empty(),
                "case {case:?}: the body must name no error shape either, got {:?}",
                answer.body
            );
        }
    }
}
