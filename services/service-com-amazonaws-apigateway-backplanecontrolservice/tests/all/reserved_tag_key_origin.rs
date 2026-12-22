// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHO may name a tag key in AWS's reserved namespace on this service's
//! taggable resources.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the multi-service
//! router into the mounted service — so what is asserted is what a caller sees, not what a
//! handler returns. The harness is this crate's existing one (`rest_api_lifecycle`), reused
//! rather than stood up again; the only thing a row changes about a request is the
//! [`CallbackRecursionDepth`] extension the framework's callback transport stamps on an
//! in-process call, which is the one thing about such a call a client cannot reproduce (an
//! extension never travels over the wire).
//!
//! The RULE under test: the `aws:` namespace the `tags` member's own documentation reserves
//! ("The tag key can be up to 128 characters and must not start with aws:") is reserved against
//! a CALLER's tag write — a create's `tags`, `TagResource` and the keys `UntagResource` removes
//! alike — and not against the in-process path another emulated service's provisioning call
//! arrives over, which is how a resource of this service carries the records AWS sets from
//! inside itself. So one key is refused on one path and stored on the other, and a key the
//! service path stored is reported by every read of that resource.
//!
//! The rows span what the rule generalises over: the taggable KINDS this service creates with
//! tags (a REST API, an API key, a client certificate), the CASE the reserved prefix is spelled
//! in, a key that merely contains the prefix, and each of the three writing paths.

use bytes::Bytes;
use serde_json::{json, Map, Value};
use service_com_amazonaws_apigateway_backplanecontrolservice::state::reserved_tag_key_prefix;
use smithy_server_runtime::CallbackRecursionDepth;

use crate::rest_api_lifecycle::{assert_failure, string_member, Answer, Gateway};
use crate::tag_reads_by_arn::{apigateway_arn, encode_label, get_tags};

/// Which path a request in this suite arrives on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Origin {
    /// A client's request, off a socket.
    Caller,
    /// Another emulated service's in-process call, as the callback transport stamps one.
    Service,
}

/// The same request this crate's harness builds, plus — for [`Origin::Service`] — the
/// extension the callback transport puts on an in-process call.
async fn call_from(
    gateway: &Gateway,
    origin: Origin,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "apigateway.us-east-1.amazonaws.com")
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 \
             Credential=AKIAIOSFODNN7EXAMPLE/20260101/us-east-1/apigateway/aws4_request, \
             SignedHeaders=host, Signature=0",
        )
        .header("content-type", "application/json");
    if origin == Origin::Service {
        builder = builder.extension(CallbackRecursionDepth(1));
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");
    let response = gateway.send(request).await;
    let status = response.status().as_u16();
    let error = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    Answer {
        status,
        error,
        body,
    }
}

/// The three records CloudFormation keeps about a resource it provisioned, which is what an
/// in-process provisioning call carries into this service's reserved namespace. The values are
/// a stack's, not this service's: the logical id of the resource in the template, the stack's
/// own id and its name.
fn provenance_tags() -> Vec<(String, String)> {
    vec![
        (
            "aws:cloudformation:logical-id".to_string(),
            "Declared".to_string(),
        ),
        (
            "aws:cloudformation:stack-id".to_string(),
            "arn:aws:cloudformation:us-east-1:000000000000:stack/a-stack/0".to_string(),
        ),
        (
            "aws:cloudformation:stack-name".to_string(),
            "a-stack".to_string(),
        ),
    ]
}

/// Those tags beside two keys of a caller's own — the set a deployment really applies, since a
/// stack propagates its own tags to the resource as well.
fn declared_and_provenance_tags() -> Value {
    let mut tags: Map<String, Value> = Map::new();
    for (key, value) in provenance_tags() {
        tags.insert(key, Value::String(value));
    }
    // A key that merely CONTAINS the reserved prefix is nobody's reserved key, so it travels
    // on either path.
    tags.insert("team:aws:owned".to_string(), Value::String("orders".into()));
    tags.insert("estate".to_string(), Value::String("payments".into()));
    Value::Object(tags)
}

/// One taggable kind: the collection its create is bound to, the body that create takes beside
/// its tags, the member it answers the record's identity under, and the resource portion of
/// that record's ARN.
struct Kind {
    case: &'static str,
    collection: &'static str,
    body: Value,
    identity: &'static str,
    arn_path: fn(&str) -> String,
}

/// The kinds whose own create carries a `tags` map and whose record this emulator stores, which
/// is what a stack provisions one of: `CreateRestApi`, `CreateApiKey` and
/// `GenerateClientCertificate` (`smithy_query(query="operation", operation="CreateRestApi,\
/// CreateApiKey,GenerateClientCertificate")`, each carrying `tags`).
fn kinds(label: &str) -> Vec<Kind> {
    vec![
        Kind {
            case: "a rest api",
            collection: "/restapis",
            body: json!({ "name": format!("reserved-{label}-api") }),
            identity: "id",
            arn_path: |id| format!("/restapis/{id}"),
        },
        Kind {
            case: "an api key",
            collection: "/apikeys",
            body: json!({ "name": format!("reserved-{label}-key") }),
            identity: "id",
            arn_path: |id| format!("/apikeys/{id}"),
        },
        Kind {
            case: "a client certificate",
            collection: "/clientcertificates",
            body: json!({ "description": format!("reserved-{label}-certificate") }),
            identity: "clientCertificateId",
            arn_path: |id| format!("/clientcertificates/{id}"),
        },
    ]
}

/// The body `body` with `tags` on it.
fn tagged(body: &Value, tags: &Value) -> Value {
    let mut members = body.as_object().cloned().unwrap_or_default();
    members.insert("tags".to_string(), tags.clone());
    Value::Object(members)
}

/// `TagResource` for `arn` from `origin`.
async fn tag_resource(gateway: &Gateway, origin: Origin, arn: &str, tags: &Value) -> Answer {
    call_from(
        gateway,
        origin,
        "PUT",
        &format!("/tags/{}", encode_label(arn)),
        Some(json!({ "tags": tags })),
    )
    .await
}

/// `UntagResource` for `arn` from `origin`, removing `keys`.
async fn untag_resource(gateway: &Gateway, origin: Origin, arn: &str, keys: &[&str]) -> Answer {
    let query = keys
        .iter()
        .map(|key| format!("tagKeys={}", encode_label(key)))
        .collect::<Vec<String>>()
        .join("&");
    call_from(
        gateway,
        origin,
        "DELETE",
        &format!("/tags/{}?{query}", encode_label(arn)),
        None,
    )
    .await
}

/// Assert `answer` is the one sentence this service refuses a reserved tag key with.
fn assert_reserved_refusal(answer: &Answer, case: &str) {
    assert_failure(answer, 400, "BadRequestException", case);
    assert_eq!(
        answer.body["message"].as_str(),
        Some(reserved_tag_key_prefix().as_str()),
        "case {case}: expected the reserved-namespace sentence, got {:?}",
        answer.body["message"]
    );
}

#[tokio::test]
async fn a_create_carries_the_reserved_keys_the_provisioning_path_names_and_refuses_a_callers() {
    let gateway = Gateway::new();
    let tags = declared_and_provenance_tags();
    for kind in kinds("create") {
        let case = kind.case;
        // A CLIENT's create naming one of those keys is refused, and nothing is created.
        let refused = call_from(
            &gateway,
            Origin::Caller,
            "POST",
            kind.collection,
            Some(tagged(&kind.body, &tags)),
        )
        .await;
        assert_reserved_refusal(&refused, &format!("{case} created by a caller"));

        // The SAME create on the in-process path another emulated service's provisioning call
        // arrives over stores every one of them.
        let created = call_from(
            &gateway,
            Origin::Service,
            "POST",
            kind.collection,
            Some(tagged(&kind.body, &tags)),
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {case} created by a service: expected 201, got {} with {:?}",
            created.status, created.body
        );
        let id = string_member(&created.body, kind.identity, case);
        // ...and every read of the record reports them: the create's own answer, the tag read
        // by ARN, and the resource's own read.
        assert_eq!(
            created.body["tags"], tags,
            "case {case}: expected the create to answer {tags:?}, got {:?}",
            created.body["tags"]
        );
        let arn = apigateway_arn(&(kind.arn_path)(&id));
        let read = get_tags(&gateway, &arn).await;
        assert_eq!(
            read.status, 200,
            "case {case}: expected 200 from GetTags, got {} with {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.body["tags"], tags,
            "case {case}: expected GetTags to report {tags:?}, got {:?}",
            read.body["tags"]
        );
        let own = gateway.call("GET", &(kind.arn_path)(&id), None).await;
        assert_eq!(
            own.body["tags"], tags,
            "case {case}: expected the resource's own read to report {tags:?}, got {:?}",
            own.body["tags"]
        );
    }
}

#[tokio::test]
async fn a_tag_write_and_a_tag_removal_read_the_namespace_by_who_asked() {
    let gateway = Gateway::new();
    let tags = declared_and_provenance_tags();
    // One record per kind, provisioned the way a stack provisions one, so each already carries
    // the keys the rows below reach for.
    for kind in kinds("write") {
        let case = kind.case;
        let created = call_from(
            &gateway,
            Origin::Service,
            "POST",
            kind.collection,
            Some(tagged(&kind.body, &tags)),
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {case}: expected 201, got {} with {:?}",
            created.status, created.body
        );
        let id = string_member(&created.body, kind.identity, case);
        let arn = apigateway_arn(&(kind.arn_path)(&id));

        // Rows differ along the CASE the reserved prefix is spelled in — the namespace is AWS's
        // however a request spells it — and along the key the prefix opens.
        for key in [
            "aws:cloudformation:stack-name",
            "AWS:cloudformation:stack-name",
            "aws:servicecatalog:provisioningPrincipalArn",
            "aws:",
        ] {
            let written = tag_resource(
                &gateway,
                Origin::Caller,
                &arn,
                &json!({ key: "a value of the caller" }),
            )
            .await;
            assert_reserved_refusal(&written, &format!("{case} tagged {key:?} by a caller"));
            let removed = untag_resource(&gateway, Origin::Caller, &arn, &[key]).await;
            assert_reserved_refusal(&removed, &format!("{case} untagged {key:?} by a caller"));
        }
        // A refused write applies none of the tags it carried, and a refused removal removes
        // none of the keys it named — including the caller's own key sent beside a reserved
        // one.
        let mixed = tag_resource(
            &gateway,
            Origin::Caller,
            &arn,
            &json!({ "estate": "moved", "aws:cloudformation:stack-name": "forged" }),
        )
        .await;
        assert_reserved_refusal(&mixed, &format!("{case} tagged a mixed set by a caller"));
        let mixed_removal =
            untag_resource(&gateway, Origin::Caller, &arn, &["estate", "aws:cloudformation:stack-name"])
                .await;
        assert_reserved_refusal(
            &mixed_removal,
            &format!("{case} untagged a mixed set by a caller"),
        );
        let held = get_tags(&gateway, &arn).await;
        assert_eq!(
            held.body["tags"], tags,
            "case {case}: expected the refused writes to change nothing, got {:?}",
            held.body["tags"]
        );

        // A caller's own key is a caller's to write and to remove, whichever way it is spelled
        // — including one that merely CONTAINS the reserved prefix.
        for key in ["estate", "team:aws:owned"] {
            let accepted =
                tag_resource(&gateway, Origin::Caller, &arn, &json!({ key: "rewritten" })).await;
            assert_eq!(
                accepted.status, 204,
                "case {case} tagged {key:?} by a caller: expected 204, got {} with {:?}",
                accepted.status, accepted.body
            );
            let dropped = untag_resource(&gateway, Origin::Caller, &arn, &[key]).await;
            assert_eq!(
                dropped.status, 204,
                "case {case} untagged {key:?} by a caller: expected 204, got {} with {:?}",
                dropped.status, dropped.body
            );
            let after = get_tags(&gateway, &arn).await;
            assert!(
                after.body["tags"].get(key).is_none(),
                "case {case}: expected {key:?} removed, got {:?}",
                after.body["tags"]
            );
        }

        // ...and the provisioning path writes and removes a key of the reserved namespace, which
        // is how a deployment re-states the records it keeps and a teardown takes them off.
        let key = "aws:cloudformation:stack-name";
        let rewritten = tag_resource(
            &gateway,
            Origin::Service,
            &arn,
            &json!({ key: "another-stack" }),
        )
        .await;
        assert_eq!(
            rewritten.status, 204,
            "case {case} tagged {key:?} by a service: expected 204, got {} with {:?}",
            rewritten.status, rewritten.body
        );
        let after_write = get_tags(&gateway, &arn).await;
        assert_eq!(
            after_write.body["tags"][key].as_str(),
            Some("another-stack"),
            "case {case}: expected the service's value, got {:?}",
            after_write.body["tags"]
        );
        let taken_off = untag_resource(&gateway, Origin::Service, &arn, &[key]).await;
        assert_eq!(
            taken_off.status, 204,
            "case {case} untagged {key:?} by a service: expected 204, got {} with {:?}",
            taken_off.status, taken_off.body
        );
        let after_removal = get_tags(&gateway, &arn).await;
        assert!(
            after_removal.body["tags"].get(key).is_none(),
            "case {case}: expected {key:?} removed by the service path, got {:?}",
            after_removal.body["tags"]
        );
    }
}
