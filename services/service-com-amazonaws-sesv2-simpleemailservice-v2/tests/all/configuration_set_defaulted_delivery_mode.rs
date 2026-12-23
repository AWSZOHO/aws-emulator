// SPDX-License-Identifier: CC0-1.0

//! Which configuration sets a read reports `DeliveryOptions` for.
//!
//! The rule under test, in one sentence: a read of a configuration set reports an option object
//! ONLY where a write configured it, the delivery options included — a set no create and no
//! `PutConfigurationSetDeliveryOptions` gave a delivery configuration carries no
//! `DeliveryOptions` member at all, rather than a structure standing for what a send would fall
//! back to, exactly as a set that configures no tracking, suppression, VDM or archiving options
//! carries none of those.
//!
//! What a set that DOES carry a delivery configuration reports, member for member and through
//! each operation that writes one, is the sibling [`crate::configuration_set_reported_defaults`]
//! and [`crate::configuration_set_option_writes`] suites' table; this one is about which sets
//! report the member at all.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with this service
//! registered — so what is asserted is the body an SESv2 client reads.
//!
//! The rows span what the rule generalises over: HOW the set came to have no delivery
//! configuration (created naming no delivery object at all, and created naming each of the
//! other option objects instead), with a set that does configure delivery created beside them,
//! so a reader that lost the member and one that invents it both fail.

use serde_json::{json, Value};

use crate::configuration_sets::Ses;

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
async fn a_set_nothing_configured_delivery_for_reports_no_delivery_options() {
    let ses = Ses::new();

    // (case, the create body). None of these names a delivery configuration, so none of the
    // sets reports one — whatever else the create configured.
    let rows: [(&str, Value); 4] = [
        (
            "a create naming nothing but the name",
            json!({"ConfigurationSetName": "bare"}),
        ),
        (
            "a create naming the reputation and sending switches",
            json!({
                "ConfigurationSetName": "switches",
                "ReputationOptions": {"ReputationMetricsEnabled": true},
                "SendingOptions": {"SendingEnabled": false},
            }),
        ),
        (
            "a create naming the suppression options",
            json!({
                "ConfigurationSetName": "suppressing",
                "SuppressionOptions": {"SuppressedReasons": ["BOUNCE"]},
            }),
        ),
        (
            "a create naming the VDM preferences",
            json!({
                "ConfigurationSetName": "vdm",
                "VdmOptions": {"DashboardOptions": {"EngagementMetrics": "ENABLED"}},
            }),
        ),
    ];

    for (case, body) in &rows {
        let set = body["ConfigurationSetName"].as_str().unwrap_or_default();
        create(&ses, case, body.clone()).await;
        let answered = reported(&ses, set).await;
        assert_eq!(
            answered,
            Value::Null,
            "case {case:?}: expected no DeliveryOptions member at all, got {answered:?}"
        );
        // A read reports the set without changing it, so the next read reports the same.
        let again = reported(&ses, set).await;
        assert_eq!(
            again,
            Value::Null,
            "case {case:?}: a read must leave the set as it was, got {again:?}"
        );
    }

    // A set that DOES configure delivery, created beside them, reports its own configuration —
    // so the rows above pin which sets report the member rather than a reader that lost it.
    create(
        &ses,
        "a create naming a delivery configuration",
        json!({
            "ConfigurationSetName": "delivering",
            "DeliveryOptions": {"TlsPolicy": "REQUIRE"},
        }),
    )
    .await;
    let answered = reported(&ses, "delivering").await;
    assert_eq!(
        answered,
        json!({"TlsPolicy": "REQUIRE"}),
        "expected the created delivery configuration to be reported, got {answered:?}"
    );
    // And the sets beside it still report none of their own.
    for (case, body) in &rows {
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
