// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the ledger record a change to a gateway's OWN
//! configuration leaves, on a gateway of EITHER kind.
//!
//! The rule under test is one rule over a set of calls rather than one recorded
//! request: a call this service accepts that applies a change to a gateway's own
//! configuration appends exactly one `GATEWAY_CONFIG_UPDATE` to that gateway's
//! update ledger, whichever kind of gateway the call addresses — the ledger is
//! what `ListUpdates` answers from, and the only place this service holds that a
//! change was accepted and whether it has committed. The record is `IN_PROGRESS`
//! while the change is in flight and `SUCCESSFUL` once the clock has made its
//! commit due. A call that applies no change accepts no change, so it records
//! none, and a retry of an accepted call is answered from the record it left
//! rather than appending a second one.
//!
//! The rows span what the rule generalises over: both kinds of gateway the
//! listing is addressed to, several configuration values a change states, a
//! sequence of changes to one gateway, a call that states no change at all and a
//! retry of an accepted call.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_rtbfabric_rtbfabric::state::{
    ComAmazonawsRtbfabricRtbfabricState, UPDATE_STATUS_IN_PROGRESS, UPDATE_STATUS_SUCCESSFUL,
    UPDATE_TYPE_GATEWAY_CONFIG, UPDATE_TYPE_LINK_CONFIG,
};
use service_com_amazonaws_rtbfabric_rtbfabric::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region the test signs for.
const REGION: &str = "us-west-2";

/// The status a gateway in service reports while a change it has taken is being
/// put into service.
const UPDATING_STATUS: &str = "PENDING_UPDATE";

/// The status the clock owes a gateway once provisioning, or a change it took, is
/// due.
const IN_SERVICE_STATUS: &str = "ACTIVE";

/// How long a poll waits for a status the clock owes before it gives up. Far
/// above any span this service owes a transition, so a slow or loaded host
/// changes how many times the loop looks, never whether it succeeds.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long such a poll pauses between two looks.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The descriptions the changes below state. Every one satisfies the
/// `^[A-Za-z0-9 ]+$` the model gives both updates' `description`
/// (`smithy_query(query="operation", operation="UpdateRequesterGateway")`), and
/// they differ along what a configuration change generalises over: one word,
/// several words, and digits.
const DESCRIPTIONS: &[&str] = &["Display", "A video exchange", "Fabric 2 of 3"];

/// Which kind of gateway a row addresses. The two kinds take the same kind of
/// configuration change, through an operation of their own, and `ListUpdates` is
/// addressed to a gateway of either kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Requester,
    Responder,
}

impl Kind {
    /// What a failing assertion names this row by.
    fn case(self) -> &'static str {
        match self {
            Kind::Requester => "a requester gateway",
            Kind::Responder => "a responder gateway",
        }
    }

    /// The path segment both the create and the update of this kind hang off, as
    /// the model's `http` bindings lay them out.
    fn segment(self) -> &'static str {
        match self {
            Kind::Requester => "requester-gateway",
            Kind::Responder => "responder-gateway",
        }
    }

    /// A create body carrying the members the model declares required for this
    /// kind.
    fn create_body(self, client_token: &str) -> Value {
        let mut body = json!({
            "vpcId": "vpc-0123456789abcdef0",
            "subnetIds": ["subnet-0123456789abcdef0"],
            "securityGroupIds": ["sg-0123456789abcdef0"],
            "clientToken": client_token,
        });
        if self == Kind::Responder {
            // `port`, `protocol` and a domain name of the caller's own: the
            // members `CreateResponderGateway` declares required.
            body["port"] = json!(443);
            body["protocol"] = json!("HTTPS");
            body["domainName"] = json!("responder.example.com");
        }
        body
    }

    /// An update body stating `description` only when the caller states one, plus
    /// whatever members the operation declares required.
    fn update_body(self, description: Option<&str>, client_token: &str) -> Value {
        let mut body = json!({ "clientToken": client_token });
        if self == Kind::Responder {
            // `UpdateResponderGateway` declares `port` and `protocol` required,
            // and applies neither.
            body["port"] = json!(443);
            body["protocol"] = json!("HTTPS");
        }
        if let Some(description) = description {
            body["description"] = json!(description);
        }
        body
    }
}

fn text(body: &Value, member: &str) -> String {
    body[member].as_str().unwrap_or_default().to_string()
}

/// The entries of a reported list member.
fn entries(body: &Value, member: &str) -> Vec<Value> {
    body[member].as_array().cloned().unwrap_or_default()
}

/// The ids of the updates a listing reports, in the order it reports them.
fn reported_ids(body: &Value) -> Vec<String> {
    entries(body, "updates")
        .iter()
        .map(|update| text(update, "updateId"))
        .collect()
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

    /// Send one restJson1 request and return `(status, parsed body)`.
    async fn send(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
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
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Send one request, asserting it answered 200, and answer with its body.
    async fn accepted(&self, case: &str, method: &str, path: &str, body: Value) -> Value {
        let (status, answered) = self.send(method, path, Some(body)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {method} {path:?} to answer 200, got {status} {answered:?}"
        );
        answered
    }

    /// Create a gateway of `kind` and answer with the id this service minted, once
    /// the gateway is in service.
    async fn in_service_gateway(&self, kind: Kind, client_token: &str) -> String {
        let created = self
            .accepted(
                kind.case(),
                "POST",
                &format!("/{}", kind.segment()),
                kind.create_body(client_token),
            )
            .await;
        let gateway_id = text(&created, "gatewayId");
        self.poll_gateway_status(kind, &gateway_id, IN_SERVICE_STATUS)
            .await;
        gateway_id
    }

    /// Read a gateway until it reports `expected`, and answer with that reading.
    ///
    /// A settled status is owed by the clock, so the test waits for the CONDITION
    /// rather than for a span.
    async fn poll_gateway_status(&self, kind: Kind, gateway_id: &str, expected: &str) -> Value {
        let path = format!("/{}/{gateway_id}", kind.segment());
        let deadline = Instant::now() + POLL_DEADLINE;
        loop {
            let (status, body) = self.send("GET", &path, None).await;
            assert_eq!(
                status, 200,
                "case {:?}: expected {path:?} to answer 200, got {status} {body:?}",
                kind.case()
            );
            if text(&body, "status") == expected {
                return body;
            }
            assert!(
                Instant::now() < deadline,
                "case {:?}: expected {path:?} to reach {expected:?}, got {:?}",
                kind.case(),
                body["status"]
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// One configuration change, over the wire, checked to be accepted.
    async fn update(
        &self,
        kind: Kind,
        gateway_id: &str,
        description: Option<&str>,
        client_token: &str,
    ) -> Value {
        self.accepted(
            kind.case(),
            "POST",
            &format!("/{}/{gateway_id}/update", kind.segment()),
            kind.update_body(description, client_token),
        )
        .await
    }

    /// `ListUpdates` over the wire, asserting the listing answered.
    async fn updates(&self, case: &str, gateway_id: &str, query: &str) -> Value {
        let path = format!("/gateway/{gateway_id}/updates{query}");
        let (status, body) = self.send("GET", &path, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {path:?} to answer 200, got {status} {body:?}"
        );
        body
    }

    /// Read the listing until the record `update_id` reports `expected`, and
    /// answer with that record.
    async fn poll_update_status(&self, gateway_id: &str, update_id: &str, expected: &str) -> Value {
        let deadline = Instant::now() + POLL_DEADLINE;
        loop {
            let body = self
                .updates("polling for a commit", gateway_id, "?maxResults=100")
                .await;
            let found = entries(&body, "updates")
                .into_iter()
                .find(|update| text(update, "updateId") == update_id);
            if let Some(found) = &found {
                if text(found, "status") == expected {
                    return found.clone();
                }
            }
            assert!(
                Instant::now() < deadline,
                "expected update {update_id:?} to reach {expected:?}, got {found:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// The ids in `gateway_id`'s ledger, oldest first, read straight out of the
    /// store.
    ///
    /// Read from state rather than over the wire for two reasons: the requester
    /// gateway's update answers no `updateId` — its modelled output carries no
    /// such member — so the record it appended is addressed through the ledger it
    /// was appended to; and a reporting call materialises the commits the clock
    /// has made due, while the store holds exactly what the accepting call wrote
    /// until something else runs.
    fn recorded_ids(&self, gateway_id: &str) -> Vec<String> {
        let state = self.engine.state::<ComAmazonawsRtbfabricRtbfabricState>();
        let store = state.lock();
        store
            .updates
            .iter()
            .filter(|update| update.gateway_id == gateway_id)
            .map(|update| update.update_id.clone())
            .collect()
    }

    /// One ledger record as the accepting call left it, as `(the kind of change,
    /// the status, whether the clock owes it a commit)`.
    fn stored_update(&self, update_id: &str) -> (String, String, bool) {
        let state = self.engine.state::<ComAmazonawsRtbfabricRtbfabricState>();
        let store = state.lock();
        let update = store
            .updates
            .iter()
            .find(|update| update.update_id == update_id)
            .expect("the accepting call recorded the change it accepted");
        (
            update.update_type.clone(),
            update.status.clone(),
            update.settles_at.is_some(),
        )
    }
}

/// Every accepted configuration change of a gateway of EITHER kind appends
/// exactly one `GATEWAY_CONFIG_UPDATE` to that gateway's ledger: in flight at
/// first, committed once the clock has made the commit due, and reported by
/// `ListUpdates` — with and without the kind filter.
#[tokio::test]
async fn a_configuration_change_on_either_kind_of_gateway_is_recorded() {
    for kind in [Kind::Requester, Kind::Responder] {
        let case = kind.case();
        let fabric = Fabric::new();
        let gateway_id = fabric.in_service_gateway(kind, "ledger-create").await;
        assert!(
            fabric.recorded_ids(&gateway_id).is_empty(),
            "case {case:?}: expected a gateway that has taken no change to have an empty ledger"
        );

        // One change per row, each under a `clientToken` of its own, so each is a
        // request the service accepts rather than a retry of another.
        let mut minted: Vec<String> = Vec::new();
        for (at, description) in DESCRIPTIONS.iter().enumerate() {
            let held = fabric.recorded_ids(&gateway_id);
            let answered = fabric
                .update(
                    kind,
                    &gateway_id,
                    Some(description),
                    &format!("ledger-change-{at}"),
                )
                .await;
            assert_eq!(
                text(&answered, "status"),
                UPDATING_STATUS,
                "case {case:?}: expected the change {description:?} to be accepted as pending, got {answered:?}"
            );

            // Exactly one record more than before, and it is the newest.
            let after = fabric.recorded_ids(&gateway_id);
            assert_eq!(
                after.len(),
                held.len() + 1,
                "case {case:?}: expected the change {description:?} to append exactly one record, held {held:?} then {after:?}"
            );
            assert_eq!(
                after[..held.len()],
                held[..],
                "case {case:?}: expected the records already held to stand, held {held:?} then {after:?}"
            );
            let update_id = after[held.len()].clone();
            assert!(
                update_id.starts_with("update-"),
                "case {case:?}: expected the modelled UpdateId spelling, got {update_id:?}"
            );

            // What the accepting call wrote: a change of this kind, in flight,
            // with the instant the clock owes its commit at.
            let (update_type, status, due) = fabric.stored_update(&update_id);
            assert_eq!(
                update_type, UPDATE_TYPE_GATEWAY_CONFIG,
                "case {case:?}: expected the record of {description:?} to name a change to the gateway's own configuration"
            );
            assert_eq!(
                status, UPDATE_STATUS_IN_PROGRESS,
                "case {case:?}: expected the accepted change {description:?} to be in flight"
            );
            assert!(
                due,
                "case {case:?}: expected the clock to owe the change {description:?} its commit"
            );
            minted.push(update_id);
        }

        // And what the listing reports once the clock has made those commits due.
        for (update_id, description) in minted.iter().zip(DESCRIPTIONS) {
            let committed = fabric
                .poll_update_status(&gateway_id, update_id, UPDATE_STATUS_SUCCESSFUL)
                .await;
            assert_eq!(
                text(&committed, "type"),
                UPDATE_TYPE_GATEWAY_CONFIG,
                "case {case:?}: expected the record of {description:?} to be reported as a gateway configuration change, got {committed:?}"
            );
            assert!(
                committed["createdAt"].is_number(),
                "case {case:?}: expected the record of {description:?} to carry the instant it was accepted, got {committed:?}"
            );
        }

        // The ledger is this gateway's changes, each reported once, oldest first —
        // under no filter, and under the one that names this kind of change.
        for (filter_case, query) in [
            ("no filter at all", String::new()),
            (
                "the kind of change the records are",
                format!("&type={UPDATE_TYPE_GATEWAY_CONFIG}"),
            ),
        ] {
            let body = fabric
                .updates(case, &gateway_id, &format!("?maxResults=100{query}"))
                .await;
            assert_eq!(
                reported_ids(&body),
                minted,
                "case {case:?}: expected {filter_case} to report the gateway's changes, oldest first"
            );
        }

        // A change to a link is another kind of change, and this gateway has taken
        // none: the record of its own configuration changes is not reported there.
        let other = fabric
            .updates(
                case,
                &gateway_id,
                &format!("?maxResults=100&type={UPDATE_TYPE_LINK_CONFIG}"),
            )
            .await;
        assert!(
            reported_ids(&other).is_empty(),
            "case {case:?}: expected no record of another kind of change, got {other:?}"
        );
    }
}

/// The ledger records a change that was ACCEPTED: a retry of an accepted call is
/// answered from the record that call left rather than appending a second one,
/// and a call that applies no change at all records nothing.
#[tokio::test]
async fn a_call_that_accepts_no_change_records_nothing() {
    for kind in [Kind::Requester, Kind::Responder] {
        let case = kind.case();
        let fabric = Fabric::new();
        let gateway_id = fabric.in_service_gateway(kind, "retry-create").await;

        // One accepted change, waited out so the gateway is back in service.
        fabric
            .update(kind, &gateway_id, Some(DESCRIPTIONS[0]), "retry-change")
            .await;
        let after_change = fabric.recorded_ids(&gateway_id);
        assert_eq!(
            after_change.len(),
            1,
            "case {case:?}: expected the accepted change to leave one record, got {after_change:?}"
        );
        fabric
            .poll_gateway_status(kind, &gateway_id, IN_SERVICE_STATUS)
            .await;

        // The retry an SDK would send: the same token with the same parameters.
        fabric
            .update(kind, &gateway_id, Some(DESCRIPTIONS[0]), "retry-change")
            .await;
        let after_retry = fabric.recorded_ids(&gateway_id);
        assert_eq!(
            after_retry, after_change,
            "case {case:?}: expected the retry to be answered from the record it left, got {after_retry:?}"
        );

        if kind == Kind::Requester {
            // `description` is the one member this operation applies and it is
            // optional, so a call stating none asks for no change: the gateway
            // keeps its configuration and its status, and no change was accepted
            // to record. The sibling operation answers a REQUIRED `updateId`, so
            // every call it accepts mints one — which is why this row is the
            // requester gateway's.
            let answered = fabric
                .update(kind, &gateway_id, None, "no-change")
                .await;
            assert_eq!(
                text(&answered, "status"),
                IN_SERVICE_STATUS,
                "case {case:?}: expected a call stating no change to leave the status alone, got {answered:?}"
            );
            let after_no_change = fabric.recorded_ids(&gateway_id);
            assert_eq!(
                after_no_change, after_change,
                "case {case:?}: expected a call that accepted no change to record none, got {after_no_change:?}"
            );
        }
    }
}
