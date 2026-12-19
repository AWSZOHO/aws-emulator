// SPDX-License-Identifier: CC0-1.0

//! `ListSequenceStores`, end to end over the wire this service speaks.
//!
//! RULE: the listing reports the sequence stores the registry HOLDS, each item read off the
//! record `CreateSequenceStore` stored, narrowed by every member the request's `filter` names
//! and bounded into pages the request's own `nextToken` resumes — so a store a delete took away
//! is absent for the same reason a per-id read of it is not found.
//!
//! The rows differ along what the rule generalises over: WHICH filter member narrows (none, the
//! name, the status, each creation-instant bound), how many stores the registry holds against
//! the page size asked for, and whether the walk is resumed by a token or started fresh.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::private_workflow_runs::{call, emulator, error_code, page_of};
use crate::sequence_stores::{create_store, created_store_id};

/// `POST /sequencestores{query}` — the modelled `ListSequenceStores` binding, whose `filter`
/// travels in the body while `maxResults` and `nextToken` are query parameters.
async fn list_stores(
    router: &MultiServiceRouter,
    query: &str,
    filter: Option<&Value>,
) -> (u16, Value) {
    let body = filter.map(|filter| json!({ "filter": filter }));
    call(
        router,
        "POST",
        &format!("/sequencestores{query}"),
        body.as_ref(),
    )
    .await
}

/// The ids the listing reported, in the order it reported them.
///
/// A page that produced no item states its `sequenceStores` member with null rather than with
/// an empty array (the rule `tests/all/collection_member_presence.rs` pins), so a null reads as
/// the page of none it stands for.
fn listed_ids(case: &str, status: u16, body: &Value) -> Vec<String> {
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ListSequenceStores, got {status} with {body:?}"
    );
    page_of(case, "sequenceStores", body)
        .iter()
        .map(|item| {
            item.get("id")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case:?}: a listed store carried no id: {item:?}"))
                .to_string()
        })
        .collect()
}

#[tokio::test]
async fn the_listing_reports_the_stores_the_registry_holds() {
    let router = emulator();
    // Three stores, created in this order, so the listing's own order can be asserted.
    let mut created = Vec::new();
    for name in ["alpha store", "beta store", "gamma store"] {
        let (status, body) = create_store(&router, &json!({ "name": name })).await;
        created.push((name, created_store_id(name, status, &body)));
    }
    let every: Vec<String> = created.iter().map(|(_, id)| id.clone()).collect();

    let (status, body) = list_stores(&router, "", None).await;
    assert_eq!(
        listed_ids("no filter", status, &body),
        every,
        "case \"no filter\": expected every store in creation order, got {body:?}"
    );
    assert!(
        body.get("nextToken").is_none(),
        "case \"no filter\": the last page must carry no nextToken, got {body:?}"
    );

    // Each listed item is the store's own record: the members `GetSequenceStore` answers are
    // the members the listing carries.
    let listed = body
        .get("sequenceStores")
        .and_then(Value::as_array)
        .expect("a sequenceStores list")
        .clone();
    for ((name, id), item) in created.iter().zip(&listed) {
        for (member, expected) in [
            ("id", Value::String(id.clone())),
            ("name", Value::String((*name).to_string())),
            ("status", Value::String("ACTIVE".to_string())),
            ("eTagAlgorithmFamily", Value::String("MD5up".to_string())),
        ] {
            assert_eq!(
                item.get(member),
                Some(&expected),
                "case {name:?}: expected {member} {expected:?} on the listed store, got {item:?}"
            );
        }
        assert!(
            item.get("updateTime").is_none(),
            "case {name:?}: a store nothing has changed carries no updateTime, got {item:?}"
        );
    }
}

#[tokio::test]
async fn a_filter_narrows_the_listing_to_what_every_member_it_names_selects() {
    let router = emulator();
    let mut ids = Vec::new();
    for name in ["alpha store", "beta store"] {
        let (status, body) = create_store(&router, &json!({ "name": name })).await;
        ids.push(created_store_id(name, status, &body));
    }
    let created_at = {
        let (status, body) = list_stores(&router, "", None).await;
        assert_eq!(status, 200, "expected 200 from ListSequenceStores, got {body:?}");
        body.get("sequenceStores")
            .and_then(Value::as_array)
            .and_then(|items| items.first())
            .and_then(|item| item.get("creationTime"))
            .and_then(Value::as_str)
            .expect("a creationTime on the first listed store")
            .to_string()
    };

    let rows: &[(&str, Value, Vec<String>)] = &[
        // One name selects the one store holding it.
        (
            "by name",
            json!({ "name": "beta store" }),
            vec![ids[1].clone()],
        ),
        // A name no store holds selects none.
        ("by a name no store holds", json!({ "name": "delta" }), Vec::new()),
        // The status every created store rests in selects all of them.
        ("by status", json!({ "status": "ACTIVE" }), ids.clone()),
        // A status none of them is in selects none.
        ("by another status", json!({ "status": "DELETING" }), Vec::new()),
        // The instant a store was recorded at is INSIDE both bounds, so each selects it.
        (
            "createdAfter at the recorded instant",
            json!({ "createdAfter": created_at, "name": "alpha store" }),
            vec![ids[0].clone()],
        ),
        (
            "createdBefore at the recorded instant",
            json!({ "createdBefore": created_at, "name": "alpha store" }),
            vec![ids[0].clone()],
        ),
        // Two members narrow together: a name and a status that do not describe one store
        // select nothing.
        (
            "name and status together",
            json!({ "name": "beta store", "status": "DELETING" }),
            Vec::new(),
        ),
        // No store has been changed, so neither UPDATE bound selects one.
        (
            "updatedAfter with nothing updated",
            json!({ "updatedAfter": created_at }),
            Vec::new(),
        ),
    ];
    for (case, filter, expected) in rows {
        let (status, body) = list_stores(&router, "", Some(filter)).await;
        let actual = listed_ids(case, status, &body);
        assert_eq!(
            &actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?} from {body:?}"
        );
    }
}

#[tokio::test]
async fn the_listing_pages_and_resumes_where_the_token_says() {
    let router = emulator();
    let mut every = Vec::new();
    for name in ["one", "two", "three", "four"] {
        let (status, body) = create_store(&router, &json!({ "name": name })).await;
        every.push(created_store_id(name, status, &body));
    }

    // A page smaller than the registry carries a token, and resuming at it continues the walk
    // exactly where the page stopped; the walk ends with a page that carries none.
    let mut seen = Vec::new();
    let mut query = "?maxResults=2".to_string();
    for page in 0..4 {
        let case = format!("page {page}");
        let (status, body) = list_stores(&router, &query, None).await;
        seen.extend(listed_ids(&case, status, &body));
        match body.get("nextToken").and_then(Value::as_str) {
            Some(token) => query = format!("?maxResults=2&nextToken={token}"),
            None => break,
        }
    }
    assert_eq!(
        seen, every,
        "expected the pages to cover every store exactly once, got {seen:?}"
    );

    // A token this listing never issued is not a resume point.
    let (status, body) = list_stores(&router, "?nextToken=not-a-token", None).await;
    assert_eq!(
        status, 400,
        "case \"a token from nowhere\": expected HTTP 400, got {status} with {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "ValidationException",
        "case \"a token from nowhere\": expected a ValidationException, got {body:?}"
    );
}

#[tokio::test]
async fn a_deleted_store_is_absent_from_the_listing() {
    let router = emulator();
    let mut ids = Vec::new();
    for name in ["kept", "reclaimed"] {
        let (status, body) = create_store(&router, &json!({ "name": name })).await;
        ids.push(created_store_id(name, status, &body));
    }
    let (status, body) = call(
        &router,
        "DELETE",
        &format!("/sequencestore/{}", ids[1]),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "expected 200 from DeleteSequenceStore, got {status} with {body:?}"
    );

    let (status, body) = list_stores(&router, "", None).await;
    assert_eq!(
        listed_ids("after the delete", status, &body),
        vec![ids[0].clone()],
        "case \"after the delete\": expected only the kept store, got {body:?}"
    );
}
