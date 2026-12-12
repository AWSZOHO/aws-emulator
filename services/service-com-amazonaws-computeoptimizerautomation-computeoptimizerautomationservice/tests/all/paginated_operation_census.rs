// SPDX-License-Identifier: CC0-1.0

//! The CENSUS of paginated operations the page-token suites are driven from.
//!
//! The rule under test: the one census a shared suite iterates is every
//! operation the MODEL marks `@paginated`, and the member each row names is that
//! operation's own `@paginated(items: …)`. A census that holds fewer operations
//! than the model marks is a suite that drives fewer listings than it claims, and
//! a guard that reads the census it is checking can only ever confirm itself — so
//! the operations here are read from the model the crate ships rather than from
//! another table of this crate.
//!
//! The tables asserted against it are the three that claim to span every
//! paginated operation of the service:
//! [`crate::page_token_refusals::paginated_operations`] (the requirement each
//! listing reports for a token taken for another query, which five suites
//! iterate), [`crate::page_token_refusals::PAGE_ITEMS`] (the output member each
//! page lands in) and [`crate::shared_page_walk::listings`] (the walk every
//! listing performs). The fingerprint table of
//! [`crate::cross_operation_page_tokens`] is asserted against this same census by
//! its own guard.

use serde_json::{json, Value};

use crate::gated_operation_census::{modelled_operations, MODEL};

/// Every operation the model marks `@paginated`, as `(operation, the output
/// member its page lands in)`, in ascending operation order.
///
/// The operations are the ones the service BINDS ([`modelled_operations`]) whose
/// shape carries `smithy.api#paginated`, and the member is that trait's `items`.
///
/// `pub(crate)` so a guard that has to iterate every paginated operation reads
/// them from the model instead of from the table it is checking.
pub(crate) fn modelled_paginated_operations() -> Vec<(String, String)> {
    let model: Value = serde_json::from_str(MODEL).expect("this service's model parses as JSON");
    let shapes = model["shapes"]
        .as_object()
        .expect("a Smithy model declares shapes");
    // A `@paginated` trait on the SERVICE shape supplies the members an
    // operation's own trait leaves out, so the items member is read through
    // both.
    let service_default = shapes
        .values()
        .find(|shape| shape["type"] == json!("service"))
        .map(|service| service["traits"]["smithy.api#paginated"].clone())
        .unwrap_or(Value::Null);

    modelled_operations()
        .into_iter()
        .filter_map(|operation| {
            let (_, shape) = shapes
                .iter()
                .find(|(id, _)| id.split('#').nth(1) == Some(operation.as_str()))?;
            let paginated = &shape["traits"]["smithy.api#paginated"];
            if !paginated.is_object() {
                return None;
            }
            let items = paginated["items"]
                .as_str()
                .or_else(|| service_default["items"].as_str())
                .unwrap_or_else(|| {
                    panic!("{operation:?} is marked @paginated, so it names an items member")
                });
            Some((operation, items.to_string()))
        })
        .collect()
}

/// Just the names, in ascending order.
fn modelled_paginated_operation_names() -> Vec<String> {
    modelled_paginated_operations()
        .into_iter()
        .map(|(operation, _)| operation)
        .collect()
}

/// The model marks more than one operation `@paginated`, and every one it marks
/// is an operation the service binds — the precondition the censuses below are
/// asserted against, so a model this reader found nothing in cannot make them
/// pass vacuously.
#[test]
fn the_model_marks_the_operations_the_censuses_are_about() {
    let paginated = modelled_paginated_operations();
    assert!(
        paginated.len() > 1,
        "case \"modelled\": the model must mark the paginated operations these censuses are \
         about, got {paginated:?}"
    );
    let bound = modelled_operations();
    for (operation, items) in &paginated {
        assert!(
            bound.contains(operation),
            "case {operation:?}: a paginated operation must be one the service binds, got {bound:?}"
        );
        assert!(
            !items.is_empty(),
            "case {operation:?}: the @paginated items member must be named, got {items:?}"
        );
    }
}

/// The requirement census every page-token suite iterates is exactly the
/// operations the model marks `@paginated`: in both directions, so neither a
/// paginated listing missing from it nor a row naming an operation the model does
/// not mark can pass unnoticed.
#[test]
fn the_requirement_census_is_every_paginated_operation() {
    // An event id of the modelled `EventId` form (`^[0-9A-Za-z]{16}$`): the
    // census is keyed by operation, so which event it names is immaterial.
    const AN_EVENT_ID: &str = "Ev0000000000000c";
    let census: Vec<String> = crate::page_token_refusals::paginated_operations(AN_EVENT_ID)
        .into_iter()
        .map(|(operation, _, _)| operation.to_string())
        .collect();

    let mut deduplicated = census.clone();
    deduplicated.sort();
    deduplicated.dedup();
    assert_eq!(
        deduplicated.len(),
        census.len(),
        "case \"duplicate-rows\": each paginated operation belongs in the census once, got \
         {census:?}"
    );
    assert_eq!(
        deduplicated,
        modelled_paginated_operation_names(),
        "case \"census\": the census must be every operation the model marks @paginated; add a \
         row to `paginated_operations` for each one it is missing. Got {deduplicated:?} against \
         {:?}",
        modelled_paginated_operation_names()
    );

    // Every row's requirement is the crate's one wording for a token taken for
    // another query: it reports what the token had to have been taken for and
    // names no value of any request.
    for (operation, _, requirement) in crate::page_token_refusals::paginated_operations(AN_EVENT_ID)
    {
        assert!(
            requirement.starts_with("Member must be a token returned "),
            "case {operation:?}: the requirement reports what the token had to have been taken \
             for, got {requirement:?}"
        );
    }
}

/// The member each census row reports its page in is that operation's own
/// `@paginated(items: …)`, for every paginated operation of the service — so a
/// suite that reads a page out of the wrong member, or stopped naming one at all,
/// fails here rather than silently reading an empty page.
#[test]
fn every_page_items_member_is_the_one_the_model_names() {
    let mut census: Vec<(String, String)> = crate::page_token_refusals::PAGE_ITEMS
        .iter()
        .map(|(operation, items)| ((*operation).to_string(), (*items).to_string()))
        .collect();
    census.sort();
    assert_eq!(
        census,
        modelled_paginated_operations(),
        "case \"items\": each paginated operation's page lands in the member its @paginated trait \
         names; expected {:?}, got {census:?}",
        modelled_paginated_operations()
    );
}

/// The shared page walk is driven through every paginated operation as well, and
/// each of its rows reads the page out of the member the model names.
#[test]
fn the_page_walk_table_is_every_paginated_operation() {
    // An event id of the modelled `EventId` form: the table is keyed by
    // operation here, so which event it names is immaterial.
    const AN_EVENT_ID: &str = "Ev0000000000000d";
    let mut walked: Vec<(String, String)> = crate::shared_page_walk::listings(AN_EVENT_ID)
        .iter()
        .map(|listing| (listing.operation.to_string(), listing.items.to_string()))
        .collect();
    walked.sort();
    assert_eq!(
        walked,
        modelled_paginated_operations(),
        "case \"walk\": every paginated operation is walked, each reading its page out of the \
         member its @paginated trait names; expected {:?}, got {walked:?}",
        modelled_paginated_operations()
    );
}
