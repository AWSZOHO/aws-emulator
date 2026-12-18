// SPDX-License-Identifier: CC0-1.0

//! A policy's `priority` is the number that ORDERS the account's policies ("A lower number
//! indicates a higher priority"), so it belongs to ONE policy at a time: a create or an
//! update that would place a second policy of the account at a priority another policy
//! already holds is refused with the modelled `ConflictException` (HTTP 409), persists
//! nothing, and leaves the holder at that number — while the number a deleted policy
//! leaves behind is free again.
//!
//! Every case drives the real wire path (`MultiServiceRouter::dispatch` with a restJson1
//! request), so what is asserted is what a client sees. The refusal is checked by reading
//! the store back through `GetPolicy`/`ListPolicies`, not from the create's own answer.

use std::sync::Arc;

use service_com_amazonaws_networksecuritymanager_piccolocustomerapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The HTTP facts a caller branches on, plus the body.
#[derive(Debug)]
struct Reply {
    status: u16,
    /// The restJson1 error code (`x-amzn-errortype`), absent on success.
    error_code: Option<String>,
    json: serde_json::Value,
}

impl Reply {
    fn string_at(&self, member: &str) -> String {
        self.json[member]
            .as_str()
            .unwrap_or_else(|| panic!("{member} is required, got {:?}", self.json))
            .to_string()
    }
}

/// The emulator under test: this one service mounted on the production router.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The wire behaviour under test is the operations', not SigV4's.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    async fn call(&self, method: &str, path: &str, body: Option<serde_json::Value>) -> Reply {
        let payload = match &body {
            Some(value) => bytes::Bytes::from(serde_json::to_vec(value).expect("serialize body")),
            None => bytes::Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(path)
            .header("host", "network-security-manager.us-east-1.amazonaws.com")
            .header("content-type", "application/json")
            // The credential scope is what routes the request to this service.
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261021/us-east-1/\
                 network-security-manager/aws4_request, SignedHeaders=host, Signature=0",
            )
            .body(payload)
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let raw = response.into_body();
        let json = if raw.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or(serde_json::Value::Null)
        };
        Reply {
            status,
            error_code,
            json,
        }
    }

    async fn create(&self, body: serde_json::Value) -> Reply {
        self.call("POST", "/policies", Some(body)).await
    }

    async fn get(&self, policy_id: &str) -> Reply {
        self.call("GET", &format!("/policies/{policy_id}"), None)
            .await
    }

    async fn update(&self, policy_id: &str, body: serde_json::Value) -> Reply {
        self.call("PATCH", &format!("/policies/{policy_id}"), Some(body))
            .await
    }

    async fn delete(&self, policy_id: &str) -> Reply {
        self.call("DELETE", &format!("/policies/{policy_id}"), None)
            .await
    }

    /// Every stored policy as `(policyId, priority)`, from `ListPolicies`.
    async fn listed(&self) -> Vec<(String, i64)> {
        let reply = self.call("GET", "/policies", None).await;
        assert_eq!(
            reply.status, 200,
            "ListPolicies expected 200, got {} {:?}",
            reply.status, reply.json
        );
        reply.json["policies"]
            .as_array()
            .unwrap_or_else(|| panic!("policies is required, got {:?}", reply.json))
            .iter()
            .map(|summary| {
                (
                    summary["policyId"]
                        .as_str()
                        .unwrap_or_else(|| panic!("policyId is required, got {summary:?}"))
                        .to_string(),
                    summary["priority"]
                        .as_i64()
                        .unwrap_or_else(|| panic!("priority is required, got {summary:?}")),
                )
            })
            .collect()
    }
}

/// A `CreatePolicy` body for `firewall_type` at `priority`.
///
/// Each firewall type carries what the model's prose requires of it: a WAF policy carries
/// the `wafConfig` members and one association ("For AWS WAF policies, specify 1 to 100
/// templates or rules"), every other type carries neither.
fn create_body(
    name: &str,
    firewall_type: &str,
    priority: i64,
    is_published: bool,
) -> serde_json::Value {
    let mut configuration = serde_json::json!({
        "remediationEnabled": false,
        "resourcesCleanUp": true,
    });
    if firewall_type == "WAF" {
        configuration["wafConfig"] = serde_json::json!({
            "existingCustomerWebACLResolution": "NO_REMEDIATION",
            "conflictResolution": "MERGE_WHERE_APPLICABLE",
        });
    }
    let mut body = serde_json::json!({
        "policyName": name,
        "priority": priority,
        "firewallType": firewall_type,
        "isPublished": is_published,
        "policyConfiguration": configuration,
    });
    if firewall_type == "WAF" {
        body["associatedTemplateAndRuleList"] = serde_json::json!([{
            "ruleIdentifier": engine::emulator_arn(
                "network-security-manager",
                "us-east-1",
                "rule/priorityrule",
            ),
        }]);
    }
    body
}

/// The sentence the refusal states for `priority`: fixed text, the number the request
/// asked for, and the account the emulator attributes its callers to — read from the same
/// helper the handlers use, never a literal.
fn expected_message(priority: i64) -> String {
    format!(
        "Priority {priority} is already used by another policy in account {}",
        engine::emulator_account_id()
    )
}

/// Assert `reply` is the collision refusal: 409 `ConflictException`, the sentence above,
/// and the holding policy named by `resourceId` / `resourceType`.
fn assert_priority_conflict(label: &str, reply: &Reply, priority: i64, holder_id: &str) {
    assert_eq!(
        reply.status, 409,
        "case {label}: expected 409, got {} {:?}",
        reply.status, reply.json
    );
    assert_eq!(
        reply.error_code.as_deref(),
        Some("ConflictException"),
        "case {label}: expected the ConflictException error code, got {:?}",
        reply.error_code
    );
    assert_eq!(
        reply.json["message"].as_str(),
        Some(expected_message(priority).as_str()),
        "case {label}: expected {:?}, got {:?}",
        expected_message(priority),
        reply.json["message"]
    );
    assert_eq!(
        reply.json["resourceId"].as_str(),
        Some(holder_id),
        "case {label}: the refusal names the policy in conflict, got {:?}",
        reply.json["resourceId"]
    );
    assert_eq!(
        reply.json["resourceType"].as_str(),
        Some("Policy"),
        "case {label}: expected the Policy resource type, got {:?}",
        reply.json["resourceType"]
    );
}

/// One row: a priority, the policy that takes it first and the policy that asks for it
/// second.
#[derive(Debug)]
struct Row {
    label: &'static str,
    priority: i64,
    holder_firewall: &'static str,
    /// Whether the holder is created published (ACTIVE) or as a draft (DRAFT) — a draft
    /// policy is a policy, so it holds its number just as a published one does.
    holder_published: bool,
    second_firewall: &'static str,
}

/// The table. The rows differ along the priority's magnitude (both published bounds of
/// `Priority`'s modelled `@range(min: 1)` domain and a value between them), the holder's
/// status, and the two firewall types involved — the refusal names the ACCOUNT, so it does
/// not depend on the two policies sharing a firewall type.
/// `PolicyFirewallType`'s values come from
/// `smithy_query(query="shape", shape="PolicyFirewallType")`.
fn rows() -> Vec<Row> {
    vec![
        Row {
            label: "two WAF policies, the recorded case",
            priority: 7,
            holder_firewall: "WAF",
            holder_published: true,
            second_firewall: "WAF",
        },
        Row {
            label: "the floor of the modelled range",
            priority: 1,
            holder_firewall: "WAF",
            holder_published: true,
            second_firewall: "WAF",
        },
        Row {
            label: "the top of the modelled range",
            priority: i32::MAX as i64,
            holder_firewall: "WAF",
            holder_published: true,
            second_firewall: "WAF",
        },
        Row {
            label: "a draft policy holds its number too",
            priority: 42,
            holder_firewall: "WAF",
            holder_published: false,
            second_firewall: "WAF",
        },
        Row {
            label: "a shield-advanced policy asking for a WAF policy's number",
            priority: 3,
            holder_firewall: "WAF",
            holder_published: true,
            second_firewall: "SHIELD_ADVANCED",
        },
        Row {
            label: "a WAF policy asking for a shield-advanced policy's number",
            priority: 500,
            holder_firewall: "SHIELD_ADVANCED",
            holder_published: true,
            second_firewall: "WAF",
        },
    ]
}

/// A priority next to `priority` that no policy of the row holds — one step inside the
/// modelled domain, so the top of the range steps down instead of overflowing.
fn neighbouring_priority(priority: i64) -> i64 {
    if priority == i32::MAX as i64 {
        priority - 1
    } else {
        priority + 1
    }
}

/// RULE: a create that asks for a priority another policy of the account already holds is
/// refused, stores nothing, and leaves the holder at that priority — while the same create
/// at a free priority succeeds.
#[tokio::test]
async fn a_create_at_a_taken_priority_is_refused() {
    for row in rows() {
        let label = row.label;
        let emulator = Emulator::new();

        let holder = emulator
            .create(create_body(
                "priority-holder",
                row.holder_firewall,
                row.priority,
                row.holder_published,
            ))
            .await;
        assert_eq!(
            holder.status, 201,
            "case {label}: the first create expected 201, got {} {:?}",
            holder.status, holder.json
        );
        let holder_id = holder.string_at("policyId");

        let refused = emulator
            .create(create_body(
                "priority-contender",
                row.second_firewall,
                row.priority,
                true,
            ))
            .await;
        assert_priority_conflict(label, &refused, row.priority, &holder_id);

        // The refused policy was not created: the listing holds the holder alone, still at
        // the priority it took.
        let listed = emulator.listed().await;
        assert_eq!(
            listed,
            vec![(holder_id.clone(), row.priority)],
            "case {label}: a refused create must store nothing, got {listed:?}"
        );
        let read = emulator.get(&holder_id).await;
        assert_eq!(
            read.json["priority"].as_i64(),
            Some(row.priority),
            "case {label}: the holder keeps its priority, got {:?}",
            read.json["priority"]
        );
        assert_eq!(
            read.json["policyName"].as_str(),
            Some("priority-holder"),
            "case {label}: the holder is the policy created first, got {:?}",
            read.json["policyName"]
        );

        // Only the collision is refused: the same body at a free number is created.
        let free = neighbouring_priority(row.priority);
        let accepted = emulator
            .create(create_body(
                "priority-contender",
                row.second_firewall,
                free,
                true,
            ))
            .await;
        assert_eq!(
            accepted.status, 201,
            "case {label}: a create at the free priority {free} expected 201, got {} {:?}",
            accepted.status, accepted.json
        );
        assert_eq!(
            accepted.json["priority"].as_i64(),
            Some(free),
            "case {label}: expected priority {free}, got {:?}",
            accepted.json["priority"]
        );
    }
}

/// RULE: the number is held by the policy, not reserved forever — deleting the holder frees
/// its priority for the next create.
#[tokio::test]
async fn deleting_a_policy_frees_its_priority() {
    for row in rows() {
        let label = row.label;
        let emulator = Emulator::new();

        let holder = emulator
            .create(create_body(
                "freed-holder",
                row.holder_firewall,
                row.priority,
                row.holder_published,
            ))
            .await;
        assert_eq!(
            holder.status, 201,
            "case {label}: the first create expected 201, got {} {:?}",
            holder.status, holder.json
        );
        let holder_id = holder.string_at("policyId");

        let deleted = emulator.delete(&holder_id).await;
        assert_eq!(
            deleted.status, 204,
            "case {label}: the delete expected 204, got {} {:?}",
            deleted.status, deleted.json
        );

        let accepted = emulator
            .create(create_body(
                "freed-successor",
                row.second_firewall,
                row.priority,
                true,
            ))
            .await;
        assert_eq!(
            accepted.status, 201,
            "case {label}: a create at the freed priority expected 201, got {} {:?}",
            accepted.status, accepted.json
        );
        let successor_id = accepted.string_at("policyId");
        assert_ne!(
            successor_id, holder_id,
            "case {label}: the successor is a new policy, got {successor_id:?}"
        );
        let read = emulator.get(&successor_id).await;
        assert_eq!(
            read.json["priority"].as_i64(),
            Some(row.priority),
            "case {label}: the successor is stored at the freed priority, got {:?}",
            read.json["priority"]
        );
    }
}

/// RULE: the same uniqueness governs an update — a policy cannot be MOVED onto a priority
/// another policy holds, the refused update changes nothing, and an update that repeats the
/// policy's own priority is not a collision with itself.
#[tokio::test]
async fn an_update_cannot_move_a_policy_onto_a_taken_priority() {
    for row in rows() {
        let label = row.label;
        let emulator = Emulator::new();

        let holder = emulator
            .create(create_body(
                "update-holder",
                row.holder_firewall,
                row.priority,
                row.holder_published,
            ))
            .await;
        assert_eq!(
            holder.status, 201,
            "case {label}: the first create expected 201, got {} {:?}",
            holder.status, holder.json
        );
        let holder_id = holder.string_at("policyId");

        let moving_priority = neighbouring_priority(row.priority);
        let moving = emulator
            .create(create_body(
                "update-mover",
                row.second_firewall,
                moving_priority,
                true,
            ))
            .await;
        assert_eq!(
            moving.status, 201,
            "case {label}: the second create expected 201, got {} {:?}",
            moving.status, moving.json
        );
        let moving_id = moving.string_at("policyId");

        let refused = emulator
            .update(
                &moving_id,
                serde_json::json!({
                    "updateToken": moving.string_at("updateToken"),
                    "isPublished": true,
                    "priority": row.priority,
                }),
            )
            .await;
        assert_priority_conflict(label, &refused, row.priority, &holder_id);

        // The refused update changed nothing: not the priority, not the version, not the
        // token a further update needs.
        let read = emulator.get(&moving_id).await;
        assert_eq!(
            read.json["priority"].as_i64(),
            Some(moving_priority),
            "case {label}: a refused update must leave the priority alone, got {:?}",
            read.json["priority"]
        );
        assert_eq!(
            read.json["version"].as_str(),
            moving.json["version"].as_str(),
            "case {label}: a refused update must not bump the version, got {:?}",
            read.json["version"]
        );
        assert_eq!(
            read.json["updateToken"].as_str(),
            moving.json["updateToken"].as_str(),
            "case {label}: a refused update must not rotate the updateToken, got {:?}",
            read.json["updateToken"]
        );

        // Repeating the policy's OWN priority is not a collision with itself.
        let kept = emulator
            .update(
                &moving_id,
                serde_json::json!({
                    "updateToken": moving.string_at("updateToken"),
                    "isPublished": true,
                    "priority": moving_priority,
                }),
            )
            .await;
        assert_eq!(
            kept.status, 200,
            "case {label}: an update repeating its own priority expected 200, got {} {:?}",
            kept.status, kept.json
        );
        assert_eq!(
            kept.json["priority"].as_i64(),
            Some(moving_priority),
            "case {label}: expected priority {moving_priority}, got {:?}",
            kept.json["priority"]
        );

        // And the holder's number becomes available to the mover once the holder is gone.
        let deleted = emulator.delete(&holder_id).await;
        assert_eq!(
            deleted.status, 204,
            "case {label}: the delete expected 204, got {} {:?}",
            deleted.status, deleted.json
        );
        let moved = emulator
            .update(
                &moving_id,
                serde_json::json!({
                    "updateToken": kept.string_at("updateToken"),
                    "isPublished": true,
                    "priority": row.priority,
                }),
            )
            .await;
        assert_eq!(
            moved.status, 200,
            "case {label}: an update onto a freed priority expected 200, got {} {:?}",
            moved.status, moved.json
        );
        let read = emulator.get(&moving_id).await;
        assert_eq!(
            read.json["priority"].as_i64(),
            Some(row.priority),
            "case {label}: the move is stored, got {:?}",
            read.json["priority"]
        );
    }
}
