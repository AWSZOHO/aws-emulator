// SPDX-License-Identifier: CC0-1.0

//! The ONE per-resource tag ceiling, driven through BOTH surfaces that apply it.
//!
//! The rule: the union of the tags a resource already carries and the keys a tagging
//! request names may not exceed the modelled per-resource maximum
//! ([`kvs::state::MAX_TAGS_PER_RESOURCE`], `ResourceTags`' `@length` maximum), a key the
//! resource already carries only replaces that key's value rather than adding to the
//! count, and a request whose union would cross the ceiling writes nothing and is refused
//! `TagsPerResourceExceededLimitException` (HTTP 400).
//!
//! Both halves of the tagging surface measure that union with the one helper beside the
//! ceiling in `crate::state`, so this suite is the table that drives it from each: the
//! `ResourceARN` half (`TagResource`, on a `channel` ARN and on a `stream` ARN, the two
//! resource types this service mints) and the `StreamName`/`StreamARN` half
//! (`TagStream`). Every row runs on every surface, so neither can drift from the other.
//!
//! The rows differ along what the rule generalises over — how many tags the resource
//! already holds, how many NEW keys a request names, and how many of its keys REPEAT one
//! the resource holds — and walk the published bound: well under it, exactly on it, one
//! key past it, and far past it.
//!
//! Every case drives the real request walk (route -> deserialize -> validate -> handle ->
//! serialize) through [`MultiServiceRouter::dispatch`], so a response here is the bytes a
//! client on the socket would see.

use std::collections::BTreeMap;
use std::sync::Arc;

use service_com_amazonaws_kinesisvideo_kinesisvideo_20170930 as kvs;
use smithy_server_runtime::MultiServiceRouter;

/// A router carrying only this service, over its own engine, with request
/// authentication off so a case can send an unsigned-but-scoped request.
fn harness() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(kvs::EmulatedService::new(engine));
    router
}

/// The emulator endpoint every case addresses.
const ENDPOINT_HOST: &str = "kinesisvideo.us-east-1.amazonaws.com";

/// One response, as a client sees it.
struct Reply {
    status: u16,
    error_type: Option<String>,
    body: serde_json::Value,
}

impl Reply {
    /// The wire error code of a failure body (`__type`), with any Smithy namespace
    /// stripped.
    fn error_code(&self) -> String {
        self.body
            .get("__type")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .rsplit('#')
            .next()
            .unwrap_or("")
            .to_string()
    }

    /// The text of a refusal, from the `Message` member every error shape of this model
    /// declares.
    fn message(&self) -> String {
        self.body
            .get("Message")
            .or_else(|| self.body.get("message"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The `Tags` map of a tag-reading response, as a sorted map.
    fn tags(&self) -> BTreeMap<String, String> {
        self.body
            .get("Tags")
            .and_then(serde_json::Value::as_object)
            .map(|map| {
                map.iter()
                    .map(|(key, value)| {
                        (
                            key.clone(),
                            value.as_str().unwrap_or_default().to_string(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// POST one restJson1 call and return its status, the header carrying the error identity,
/// and the parsed JSON body.
async fn call(router: &MultiServiceRouter, path: &str, body: serde_json::Value) -> Reply {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{ENDPOINT_HOST}{path}"))
        .header("host", ENDPOINT_HOST)
        .header("content-type", "application/json")
        // The SigV4 credential scope is what routes the request to this service and names
        // its region; the signature itself is not checked here.
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/kinesisvideo/aws4_request, \
             SignedHeaders=host, Signature=0",
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(ToString::to_string);
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null)
    };
    Reply {
        status,
        error_type,
        body: parsed,
    }
}

/// Which tagging surface a row is driven through: the two halves that each measure the
/// merged tag count, and — for the `ResourceARN` half — each resource type this service
/// mints, since that half addresses whichever type the ARN names.
#[derive(Debug, Clone, Copy)]
enum Surface {
    /// `TagResource` on a signaling channel's ARN.
    ResourceArnOfChannel,
    /// `TagResource` on a stream's ARN.
    ResourceArnOfStream,
    /// `TagStream` on a `StreamName`.
    StreamName,
}

/// One row of the table: the tag counts a case is built from.
#[derive(Debug, Clone, Copy)]
struct Row {
    /// What the case is called in an assertion.
    name: &'static str,
    /// How many tags the resource carries before the request.
    stored: usize,
    /// How many keys of the request the resource does NOT already carry.
    fresh: usize,
    /// How many keys of the request repeat one the resource already carries.
    repeated: usize,
}

/// The key a seeded tag sits under.
fn stored_key(index: usize) -> String {
    format!("stored-{index}")
}

/// The key a request's NEW tag sits under.
fn fresh_key(index: usize) -> String {
    format!("fresh-{index}")
}

/// Seed `name` on `surface` with `row.stored` tags, through the create that carries them,
/// and answer the resource's ARN.
async fn seed(router: &MultiServiceRouter, surface: Surface, name: &str, stored: usize) -> String {
    let (path, arn_member, mut body) = match surface {
        Surface::ResourceArnOfChannel => (
            "/createSignalingChannel",
            "ChannelARN",
            serde_json::json!({ "ChannelName": name }),
        ),
        Surface::ResourceArnOfStream | Surface::StreamName => (
            "/createStream",
            "StreamARN",
            serde_json::json!({ "StreamName": name }),
        ),
    };
    if stored > 0 {
        // A channel's create carries a LIST of pairs, a stream's a MAP: the same tags in
        // the two forms the model declares.
        let tags = match surface {
            Surface::ResourceArnOfChannel => serde_json::Value::Array(
                (0..stored)
                    .map(|index| serde_json::json!({ "Key": stored_key(index), "Value": "seeded" }))
                    .collect(),
            ),
            Surface::ResourceArnOfStream | Surface::StreamName => serde_json::Value::Object(
                (0..stored)
                    .map(|index| (stored_key(index), serde_json::Value::from("seeded")))
                    .collect(),
            ),
        };
        body["Tags"] = tags;
    }
    let reply = call(router, path, body).await;
    assert_eq!(
        reply.status, 200,
        "case {name:?}: the create that seeds {stored} tags failed with {:?}",
        reply.body
    );
    reply.body[arn_member]
        .as_str()
        .unwrap_or_else(|| panic!("case {name:?}: the create returned no {arn_member}"))
        .to_string()
}

/// Send `row`'s tagging request on `surface`, in the shape that surface's input declares.
async fn tag(
    router: &MultiServiceRouter,
    surface: Surface,
    name: &str,
    arn: &str,
    row: Row,
) -> Reply {
    // The request's keys: `fresh` keys the resource does not carry, then `repeated` keys
    // it does — which replace a value rather than adding to the count.
    let keys: Vec<String> = (0..row.fresh)
        .map(fresh_key)
        .chain((0..row.repeated).map(stored_key))
        .collect();
    match surface {
        Surface::ResourceArnOfChannel | Surface::ResourceArnOfStream => {
            let tags = serde_json::Value::Array(
                keys.iter()
                    .map(|key| serde_json::json!({ "Key": key, "Value": "written" }))
                    .collect(),
            );
            call(
                router,
                "/TagResource",
                serde_json::json!({ "ResourceARN": arn, "Tags": tags }),
            )
            .await
        }
        Surface::StreamName => {
            let tags = serde_json::Value::Object(
                keys.iter()
                    .map(|key| (key.clone(), serde_json::Value::from("written")))
                    .collect(),
            );
            call(
                router,
                "/tagStream",
                serde_json::json!({ "StreamName": name, "Tags": tags }),
            )
            .await
        }
    }
}

/// The tags `surface`'s reader reports for the resource, as a sorted map.
async fn read_tags(
    router: &MultiServiceRouter,
    surface: Surface,
    name: &str,
    arn: &str,
) -> BTreeMap<String, String> {
    let (path, body) = match surface {
        Surface::ResourceArnOfChannel | Surface::ResourceArnOfStream => (
            "/ListTagsForResource",
            serde_json::json!({ "ResourceARN": arn }),
        ),
        Surface::StreamName => (
            "/listTagsForStream",
            serde_json::json!({ "StreamName": name }),
        ),
    };
    let reply = call(router, path, body).await;
    assert_eq!(
        reply.status, 200,
        "case {name:?}: reading the tags back failed with {:?}",
        reply.body
    );
    reply.tags()
}

/// RULE: a tagging request is admitted when the UNION of the keys the resource already
/// carries and the keys the request names fits the modelled per-resource ceiling — a
/// repeated key replaces a value and does not count twice — and is otherwise refused
/// `TagsPerResourceExceededLimitException` (400) with nothing written. Both surfaces that
/// apply the rule answer the same way for every row.
#[tokio::test]
async fn the_merged_tag_ceiling_holds_on_both_tagging_surfaces() {
    let max = kvs::state::MAX_TAGS_PER_RESOURCE;
    // The ceiling is the MODEL's: `ResourceTags` is `@length(min: 1, max: 50)`
    // (`smithy_query(query="shape", shape="ResourceTags")`), and every bound below is
    // taken from it rather than written out.
    assert_eq!(
        max, 50,
        "case \"the modelled ceiling\": ResourceTags' modelled maximum is 50, got {max}"
    );

    // The rows walk what the rule generalises over. A request carries at most `max` keys
    // (the input's own modelled `@length`), so the union crosses the ceiling through what
    // the resource ALREADY holds.
    let rows = [
        Row {
            name: "an empty resource takes one tag",
            stored: 0,
            fresh: 1,
            repeated: 0,
        },
        Row {
            name: "well under the ceiling",
            stored: 10,
            fresh: 39,
            repeated: 0,
        },
        Row {
            name: "exactly on the ceiling",
            stored: 10,
            fresh: 40,
            repeated: 0,
        },
        Row {
            name: "one key past the ceiling",
            stored: 10,
            fresh: 41,
            repeated: 0,
        },
        Row {
            name: "a full resource re-set under keys it already carries",
            stored: 50,
            fresh: 0,
            repeated: 5,
        },
        Row {
            name: "a full resource and one new key",
            stored: 50,
            fresh: 1,
            repeated: 5,
        },
        Row {
            name: "a full request onto a resource that already holds tags",
            stored: 20,
            fresh: 50,
            repeated: 0,
        },
    ];

    let surfaces = [
        ("TagResource on a channel ARN", Surface::ResourceArnOfChannel),
        ("TagResource on a stream ARN", Surface::ResourceArnOfStream),
        ("TagStream on a StreamName", Surface::StreamName),
    ];

    let router = harness();
    for (surface_index, (surface_name, surface)) in surfaces.into_iter().enumerate() {
        for (row_index, row) in rows.into_iter().enumerate() {
            let case = format!("{surface_name}: {}", row.name);
            let name = format!("ceiling-{surface_index}-{row_index}");
            let arn = seed(&router, surface, &name, row.stored).await;

            // A repeated key is already counted in `stored`, so only the FRESH keys can
            // take the union past the ceiling.
            let merged = row.stored + row.fresh;
            let refused = merged > max;
            let reply = tag(&router, surface, &name, &arn, row).await;

            if refused {
                assert_eq!(
                    (reply.status, reply.error_code().as_str()),
                    (400, "TagsPerResourceExceededLimitException"),
                    "case {case:?}: a union of {merged} tags must be refused, got {} {:?}",
                    reply.status,
                    reply.body
                );
                assert_eq!(
                    reply.error_type.as_deref(),
                    Some("TagsPerResourceExceededLimitException"),
                    "case {case:?}: expected the modelled error type on the wire, got {:?}",
                    reply.error_type
                );
                // Both surfaces state the ceiling the same way, because they measure it
                // the same way; each keeps its own ending after that clause.
                let expected_opening = format!(
                    "You have exceeded the limit of tags that you can associate with the \
                     resource. A Kinesis video stream can support up to {max} tags"
                );
                assert!(
                    reply.message().starts_with(&expected_opening),
                    "case {case:?}: expected the refusal to open {expected_opening:?}, got {:?}",
                    reply.message()
                );
            } else {
                assert_eq!(
                    reply.status, 200,
                    "case {case:?}: a union of {merged} tags must be admitted, got {} {:?}",
                    reply.status, reply.body
                );
            }

            // What the resource carries afterwards: the seeded tags when the request was
            // refused (a refusal writes nothing), and the merge when it was admitted — a
            // repeated key holding the request's value.
            let mut expected: BTreeMap<String, String> = (0..row.stored)
                .map(|index| (stored_key(index), "seeded".to_string()))
                .collect();
            if !refused {
                for index in 0..row.fresh {
                    expected.insert(fresh_key(index), "written".to_string());
                }
                for index in 0..row.repeated {
                    expected.insert(stored_key(index), "written".to_string());
                }
            }
            let observed = read_tags(&router, surface, &name, &arn).await;
            assert_eq!(
                observed.len(),
                expected.len(),
                "case {case:?}: expected {} tags, got {}",
                expected.len(),
                observed.len()
            );
            assert_eq!(
                observed, expected,
                "case {case:?}: expected {expected:?}, got {observed:?}"
            );
        }
    }
}
