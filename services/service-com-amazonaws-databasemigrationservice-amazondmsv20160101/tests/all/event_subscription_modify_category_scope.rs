// SPDX-License-Identifier: CC0-1.0

//! `ModifyEventSubscription` and the event categories a source type publishes, read on a
//! subscription that has SETTLED out of `creating` — the state a client has one in by the
//! time it modifies it — over the real wire path (`POST /` with
//! `X-Amz-Target: AmazonDMSv20160101.ModifyEventSubscription`).
//!
//! The rule under test: the event categories a subscription holds belong to the source type
//! it holds, so a modify reads the categories the call LEAVES the subscription with against
//! the source type it leaves it with, and an entry that source type does not publish names a
//! category that does not exist for it — refused with the operation's modelled
//! `ResourceNotFoundFault`, HTTP 400, and AWS's sentence, leaving the subscription exactly as
//! it stood.
//!
//! `ResourceNotFoundFault` is the code because it is one the operation MODELS
//! (`smithy_query(query="operation",operation="ModifyEventSubscription")` lists
//! `AccessDeniedFault`, the five `KMS*` faults, `ResourceNotFoundFault`,
//! `ResourceQuotaExceededFault`, `SNSInvalidTopicFault` and `SNSNoAuthorizationFault`, and
//! nothing else): an SDK's exception classes are generated from exactly that set, so a
//! refusal carrying any other code reaches a client as an unmodeled error and the handler it
//! wrapped the call in never fires.
//!
//! The suite in `event_subscriptions.rs` asserts the same rule on a subscription the create
//! has only just accepted; the rows here add what a settled one shows: the refusal leaves the
//! WHOLE record — its status included — as it stood, every way of putting the pair out of
//! step (`EventCategories` alone, both members at once, `SourceType` alone) reads alike, and
//! the pair in step is still accepted afterwards. Its helpers and catalogs are shared rather
//! than copied.

use serde_json::{json, Value};
use service_com_amazonaws_databasemigrationservice_amazondmsv20160101::state::{
    event_categories_of, EVENT_CATEGORY_GROUPS, EVENT_SUBSCRIPTION_ACTIVE,
    EVENT_SUBSCRIPTION_MODIFYING,
};

use crate::event_subscriptions::{
    category_absent, described, list, poll_until_status, published_category, topic_arn,
    RESOURCE_NOT_FOUND, UNPUBLISHED_CATEGORY,
};
use crate::migration_task_slice::{error_code, text, Emulator};

/// The name the subscription of row `index` is created under.
fn subscription_name(index: usize) -> String {
    format!("es-modify-category-{index}")
}

/// The categories `source_type` publishes, as the service itself reads them
/// ([`event_categories_of`] over the catalog [`EVENT_CATEGORY_GROUPS`], which is what
/// `DescribeEventCategories` reports), rather than scanned again here.
fn published_categories(source_type: &str) -> &'static [&'static str] {
    event_categories_of(source_type).expect("every row names a source type the service announces")
}

/// One case: the subscription a modify is driven against, the members that modify names, and
/// the refusal it has to answer with.
struct Row {
    /// What the case is called in every assertion message.
    case: String,
    /// The source type the subscription is CREATED with.
    created_source_type: String,
    /// The categories the subscription is created with, each one `created_source_type`
    /// publishes.
    created_categories: Vec<String>,
    /// The members the modify names beyond `SubscriptionName`.
    asks: Value,
    /// The source type the call LEAVES the subscription with, which the refusal names.
    effective_source_type: String,
    /// The entry of the effective categories the refusal has to name.
    offending: String,
}

/// The rows, derived from the catalog the service publishes rather than listed again here.
///
/// For every announced source type: each category ANOTHER announced type publishes and it
/// does not, and a category no type publishes at all — asked for with `EventCategories`
/// alone, with both members at once, and with the offending entry sitting after a published
/// one. Then, for every ordered pair of distinct announced types, the rule read from the
/// other side: the categories stay and the SOURCE TYPE moves out from under them.
fn rows() -> Vec<Row> {
    let mut rows = Vec::new();
    for (source_type, published) in EVENT_CATEGORY_GROUPS {
        let in_step = published_category(source_type);
        let mut offenders: Vec<String> = EVENT_CATEGORY_GROUPS
            .iter()
            .flat_map(|(_, others)| others.iter())
            .filter(|category| !published.contains(*category))
            .map(|category| (*category).to_string())
            .collect();
        offenders.push(UNPUBLISHED_CATEGORY.to_string());
        for offending in &offenders {
            // The categories alone: the member that moves, with the source type left as the
            // subscription holds it.
            rows.push(Row {
                case: format!("{source_type} asked for {offending}"),
                created_source_type: (*source_type).to_string(),
                created_categories: vec![in_step.clone()],
                asks: json!({ "EventCategories": [offending] }),
                effective_source_type: (*source_type).to_string(),
                offending: offending.clone(),
            });
            // The same mismatch with BOTH members named: the pair is read together, whichever
            // of the two the call carries.
            rows.push(Row {
                case: format!("{source_type} re-asked for {offending}"),
                created_source_type: (*source_type).to_string(),
                created_categories: vec![in_step.clone()],
                asks: json!({ "SourceType": source_type, "EventCategories": [offending] }),
                effective_source_type: (*source_type).to_string(),
                offending: offending.clone(),
            });
            // The refusal names the offending ENTRY, which is not always the first one.
            rows.push(Row {
                case: format!("{source_type} asked for {offending} after a published one"),
                created_source_type: (*source_type).to_string(),
                created_categories: vec![in_step.clone()],
                asks: json!({ "EventCategories": [in_step.clone(), offending] }),
                effective_source_type: (*source_type).to_string(),
                offending: offending.clone(),
            });
        }
    }
    for (from, published) in EVENT_CATEGORY_GROUPS {
        for (to, _) in EVENT_CATEGORY_GROUPS {
            if from == to {
                continue;
            }
            let Some(held) = published
                .iter()
                .find(|category| !published_categories(to).contains(*category))
            else {
                continue;
            };
            rows.push(Row {
                case: format!("{from} retargeted at {to} holding {held}"),
                created_source_type: (*from).to_string(),
                created_categories: vec![(*held).to_string()],
                asks: json!({ "SourceType": to }),
                effective_source_type: (*to).to_string(),
                offending: (*held).to_string(),
            });
        }
    }
    rows
}

#[tokio::test]
async fn a_settled_subscription_keeps_its_categories_within_its_source_type() {
    let emulator = Emulator::new();
    let rows = rows();
    assert!(
        rows.len() > 1,
        "case \"the table\": expected the published catalogs to yield several rows, got {} row(s)",
        rows.len()
    );

    // Every subscription is created up front, so the one clock-owed settle out of `creating`
    // runs for all of them at once rather than once per row.
    for (index, row) in rows.iter().enumerate() {
        emulator
            .ok(
                &row.case,
                "CreateEventSubscription",
                &json!({
                    "SubscriptionName": subscription_name(index),
                    "SnsTopicArn": topic_arn("es-topic"),
                    "SourceType": row.created_source_type,
                    "EventCategories": row.created_categories,
                }),
            )
            .await;
    }

    for (index, row) in rows.iter().enumerate() {
        let case = row.case.as_str();
        let name = subscription_name(index);
        let settled = poll_until_status(&emulator, case, &name, EVENT_SUBSCRIPTION_ACTIVE).await;

        let mut body = json!({ "SubscriptionName": name });
        for (member, value) in row.asks.as_object().into_iter().flatten() {
            body[member.clone()] = value.clone();
        }
        let (status, response) = emulator.call("ModifyEventSubscription", &body).await;
        assert_eq!(
            (status, error_code(&response), text(&response, "/message")),
            (
                400,
                RESOURCE_NOT_FOUND.to_string(),
                category_absent(&row.offending, &row.effective_source_type)
            ),
            "case {case:?}: expected the modify to be refused as the modelled fault, got \
             {status} {response}"
        );

        // Refused, so the subscription is left exactly as it stood — every member of it, its
        // status included.
        let after = described(&emulator, case, &name).await;
        assert_eq!(
            after, settled,
            "case {case:?}: expected the refused modify to have changed nothing, got {after}"
        );

        // The other side of the rule: the same pair IN step is accepted.
        let in_step = published_category(&row.effective_source_type);
        let accepted = emulator
            .ok(
                case,
                "ModifyEventSubscription",
                &json!({
                    "SubscriptionName": name,
                    "SourceType": row.effective_source_type,
                    "EventCategories": [in_step.clone()],
                }),
            )
            .await;
        assert_eq!(
            (
                text(&accepted, "/EventSubscription/SourceType"),
                list(&accepted, "/EventSubscription/EventCategoriesList"),
                text(&accepted, "/EventSubscription/Status"),
            ),
            (
                row.effective_source_type.clone(),
                vec![in_step.clone()],
                EVENT_SUBSCRIPTION_MODIFYING.to_string()
            ),
            "case {case:?}: expected the in-step pair to be accepted, got {accepted}"
        );
    }
}
