// SPDX-License-Identifier: CC0-1.0

//! What this service answers for a success its model gives no output member, over the
//! wire.
//!
//! Every assertion goes through the router, so each case exercises routing,
//! deserialization, the handler, the persisted state and serialization — the same path a
//! client takes.
//!
//! The model leaves the success code of every operation of this service DEFAULTED and
//! gives six of them an output with no member at all
//! (`smithy_query(query="operation", operation="TagResource,UntagResource,PutMetadataFlag,DeleteComponent,DeleteForm,DeleteTheme")`
//! reports an empty output and `http.code: 200, codeDefaulted: true` for each), so neither
//! the status nor the body of those answers is a modelled fact. The two rules under test,
//! each over a SET of inputs rather than one recorded request:
//!
//! 1. NO CONTENT. An operation that carries NOTHING for the caller to read — the two tag
//!    writes and the metadata write — answers `204 No Content` with no body byte at all
//!    and so with no entity tag, and the write it made is still what its reader reports:
//!    the 204 is a served write, not a refusal in disguise.
//! 2. THE ID A DELETE REMOVED. A delete of a resource addressed by an id in the request
//!    path answers `200` with a body whose single member `id` is the id of the record it
//!    removed, and the service's front door puts an `ETag` on that representation — the
//!    same answer for the component, the form and the theme, since one rule serves all
//!    three. A delete that removes nothing answers its refusal and names no id.
//!
//! Each suite in this crate carries its own request harness, so this one does too.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Map, Value};
use service_com_amazonaws_amplifyuibuilder_amplifyuibuilder::state::{
    metadata_feature_starting_value, METADATA_FEATURES,
};
use service_com_amazonaws_amplifyuibuilder_amplifyuibuilder::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service: it is what routes a request here.
const SIGNED_FOR_AMPLIFYUIBUILDER: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/amplifyuibuilder/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The app and backend environment every case addresses.
const APP_ID: &str = "d1234abcd";
const ENVIRONMENT: &str = "staging";

/// The region the requests are signed for and the one account id a generated emulator
/// presents, which are the ARN elements a tagging call addresses a resource through.
const REGION: &str = "eu-west-1";
const ACCOUNT: &str = "000000000000";

/// The status an answer that carries nothing for the caller to read is served at.
const NO_CONTENT: u16 = 204;

/// The collection element of each resource kind addressed by an `id` in the request path,
/// which is also the collection element of its ARN
/// (`arn:aws:amplifyuibuilder:<region>:<account>:app/<appId>/environment/<environmentName>/<collection>/<id>`)
/// and of its own REST URIs (see this crate's `OPERATIONS.md`): the three kinds this
/// service deletes.
const DELETED_KINDS: [&str; 3] = ["components", "forms", "themes"];

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the status, the body bytes as they reach the client, and the
/// entity tag the service's front door puts on a representation.
struct Answer {
    status: u16,
    body: Vec<u8>,
    etag: Option<String>,
}

impl Answer {
    /// The answer's body as JSON, or `Value::Null` when it carries no body.
    fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body).unwrap_or_else(|error| {
            panic!(
                "the answer is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&self.body)
            )
        })
    }

    /// The `id` member the answer carries, or the empty string.
    fn id(&self) -> String {
        self.json()["id"].as_str().unwrap_or_default().to_string()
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
    let etag = response
        .headers()
        .get("etag")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    Answer {
        status,
        etag,
        body: response.into_body().to_vec(),
    }
}

/// Percent-encode one value the way an SDK encodes a non-greedy `@httpLabel` or a query
/// value, so a whole ARN is ONE path segment.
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

/// The ARN of one resource of this app environment.
fn arn(collection: &str, id: &str) -> String {
    format!(
        "arn:aws:amplifyuibuilder:{REGION}:{ACCOUNT}:app/{APP_ID}/environment/{ENVIRONMENT}/\
         {collection}/{id}"
    )
}

/// The collection URI of one resource kind in the app environment under test.
fn collection_uri(collection: &str) -> String {
    format!("/app/{APP_ID}/environment/{ENVIRONMENT}/{collection}")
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
        other => panic!("case {other:?}: this suite names no create for that collection"),
    }
}

/// Create one record of `collection` and answer its minted id.
async fn create(router: &MultiServiceRouter, collection: &str, name: &str) -> String {
    let created = call(
        router,
        "POST",
        &collection_uri(collection),
        Some(create_payload(collection, name)),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case {collection:?}/{name:?}: the create must succeed, got {} with {:?}",
        created.status,
        created.json()
    );
    created.id()
}

async fn tag(router: &MultiServiceRouter, resource_arn: &str, tags: &Value) -> Answer {
    call(
        router,
        "POST",
        &format!("/tags/{}", encoded(resource_arn)),
        Some(json!({ "tags": tags })),
    )
    .await
}

async fn untag(router: &MultiServiceRouter, resource_arn: &str, keys: &[&str]) -> Answer {
    let query = keys
        .iter()
        .map(|key| format!("tagKeys={}", encoded(key)))
        .collect::<Vec<String>>()
        .join("&");
    call(
        router,
        "DELETE",
        &format!("/tags/{}?{query}", encoded(resource_arn)),
        None,
    )
    .await
}

/// The tag set `ListTagsForResource` reports for one ARN.
async fn listed_tags(router: &MultiServiceRouter, case: &str, resource_arn: &str) -> Value {
    let listed = call(
        router,
        "GET",
        &format!("/tags/{}", encoded(resource_arn)),
        None,
    )
    .await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: ListTagsForResource must answer HTTP 200, got {} with {:?}",
        listed.status,
        listed.json()
    );
    listed.json()["tags"].clone()
}

async fn put_flag(
    router: &MultiServiceRouter,
    app_id: &str,
    feature: &str,
    new_value: &str,
) -> Answer {
    call(
        router,
        "PUT",
        &format!("/app/{app_id}/environment/{ENVIRONMENT}/metadata/features/{feature}"),
        Some(json!({"newValue": new_value})),
    )
    .await
}

/// The features `GetMetadata` reports for one app environment.
async fn reported_features(router: &MultiServiceRouter, case: &str, app_id: &str) -> Value {
    let reported = call(
        router,
        "GET",
        &format!("/app/{app_id}/environment/{ENVIRONMENT}/metadata"),
        None,
    )
    .await;
    assert_eq!(
        reported.status, 200,
        "case {case:?}: GetMetadata must answer HTTP 200, got {} with {:?}",
        reported.status,
        reported.json()
    );
    reported.json()["features"].clone()
}

/// Assert rule 1 on one answer: the no-content status, no body byte, and no validator for
/// a representation it does not carry.
fn assert_no_content(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, NO_CONTENT,
        "case {case:?}: an answer that carries nothing to read must be HTTP {NO_CONTENT}, got \
         {} with {:?}",
        answer.status,
        answer.json()
    );
    assert!(
        answer.body.is_empty(),
        "case {case:?}: HTTP {NO_CONTENT} carries no body, got {} bytes: {:?}",
        answer.body.len(),
        String::from_utf8_lossy(&answer.body)
    );
    assert_eq!(
        answer.etag, None,
        "case {case:?}: an answer with no representation carries no ETag, got {:?}",
        answer.etag
    );
}

/// Rule 1 on the tag write: `TagResource` answers No Content, whichever resource kind the
/// ARN names and however many pairs the request carries — and the merged set is what the
/// reader reports.
#[tokio::test]
async fn a_tag_write_answers_no_content_and_still_merges_its_pairs() {
    let router = emulator();

    // The rows differ along the resource kind the ARN names and along the WRITE: a key the
    // resource does not carry, a key it carries (whose value is replaced), several at once,
    // and an empty map, which asks for nothing.
    let writes: [(&str, Value); 4] = [
        ("a key the resource does not carry", json!({"env": "test"})),
        ("a key it carries takes a new value", json!({"env": "prod"})),
        (
            "several keys at once",
            json!({"cost-center": "17", "tier": "free"}),
        ),
        ("no pair at all", json!({})),
    ];

    for collection in DELETED_KINDS {
        let id = create(&router, collection, "Tagged").await;
        let resource_arn = arn(collection, &id);
        let mut expected = Map::new();

        for (write, pairs) in &writes {
            let case = format!("{write} on a {collection} resource");
            let answered = tag(&router, &resource_arn, pairs).await;
            assert_no_content(&case, &answered);

            for (key, value) in pairs.as_object().expect("the written pairs are an object") {
                expected.insert(key.clone(), value.clone());
            }
            assert_eq!(
                listed_tags(&router, &case, &resource_arn).await,
                Value::Object(expected.clone()),
                "case {case:?}: the write must be what the reader reports, expected {:?}",
                Value::Object(expected.clone())
            );
        }
    }
}

/// Rule 1 on the tag removal: `UntagResource` answers No Content for every removal,
/// including one that removes nothing, and the remaining set is what the reader reports.
#[tokio::test]
async fn a_tag_removal_answers_no_content_and_still_removes_the_named_keys() {
    let router = emulator();

    // The rows differ along how much of the set the removal takes: one key, several at
    // once, a key the resource no longer carries, and the last one it holds.
    let removals: [(&str, &[&str]); 4] = [
        ("one of the keys", &["owner"]),
        ("several keys at once", &["cost-center", "tier"]),
        ("a key it no longer carries", &["owner"]),
        ("the last key it holds", &["env"]),
    ];

    for collection in DELETED_KINDS {
        let id = create(&router, collection, "Untagged").await;
        let resource_arn = arn(collection, &id);
        let seeded = json!({"env": "test", "owner": "studio", "cost-center": "17", "tier": "free"});
        let seed = tag(&router, &resource_arn, &seeded).await;
        assert_no_content(&format!("the seeding write on a {collection} resource"), &seed);

        let mut expected = seeded
            .as_object()
            .expect("the seeded pairs are an object")
            .clone();
        for (removal, keys) in removals {
            let case = format!("{removal} of a {collection} resource");
            let answered = untag(&router, &resource_arn, keys).await;
            assert_no_content(&case, &answered);

            for key in keys {
                expected.remove(*key);
            }
            assert_eq!(
                listed_tags(&router, &case, &resource_arn).await,
                Value::Object(expected.clone()),
                "case {case:?}: the removal must be what the reader reports, expected {:?}",
                Value::Object(expected.clone())
            );
        }
    }
}

/// Rule 1 on the metadata write: `PutMetadataFlag` answers No Content for every feature of
/// the catalogue and every value, and `GetMetadata` reports what it wrote.
#[tokio::test]
async fn a_metadata_write_answers_no_content_and_still_stores_its_value() {
    let router = emulator();

    // The catalogue is the service's own (`crate::state::METADATA_FEATURES`), imported
    // rather than written out here, so a feature added to it is driven too; the values span
    // the two flag spellings, so every feature is driven both off its own starting value
    // and onto it (what that starting value is belongs to
    // `tests/all/metadata_feature_starting_value.rs`).
    for feature in METADATA_FEATURES {
        for value in ["true", "false"] {
            let case = format!("{feature}={value}");
            let answered = put_flag(&router, APP_ID, feature, value).await;
            assert_no_content(&case, &answered);

            let features = reported_features(&router, &case, APP_ID).await;
            assert_eq!(
                features[feature],
                json!(value),
                "case {case:?}: GetMetadata must report the written value, got {features:?}"
            );
        }
    }

    // Another app environment's metadata is untouched by those writes, so the 204 answered
    // for exactly the app environment the request addressed.
    let elsewhere = reported_features(&router, "another app", "d9999zzzz").await;
    for feature in METADATA_FEATURES {
        let starting = metadata_feature_starting_value(feature);
        assert_eq!(
            elsewhere[feature],
            json!(starting),
            "case \"another app\": {feature:?} must still report {starting:?}, got {elsewhere:?}"
        );
    }
}

/// Rule 2: every delete of this service answers 200 with the id of the record it removed
/// and a validator over that representation, and removes exactly that one record.
#[tokio::test]
async fn a_delete_answers_the_id_of_the_record_it_removed() {
    let router = emulator();

    // (the case, the validator it answered), so two answers can be compared: a different
    // id is a different representation and so must carry a different tag.
    let mut tagged: Vec<(String, String)> = Vec::new();

    for collection in DELETED_KINDS {
        // Three records per kind, so the row's id is one of several the store holds and the
        // delete can be shown to have removed exactly the one it names.
        let names = ["First", "Second", "Third"];
        let mut ids: Vec<String> = Vec::new();
        for name in names {
            ids.push(create(&router, collection, name).await);
        }

        for (index, name) in names.iter().enumerate() {
            let case = format!("the {name} {collection} record");
            let id = ids[index].clone();
            let answered = call(
                &router,
                "DELETE",
                &format!("{}/{id}", collection_uri(collection)),
                None,
            )
            .await;
            assert_eq!(
                answered.status, 200,
                "case {case:?}: a delete that removed the record must answer HTTP 200, got {} \
                 with {:?}",
                answered.status,
                answered.json()
            );
            assert_eq!(
                answered.json(),
                json!({"id": id}),
                "case {case:?}: the answer must name the id it removed, got {:?}",
                answered.json()
            );
            let tag = answered.etag.clone().unwrap_or_else(|| {
                panic!("case {case:?}: expected an ETag over the answer, got none")
            });
            assert!(
                !tag.is_empty(),
                "case {case:?}: expected a non-empty ETag, got {tag:?}"
            );
            for (other, other_tag) in &tagged {
                assert_ne!(
                    &tag, other_tag,
                    "cases {case:?} and {other:?} removed different ids, so their validators \
                     must differ, got {tag:?} twice"
                );
            }
            tagged.push((case.clone(), tag));

            // Exactly that record went: its own reader reports it absent and every record
            // the store still holds reads back.
            let gone = call(
                &router,
                "GET",
                &format!("{}/{id}", collection_uri(collection)),
                None,
            )
            .await;
            assert_eq!(
                gone.status, 404,
                "case {case:?}: the removed record must be absent, got {} with {:?}",
                gone.status,
                gone.json()
            );
            for (other_index, other_name) in names.iter().enumerate().skip(index + 1) {
                let other_id = ids[other_index].clone();
                let kept = call(
                    &router,
                    "GET",
                    &format!("{}/{other_id}", collection_uri(collection)),
                    None,
                )
                .await;
                assert_eq!(
                    kept.status, 200,
                    "case {case:?}: the {other_name} record must still read back, got {} with \
                     {:?}",
                    kept.status,
                    kept.json()
                );
            }
        }
    }

    assert_eq!(
        tagged.len(),
        DELETED_KINDS.len() * 3,
        "every delete the table drives must answer a validator, got {}",
        tagged.len()
    );
}

/// Rule 2's other half: a delete that removed nothing is a refusal, and a refusal names no
/// id — so a client reading `id` off a delete answer cannot read one off a failed delete.
#[tokio::test]
async fn a_delete_that_removes_nothing_names_no_id() {
    let router = emulator();

    // A well-formed `Uuid` nothing created, and an id another app environment owns: the two
    // classes a delete of this service tells apart.
    const NEVER_CREATED: &str = "11111111-2222-4333-8444-555555555555";

    for collection in DELETED_KINDS {
        let elsewhere_id = create(&router, collection, "Elsewhere").await;
        let removed = call(
            &router,
            "DELETE",
            &format!("{}/{elsewhere_id}", collection_uri(collection)),
            None,
        )
        .await;
        assert_eq!(
            removed.status, 200,
            "case {collection:?}: the setup delete must succeed, got {} with {:?}",
            removed.status,
            removed.json()
        );

        for (case, id, status) in [
            ("an id nothing created", NEVER_CREATED, 404),
            ("an id a delete already removed", elsewhere_id.as_str(), 404),
        ] {
            let case = format!("{case} of a {collection} record");
            let refused = call(
                &router,
                "DELETE",
                &format!("{}/{id}", collection_uri(collection)),
                None,
            )
            .await;
            assert_eq!(
                refused.status, status,
                "case {case:?}: expected HTTP {status}, got {} with {:?}",
                refused.status,
                refused.json()
            );
            assert_eq!(
                refused.json().get("id"),
                None,
                "case {case:?}: a refused delete removed nothing, so it names no id, got {:?}",
                refused.json()
            );
        }
    }
}
