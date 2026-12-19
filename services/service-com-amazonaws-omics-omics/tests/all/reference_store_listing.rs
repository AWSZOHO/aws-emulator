// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `ListReferenceStores`.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is
//! what a signed AWS SDK request observes. The HTTP harness is the one
//! `private_workflow_runs` owns and the create/read helpers the ones `reference_stores`
//! owns.
//!
//! The rules under test:
//!
//! * a listing reports the collection the registry holds: every store
//!   `CreateReferenceStore` stored appears exactly once, in creation order, and an account
//!   holding none is an empty page rather than a refusal;
//! * every member of a listed item is the one the single stored record carries, so an item
//!   and `GetReferenceStore` cannot disagree, and the item carries nothing
//!   `ReferenceStoreDetail` does not model;
//! * `maxResults` bounds one page, only a page with more behind it carries the `nextToken`
//!   that resumes exactly there, and the pages concatenate to the whole collection at any
//!   page size;
//! * a `nextToken` this listing never issued — another listing's included — is the
//!   modelled 400 rather than a resume point;
//! * each `filter` member narrows the listing on its own, a member the filter leaves out
//!   narrows nothing, and the two instant bounds are inclusive;
//! * a store a delete took away is held by nothing, so it leaves the listing;
//! * listing is reporting-only, so a second call answers identically.
//!
//! The rows differ along what the rules generalise over: which optional members a store
//! carries, the width of its text members, whether two stores share one name, the page
//! size, and the filter member named.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::private_workflow_runs::{
    assert_absent, assert_members, call, emulator, error_code, page_of, tag_map,
};
use crate::reference_stores::{create_reference_store, created_reference_store_id};

/// Every member `ReferenceStoreDetail` models, so each is asserted against the one record
/// `GetReferenceStore` reports rather than against whichever member a single row happened
/// to carry.
/// Source: `smithy_query(query="shape",shape="ReferenceStoreDetail")` -> arn | id | name |
/// description | sseConfig | creationTime.
const LIST_ITEM_MEMBERS: &[&str] = &[
    "arn",
    "id",
    "name",
    "description",
    "sseConfig",
    "creationTime",
];

/// Members `ReferenceStoreDetail` does NOT model, so a listed item carries none of them
/// however much the stored store holds — its tags included, which are read through the
/// tagging operations.
/// Source: the same shape, which models no `status`, `statusMessage`, `updateTime` or
/// `tags`.
const NOT_ON_A_LIST_ITEM: &[&str] = &["status", "statusMessage", "updateTime", "tags"];

/// The published bounds of the modelled `maxResults` range (1..100).
/// Source: the `maxResults` member of `ListReferenceStoresRequest`.
const MAX_RESULTS_RANGE: (i64, i64) = (1, 100);

/// The published upper bound of the modelled `ReferenceStoreName` length (1..127).
/// Source: the `name` member of `ReferenceStoreDetail`.
const NAME_BOUND: usize = 127;

/// The published upper bound of the modelled `ReferenceStoreDescription` length (1..255).
/// Source: the `description` member of `ReferenceStoreDetail`.
const DESCRIPTION_BOUND: usize = 255;

/// A KMS key ARN satisfying the modelled `SseConfig$keyArn` (len 20..2048).
const KEY_ARN: &str = "arn:aws:kms:us-west-2:000000000000:key/omics-emulator-key";

/// The name two rows SHARE, so the name filter is asserted on a value that selects more
/// than one store rather than only on a unique one.
const SHARED_NAME: &str = "the shared cohort";

/// `POST /referencestores{query}` — `ListReferenceStores`.
async fn list_reference_stores(
    router: &MultiServiceRouter,
    query: &str,
    filter: Option<&Value>,
) -> (u16, Value) {
    let body = match filter {
        Some(filter) => json!({ "filter": filter }),
        None => json!({}),
    };
    call(
        router,
        "POST",
        &format!("/referencestores{query}"),
        Some(&body),
    )
    .await
}

/// The `referenceStores` of a listing page, with the page asserted to have been served at
/// all. A page that produced no item states the member with nothing, so the page of none is
/// read off that too.
fn listed(case: &str, status: u16, body: &Value) -> Vec<Value> {
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from ListReferenceStores, got {body:?}"
    );
    // A page that produced no item states its `referenceStores` member with null rather than
    // with an empty array (the rule `tests/all/collection_member_presence.rs` pins), so a
    // null reads as the page of none it stands for.
    page_of(case, "referenceStores", body)
}

/// The `id` of each item of a page, in the order the page carried them.
fn listed_ids(page: &[Value]) -> Vec<String> {
    page.iter()
        .map(|item| {
            item.get("id")
                .and_then(Value::as_str)
                .unwrap_or("<no id>")
                .to_string()
        })
        .collect()
}

/// `GET /referencestore/{id}` — `GetReferenceStore`, the per-id reader a listed item is
/// asserted against.
async fn get_reference_store(router: &MultiServiceRouter, id: &str) -> (u16, Value) {
    call(router, "GET", &format!("/referencestore/{id}"), None).await
}

/// One row of the fixture: a create request and the name it stores under.
struct StoreCase {
    case: &'static str,
    /// The `name` the row creates its store under, which is also what the name filter
    /// selects it by.
    name: String,
    /// The rest of the request body, without the `name`/`clientToken` the row fills in.
    request: Value,
}

/// The rows the listing is asserted over: one per way a stored reference store can differ,
/// so the rules are asserted over the class and not over one store. They vary along which
/// optional members the create carried, the form of the encryption settings, the size of
/// the tag map, the width of the text members up to each published bound, and whether the
/// store shares its name with another.
fn store_cases() -> Vec<StoreCase> {
    vec![
        StoreCase {
            case: "only the required name",
            name: "only the required name".to_string(),
            request: json!({}),
        },
        StoreCase {
            case: "a described store",
            name: "a described store".to_string(),
            request: json!({ "description": "the autumn cohort's reference genomes" }),
        },
        StoreCase {
            case: "a customer managed key",
            name: "a customer managed key".to_string(),
            request: json!({ "sseConfig": { "type": "KMS", "keyArn": KEY_ARN } }),
        },
        StoreCase {
            case: "the first store of a shared name",
            name: SHARED_NAME.to_string(),
            request: json!({ "description": "the first of two" }),
        },
        StoreCase {
            case: "a name at the published bound",
            name: "n".repeat(NAME_BOUND),
            request: json!({ "tags": tag_map(3) }),
        },
        StoreCase {
            case: "the second store of a shared name",
            name: SHARED_NAME.to_string(),
            request: json!({ "sseConfig": { "type": "KMS" } }),
        },
        StoreCase {
            case: "every optional member at once",
            name: "every optional member at once".to_string(),
            request: json!({
                "description": "d".repeat(DESCRIPTION_BOUND),
                "sseConfig": { "type": "KMS", "keyArn": KEY_ARN },
                "tags": tag_map(2),
            }),
        },
    ]
}

/// The request body for a row: its own members plus the `name` and `clientToken` the row
/// is named by.
fn request_for(store: &StoreCase) -> Value {
    let mut body = store.request.as_object().cloned().unwrap_or_default();
    body.insert("name".to_string(), Value::String(store.name.clone()));
    body.insert(
        "clientToken".to_string(),
        Value::String(format!("listing-{}", store.case)),
    );
    Value::Object(body)
}

/// A router holding every row of [`store_cases`], answering it and the store ids in the
/// order they were created.
async fn fixture() -> (MultiServiceRouter, Vec<String>) {
    let router = emulator();
    let mut ids = Vec::new();
    for row in store_cases() {
        let (status, body) = create_reference_store(&router, &request_for(&row)).await;
        ids.push(created_reference_store_id(row.case, status, &body));
    }
    (router, ids)
}

/// Walk the listing from the first page to the last at `page_size`, answering every id it
/// reported in order. Follows the token the listing itself issued, so what is asserted is
/// that the pages concatenate to the whole collection.
async fn walk_listing(
    router: &MultiServiceRouter,
    case: &str,
    page_size: usize,
    total: usize,
) -> Vec<String> {
    let mut seen = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0;
    loop {
        let query = match &token {
            Some(token) => format!("?maxResults={page_size}&nextToken={token}"),
            None => format!("?maxResults={page_size}"),
        };
        let (status, body) = list_reference_stores(router, &query, None).await;
        let page = listed(case, status, &body);
        assert!(
            page.len() <= page_size,
            "case {case:?}: a page of at most {page_size} carried {} items",
            page.len()
        );
        seen.extend(listed_ids(&page));
        pages += 1;
        assert!(
            pages <= total + 1,
            "case {case:?}: paging did not terminate after {pages} pages"
        );
        match body.get("nextToken").and_then(Value::as_str) {
            Some(next) => token = Some(next.to_string()),
            None => break,
        }
    }
    seen
}

#[tokio::test]
async fn the_listing_reports_every_persisted_store_and_pages_over_it() {
    // An account holding no reference store is an empty page, not a refusal and not a
    // token; the modelled `@required` list is still carried.
    let empty = emulator();
    let (status, body) = list_reference_stores(&empty, "", None).await;
    let page = listed("an account with no stores", status, &body);
    assert!(
        page.is_empty(),
        "an account holding no reference store must list none, got {body:?}"
    );
    assert!(
        body.get("nextToken").is_none(),
        "an empty page must carry no nextToken, got {body:?}"
    );

    let (router, created) = fixture().await;

    // The rule generalises over the page size: the pages concatenate to the whole
    // collection in creation order, whatever size is asked for, and only a page with more
    // behind it carries a nextToken.
    for page_size in [1usize, 2, 3, created.len(), MAX_RESULTS_RANGE.1 as usize] {
        let case = format!("page size {page_size}");
        let seen = walk_listing(&router, &case, page_size, created.len()).await;
        assert_eq!(
            seen, created,
            "case {case:?}: expected every reference store in creation order, got {seen:?}"
        );
    }

    // A page that exactly exhausts the collection has nothing behind it, so it carries no
    // token to resume from.
    let query = format!("?maxResults={}", created.len());
    let (status, body) = list_reference_stores(&router, &query, None).await;
    let page = listed("an exact fit", status, &body);
    assert_eq!(
        page.len(),
        created.len(),
        "an exact fit must carry every reference store, got {body:?}"
    );
    assert!(
        body.get("nextToken").is_none(),
        "a page with nothing behind it must carry no nextToken, got {body:?}"
    );
}

#[tokio::test]
async fn a_listed_store_is_the_record_the_reader_reports() {
    let (router, created) = fixture().await;
    let rows = store_cases();

    let (status, body) = list_reference_stores(&router, "", None).await;
    let page = listed("the whole collection", status, &body);
    assert_eq!(
        page.len(),
        created.len(),
        "the listing must report every stored reference store, got {body:?}"
    );

    for (row, (id, item)) in rows.iter().zip(created.iter().zip(&page)) {
        let (status, stored) = get_reference_store(&router, id).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected 200 from GetReferenceStore, got {stored:?}",
            row.case
        );
        for member in LIST_ITEM_MEMBERS {
            assert_eq!(
                item.get(*member),
                stored.get(*member),
                "case {:?}: the listed {member} must be the one GetReferenceStore reports, \
                 got {:?} against {stored:?}",
                row.case,
                item.get(*member)
            );
        }
        assert_members(row.case, "ListReferenceStores", &json!({ "id": id }), item);
        assert_absent(row.case, NOT_ON_A_LIST_ITEM, item);
    }

    // Listing reports: a second call answers identically, so nothing was moved or
    // restamped by the read.
    let (status, again) = list_reference_stores(&router, "", None).await;
    assert_eq!(
        status, 200,
        "expected 200 from a second listing, got {again:?}"
    );
    assert_eq!(
        again, body,
        "a second listing must report the same records, got {again:?}"
    );
}

#[tokio::test]
async fn a_next_token_this_listing_never_issued_is_refused() {
    let (router, created) = fixture().await;

    // A token no listing issued, a tag with nothing behind it, and tokens belonging to
    // this crate's OTHER listings: none of them resumes a walk over the reference stores.
    for token in [
        "not-a-token",
        "refstore_",
        "run_6a6f",
        "rs_3130",
        "ref_3130",
        "rij_3130",
        "mrsu_zz",
        "wf_zz",
    ] {
        let query = format!("?nextToken={token}");
        let (status, body) = list_reference_stores(&router, &query, None).await;
        assert_eq!(
            status, 400,
            "case {token:?}: an unissued nextToken must be refused, got {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {token:?}: expected ValidationException, got {body:?}"
        );
    }

    // The token this listing DID issue resumes exactly where the page stopped.
    let (status, body) = list_reference_stores(&router, "?maxResults=2", None).await;
    let first = listed("the first page", status, &body);
    assert_eq!(
        listed_ids(&first),
        created[..2].to_vec(),
        "the first page must carry the first two stored stores, got {body:?}"
    );
    let token = body
        .get("nextToken")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("expected a ListReferenceStores nextToken, got {body:?}"))
        .to_string();
    let query = format!("?nextToken={token}");
    let (status, body) = list_reference_stores(&router, &query, None).await;
    let resumed = listed("the resumed page", status, &body);
    assert_eq!(
        listed_ids(&resumed),
        created[2..].to_vec(),
        "a nextToken must resume exactly where the page stopped, got {body:?}"
    );
}

#[tokio::test]
async fn max_results_is_honoured_inside_its_published_bounds() {
    let (router, created) = fixture().await;
    let (min, max) = MAX_RESULTS_RANGE;

    // Each published bound of the modelled range is served, bounding the page by the
    // smaller of what was asked for and what the registry holds.
    for requested in [min, 2, max] {
        let query = format!("?maxResults={requested}");
        let (status, body) = list_reference_stores(&router, &query, None).await;
        let page = listed(&format!("maxResults={requested}"), status, &body);
        let expected = (requested as usize).min(created.len());
        assert_eq!(
            page.len(),
            expected,
            "case maxResults={requested}: expected {expected} items, got {body:?}"
        );
    }

    // One past each bound is outside the modelled range, so it is refused rather than
    // clamped.
    for requested in [min - 1, max + 1] {
        let query = format!("?maxResults={requested}");
        let (status, body) = list_reference_stores(&router, &query, None).await;
        assert_eq!(
            status, 400,
            "case maxResults={requested}: expected 400, got {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case maxResults={requested}: expected ValidationException, got {body:?}"
        );
    }
}

#[tokio::test]
async fn each_filter_member_narrows_the_listing_on_its_own() {
    let (router, created) = fixture().await;
    let rows = store_cases();

    // A filter that names no member narrows nothing.
    let (status, body) = list_reference_stores(&router, "", Some(&json!({}))).await;
    let page = listed("a filter naming nothing", status, &body);
    assert_eq!(
        listed_ids(&page),
        created,
        "a filter naming no member must narrow nothing, got {body:?}"
    );

    // The name filter, over every name the fixture stored: each selects exactly the stores
    // carrying it — the two that SHARE a name included — and a name no store carries is an
    // empty page.
    let mut names: Vec<String> = rows.iter().map(|row| row.name.clone()).collect();
    names.push("a name no store carries".to_string());
    for name in &names {
        let expected: Vec<String> = rows
            .iter()
            .zip(&created)
            .filter(|(row, _)| &row.name == name)
            .map(|(_, id)| id.clone())
            .collect();
        let filter = json!({ "name": name });
        let (status, body) = list_reference_stores(&router, "", Some(&filter)).await;
        let page = listed(name, status, &body);
        assert_eq!(
            listed_ids(&page),
            expected,
            "case {name:?}: expected exactly the stores carrying that name, got {body:?}"
        );
    }

    // The two instant bounds, over an interval that holds every store and over one that
    // holds none: each narrows on its own and the two combine.
    let before_everything = "2000-01-01T00:00:00Z";
    let after_everything = "2100-01-01T00:00:00Z";
    for (case, filter, expected) in [
        (
            "createdAfter before every store",
            json!({ "createdAfter": before_everything }),
            created.clone(),
        ),
        (
            "createdBefore after every store",
            json!({ "createdBefore": after_everything }),
            created.clone(),
        ),
        (
            "an interval holding every store",
            json!({ "createdAfter": before_everything, "createdBefore": after_everything }),
            created.clone(),
        ),
        (
            "createdAfter after every store",
            json!({ "createdAfter": after_everything }),
            Vec::new(),
        ),
        (
            "createdBefore before every store",
            json!({ "createdBefore": before_everything }),
            Vec::new(),
        ),
        (
            "an interval holding no store",
            json!({ "createdAfter": before_everything, "createdBefore": before_everything }),
            Vec::new(),
        ),
    ] {
        let (status, body) = list_reference_stores(&router, "", Some(&filter)).await;
        let page = listed(case, status, &body);
        assert_eq!(
            listed_ids(&page),
            expected,
            "case {case:?}: expected {expected:?}, got {body:?}"
        );
    }

    // The name filter composes with the instant bounds: a name the fixture stored, inside
    // an interval that holds nothing, selects nothing.
    let filter = json!({ "name": SHARED_NAME, "createdAfter": after_everything });
    let (status, body) = list_reference_stores(&router, "", Some(&filter)).await;
    let page = listed("a stored name outside the interval", status, &body);
    assert!(
        page.is_empty(),
        "every filter member must narrow together, got {body:?}"
    );

    // Both bounds are INCLUSIVE: a store's own creation instant, named as either bound,
    // selects that store rather than excluding it.
    let (http_status, body) = list_reference_stores(&router, "?maxResults=1", None).await;
    let first = listed("the first store", http_status, &body);
    let instant = first[0]
        .get("creationTime")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("expected a creationTime on the first item, got {body:?}"))
        .to_string();
    for (case, filter) in [
        (
            "createdAfter at the store's own instant",
            json!({ "createdAfter": instant }),
        ),
        (
            "createdBefore at the store's own instant",
            json!({ "createdBefore": instant }),
        ),
    ] {
        let (status, body) = list_reference_stores(&router, "", Some(&filter)).await;
        let page = listed(case, status, &body);
        assert!(
            listed_ids(&page).contains(&created[0]),
            "case {case:?}: an inclusive bound must select the store at that instant, \
             got {body:?}"
        );
    }

    // A filter narrows WITHIN a page, so a filter and maxResults compose: the first store
    // of the shared name is a page of one with the other behind it.
    let shared: Vec<String> = rows
        .iter()
        .zip(&created)
        .filter(|(row, _)| row.name == SHARED_NAME)
        .map(|(_, id)| id.clone())
        .collect();
    assert!(
        shared.len() > 1,
        "the fixture must hold more than one store of the shared name, got {shared:?}"
    );
    let filter = json!({ "name": SHARED_NAME });
    let (status, body) = list_reference_stores(&router, "?maxResults=1", Some(&filter)).await;
    let page = listed("one store of the shared name", status, &body);
    assert_eq!(
        listed_ids(&page),
        shared[..1].to_vec(),
        "a filtered page must carry only the filtered stores, got {body:?}"
    );
    let token = body
        .get("nextToken")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("a filtered page with more behind it must resume, got {body:?}"))
        .to_string();
    let query = format!("?nextToken={token}");
    let (status, body) = list_reference_stores(&router, &query, Some(&filter)).await;
    let page = listed("the rest of the shared name", status, &body);
    assert_eq!(
        listed_ids(&page),
        shared[1..].to_vec(),
        "a filtered walk must concatenate to every filtered store, got {body:?}"
    );
}

#[tokio::test]
async fn a_deleted_store_leaves_the_listing() {
    let (router, created) = fixture().await;

    // A delete takes the store out of the registry, so the listing reports the stores that
    // are left — in the same order — rather than a record nothing can read.
    let mut remaining = created.clone();
    for id in &created {
        let (status, body) = call(&router, "DELETE", &format!("/referencestore/{id}"), None).await;
        assert_eq!(
            status, 200,
            "case {id:?}: expected 200 from DeleteReferenceStore, got {body:?}"
        );
        remaining.retain(|held| held != id);

        let (status, body) = list_reference_stores(&router, "", None).await;
        let page = listed(id, status, &body);
        assert_eq!(
            listed_ids(&page),
            remaining,
            "case {id:?}: a deleted store must leave the listing, got {body:?}"
        );
    }

    // Every store deleted leaves the empty page the account started from.
    let (status, body) = list_reference_stores(&router, "", None).await;
    let page = listed("every store deleted", status, &body);
    assert!(
        page.is_empty(),
        "an emptied registry must list nothing, got {body:?}"
    );
}
