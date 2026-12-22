// SPDX-License-Identifier: CC0-1.0

//! `ListNodes` over the wire: the nodes an appliance HOLDS, a page at a time.
//!
//! Every case builds the production `MultiServiceRouter`, mounts this service on one shared
//! engine and dispatches real `restJson1` requests — the same path a socket-served SDK
//! request takes — so what is pinned is the HTTP behaviour, not a handler called directly.
//!
//! The rules under test, each asserted over a SET of inputs rather than one request:
//!
//! * `ListNodes` reports exactly the nodes the stored appliance the `ApplianceArn` names
//!   holds, in the order they came up, each entry rendered from that node's own record and
//!   from the appliance that holds it — whatever the collection's size;
//! * the operation is `@paginated`, so `MaxResults` bounds the page, a `NextToken` resumes
//!   exactly after the node the previous page ended on, and the last page carries none;
//! * a `NextToken` this listing did not issue — forged, minted for ANOTHER appliance's
//!   nodes, minted for the Region's appliances, or naming a node the appliance no longer
//!   holds — is REFUSED (400 `ValidationException`), never served as a restart;
//! * an `ApplianceArn` this emulator holds no appliance for is REFUSED (404
//!   `ResourceNotFoundException`), never answered with a hollow empty page;
//! * the listing is a READ: repeating it reports what was there before.
//!
//! Nothing here waits: the emulator's clock is STOPPED by the harness.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_backupexternal_backupexternal::ops::types::{
    APPLIANCE_ENVIRONMENT_TYPE_VALUES, NODE_MANAGEMENT_STATUS_VALUES,
};
use service_com_amazonaws_backupexternal_backupexternal::state;
use service_com_amazonaws_backupexternal_backupexternal::{
    ComAmazonawsBackupexternalBackupexternalState as ApplianceStore, EmulatedService,
};
use smithy_server_runtime::MultiServiceRouter;

/// The Region the caller's SigV4 credential scope names. Deliberately not the Region a
/// request carrying no scope at all would fall back to, so a case cannot pass by accident.
const REGION: &str = "eu-central-1";

/// An IAM role ARN inside `RoleArn`'s modelled pattern
/// (`^arn:aws[a-z0-9-]{0,30}:iam::[0-9]{12}:role/[a-zA-Z0-9+=,.@_/-]+$`).
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/BackupExternalRole";

/// How many pages one case walks before the listing is declared non-terminating. Far more
/// than any case here needs, so a page that fails to advance is caught rather than looped on
/// forever.
const PAGE_WALK_CEILING: usize = 50;

/// A backup-external emulator and the one wire path into it.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These cases exercise the modelled behaviour, not signature verification.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        // With the clock stopped no transition falls due, so nothing a case asserts can
        // depend on how fast the host ran the case before it.
        ::service_common::clock::stop(&*engine).expect("the in-memory engine holds a clock");
        Self { router, engine }
    }

    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> Answer {
        let payload = body
            .map(|value| serde_json::to_vec(&value).expect("a serializable request body"))
            .unwrap_or_default();
        let request = ::http::Request::builder()
            .method(method)
            .uri(format!(
                "https://backup-external.{REGION}.amazonaws.com{path}"
            ))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEXAMPLE/20260112/{REGION}/backup-external/aws4_request, \
                     SignedHeaders=host, Signature=deadbeef"
                ),
            )
            .header("content-type", "application/json")
            .body(::bytes::Bytes::from(payload))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let raw = response.body().clone();
        let document = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or_else(|error| {
                panic!(
                    "{method} {path} answered {status} with a body that is not JSON \
                     ({error}): {:?}",
                    String::from_utf8_lossy(&raw)
                )
            })
        };
        Answer {
            status,
            error_type,
            document,
        }
    }

    /// Create an appliance of `environment_type` that must be accepted, answering its
    /// `ApplianceArn`.
    async fn create_appliance(&self, case: &str, environment_type: &str) -> String {
        let body = json!({
            "ApplianceName": format!("nodes-{case}"),
            "EnvironmentType": environment_type,
            "ApplianceIamRoleArn": ROLE_ARN,
            "NodeFaultTolerance": 1,
            "NetworkConfiguration": {
                "SubnetGateway": "10.0.0.1",
                "SubnetMask": "255.255.255.0",
                "DnsServers": ["10.0.0.2"],
                "NtpServers": ["10.0.0.3"],
            },
        });
        let answer = self.call("POST", "/appliances/appliance", Some(body)).await;
        answer.expect_status(case, 201);
        answer.text(case, "ApplianceArn")
    }

    /// Record `nodes` on the stored appliance, as nodes that came up on it.
    ///
    /// A node registers itself out of band — no operation of this model registers one — so a
    /// case that needs an appliance holding nodes records them in the store directly, the way
    /// the sibling suites arrange a state no operation reaches.
    fn register_nodes(&self, appliance_arn: &str, nodes: Vec<state::ApplianceNode>) {
        let store = self.engine.state::<ApplianceStore>();
        let mut held = store.lock();
        let appliance = held
            .appliances
            .get_mut(appliance_arn)
            .unwrap_or_else(|| panic!("the store holds the appliance {appliance_arn}"));
        appliance.nodes.extend(nodes);
    }

    /// Drop the node `node_arn` from the stored appliance, leaving every other node it holds.
    fn release_node(&self, appliance_arn: &str, node_arn: &str) {
        let store = self.engine.state::<ApplianceStore>();
        let mut held = store.lock();
        let appliance = held
            .appliances
            .get_mut(appliance_arn)
            .unwrap_or_else(|| panic!("the store holds the appliance {appliance_arn}"));
        appliance.nodes.retain(|node| node.arn != node_arn);
    }

    /// One `ListNodes` call.
    async fn list_nodes(
        &self,
        appliance_arn: &str,
        max_results: Option<i64>,
        next_token: Option<&str>,
    ) -> Answer {
        let mut query: Vec<String> = Vec::new();
        if let Some(max) = max_results {
            query.push(format!("maxResults={max}"));
        }
        if let Some(token) = next_token {
            query.push(format!("nextToken={token}"));
        }
        let suffix = if query.is_empty() {
            String::new()
        } else {
            format!("?{}", query.join("&"))
        };
        self.call(
            "GET",
            &format!(
                "/appliances/appliance/{}/nodes{suffix}",
                encoded(appliance_arn)
            ),
            None,
        )
        .await
    }

    /// Walk the WHOLE listing of `appliance_arn`'s nodes: every `NodeArn` reported, in the
    /// order the pages reported them, and how many pages that took.
    ///
    /// Every page is checked against `max_results` as it arrives, so a page wider than the
    /// one the request asked for fails the case that walked it.
    async fn walk_nodes(
        &self,
        case: &str,
        appliance_arn: &str,
        max_results: Option<i64>,
    ) -> (Vec<String>, usize) {
        let mut reported: Vec<String> = Vec::new();
        let mut next_token: Option<String> = None;
        let mut pages = 0_usize;
        loop {
            let answer = self
                .list_nodes(appliance_arn, max_results, next_token.as_deref())
                .await;
            answer.expect_status(case, 200);
            let nodes = answer.nodes(case);
            if let Some(max) = max_results {
                assert!(
                    i64::try_from(nodes.len()).unwrap_or(i64::MAX) <= max,
                    "case {case:?}: a page holds at most the {max} entries the request asked \
                     for, got {}",
                    nodes.len()
                );
            }
            for node in &nodes {
                reported.push(
                    node["NodeArn"]
                        .as_str()
                        .unwrap_or_else(|| {
                            panic!("case {case:?}: every entry carries a NodeArn, got {node}")
                        })
                        .to_string(),
                );
            }
            pages += 1;
            assert!(
                pages <= PAGE_WALK_CEILING,
                "case {case:?}: the listing did not end within {PAGE_WALK_CEILING} pages"
            );
            next_token = answer.document["NextToken"].as_str().map(str::to_string);
            if next_token.is_none() {
                return (reported, pages);
            }
        }
    }
}

/// One answer from the wire: its status, the error shape `restJson1` names in
/// `x-amzn-errortype`, and its JSON document.
struct Answer {
    status: u16,
    error_type: String,
    document: Value,
}

impl Answer {
    fn expect_status(&self, case: &str, expected: u16) {
        assert_eq!(
            self.status, expected,
            "case {case:?}: expected HTTP {expected}, got {} ({})",
            self.status, self.document
        );
    }

    /// The error CLASS this answer names: the shape `x-amzn-errortype` carries — the header
    /// `restJson1` resolves an error shape from — falling back to the `__type` the error
    /// envelope carries in the document, with any namespace prefix dropped.
    fn error_code(&self) -> String {
        let raw = if self.error_type.is_empty() {
            self.document["__type"].as_str().unwrap_or_default()
        } else {
            self.error_type.as_str()
        };
        raw.rsplit(['#', '/', ':'])
            .next()
            .unwrap_or(raw)
            .to_string()
    }

    /// The error message this answer carries, under either casing the protocols render the
    /// member with.
    fn message(&self) -> String {
        for key in ["Message", "message"] {
            if let Some(text) = self.document[key].as_str() {
                return text.to_string();
            }
        }
        String::new()
    }

    fn text(&self, case: &str, member: &str) -> String {
        self.document[member]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a {member} in the answer, got {}",
                    self.document
                )
            })
            .to_string()
    }

    /// The `Nodes` list the answer carries, which the model makes `@required`.
    fn nodes(&self, case: &str) -> Vec<Value> {
        self.document["Nodes"]
            .as_array()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: Nodes is @required, got {}",
                    self.document
                )
            })
            .clone()
    }
}

/// Percent-encode the one reserved character an `ApplianceArn` carries so the whole ARN fits
/// the single URI label `ListNodes` binds it to: `:` is a path delimiter (RFC 3986 section
/// 2.2). Written out rather than pulled from an escaping crate so this test target adds no
/// dependency, as the sibling suites that bind an ARN to a URI label do.
fn encoded(appliance_arn: &str) -> String {
    appliance_arn.replace('%', "%25").replace(':', "%3A")
}

/// The identifier of the `index`th node a case records, written in the 36-character layout
/// `NodeArn`'s modelled pattern admits (`:appliance-node:[a-zA-Z0-9-]{36}$`).
fn node_id(index: usize) -> String {
    format!("00000000-0000-0000-0000-{index:012}")
}

/// The `index`th node of a case, as it came up: a distinct ARN and a distinct address, so a
/// page that reports the wrong node, or reports one twice, fails the case.
fn node(index: usize) -> state::ApplianceNode {
    state::ApplianceNode::registered(
        state::node_arn(REGION, &node_id(index)),
        format!("10.0.1.{index}"),
        Some("1.2.3".to_string()),
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000 + index as u64),
    )
}

/// The ARNs of `count` nodes, in the order they came up.
fn node_arns(count: usize) -> Vec<String> {
    (0..count).map(node_arn_of).collect()
}

fn node_arn_of(index: usize) -> String {
    state::node_arn(REGION, &node_id(index))
}

/// RULE: a listing reports exactly the nodes the appliance holds, in the order they came up,
/// in pages no wider than the `MaxResults` the request asked for, ending on the page that
/// carries no `NextToken`.
///
/// The rows differ along what the rule generalises over: how many nodes the appliance holds
/// and how wide a page the request asks for — none at all, a page of one, a page narrower
/// than the collection, and a page wider than it.
#[tokio::test]
async fn a_listing_pages_the_nodes_the_appliance_holds_in_order() {
    // (case, how many nodes the appliance holds, the MaxResults asked for, how many pages
    // that listing takes).
    let rows: [(&str, usize, Option<i64>, usize); 7] = [
        ("no nodes at all", 0, None, 1),
        ("no nodes at all, page of one", 0, Some(1), 1),
        ("one node, no page size", 1, None, 1),
        ("one node, page of one", 1, Some(1), 1),
        ("three nodes, page of two", 3, Some(2), 2),
        ("five nodes, page of one", 5, Some(1), 5),
        ("four nodes, page wider than the collection", 4, Some(100), 1),
    ];

    for (case, held, max_results, expected_pages) in rows {
        let emulator = Emulator::new();
        let appliance_arn = emulator.create_appliance(case, "EC2").await;
        emulator.register_nodes(
            &appliance_arn,
            (0..held).map(node).collect::<Vec<state::ApplianceNode>>(),
        );

        let (reported, pages) = emulator.walk_nodes(case, &appliance_arn, max_results).await;
        assert_eq!(
            reported,
            node_arns(held),
            "case {case:?}: expected the appliance's nodes in the order they came up"
        );
        assert_eq!(
            pages, expected_pages,
            "case {case:?}: expected {expected_pages} page(s), got {pages}"
        );
    }
}

/// RULE: every entry is rendered from the stored node and the appliance that holds it — the
/// appliance's ARN and environment, the node's own ARN, address, status, creation time and
/// software version, and the health a node in that status reports.
///
/// The rows differ along the appliance's environment and the node's management status, which
/// is what the rendering varies over; the statuses span the whole modelled vocabulary.
#[tokio::test]
async fn a_node_entry_is_rendered_from_the_stored_record() {
    for environment_type in APPLIANCE_ENVIRONMENT_TYPE_VALUES {
        let emulator = Emulator::new();
        let appliance_arn = emulator
            .create_appliance(environment_type, environment_type)
            .await;
        let deleted_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let mut recorded: Vec<state::ApplianceNode> = Vec::new();
        for (index, status) in NODE_MANAGEMENT_STATUS_VALUES.iter().enumerate() {
            let mut held = node(index);
            held.management_status = (*status).to_string();
            // A node that is gone carries the instant it went; one that is not carries none.
            if *status == "DELETED" {
                held.deleted_at = Some(deleted_at);
            }
            recorded.push(held);
        }
        emulator.register_nodes(&appliance_arn, recorded.clone());

        let answer = emulator.list_nodes(&appliance_arn, None, None).await;
        answer.expect_status(environment_type, 200);
        let reported = answer.nodes(environment_type);
        assert_eq!(
            reported.len(),
            recorded.len(),
            "case {environment_type:?}: expected every recorded node, got {}",
            answer.document
        );

        for (held, entry) in recorded.iter().zip(reported.iter()) {
            let case = format!("{environment_type} {}", held.management_status);
            assert_eq!(
                entry["ApplianceArn"].as_str(),
                Some(appliance_arn.as_str()),
                "case {case:?}: expected the holding appliance's ARN, got {entry}"
            );
            assert_eq!(
                entry["NodeArn"].as_str(),
                Some(held.arn.as_str()),
                "case {case:?}: expected the stored node's ARN, got {entry}"
            );
            assert_eq!(
                entry["IpAddress"].as_str(),
                Some(held.ip_address.as_str()),
                "case {case:?}: expected the stored address, got {entry}"
            );
            assert_eq!(
                entry["EnvironmentType"].as_str(),
                Some(*environment_type),
                "case {case:?}: a node runs in its appliance's environment, got {entry}"
            );
            assert_eq!(
                entry["NodeManagementStatus"].as_str(),
                Some(held.management_status.as_str()),
                "case {case:?}: expected the stored status, got {entry}"
            );
            let expected_health = if held.management_status == state::NODE_STATUS_AVAILABLE {
                "HEALTHY"
            } else {
                "UNKNOWN"
            };
            assert_eq!(
                entry["HealthStatus"].as_str(),
                Some(expected_health),
                "case {case:?}: expected {expected_health}, got {entry}"
            );
            assert_eq!(
                entry["SoftwareVersion"].as_str(),
                held.software_version.as_deref(),
                "case {case:?}: expected the build the node reported, got {entry}"
            );
            assert_eq!(
                entry["CreatedAt"].as_f64(),
                Some(epoch_seconds(held.created_at)),
                "case {case:?}: expected the instant the node came up, got {entry}"
            );
            assert_eq!(
                entry["DeletedAt"].as_f64(),
                held.deleted_at.map(epoch_seconds),
                "case {case:?}: a node that is gone carries the instant it went, got {entry}"
            );
            assert!(
                entry["Notifications"].is_null(),
                "case {case:?}: nothing notifies about a node in this slice, got {entry}"
            );
        }
    }
}

/// RULE: an `ApplianceArn` this emulator holds no appliance for is refused 404
/// `ResourceNotFoundException`, naming the appliance's own identifier.
///
/// The rows differ along what makes the ARN resolve to nothing: an identifier never minted,
/// another Region's appliance, and another account's — each inside `ApplianceArn`'s own
/// pattern, so the request reaches the handler.
#[tokio::test]
async fn an_appliance_no_record_is_held_for_is_refused() {
    let emulator = Emulator::new();
    // The store holds one appliance with one node, so a refusal cannot come from an empty
    // store.
    let held_arn = emulator.create_appliance("held", "EC2").await;
    emulator.register_nodes(&held_arn, vec![node(0)]);

    let unminted = state::appliance_arn(REGION, "ffffffff-ffff-ffff-ffff-ffffffffffff");
    let other_region = state::appliance_arn("us-west-2", "11111111-1111-1111-1111-111111111111");
    let other_account = held_arn.replace(
        &format!(":{}:", ::engine::emulator_account_id()),
        ":210987654321:",
    );
    let rows: [(&str, String); 3] = [
        ("an identifier never minted", unminted),
        ("an appliance of another Region", other_region),
        ("an appliance of another account", other_account),
    ];

    for (case, appliance_arn) in rows {
        let answer = emulator.list_nodes(&appliance_arn, None, None).await;
        answer.expect_status(case, 404);
        assert_eq!(
            answer.error_code(),
            "ResourceNotFoundException",
            "case {case:?}: expected the modelled refusal, got {}",
            answer.document
        );
        let identifier = appliance_arn
            .rsplit(':')
            .next()
            .expect("an ARN carries a resource identifier");
        assert_eq!(
            answer.message(),
            format!("Appliance not found: {identifier}"),
            "case {case:?}: expected the service's wording for an unresolvable appliance"
        );
    }
}

/// RULE: a `NextToken` this listing did not issue names no page, and is refused 400
/// `ValidationException`.
///
/// The rows differ along how the token fails to name a page of this listing: not a token at
/// all, one minted for another appliance's nodes, one minted for the Region's appliances,
/// and one naming a node the appliance no longer holds.
#[tokio::test]
async fn a_next_token_this_listing_did_not_issue_is_refused() {
    let emulator = Emulator::new();
    let appliance_arn = emulator.create_appliance("listed", "EC2").await;
    emulator.register_nodes(&appliance_arn, (0..3).map(node).collect::<Vec<_>>());
    let other_arn = emulator.create_appliance("other", "EC2").await;
    emulator.register_nodes(&other_arn, (0..3).map(node).collect::<Vec<_>>());

    // A token this listing DID issue, for the page after the first node of the other
    // appliance.
    let other_token = emulator
        .list_nodes(&other_arn, Some(1), None)
        .await
        .text("other", "NextToken");
    // A token the Region's APPLIANCE listing issued: a different sequence under a different
    // scope.
    let appliance_token = emulator
        .call("GET", "/appliances/appliance?maxResults=1", None)
        .await
        .text("appliances", "NextToken");
    // A token of THIS listing whose node the appliance no longer holds.
    let stale_token = emulator
        .list_nodes(&appliance_arn, Some(1), None)
        .await
        .text("stale", "NextToken");
    emulator.release_node(&appliance_arn, &node_arn_of(0));

    let rows: [(&str, String); 5] = [
        ("not a token at all", "not-a-token".to_string()),
        ("hexadecimal this store never minted", "deadbeef".to_string()),
        ("a token minted for another appliance's nodes", other_token),
        ("a token minted for the Region's appliances", appliance_token),
        ("a token naming a node no longer held", stale_token),
    ];

    for (case, token) in rows {
        let answer = emulator
            .list_nodes(&appliance_arn, None, Some(&token))
            .await;
        answer.expect_status(case, 400);
        assert_eq!(
            answer.error_code(),
            "ValidationException",
            "case {case:?}: expected the modelled refusal, got {}",
            answer.document
        );
        assert_eq!(
            answer.message(),
            "Invalid NextToken",
            "case {case:?}: expected the listing's wording for a token it did not issue"
        );
    }
}

/// RULE: the listing is a READ — it reports the same nodes however often it is called, and
/// changes nothing a later caller sees.
#[tokio::test]
async fn the_listing_reports_the_same_nodes_however_often_it_is_called() {
    let emulator = Emulator::new();
    let appliance_arn = emulator.create_appliance("repeated", "VMWARE").await;
    emulator.register_nodes(&appliance_arn, (0..4).map(node).collect::<Vec<_>>());

    let first = emulator.list_nodes(&appliance_arn, None, None).await;
    first.expect_status("repeated", 200);
    for repeat in 1..=3 {
        let again = emulator.list_nodes(&appliance_arn, None, None).await;
        again.expect_status("repeated", 200);
        assert_eq!(
            again.document, first.document,
            "case {repeat}: a read reports what was there before"
        );
    }
}

/// The wire rendering of a stored instant: `restJson1` carries a `Timestamp` member as
/// seconds since the epoch.
fn epoch_seconds(at: SystemTime) -> f64 {
    at.duration_since(SystemTime::UNIX_EPOCH)
        .expect("an instant at or after the epoch")
        .as_secs_f64()
}
