// SPDX-License-Identifier: CC0-1.0

//! Which configuration sets a read reports `DeliveryOptions` for, and what is inside it.
//!
//! The rule under test, in one sentence: a read of a configuration set reports the
//! `DeliveryOptions` structure ONLY for a set that carries a delivery configuration of its own
//! — the structure is the delivery behaviour the set OVERRIDES, so a set no write configured
//! delivery for overrides nothing, follows the account's delivery behaviour and is read back
//! with no such member at all — and the structure a configured set does report states the
//! members that write configured beside the shared-pool delivery mode the set is delivered
//! under, which for a configuration that states none is the `ACCOUNT` value the member
//! documents for exactly that case ("if you don't specify a value, the configuration set uses
//! the shared pool delivery mode of your account").
//!
//! What a set that DOES carry a delivery configuration reports, member for member and through
//! each operation that writes one, is the sibling [`crate::configuration_set_reported_defaults`]
//! and [`crate::configuration_set_option_writes`] suites' table; this one is about which sets
//! report the structure at all and the mode every read of one states.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with this service
//! registered — so what is asserted is the body an SESv2 client reads.
//!
//! The rows span what the rule generalises over: HOW the set came to have no delivery
//! configuration of its own (created naming no delivery object at all, created naming an empty
//! one, created naming each of the other option objects instead, and written back to none by a
//! `PutConfigurationSetDeliveryOptions` that states no member), with sets that DO state a
//! delivery configuration created beside them — each member that may stand alone, and each
//! value the mode's own enum declares — so a reader that invents the structure for a set that
//! configured nothing, one that loses it for a set that configured something, one that invents
//! members inside it and one that overwrites a stated mode with the defaulted value all fail.

use serde_json::{json, Value};
use service_com_amazonaws_sesv2_simpleemailservice_v2::ops::types::SHARED_POOL_DELIVERY_MODE_VALUES;

use crate::configuration_sets::{reported_delivery_options, Ses};

/// Create the set `body` names, asserting the modelled 200.
async fn create(ses: &Ses, case: &str, body: Value) {
    let created = ses.create_set(body).await;
    assert_eq!(
        created.status,
        200,
        "case {case:?}: expected 200 from CreateConfigurationSet, got {} ({})",
        created.status,
        created.message()
    );
}

/// The `DeliveryOptions` the read of `set` reports, or `Value::Null` where it reports none.
async fn reported(ses: &Ses, set: &str) -> Value {
    ses.get_set(set).await.member("DeliveryOptions")
}

#[tokio::test]
async fn a_set_that_configured_no_delivery_is_read_back_with_no_delivery_object() {
    let ses = Ses::new();

    // (case, the create body, the delivery options to write afterwards when the row covers the
    // per-option write). None of these rows leaves the set carrying a delivery configuration of
    // its own, so none of them reports the structure — whatever else the create configured.
    let rows: [(&str, Value, Option<Value>); 6] = [
        (
            "a create naming nothing but the name",
            json!({"ConfigurationSetName": "bare"}),
            None,
        ),
        (
            "a create naming a delivery object that states nothing",
            json!({"ConfigurationSetName": "empty-object", "DeliveryOptions": {}}),
            None,
        ),
        (
            "a create naming the reputation and sending switches",
            json!({
                "ConfigurationSetName": "switches",
                "ReputationOptions": {"ReputationMetricsEnabled": true},
                "SendingOptions": {"SendingEnabled": false},
            }),
            None,
        ),
        (
            "a create naming the suppression options",
            json!({
                "ConfigurationSetName": "suppressing",
                "SuppressionOptions": {"SuppressedReasons": ["BOUNCE"]},
            }),
            None,
        ),
        (
            "a create naming the VDM preferences",
            json!({
                "ConfigurationSetName": "vdm",
                "VdmOptions": {"DashboardOptions": {"EngagementMetrics": "ENABLED"}},
            }),
            None,
        ),
        (
            "a write that states no member over a configured set",
            json!({
                "ConfigurationSetName": "reset",
                "DeliveryOptions": {
                    "TlsPolicy": "REQUIRE",
                    "MaxDeliverySeconds": 900,
                    "SharedPoolDeliveryMode": "REGIONAL",
                },
            }),
            Some(json!({})),
        ),
    ];

    for (case, body, written) in &rows {
        let set = body["ConfigurationSetName"].as_str().unwrap_or_default();
        create(&ses, case, body.clone()).await;
        if let Some(body) = written.clone() {
            let reply = ses
                .call(
                    "PUT",
                    &format!("/v2/email/configuration-sets/{set}/delivery-options"),
                    Some(body),
                )
                .await;
            assert_eq!(
                reply.status,
                200,
                "case {case:?}: expected 200 from PutConfigurationSetDeliveryOptions, got {} ({})",
                reply.status,
                reply.message()
            );
        }
        let answered = reported(&ses, set).await;
        assert_eq!(
            answered,
            Value::Null,
            "case {case:?}: a set that overrides no delivery behaviour must report no \
             DeliveryOptions member, got {answered:?}"
        );
        // A read reports the set without changing it, so the next read reports the same.
        let again = reported(&ses, set).await;
        assert_eq!(
            again,
            Value::Null,
            "case {case:?}: a read must leave the set as it was, got {again:?}"
        );
    }

    // Sets that DO state a delivery configuration, created beside them, report their own — so
    // the rows above pin the absent member rather than a reader that reports nothing at all.
    let mut stated: Vec<(String, Value)> = vec![
        ("delivering".to_string(), json!({"TlsPolicy": "REQUIRE"})),
        (
            "delivering-window".to_string(),
            json!({"MaxDeliverySeconds": 900}),
        ),
    ];
    // One row per value the member's own enum declares
    // (`smithy_query(query="shape",shape="SharedPoolDeliveryMode")`: GLOBAL, REGIONAL, ACCOUNT),
    // the value a caller states to say the set follows the account included.
    for mode in SHARED_POOL_DELIVERY_MODE_VALUES {
        stated.push((
            format!("delivering-{}", mode.to_lowercase()),
            json!({"SharedPoolDeliveryMode": mode}),
        ));
    }
    for (set, options) in &stated {
        create(
            &ses,
            &format!("a create naming the delivery configuration {options:?}"),
            json!({"ConfigurationSetName": set, "DeliveryOptions": options}),
        )
        .await;
        let expected = reported_delivery_options(options.clone());
        let answered = reported(&ses, set).await;
        assert_eq!(
            answered, expected,
            "case {set:?}: expected the configured delivery options {expected:?}, got \
             {answered:?}"
        );
    }

    // And the sets beside them still carry no delivery configuration of their own.
    for (case, body, _) in &rows {
        let set = body["ConfigurationSetName"].as_str().unwrap_or_default();
        let answered = reported(&ses, set).await;
        assert_eq!(
            answered,
            Value::Null,
            "case {case:?}: another set's delivery configuration is not this one's, got \
             {answered:?}"
        );
    }
}
