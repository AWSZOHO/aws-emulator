// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for `GetUpdate`: ONE change a gateway has accepted, read back
//! out of the ledger through the `updateId` the accepting call answered with.
//!
//! The rule under test is about state, not about one recorded request: every call
//! this service accepts that changes a gateway, a link one of its ends is, or a
//! routing rule of such a link mints an `updateId` and records the change on the
//! gateway it was addressed to, and this read answers from that record — its kind,
//! the status it stands in, the instant it was accepted and the resource it was
//! accepted on. An id the addressed gateway's ledger does not hold is the one
//! not-found this service answers every unresolved read with, whether nothing ever
//! minted it or another gateway did.
//!
//! The tables span what those rules generalise over: every operation of this
//! service that mints an update id, each member of the modelled `UpdateTarget`
//! union (the gateway itself, a link, a routing rule), both ways an id can fail to
//! resolve, and each published bound of the modelled `UpdateId` length with one
//! value past it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_rtbfabric_rtbfabric::state::{
    ComAmazonawsRtbfabricRtbfabricState, LINK_STATUS_ACTIVE, RESOURCE_NOT_FOUND_MESSAGE,
    UPDATE_STATUS_SUCCESSFUL, UPDATE_TYPE_GATEWAY_CONFIG, UPDATE_TYPE_LINK_CONFIG,
    UPDATE_TYPE_LINK_FLOW, UPDATE_TYPE_ROUTING_RULE,
};
use service_com_amazonaws_rtbfabric_rtbfabric::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region the test signs for.
const REGION: &str = "us-west-2";

/// How long a poll waits for a status the clock owes before it gives up. Far
/// above any span this service owes a transition, so a slow or loaded host
/// changes how many times the loop looks, never whether it succeeds.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits between two looks.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The modelled client errors this read answers with
/// (`smithy_query(query="operation", operation="GetUpdate")`: `errors` carries
/// `ResourceNotFoundException` at `httpError` 404 and `ValidationException` at
/// 400).
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// `LinkLogSettings` with its one required member, as
/// `smithy_query(query="shape", shape="LinkLogSettings")` declares it.
fn log_settings() -> Value {
    json!({ "applicationLogs": { "sampling": { "errorLog": 100.0, "filterLog": 0.0 } } })
}

fn text(body: &Value, member: &str) -> String {
    body[member].as_str().unwrap_or_default().to_string()
}

/// One change a call accepted, and the record `GetUpdate` must report for it.
struct Accepted {
    /// What the call was, for a failing assertion to name.
    case: &'static str,
    /// The gateway the call was addressed to, and so the one whose ledger holds
    /// the record and the one this read is addressed through.
    gateway_id: String,
    /// The id the call answered with.
    update_id: String,
    /// The member of `UpdateType` the change is.
    update_type: &'static str,
    /// The member of `UpdateTarget` the record names, as the read must render it.
    target: Value,
    /// The resource the sibling listing is addressed to for this record, as its
    /// query members state it: a change accepted on a rule is addressed through
    /// its link and that rule, one accepted on a link through that link, and one
    /// accepted on the gateway itself by stating neither member.
    scope: String,
}

/// The one emulated service, behind the same `MultiServiceRouter` the production
/// router assembles, so these calls take the real deserialize -> validate ->
/// handle -> serialize path.
struct Fabric {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Fabric {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// Send one restJson1 request and return `(status, the error code, parsed
    /// body)`.
    async fn send(&self, method: &str, path: &str, body: Option<Value>) -> (u16, String, Value) {
        let bytes = match body {
            Some(body) => Bytes::from(serde_json::to_vec(&body).expect("serialize the body")),
            None => Bytes::new(),
        };
        let request = ::http::Request::builder()
            .method(method)
            .uri(format!("https://rtbfabric.{REGION}.amazonaws.com{path}"))
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/rtbfabric/aws4_request, \
                     SignedHeaders=host, Signature=00"
                ),
            )
            .body(bytes)
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, code, parsed)
    }

    /// Send one request, asserting it answered 200, and answer with its body.
    async fn accepted(&self, case: &str, method: &str, path: &str, body: Value) -> Value {
        let (status, _, answered) = self.send(method, path, Some(body)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {method} {path:?} to answer 200, got {status} {answered:?}"
        );
        answered
    }

    /// A requester gateway, a responder gateway and a link between them that is
    /// up, all over the wire.
    async fn active_link(&self, token: &str) -> (String, String, String) {
        let requester = self
            .accepted(
                "CreateRequesterGateway",
                "POST",
                "/requester-gateway",
                json!({
                    "vpcId": "vpc-0123456789abcdef0",
                    "subnetIds": ["subnet-0123456789abcdef0"],
                    "securityGroupIds": ["sg-0123456789abcdef0"],
                    "clientToken": format!("{token}-requester"),
                }),
            )
            .await;
        let responder = self
            .accepted(
                "CreateResponderGateway",
                "POST",
                "/responder-gateway",
                json!({
                    "vpcId": "vpc-0123456789abcdef0",
                    "subnetIds": ["subnet-0123456789abcdef0"],
                    "securityGroupIds": ["sg-0123456789abcdef0"],
                    "port": 443,
                    "protocol": "HTTPS",
                    "domainName": "responder.example.com",
                    "clientToken": format!("{token}-responder"),
                }),
            )
            .await;
        let requester_id = text(&requester, "gatewayId");
        let responder_id = text(&responder, "gatewayId");
        let link = self
            .accepted(
                "CreateLink",
                "POST",
                &format!("/gateway/{requester_id}/create-link"),
                json!({ "peerGatewayId": responder_id, "logSettings": log_settings() }),
            )
            .await;
        let link_id = text(&link, "linkId");
        self.accepted(
            "AcceptLink",
            "POST",
            &format!("/gateway/{responder_id}/link/{link_id}/accept"),
            json!({ "logSettings": log_settings() }),
        )
        .await;
        self.poll_link_status(&requester_id, &link_id, LINK_STATUS_ACTIVE)
            .await;
        (requester_id, responder_id, link_id)
    }

    /// Read a link until it reports `expected`.
    ///
    /// A settled status is owed by the clock, so the test waits for the CONDITION
    /// rather than for a span.
    async fn poll_link_status(&self, gateway_id: &str, link_id: &str, expected: &str) {
        let path = format!("/gateway/{gateway_id}/link/{link_id}");
        let deadline = Instant::now() + POLL_DEADLINE;
        loop {
            let (status, _, body) = self.send("GET", &path, None).await;
            assert_eq!(
                status, 200,
                "expected GetLink on {path:?} to answer 200, got {status} {body:?}"
            );
            if text(&body, "status") == expected {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "expected {path:?} to reach {expected:?}, got {:?}",
                body["status"]
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// `GetUpdate` over the wire: `(status, the error code, parsed body)`.
    async fn get_update(&self, gateway_id: &str, update_id: &str) -> (u16, String, Value) {
        self.send(
            "GET",
            &format!("/gateway/{gateway_id}/updates/{update_id}"),
            None,
        )
        .await
    }

    /// `GetUpdate` over the wire, asserting it answered 200, and the `update` it
    /// reported.
    async fn update(&self, case: &str, gateway_id: &str, update_id: &str) -> Value {
        let (status, _, body) = self.get_update(gateway_id, update_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetUpdate on {update_id:?} to answer 200, got {status} {body:?}"
        );
        body["update"].clone()
    }

    /// Read one update through `GetUpdate` until it reports `expected`.
    async fn poll_update_status(&self, gateway_id: &str, update_id: &str, expected: &str) -> Value {
        let deadline = Instant::now() + POLL_DEADLINE;
        loop {
            let reported = self
                .update("polling for a commit", gateway_id, update_id)
                .await;
            if text(&reported, "status") == expected {
                return reported;
            }
            assert!(
                Instant::now() < deadline,
                "expected update {update_id:?} to reach {expected:?}, got {reported:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// The status the store holds for `update_id`, read straight out of state.
    fn stored_status(&self, update_id: &str) -> String {
        let state = self.engine.state::<ComAmazonawsRtbfabricRtbfabricState>();
        let store = state.lock();
        store
            .updates
            .iter()
            .find(|update| update.update_id == update_id)
            .expect("the accepting call recorded the update it answered with")
            .status
            .clone()
    }

    /// The summary the sibling listing reports for `update_id`, if the listing
    /// addressing `scope` reports it.
    async fn listed(&self, gateway_id: &str, scope: &str, update_id: &str) -> Option<Value> {
        let path = format!("/gateway/{gateway_id}/updates?maxResults=100{scope}");
        let (status, _, body) = self.send("GET", &path, None).await;
        assert_eq!(
            status, 200,
            "expected ListUpdates on {path:?} to answer 200, got {status} {body:?}"
        );
        body["updates"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .find(|update| text(update, "updateId") == update_id)
    }
}

/// Every call that mints an update id records a change the ledger then hands back
/// through that id: `GetUpdate` reports the kind of change, the resource it was
/// accepted on, the instant it was accepted and the status the record stands in,
/// and the commit the clock owes surfaces through this read too.
#[tokio::test]
async fn every_accepted_change_is_read_back_through_the_id_the_call_answered_with() {
    let fabric = Fabric::new();
    let (requester_id, responder_id, link_id) = fabric.active_link("get-update").await;

    // A rule to change, created on the responder gateway the link answers to.
    let rule = fabric
        .accepted(
            "CreateLinkRoutingRule",
            "POST",
            &format!("/responder-gateway/{responder_id}/link/{link_id}/routing-rule"),
            json!({
                "clientToken": "get-update-rule",
                "priority": 10,
                "conditions": { "pathPrefix": "/bid" },
            }),
        )
        .await;
    let rule_id = text(&rule, "ruleId");

    // Each row is one operation of this service that mints an update id, and the
    // member of `UpdateTarget` its record names.
    let mut accepted: Vec<Accepted> = Vec::new();

    let answered = fabric
        .accepted(
            "UpdateLink",
            "PATCH",
            &format!("/gateway/{requester_id}/link/{link_id}"),
            json!({ "timeoutInMillis": 1_000, "clientToken": "get-update-link" }),
        )
        .await;
    accepted.push(Accepted {
        case: "UpdateLink",
        gateway_id: requester_id.clone(),
        update_id: text(&answered, "updateId"),
        update_type: UPDATE_TYPE_LINK_CONFIG,
        target: json!({ "link": { "linkId": link_id } }),
        scope: format!("&linkId={link_id}"),
    });

    let answered = fabric
        .accepted(
            "UpdateLinkModuleFlow",
            "POST",
            &format!("/gateway/{requester_id}/link/{link_id}/module-flow"),
            json!({ "clientToken": "get-update-module-flow", "modules": [{ "name": "Observe" }] }),
        )
        .await;
    accepted.push(Accepted {
        case: "UpdateLinkModuleFlow",
        gateway_id: requester_id.clone(),
        update_id: text(&answered, "updateId"),
        update_type: UPDATE_TYPE_LINK_FLOW,
        target: json!({ "link": { "linkId": link_id } }),
        scope: format!("&linkId={link_id}"),
    });

    // The precondition `PutLinkFlows` presents back, read here rather than
    // earlier: each change accepted above makes the token a reader handed out
    // before it stale.
    let link_lock_token = text(
        &fabric
            .send(
                "GET",
                &format!("/gateway/{requester_id}/link/{link_id}"),
                None,
            )
            .await
            .2,
        "lockToken",
    );
    let answered = fabric
        .accepted(
            "PutLinkFlows",
            "PUT",
            &format!("/gateway/{requester_id}/link/{link_id}/flows"),
            json!({
                "lockToken": link_lock_token,
                "flows": [],
                "clientToken": "get-update-flows",
            }),
        )
        .await;
    accepted.push(Accepted {
        case: "PutLinkFlows",
        gateway_id: requester_id.clone(),
        update_id: text(&answered, "updateId"),
        update_type: UPDATE_TYPE_LINK_FLOW,
        target: json!({ "link": { "linkId": link_id } }),
        scope: format!("&linkId={link_id}"),
    });

    let answered = fabric
        .accepted(
            "UpdateLinkRoutingRule",
            "PUT",
            &format!("/responder-gateway/{responder_id}/link/{link_id}/routing-rule/{rule_id}"),
            json!({
                "priority": 20,
                "conditions": { "pathPrefix": "/bid/openrtb" },
                "clientToken": "get-update-rule-change",
            }),
        )
        .await;
    accepted.push(Accepted {
        case: "UpdateLinkRoutingRule",
        gateway_id: responder_id.clone(),
        update_id: text(&answered, "updateId"),
        update_type: UPDATE_TYPE_ROUTING_RULE,
        target: json!({ "routingRule": { "linkId": link_id, "ruleId": rule_id } }),
        scope: format!("&linkId={link_id}&ruleId={rule_id}"),
    });

    let answered = fabric
        .accepted(
            "UpdateResponderGateway",
            "POST",
            &format!("/responder-gateway/{responder_id}/update"),
            json!({
                "clientToken": "get-update-gateway",
                "port": 443,
                "protocol": "HTTPS",
                "description": "a changed description",
            }),
        )
        .await;
    accepted.push(Accepted {
        case: "UpdateResponderGateway",
        gateway_id: responder_id.clone(),
        update_id: text(&answered, "updateId"),
        update_type: UPDATE_TYPE_GATEWAY_CONFIG,
        // `smithy.api#Unit`: the target is the gateway itself, so the member
        // carries no value of its own.
        target: json!({ "gateway": {} }),
        // The change was accepted on the gateway itself, which is the resource a
        // listing stating neither member addresses.
        scope: String::new(),
    });

    for change in &accepted {
        let case = change.case;
        // The status this read reports is the one the store holds: nothing runs
        // between the two, and the only write the read makes is the commit the
        // clock had already made due when it ran.
        let reported = fabric
            .update(case, &change.gateway_id, &change.update_id)
            .await;
        assert_eq!(
            text(&reported, "status"),
            fabric.stored_status(&change.update_id),
            "case {case:?}: expected the read to report the status the ledger holds, got {reported:?}"
        );
        assert_eq!(
            text(&reported, "updateId"),
            change.update_id,
            "case {case:?}: expected the record addressed, got {reported:?}"
        );
        assert_eq!(
            text(&reported, "type"),
            change.update_type,
            "case {case:?}: expected the record to name the kind of change, got {reported:?}"
        );
        assert_eq!(
            reported["target"], change.target,
            "case {case:?}: expected the record to name the resource the change was accepted on, got {reported:?}"
        );
        assert!(
            reported["createdAt"].is_number(),
            "case {case:?}: expected the instant the change was accepted, got {reported:?}"
        );
        assert!(
            reported["errorDetails"].is_null(),
            "case {case:?}: expected no failure cause on a change that has not failed, got {reported:?}"
        );

        // And the commit the clock owes, through this same read.
        let committed = fabric
            .poll_update_status(
                &change.gateway_id,
                &change.update_id,
                UPDATE_STATUS_SUCCESSFUL,
            )
            .await;
        assert_eq!(
            committed["target"], change.target,
            "case {case:?}: expected the committed record to name the same resource, got {committed:?}"
        );

        // One update, not two renderings of one: what this read reports and what
        // the listing summarises agree member for member.
        let listed = fabric
            .listed(&change.gateway_id, &change.scope, &change.update_id)
            .await
            .unwrap_or(Value::Null);
        for member in ["updateId", "type", "status", "createdAt"] {
            assert_eq!(
                committed[member], listed[member],
                "case {case:?}: expected the read and the listing to agree on {member:?}, got {committed:?} and {listed:?}"
            );
        }
    }

    // A change accepted on one gateway is not in another's ledger, so the id it
    // minted does not resolve there.
    let other_end = &accepted[0];
    let (status, code, body) = fabric.get_update(&responder_id, &other_end.update_id).await;
    assert_eq!(
        (status, code.as_str()),
        (404, RESOURCE_NOT_FOUND),
        "expected the id of a change accepted on another gateway not to resolve, got {body:?}"
    );
}

/// An id the addressed gateway's ledger does not hold is the one not-found this
/// service answers an unresolved read with — whether nothing minted it, or a
/// gateway this service never stored is addressed.
#[tokio::test]
async fn an_id_the_ledger_does_not_hold_is_not_found() {
    let fabric = Fabric::new();
    let (requester_id, _, _) = fabric.active_link("get-update-absent").await;

    // Each row is one way an id can fail to resolve: the gateway addressed and
    // the id asked for, both well-formed, with nothing behind them.
    let rows: Vec<(&str, String, String)> = vec![
        (
            "an id nothing minted",
            requester_id.clone(),
            "update-0000000000000001".to_string(),
        ),
        (
            "a gateway this service never stored",
            "rtb-gw-00000000".to_string(),
            "update-0000000000000001".to_string(),
        ),
        (
            "an id at the modelled minimum length",
            requester_id.clone(),
            "update-a".to_string(),
        ),
        (
            "an id at the modelled maximum length",
            requester_id.clone(),
            format!("update-{}", "a".repeat(57)),
        ),
    ];

    for (case, gateway_id, update_id) in &rows {
        let (status, code, body) = fabric.get_update(gateway_id, update_id).await;
        assert_eq!(
            (status, code.as_str()),
            (404, RESOURCE_NOT_FOUND),
            "case {case:?}: expected {update_id:?} on {gateway_id:?} not to resolve, got {status} {body:?}"
        );
        assert_eq!(
            text(&body, "message"),
            RESOURCE_NOT_FOUND_MESSAGE,
            "case {case:?}: expected this service's one not-found wording, got {body:?}"
        );
    }
}

/// An `updateId` outside the constraints the model declares for it is refused
/// before any record is looked for.
///
/// The bounds are `UpdateId`'s own, from `smithy_query(query="operation",
/// operation="GetUpdate")`: `length 8..64`, `pattern ^update-[a-z0-9]{1,57}$`. The
/// rows sit one value past each published bound and one outside the pattern's
/// character class; the values AT those bounds are rows of
/// [`an_id_the_ledger_does_not_hold_is_not_found`], which reach the handler.
#[tokio::test]
async fn an_update_id_outside_its_modelled_constraints_is_refused() {
    let fabric = Fabric::new();
    let (requester_id, _, _) = fabric.active_link("get-update-refused").await;

    let rows: Vec<(&str, String)> = vec![
        ("one character short of the minimum length", "update-".to_string()),
        (
            "one character past the maximum length",
            format!("update-{}", "a".repeat(58)),
        ),
        ("uppercase, which the pattern excludes", "update-ABCDEF".to_string()),
        ("another prefix entirely", "change-abcdef".to_string()),
    ];

    for (case, update_id) in &rows {
        let (status, code, body) = fabric.get_update(&requester_id, update_id).await;
        assert_eq!(
            (status, code.as_str()),
            (400, VALIDATION_EXCEPTION),
            "case {case:?}: expected {update_id:?} to be refused, got {status} {body:?}"
        );
    }
}
