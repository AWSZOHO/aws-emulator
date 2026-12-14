// SPDX-License-Identifier: CC0-1.0

//! Which CLASS a read of one network refuses in, driven over HTTP against one running
//! emulator.
//!
//! The rule under test: a read of one network resolves the `networkId` against the
//! caller's own account before it reads anything, so WHAT it answers follows from what the
//! store can say about that id — and every id it cannot serve the caller a network for is
//! refused in the PERMISSION class, the modelled `ForbiddenError` (`@httpError(403)`, from
//! `smithy_query(query="operation",operation="GetNetwork")`): an id it cannot PLACE as a
//! network of this account, an id this account owned and DELETED, and a label outside
//! `NetworkId` altogether. What the store can say decides which fixed sentence the refusal
//! states, not its status or its shape; the modelled `UnauthorizedError`
//! (`@httpError(401)`) is left for a request whose credentials are the problem, which this
//! read never decides. Every refusal discloses neither the id nor whether a network holds
//! it.
//!
//! The rows span what the store can answer about an id: one it never minted (over the
//! `NetworkId` digit space, both published bounds included), one it minted and deleted, and a
//! label outside `NetworkId` altogether. A network the store does hold is the control: it is
//! reported, so the rule is not "every read is refused". The second test states the rule as
//! one proposition over those rows and over what the store HOLDS while the read is made: the
//! (status, shape) pairs the refusals carry collapse to the single permission class.
//!
//! Every case goes through the real multi-service router — route resolution, restJson1
//! deserialization, modelled-constraint validation, the handler and response serialization —
//! so what it asserts is the wire behaviour a client sees.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_wickr_wickradminapi::state::{
    ACCESS_DENIED_MESSAGE, NETWORK_GONE_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

/// The status the model declares for `ForbiddenError` (`@httpError(403)`) — the permission
/// class, which every `networkId` this API cannot serve the caller a network for travels
/// in.
const FORBIDDEN_STATUS: u16 = 403;

/// The status the model declares for `UnauthorizedError` (`@httpError(401)`) — the
/// authentication class, which this read answers in for no id at all: it is a request's
/// credentials that are refused there, not the network they may reach.
const UNAUTHORIZED_STATUS: u16 = 401;

/// One answer as a client sees it: the status, the `x-amzn-errortype` header restJson1
/// resolves an error shape from, and the parsed body.
struct Answer {
    status: u16,
    error_type: String,
    body: Value,
}

impl Answer {
    /// The `message` member of the body, or `""` when there is none.
    fn message(&self) -> &str {
        self.body["message"].as_str().unwrap_or_default()
    }

    /// The `__type` discriminator of the body, or `""` when there is none.
    fn wire_code(&self) -> &str {
        self.body["__type"].as_str().unwrap_or_default()
    }
}

/// A fresh emulator holding only this service, over its own engine, so one test's networks
/// are invisible to another's.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The signature is not the subject here: every request below is an AUTHENTICATED one, and
    // what is under test is how the read classifies the id it carries.
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_wickr_wickradminapi::EmulatedService::new(
        engine,
    ));
    router
}

/// One request/response round trip.
async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body
        .map(|value| serde_json::to_vec(&value).expect("serialize the request body"))
        .unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "admin.wickr.us-east-1.amazonaws.com")
        // The SigV4 credential scope is how the router picks the service.
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260102/us-east-1/wickr/aws4_request, \
             SignedHeaders=host, Signature=00",
        )
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(payload))
        .expect("build the request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let raw = response.into_body();
    let body = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).into_owned()))
    };
    Answer {
        status,
        error_type,
        body,
    }
}

/// Create a network and return its minted id, failing the test if it was refused.
async fn create_network(router: &MultiServiceRouter, name: &str) -> String {
    let answer = call(
        router,
        "POST",
        "/networks",
        Some(json!({ "networkName": name, "accessLevel": "STANDARD" })),
    )
    .await;
    assert!(
        (200..300).contains(&answer.status),
        "CreateNetwork {name:?}: expected a success, got {} with {}",
        answer.status,
        answer.body
    );
    answer.body["networkId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateNetwork {name:?}: no networkId in {}", answer.body))
        .to_string()
}

#[tokio::test]
async fn every_network_read_refusal_travels_in_the_permission_class() {
    let router = emulator();
    // A network this store minted and then deleted, so the id can still be placed; and one it
    // keeps, as the control that a resolvable id is reported rather than refused.
    let deleted = create_network(&router, "class-doomed-net").await;
    let kept = create_network(&router, "class-kept-net").await;
    let answer = call(&router, "DELETE", &format!("/networks/{deleted}"), None).await;
    assert!(
        (200..300).contains(&answer.status),
        "DeleteNetwork: expected a success, got {} with {}",
        answer.status,
        answer.body
    );

    // (case, the id asked for, the sentence this API states for it, the status and the
    // modelled error shape its outcome decides)
    // The unplaceable rows walk the `NetworkId` space (`@length` 8, `@pattern ^[0-9]{8}$`):
    // both published bounds, a repeated digit, one just below the minted range and one in the
    // middle. The last two rows are the other things an id can be: owned-and-deleted, and a
    // label outside the shape entirely. Every row is the permission class; only the sentence
    // changes with what the store can say.
    let cases: Vec<(&str, String, &str, u16, &str)> = vec![
        (
            "the low bound of the id space",
            "00000000".to_string(),
            ACCESS_DENIED_MESSAGE,
            FORBIDDEN_STATUS,
            "ForbiddenError",
        ),
        (
            "the high bound of the id space",
            "99999999".to_string(),
            ACCESS_DENIED_MESSAGE,
            FORBIDDEN_STATUS,
            "ForbiddenError",
        ),
        (
            "one digit repeated",
            "77777777".to_string(),
            ACCESS_DENIED_MESSAGE,
            FORBIDDEN_STATUS,
            "ForbiddenError",
        ),
        (
            "just below the minted range",
            "09999999".to_string(),
            ACCESS_DENIED_MESSAGE,
            FORBIDDEN_STATUS,
            "ForbiddenError",
        ),
        (
            "the middle of the id space",
            "45678901".to_string(),
            ACCESS_DENIED_MESSAGE,
            FORBIDDEN_STATUS,
            "ForbiddenError",
        ),
        (
            "owned and deleted",
            deleted.clone(),
            NETWORK_GONE_MESSAGE,
            FORBIDDEN_STATUS,
            "ForbiddenError",
        ),
        (
            "a label outside the modelled shape",
            "12x".to_string(),
            ACCESS_DENIED_MESSAGE,
            FORBIDDEN_STATUS,
            "ForbiddenError",
        ),
    ];

    for (case, network_id, message, status, code) in &cases {
        assert_ne!(
            network_id, &kept,
            "case {case:?}: the refused id must not be the one this store still holds"
        );
        let answer = call(&router, "GET", &format!("/networks/{network_id}"), None).await;
        assert_eq!(
            answer.status, *status,
            "case {case:?}: expected the class this outcome decides ({status}), got {} with {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.wire_code(),
            *code,
            "case {case:?}: expected the modelled {code} in the body, got {}",
            answer.body
        );
        assert_eq!(
            answer.error_type, *code,
            "case {case:?}: expected x-amzn-errortype {code}, got {:?}",
            answer.error_type
        );
        assert_eq!(
            answer.message(),
            *message,
            "case {case:?}: expected the fixed sentence {message:?}, got {:?}",
            answer.message()
        );
        assert!(
            !answer.body.to_string().contains(network_id.as_str()),
            "case {case:?}: the refusal must not disclose the id it was asked about, got {}",
            answer.body
        );
        // The authentication class is for a request whose credentials are the problem, so
        // this authenticated read reaches it for no id at all.
        assert_ne!(
            answer.status, UNAUTHORIZED_STATUS,
            "case {case:?}: an authenticated read must not be refused in the authentication \
             class, got {} with {}",
            answer.status, answer.body
        );
    }

    // The control: an id this store CAN place as a network of this account is reported.
    let answer = call(&router, "GET", &format!("/networks/{kept}"), None).await;
    assert_eq!(
        answer.status, 200,
        "case \"a network this store holds\": expected 200, got {} with {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.body["networkId"].as_str(),
        Some(kept.as_str()),
        "case \"a network this store holds\": expected the network back, got {}",
        answer.body
    );
}

/// The rule as ONE statement: whatever the store can say about a `networkId` it cannot
/// serve the caller a network for, the refusal travels in the same class.
///
/// The labels span the three resolutions — a well-formed id the store cannot place (both
/// published bounds of the `NetworkId` digit space, from
/// `smithy_query(query="shape",shape="NetworkId")`, and the middle of it), an id this
/// account owned and deleted, and a label outside `NetworkId` — and the rows span what the
/// store HOLDS while the read is made, so the class can be a function of neither. The set
/// of (status, shape) pairs the refusals carry must therefore hold exactly one element:
/// the permission class.
#[tokio::test]
async fn every_unservable_network_id_is_refused_in_one_class_whatever_the_store_holds() {
    for held in [0_usize, 2] {
        let router = emulator();
        let mut kept = Vec::new();
        for which in 0..held {
            kept.push(create_network(&router, &format!("one-class-kept-{which}")).await);
        }
        let doomed = create_network(&router, "one-class-doomed").await;
        let answer = call(&router, "DELETE", &format!("/networks/{doomed}"), None).await;
        assert!(
            (200..300).contains(&answer.status),
            "{held} network(s) held: DeleteNetwork expected a success, got {} with {}",
            answer.status,
            answer.body
        );

        let labels: Vec<(&str, String)> = vec![
            ("the low bound of the id space", "00000000".to_string()),
            ("the high bound of the id space", "99999999".to_string()),
            ("the middle of the id space", "45678901".to_string()),
            ("owned and deleted", doomed.clone()),
            ("outside the modelled shape", "12x".to_string()),
        ];
        let mut observed: std::collections::BTreeSet<(u16, String)> =
            std::collections::BTreeSet::new();
        for (case, label) in &labels {
            assert!(
                !kept.contains(label),
                "case {case:?} with {held} network(s) held: the refused label must not be one \
                 this store still holds"
            );
            let answer = call(&router, "GET", &format!("/networks/{label}"), None).await;
            observed.insert((answer.status, answer.wire_code().to_string()));
            assert_eq!(
                answer.status, FORBIDDEN_STATUS,
                "case {case:?} with {held} network(s) held: expected the permission class \
                 ({FORBIDDEN_STATUS}), got {} with {}",
                answer.status, answer.body
            );
        }
        let one_class: std::collections::BTreeSet<(u16, String)> =
            [(FORBIDDEN_STATUS, "ForbiddenError".to_string())]
                .into_iter()
                .collect();
        assert_eq!(
            observed, one_class,
            "{held} network(s) held: every refusal of a networkId this API cannot serve must \
             carry one status and one shape, got {observed:?}"
        );

        // The control, per row: a network this store holds is still reported, so the one
        // class is not "every read is refused".
        for id in &kept {
            let answer = call(&router, "GET", &format!("/networks/{id}"), None).await;
            assert_eq!(
                answer.status, 200,
                "{held} network(s) held: the network {id} must still be reported, got {} with {}",
                answer.status, answer.body
            );
        }
    }
}
