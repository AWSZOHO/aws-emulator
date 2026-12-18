// SPDX-License-Identifier: CC0-1.0

//! The request-only switch of a multi-Region configuration, over the wire.
//!
//! RULE under test: `multiRegionProperties.multiRegionEnabled` says whether the
//! configuration asks for a multi-Region cluster and is a member of REQUESTS alone
//! (`smithy_query(query="doc", shape="MultiRegionProperties",
//! member="multiRegionEnabled")`), so:
//!
//! * a `multiRegionProperties` carrying none of `multiRegionEnabled`,
//!   `witnessRegion` and `clusters` configures nothing and is refused with the
//!   modelled 400 `ValidationException` — a single-Region cluster is asked for by
//!   carrying no `multiRegionProperties` at all;
//! * on `CreateCluster` a switch turned off while a `witnessRegion` or a non-empty
//!   `clusters` is named contradicts itself and is refused the same way;
//! * on `UpdateCluster` a switch turned off is refused whatever else it carries,
//!   because a multi-Region cluster never becomes a single-Region one;
//! * no read reports the switch back: the configuration a cluster reports is the
//!   one it was sent, minus that member, and a configuration that carried only the
//!   switch leaves nothing to report;
//! * a cluster the switch turned on IS a multi-Region cluster before any peer or
//!   witness Region is configured, so it waits in `PENDING_SETUP` until an
//!   `UpdateCluster` peers it with the other clusters, and only then reaches
//!   `ACTIVE`;
//! * and the switch is part of the request a `clientToken` is bound to, so two
//!   requests that differ only in it are two requests.
//!
//! The table spans the class rather than one request: every combination of the
//! switch absent, on and off against no other member, a witness Region, an empty
//! peer list and a named peer, driven through BOTH operations that accept the
//! member.
//!
//! Every case drives the real request path through the `Dsql` harness in
//! `tests/all/harness.rs` — this crate's one test client.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_dsql_dsql::state::{
    STATUS_ACTIVE, STATUS_PENDING_SETUP, STATUS_UPDATING,
};

use crate::client_token_parameter_distinctness::assert_token_conflict;
use crate::harness::{wait_for_the_clock, Answer, Dsql};
use crate::multi_region_cluster_status::{FIRST_REGION, SECOND_REGION, WITNESS_REGION};

/// The `ValidationExceptionReason` a member-value refusal carries. Source: the
/// service's own model, `smithy_query(query="shape",
/// shape="ValidationExceptionReason")` — one of `unknownOperation`, `cannotParse`,
/// `fieldValidationFailed`, `deletionProtectionEnabled`, `other`.
const REASON_FIELD_VALIDATION_FAILED: &str = "fieldValidationFailed";

/// The members a refusal names in `fieldList`, spelled with their path from the
/// request root the way the model's own documentation spells them.
const CONFIGURATION_MEMBER: &str = "multiRegionProperties";
const SWITCH_MEMBER: &str = "multiRegionProperties.multiRegionEnabled";

/// A peer ARN naming a cluster this store does not hold, as `ClusterArn`'s pattern
/// requires one (`^arn:aws(-[^:]+)?:dsql:[a-z0-9-]{1,20}:[0-9]{12}:cluster/[a-z0-9]{26}$`).
fn peer_arn() -> String {
    crate::harness::expected_arn(SECOND_REGION, &crate::cluster_lifecycle::cluster_id_for(910))
}

/// One `multiRegionProperties` and what each operation that writes it must answer.
struct SwitchCase {
    name: &'static str,
    /// The configuration the request carries.
    configuration: Value,
    /// The member a refusal must name, or `None` when the configuration is
    /// accepted by `CreateCluster`.
    create_refuses: Option<&'static str>,
    /// The same for `UpdateCluster`.
    update_refuses: Option<&'static str>,
}

/// The whole class: the switch absent, on and off, crossed with the other members
/// a configuration can name.
fn switch_cases() -> Vec<SwitchCase> {
    vec![
        SwitchCase {
            name: "a configuration that carries nothing at all",
            configuration: json!({}),
            create_refuses: Some(CONFIGURATION_MEMBER),
            update_refuses: Some(CONFIGURATION_MEMBER),
        },
        SwitchCase {
            name: "the switch alone, turned on",
            configuration: json!({"multiRegionEnabled": true}),
            create_refuses: None,
            update_refuses: None,
        },
        SwitchCase {
            name: "the switch alone, turned off",
            configuration: json!({"multiRegionEnabled": false}),
            create_refuses: None,
            update_refuses: Some(SWITCH_MEMBER),
        },
        SwitchCase {
            name: "the switch turned off beside an empty peer list",
            configuration: json!({"multiRegionEnabled": false, "clusters": []}),
            create_refuses: None,
            update_refuses: Some(SWITCH_MEMBER),
        },
        SwitchCase {
            name: "the switch turned off beside a witness Region",
            configuration: json!({"multiRegionEnabled": false, "witnessRegion": WITNESS_REGION}),
            create_refuses: Some(SWITCH_MEMBER),
            update_refuses: Some(SWITCH_MEMBER),
        },
        SwitchCase {
            name: "the switch turned off beside a named peer",
            configuration: json!({"multiRegionEnabled": false, "clusters": [peer_arn()]}),
            create_refuses: Some(SWITCH_MEMBER),
            update_refuses: Some(SWITCH_MEMBER),
        },
        SwitchCase {
            name: "the switch turned on beside a witness Region",
            configuration: json!({"multiRegionEnabled": true, "witnessRegion": WITNESS_REGION}),
            create_refuses: None,
            update_refuses: None,
        },
        SwitchCase {
            name: "the switch turned on beside a named peer",
            configuration: json!({
                "multiRegionEnabled": true,
                "witnessRegion": WITNESS_REGION,
                "clusters": [peer_arn()],
            }),
            create_refuses: None,
            update_refuses: None,
        },
        SwitchCase {
            name: "a witness Region with no switch",
            configuration: json!({"witnessRegion": WITNESS_REGION}),
            create_refuses: None,
            update_refuses: None,
        },
        SwitchCase {
            name: "an empty peer list with no switch",
            configuration: json!({"clusters": []}),
            create_refuses: None,
            update_refuses: None,
        },
    ]
}

/// The configuration a read of the cluster must report: the one that was sent,
/// minus the request-only switch, and nothing at all when the switch was all it
/// carried.
fn reported_configuration(sent: &Value) -> Value {
    let mut remaining = sent.as_object().cloned().unwrap_or_default();
    remaining.remove("multiRegionEnabled");
    if remaining.is_empty() {
        return Value::Null;
    }
    Value::Object(remaining)
}

/// Assert `answer` is the modelled 400 `ValidationException` naming `member`.
fn assert_refused(case: &str, member: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: the configuration must be refused with 400, got {} {:?}",
        answer.status, answer.body
    );
    assert!(
        answer
            .error
            .as_deref()
            .is_some_and(|code| code.contains("ValidationException")),
        "case {case:?}: the wire code must be ValidationException, got {:?}",
        answer.error
    );
    assert!(
        !answer.message().is_empty(),
        "case {case:?}: the modelled @required message must be filled, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.str("reason"),
        REASON_FIELD_VALIDATION_FAILED,
        "case {case:?}: a member-value refusal reports {REASON_FIELD_VALIDATION_FAILED}, got {:?}",
        answer.body
    );
    let field_list = answer.get("fieldList");
    let fields = field_list.as_array().map(Vec::as_slice).unwrap_or_default();
    assert!(
        fields.iter().any(|field| {
            field.get("name").and_then(Value::as_str) == Some(member)
                && field
                    .get("message")
                    .and_then(Value::as_str)
                    .is_some_and(|message| !message.is_empty())
        }),
        "case {case:?}: fieldList must name {member} with a message saying why, got {field_list:?}"
    );
}

/// RULE: `CreateCluster` accepts a `multiRegionProperties` only when it configures
/// something and does not contradict its own switch; a refused create mints
/// nothing, and an accepted one reports the configuration back without the
/// request-only switch.
#[tokio::test]
async fn create_cluster_weighs_the_multi_region_switch_against_the_configuration() {
    for case in switch_cases() {
        let dsql = Dsql::in_region(FIRST_REGION);
        let created = dsql
            .create(json!({
                "deletionProtectionEnabled": false,
                "multiRegionProperties": case.configuration.clone(),
            }))
            .await;

        if let Some(member) = case.create_refuses {
            assert_refused(case.name, member, &created);
            let listed = dsql.list("").await;
            assert_eq!(
                listed
                    .get("clusters")
                    .as_array()
                    .map(Vec::len)
                    .unwrap_or_default(),
                0,
                "case {:?}: a refused CreateCluster must create nothing, got {:?}",
                case.name,
                listed.get("clusters")
            );
            continue;
        }

        assert_eq!(
            created.status, 200,
            "case {:?}: the configuration must be accepted, got {} {:?}",
            case.name, created.status, created.body
        );
        let expected = reported_configuration(&case.configuration);
        assert_eq!(
            created.get("multiRegionProperties"),
            expected,
            "case {:?}: the create must answer {expected:?}, got {:?}",
            case.name,
            created.get("multiRegionProperties")
        );
        let fetched = dsql.get(&created.str("identifier")).await;
        assert_eq!(
            fetched.get("multiRegionProperties"),
            expected,
            "case {:?}: GetCluster must report {expected:?}, got {:?}",
            case.name,
            fetched.get("multiRegionProperties")
        );
    }
}

/// RULE: `UpdateCluster` weighs the same configuration the same way, except that it
/// takes no switch turned off at all; a refused update leaves the cluster exactly as
/// it was, and an accepted one persists the configuration without the switch.
#[tokio::test]
async fn update_cluster_refuses_a_switch_turned_off_whatever_else_it_carries() {
    let cases = switch_cases();
    let dsql = Dsql::in_region(FIRST_REGION);
    // Every fixture is created before the one wait, so the suite waits for the
    // clock once rather than per case.
    let fixtures = dsql.create_settled_many(cases.len()).await;

    for (case, identifier) in cases.iter().zip(fixtures.iter()) {
        let updated = dsql
            .update(
                identifier,
                json!({"multiRegionProperties": case.configuration.clone()}),
            )
            .await;

        if let Some(member) = case.update_refuses {
            assert_refused(case.name, member, &updated);
            let fetched = dsql.get(identifier).await;
            assert_eq!(
                fetched.get("multiRegionProperties"),
                Value::Null,
                "case {:?}: a refused UpdateCluster must persist no configuration, got {:?}",
                case.name,
                fetched.get("multiRegionProperties")
            );
            assert_eq!(
                fetched.str("status"),
                STATUS_ACTIVE,
                "case {:?}: a refused UpdateCluster must not move the cluster's status, got {:?}",
                case.name,
                fetched.str("status")
            );
            continue;
        }

        assert_eq!(
            (updated.status, updated.str("status")),
            (200, STATUS_UPDATING.to_string()),
            "case {:?}: the configuration must be accepted, got {} {:?}",
            case.name,
            updated.status,
            updated.body
        );
        let expected = reported_configuration(&case.configuration);
        let fetched = dsql.get(identifier).await;
        assert_eq!(
            fetched.get("multiRegionProperties"),
            expected,
            "case {:?}: GetCluster must report {expected:?}, got {:?}",
            case.name,
            fetched.get("multiRegionProperties")
        );
    }
}

/// RULE: an `UpdateCluster` REPLACES the configuration a cluster carries, and the
/// request-only switch is no part of that configuration — so an update carrying only the
/// switch leaves the cluster with nothing to report, while the cluster stays the
/// multi-Region cluster it is and keeps waiting for a peering.
#[tokio::test]
async fn an_update_carrying_only_the_switch_replaces_the_configuration_it_found() {
    let dsql = Dsql::in_region(FIRST_REGION);
    let configuration = json!({"witnessRegion": WITNESS_REGION, "clusters": [peer_arn()]});
    let created = dsql
        .create(json!({
            "deletionProtectionEnabled": false,
            "multiRegionProperties": configuration.clone(),
        }))
        .await;
    assert_eq!(
        created.status, 200,
        "the fixture cluster must be created, got {} {:?}",
        created.status, created.body
    );
    let identifier = created.str("identifier");
    wait_for_the_clock().await;
    let before = dsql.get(&identifier).await;
    assert_eq!(
        before.get("multiRegionProperties"),
        configuration,
        "the fixture must enter the update holding {configuration:?}, got {:?}",
        before.get("multiRegionProperties")
    );

    let updated = dsql
        .update(
            &identifier,
            json!({"multiRegionProperties": {"multiRegionEnabled": true}}),
        )
        .await;
    assert_eq!(
        (updated.status, updated.str("status")),
        (200, STATUS_UPDATING.to_string()),
        "the configuration change must be accepted, got {} {:?}",
        updated.status,
        updated.body
    );

    let after = dsql.get(&identifier).await;
    assert_eq!(
        after.get("multiRegionProperties"),
        Value::Null,
        "an update carrying only the switch leaves nothing to report, got {:?}",
        after.get("multiRegionProperties")
    );
    wait_for_the_clock().await;
    let settled = dsql.get(&identifier).await.str("status");
    assert_eq!(
        settled, STATUS_PENDING_SETUP,
        "the cluster stays the multi-Region cluster the switch made it, so it keeps waiting \
         for its peering, got {settled:?}"
    );
}

/// RULE: a cluster the switch turned on is a multi-Region cluster before any peer
/// or witness Region is configured, so the clock settles it into `PENDING_SETUP`
/// and it reaches `ACTIVE` only once an `UpdateCluster` has peered it with the
/// other cluster from both sides.
#[tokio::test]
async fn a_cluster_switched_on_waits_in_pending_setup_until_it_is_peered() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let first = Dsql::sharing(&engine, FIRST_REGION);
    let second = Dsql::sharing(&engine, SECOND_REGION);

    // The cluster the switch alone configures: nothing to report, and nothing
    // peered with it yet.
    let one = first
        .create(json!({
            "deletionProtectionEnabled": false,
            "multiRegionProperties": {"multiRegionEnabled": true},
        }))
        .await;
    assert_eq!(
        one.status, 200,
        "the switched-on cluster must be created, got {} {:?}",
        one.status, one.body
    );
    let (one_id, one_arn) = (one.str("identifier"), one.str("arn"));

    let two = second
        .create(json!({
            "deletionProtectionEnabled": false,
            "multiRegionProperties": {"multiRegionEnabled": true, "clusters": [one_arn]},
        }))
        .await;
    assert_eq!(
        two.status, 200,
        "the peer cluster must be created, got {} {:?}",
        two.status, two.body
    );
    let (two_id, two_arn) = (two.str("identifier"), two.str("arn"));

    wait_for_the_clock().await;
    for (case, client, identifier) in [
        ("the cluster the switch alone configured", &first, &one_id),
        ("the cluster that names it", &second, &two_id),
    ] {
        let settled = client.get(identifier).await;
        assert_eq!(
            settled.str("status"),
            STATUS_PENDING_SETUP,
            "case {case:?}: a cluster switched on waits for its peering, got {:?}",
            settled.str("status")
        );
        assert!(
            settled
                .get("multiRegionProperties")
                .get("multiRegionEnabled")
                .is_none(),
            "case {case:?}: no read reports the request-only switch, got {:?}",
            settled.get("multiRegionProperties")
        );
    }

    // The call the wait is for: the peering is now named from both sides.
    let peered = first
        .update(&one_id, json!({"multiRegionProperties": {"clusters": [two_arn]}}))
        .await;
    assert_eq!(
        (peered.status, peered.str("status")),
        (200, STATUS_UPDATING.to_string()),
        "the configuration change completing the peering must be accepted, got {} {:?}",
        peered.status,
        peered.body
    );

    // One span settles the reconfigured cluster, and one more carries the cluster
    // that was waiting for it.
    wait_for_the_clock().await;
    wait_for_the_clock().await;
    for (case, client, identifier) in [
        ("the reconfigured cluster", &first, &one_id),
        ("the cluster that was waiting for it", &second, &two_id),
    ] {
        let active = client.get(identifier).await.str("status");
        assert_eq!(
            active, STATUS_ACTIVE,
            "case {case:?}: an established peering leaves the cluster {STATUS_ACTIVE}, \
             got {active:?}"
        );
    }
}

/// RULE: the switch is part of the request a `clientToken` is bound to, so two
/// requests that differ only in it are two requests: the second is refused 409
/// `ConflictException` and mints nothing.
#[tokio::test]
async fn a_create_token_is_bound_to_the_multi_region_switch() {
    let pairs = [
        (
            "the switch added to a witness Region",
            json!({"witnessRegion": WITNESS_REGION}),
            json!({"witnessRegion": WITNESS_REGION, "multiRegionEnabled": true}),
        ),
        (
            "the switch turned from on to off",
            json!({"multiRegionEnabled": true}),
            json!({"multiRegionEnabled": false}),
        ),
    ];

    for (index, (case, first, second)) in pairs.iter().enumerate() {
        let dsql = Dsql::in_region(FIRST_REGION);
        let token = format!("switch-bound-{index}");
        let created = dsql
            .create(json!({
                "deletionProtectionEnabled": false,
                "clientToken": token,
                "multiRegionProperties": first.clone(),
            }))
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the first call must answer 200, got {} {:?}",
            created.status, created.body
        );

        let conflict = dsql
            .create(json!({
                "deletionProtectionEnabled": false,
                "clientToken": token,
                "multiRegionProperties": second.clone(),
            }))
            .await;
        assert_token_conflict(case, &conflict);

        let listed = dsql.list("").await;
        assert_eq!(
            listed
                .get("clusters")
                .as_array()
                .map(Vec::len)
                .unwrap_or_default(),
            1,
            "case {case:?}: the refused request must mint nothing, got {:?}",
            listed.get("clusters")
        );
    }
}
