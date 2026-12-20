// SPDX-License-Identifier: CC0-1.0

//! The TAG PLANE over a WORKLOAD IDENTITY, driven end to end over the wire path.
//!
//! The rule under test, one sentence: a family of this control plane carries tags exactly
//! when its own create takes the `tags` map, and a workload identity's create does
//! (`smithy_query(query="operation",operation="CreateWorkloadIdentity")` — `tags` targets
//! `TagsMap`, `len 0..50`), so the tag plane serves the identity's ARN — which
//! `TaggableResourcesArn` admits as the multi-segment path
//! `workload-identity-directory/<directory>/workload-identity/<name>`
//! (`^arn:(?:[^:]+)?:bedrock-agentcore:[a-z0-9-]+:[0-9]{12}:([a-z-]+/[^/]+)(?:/[a-z-]+/[^/]+)*$`,
//! `smithy_query(query="shape",shape="TaggableResourcesArn")`) — against the map that
//! identity's own record holds.
//!
//! The rows differ along what the rule generalises over: how many tags the create persisted
//! (none, one, and the whole 50 the map admits), and the character classes
//! `WorkloadIdentityNameType` allows in the name the ARN ends in (`^[A-Za-z0-9_.-]+$`,
//! `len 3..255`). The control rows then show the two ARNs of the same family this plane
//! still does not serve: the DIRECTORY itself, which no create of this service mints and
//! which therefore carries no tag set, and an identity this account does not hold.

use std::collections::BTreeMap;
use std::sync::Arc;

use bytes::Bytes;
use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The Region every row signs for.
const REGION: &str = "us-east-1";

/// The account every ARN this emulator mints carries (`engine::mock_account_id`).
const ACCOUNT: &str = "000000000000";

/// The workload identity directory of an account, which the identity's ARN nests it under.
const DIRECTORY: &str = "default";

/// How many tags one resource holds at most: `TagsMap`'s own ceiling, `len 0..50`
/// (`smithy_query(query="shape",shape="TagsMap")`).
const MAX_TAGS_PER_RESOURCE: usize = 50;

/// How this plane words an ARN of a taggable type that names no resource this account
/// holds, and the error code it answers it with.
const RESOURCE_MISSING: &str = "Resource was not found";
const NOT_FOUND_CODE: &str = "NotFoundException";

/// How this plane words a `resourceArn` whose resource type it does not tag.
const UNSUPPORTED_TYPE: &str = "resourceArn: tagging is not supported for this resource type";

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

async fn send(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
                 aws4_request, SignedHeaders=host, Signature=abc"
            ),
        )
        .header("host", "bedrock-agentcore-control.amazonaws.com");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Percent-encode every byte a URI component may not carry literally, leaving RFC 3986's
/// unreserved set alone — how a client encodes a non-greedy `@httpLabel`.
fn percent_encoded(value: &str) -> String {
    const UNRESERVED: &AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'.')
        .remove(b'_')
        .remove(b'~');
    utf8_percent_encode(value, UNRESERVED).to_string()
}

fn tags_uri(arn: &str) -> String {
    format!("/tags/{}", percent_encoded(arn))
}

async fn create_identity(
    router: &MultiServiceRouter,
    name: &str,
    tags: &BTreeMap<String, String>,
) -> (u16, Value) {
    let mut body = Map::new();
    body.insert("name".to_string(), Value::String(name.to_string()));
    body.insert(
        "tags".to_string(),
        Value::Object(
            tags.iter()
                .map(|(key, value)| (key.clone(), Value::String(value.clone())))
                .collect(),
        ),
    );
    send(
        router,
        "POST",
        "/identities/CreateWorkloadIdentity",
        Some(&Value::Object(body)),
    )
    .await
}

async fn list_tags(router: &MultiServiceRouter, arn: &str) -> (u16, Value) {
    send(router, "GET", &tags_uri(arn), None).await
}

async fn tag(
    router: &MultiServiceRouter,
    arn: &str,
    tags: &BTreeMap<String, String>,
) -> (u16, Value) {
    let mut body = Map::new();
    body.insert(
        "tags".to_string(),
        Value::Object(
            tags.iter()
                .map(|(key, value)| (key.clone(), Value::String(value.clone())))
                .collect(),
        ),
    );
    send(router, "POST", &tags_uri(arn), Some(&Value::Object(body))).await
}

async fn untag(router: &MultiServiceRouter, arn: &str, keys: &[&str]) -> (u16, Value) {
    let query = keys
        .iter()
        .map(|key| format!("tagKeys={}", percent_encoded(key)))
        .collect::<Vec<_>>()
        .join("&");
    send(router, "DELETE", &format!("{}?{query}", tags_uri(arn)), None).await
}

fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

fn text(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The `tags` member of a `ListTagsForResource` answer, as a map a row compares.
fn reported_tags(body: &Value) -> BTreeMap<String, String> {
    body.get("tags")
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .map(|(key, value)| (key.clone(), value.as_str().unwrap_or_default().to_string()))
                .collect()
        })
        .unwrap_or_default()
}

/// A tag set of `count` entries, keyed `tag<aa>`… so the keys are distinct and inside
/// `TagKey`'s `len 1..128`.
fn tag_set(count: usize) -> BTreeMap<String, String> {
    (0..count)
        .map(|index| {
            let key = format!(
                "tag{}{}",
                char::from(b'a' + u8::try_from(index / 26).unwrap_or_default()),
                char::from(b'a' + u8::try_from(index % 26).unwrap_or_default())
            );
            (key, "v".to_string())
        })
        .collect()
}

/// The ARN a workload identity named `name` carries: the directory that holds it, then the
/// identity itself.
fn identity_arn(name: &str) -> String {
    format!(
        "arn:aws:bedrock-agentcore:{REGION}:{ACCOUNT}:workload-identity-directory/{DIRECTORY}/\
         workload-identity/{name}"
    )
}

/// The tag set a workload identity's create persisted is the one the tag plane reports,
/// writes into and removes from — whatever its size and whatever the identity is named.
#[tokio::test]
async fn a_workload_identitys_tag_set_is_served_through_the_tag_plane() {
    // (case, the identity's name, how many tags its create carried)
    let rows: [(&str, &str, usize); 5] = [
        ("no tags at all", "plain-identity", 0),
        ("one tag", "tagged-identity", 1),
        ("a handful", "Identity_9.probe", 7),
        (
            "the whole map the model admits",
            "full-tag-set-identity",
            MAX_TAGS_PER_RESOURCE,
        ),
        ("the shortest name the pattern admits", "a_b", 2),
    ];

    for (case, name, count) in rows {
        let router = router();
        let created_tags = tag_set(count);
        let (status, created) = create_identity(&router, name, &created_tags).await;
        assert_eq!(
            status, 201,
            "case {case:?}: the identity must be created, got {status} ({created})"
        );
        let published = text(&created, "workloadIdentityArn");
        assert_eq!(
            published,
            identity_arn(name),
            "case {case:?}: the identity publishes the nested ARN of its directory, got \
             {published:?}"
        );

        // The create's own set is what a read of the tags reports.
        let (status, listed) = list_tags(&router, &published).await;
        assert_eq!(
            (status, reported_tags(&listed)),
            (200, created_tags.clone()),
            "case {case:?}: expected HTTP 200 and the create's own tag set, got {status} \
             ({listed})"
        );

        // A write merges into that same set, and an untag removes from it — so what the
        // plane serves is the identity's own map rather than a copy.
        if count < MAX_TAGS_PER_RESOURCE {
            let added = BTreeMap::from([("owner".to_string(), "governance".to_string())]);
            let (status, answer) = tag(&router, &published, &added).await;
            assert_eq!(
                status, 204,
                "case {case:?}: the tag write is served, got {status} ({answer})"
            );
            let mut expected = created_tags.clone();
            expected.extend(added);
            let (status, listed) = list_tags(&router, &published).await;
            assert_eq!(
                (status, reported_tags(&listed)),
                (200, expected),
                "case {case:?}: expected the merged tag set, got {status} ({listed})"
            );
            let (status, answer) = untag(&router, &published, &["owner"]).await;
            assert_eq!(
                status, 204,
                "case {case:?}: the untag is served, got {status} ({answer})"
            );
            let (status, listed) = list_tags(&router, &published).await;
            assert_eq!(
                (status, reported_tags(&listed)),
                (200, created_tags.clone()),
                "case {case:?}: expected the create's set again once the key was removed, got \
                 {status} ({listed})"
            );
        }

        // The DIRECTORY the identity is nested under is not a resource any create of this
        // service mints, so it carries no tag set of its own: the type refusal, not the
        // identity's tags.
        let directory_arn =
            format!("arn:aws:bedrock-agentcore:{REGION}:{ACCOUNT}:workload-identity-directory/{DIRECTORY}");
        let (status, answer) = list_tags(&router, &directory_arn).await;
        assert_eq!(
            (status, error_code(&answer), text(&answer, "message")),
            (
                400,
                "ValidationException".to_string(),
                UNSUPPORTED_TYPE.to_string()
            ),
            "case {case:?}: the directory itself takes no tags, got {status} ({answer})"
        );

        // An identity of the same form this account does not hold resolves nothing.
        let (status, answer) = list_tags(&router, &identity_arn("no-such-identity")).await;
        assert_eq!(
            (status, error_code(&answer), text(&answer, "message")),
            (
                404,
                NOT_FOUND_CODE.to_string(),
                RESOURCE_MISSING.to_string()
            ),
            "case {case:?}: an identity this account does not hold resolves nothing, got \
             {status} ({answer})"
        );
    }
}

/// A tag written through the plane is on the IDENTITY, so a delete of the identity takes it
/// with it: the ARN then resolves nothing, and a new identity of the same name starts from
/// the tag set ITS own create carried.
#[tokio::test]
async fn an_identitys_tags_go_with_the_identity() {
    let router = router();
    let name = "recycled-identity";
    let first = tag_set(3);
    let (status, created) = create_identity(&router, name, &first).await;
    assert_eq!(
        status, 201,
        "setup: the identity must be created, got {status} ({created})"
    );
    let arn = text(&created, "workloadIdentityArn");

    let (status, deleted) = send(
        &router,
        "POST",
        "/identities/DeleteWorkloadIdentity",
        Some(&json!({"name": name})),
    )
    .await;
    assert_eq!(
        status, 204,
        "the identity's delete is served, got {status} ({deleted})"
    );
    let (status, answer) = list_tags(&router, &arn).await;
    assert_eq!(
        (status, error_code(&answer), text(&answer, "message")),
        (
            404,
            NOT_FOUND_CODE.to_string(),
            RESOURCE_MISSING.to_string()
        ),
        "a deleted identity carries no tags, got {status} ({answer})"
    );

    let second = tag_set(1);
    let (status, recreated) = create_identity(&router, name, &second).await;
    assert_eq!(
        status, 201,
        "the name takes a new identity, got {status} ({recreated})"
    );
    let (status, listed) = list_tags(&router, &arn).await;
    assert_eq!(
        (status, reported_tags(&listed)),
        (200, second),
        "the re-created identity reports the tag set ITS create carried, got {status} \
         ({listed})"
    );
}
