// SPDX-License-Identifier: CC0-1.0

//! What a tag listing reads, and what it leaves behind.
//!
//! RULE: a tag listing REPORTS the tag list the store holds for the resource its
//! `resourceArn` addresses and writes nothing — so the tags it reports are the stored
//! ones rather than anything the create echoed back, and the store is byte-for-byte what
//! it was before the listing ran.
//!
//! This suite seeds the store DIRECTLY and compares it before and after, which is what a
//! test inside the crate can do and a test over the wire cannot: the same rule as seen by
//! a client is the tag section of `tests/all/dataset_group_lifecycle.rs`.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ops::types::Tag;
use crate::state::{service_state, DatasetGroupRecord};

/// The region the request's SigV4 credential scope names.
const REGION: &str = "us-east-1";

/// A dataset group record the store holds, carrying `tags`. Every other member is a value
/// a create would have written; none of them is read by a tag listing, which is the point:
/// the listing must report the tags of the record it resolves and nothing else about it.
fn seeded_group(arn: &str, tags: Vec<Tag>) -> DatasetGroupRecord {
    let created_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    DatasetGroupRecord {
        name: "seeded-group".to_string(),
        dataset_group_arn: arn.to_string(),
        region: REGION.to_string(),
        role_arn: None,
        kms_key_arn: None,
        domain: None,
        creation_date_time: created_at,
        last_updated_date_time: created_at,
        active_at: created_at,
        tags,
    }
}

/// A tag, as the record holds it.
fn tag(key: &str, value: &str) -> Tag {
    Tag {
        tag_key: key.to_string(),
        tag_value: value.to_string(),
    }
}

/// Call `ListTagsForResource` for `arn` through the production router, returning the HTTP
/// status and the parsed response.
async fn list_tags(router: &MultiServiceRouter, arn: &str) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", "AmazonPersonalize.ListTagsForResource")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEMULATOR/20260101/{REGION}\
                 /personalize/aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&json!({ "resourceArn": arn })).expect("the body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// A listing reports the tags the STORE holds — tags no call of this emulator ever
/// supplied are reported just as a create's would be — and leaves the store unchanged,
/// whether the ARN resolves to a resource or to nothing.
#[tokio::test]
async fn a_tag_listing_reports_the_stored_tags_and_writes_nothing() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The suite drives unsigned requests, so signature verification is off; the
    // `Authorization` header is still what routes the request and names the region.
    router.set_request_authentication(false);
    router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));

    // The rows differ in how many tags the seeded record holds, so the reported list
    // follows the stored one rather than a shape the handler fixed.
    let rows: Vec<(&str, Vec<Tag>)> = vec![
        ("a record holding no tags", vec![]),
        ("a record holding one tag", vec![tag("env", "seeded")]),
        (
            "a record holding several tags",
            vec![
                tag("env", "seeded"),
                tag("team", "personalization"),
                tag("costCenter", "4711"),
            ],
        ),
    ];

    for (index, (case, tags)) in rows.into_iter().enumerate() {
        let arn = format!("arn:aws:personalize:{REGION}:000000000000:dataset-group/seeded-{index}");
        {
            let state = service_state(&*engine).expect("the shared engine holds this state");
            let mut state = state.lock();
            state
                .dataset_groups
                .insert(arn.clone(), seeded_group(&arn, tags.clone()));
        }

        // What the store holds, before the listing runs.
        let before = {
            let state = service_state(&*engine).expect("the shared engine holds this state");
            let snapshot = format!("{:?}", *state.lock());
            snapshot
        };

        let (status, body) = list_tags(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListTagsForResource to answer 200, got {status} {body:?}"
        );
        let expected: Vec<Value> = tags
            .iter()
            .map(|tag| json!({ "tagKey": tag.tag_key, "tagValue": tag.tag_value }))
            .collect();
        assert_eq!(
            body["tags"],
            Value::Array(expected),
            "case {case:?}: expected the tags the store holds, got {body:?}"
        );

        // An ARN that resolves to nothing is refused, and that refusal is a read too.
        let absent = format!("arn:aws:personalize:{REGION}:000000000000:dataset-group/absent");
        let (refused_status, refused) = list_tags(&router, &absent).await;
        assert_eq!(
            refused_status, 400,
            "case {case:?}: expected an absent group to be refused, got {refused_status} \
             {refused:?}"
        );

        let after = {
            let state = service_state(&*engine).expect("the shared engine holds this state");
            let snapshot = format!("{:?}", *state.lock());
            snapshot
        };
        assert_eq!(
            after, before,
            "case {case:?}: a tag listing must leave the store exactly as it found it"
        );
    }
}
