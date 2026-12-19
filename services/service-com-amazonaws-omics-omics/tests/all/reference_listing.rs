// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `ListReferences`.
//!
//! Every case drives the real wire path — restJson1 serialization, the modelled-constraint
//! walk and the handlers — so what is asserted is what a signed AWS SDK request observes. A
//! reference exists only because an import put it there, so the harness is the one
//! `reference_imports` owns: this service mounted beside Amazon S3 on ONE engine, with every
//! genome staged through Amazon S3's own `PutObject`.
//!
//! The rules under test:
//!
//! * a listing reports the collection ITS reference store holds at the instant of the call:
//!   every reference an import put there appears exactly once, in creation order, one a
//!   delete took away appears no more, and a store holding none is an empty page rather
//!   than a refusal;
//! * every member of a listed item is the one the single stored record carries, so an item
//!   and `GetReferenceMetadata` cannot disagree, and the item carries nothing
//!   `ReferenceListItem` does not model;
//! * `maxResults` bounds one page, only a page with more behind it carries the `nextToken`
//!   that resumes exactly there, and the pages concatenate to the whole collection at any
//!   page size;
//! * a `nextToken` this listing never issued — another listing's included — is the modelled
//!   400 rather than a resume point;
//! * each `filter` member narrows the listing on its own, a member the filter leaves out
//!   narrows nothing, and the two instant bounds are inclusive;
//! * a reference is held BY a reference store: a store id the registry does not hold — one a
//!   delete took away included — is the modelled 404, and one store's references are never
//!   listed under another;
//! * listing is reporting-only, so a second call over the same collection answers
//!   identically.
//!
//! The rows differ along what the rules generalise over: how many records the imported
//! genome holds, how wide its lines are (so whether any index can address it), the case of
//! its bases and therefore its digest, which optional members its import source carried, the
//! page size, the filter member named, and the width and value of a store id no registry
//! holds.

use serde_json::{json, Value};

use crate::private_workflow_runs::{assert_absent, error_code, page_of, tag_map};
use crate::reference_imports::{
    create_store, emulator_with_bucket, settled_job, stage, start_import, BUCKET, ROLE_ARN,
};
use crate::run_output_objects::Emulator;

/// Every member `ReferenceListItem` models, so each is asserted against the one record
/// `GetReferenceMetadata` reports rather than against whichever member a single row happened
/// to carry.
/// Source: `smithy_query(query="shape",shape="ReferenceListItem")` -> arn | creationTime |
/// description | id | md5 | name | referenceStoreId | status | updateTime.
const LIST_ITEM_MEMBERS: &[&str] = &[
    "arn",
    "creationTime",
    "description",
    "id",
    "md5",
    "name",
    "referenceStoreId",
    "status",
    "updateTime",
];

/// Members `ReferenceListItem` does NOT model, so a listed item carries none of them however
/// much the stored reference holds.
/// Source: the same shape, which models neither `files`, `creationType` nor `creationJobId`
/// — all three of which `GetReferenceMetadataResponse` does.
const NOT_ON_A_LIST_ITEM: &[&str] = &["files", "creationType", "creationJobId"];

/// The published bounds of the modelled `maxResults` range (1..100).
/// Source: the `maxResults` member of `ListReferencesRequest`.
const MAX_RESULTS_RANGE: (i64, i64) = (1, 100);

/// The published bounds of the modelled `ReferenceStoreId` length (10..36).
/// Source: the `referenceStoreId` member of `ListReferencesRequest`.
const STORE_ID_WIDTH: (usize, usize) = (10, 36);

/// One genome to import, and how its import's source is described.
struct Row {
    /// How the row is reported in a failure, and what its reference is named after.
    case: &'static str,
    /// The object key the genome is staged at.
    key: &'static str,
    /// The FASTA staged there: the bytes the reference's `SOURCE` file holds, and therefore
    /// what its `md5` is the digest of.
    fasta: String,
    /// The source's optional `description`, so the listing is asserted over an item that
    /// carries one and one that does not.
    description: Option<&'static str>,
    /// How many tags the import's source carries.
    tags: usize,
}

impl Row {
    /// The reference name this row imports under, inside the modelled `ReferenceName`
    /// length (3..255).
    fn name(&self) -> String {
        format!("ref-{}", self.case)
    }

    /// The source entry of the start request.
    fn source(&self) -> Value {
        let mut source = json!({
            "sourceFile": format!("s3://{BUCKET}/{}", self.key),
            "name": self.name(),
        });
        if let Some(description) = self.description {
            source["description"] = json!(description);
        }
        if self.tags > 0 {
            source["tags"] = tag_map(self.tags);
        }
        source
    }
}

/// The table: one row per way a stored reference can differ. The rows vary in how many
/// records the genome holds, how wide its lines are, whether any index can address it, the
/// case of its bases (so every row's digest differs), and which optional members its source
/// carried.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one record on a single line",
            key: "listing/single-line.fasta",
            fasta: ">chr1\nACGTACGTAC\n".to_string(),
            description: None,
            tags: 0,
        },
        Row {
            case: "two records, described and tagged",
            key: "listing/two-records.fasta",
            fasta: ">chr1\nACGT\n>chr2 second\nTTTTTTTT\nTT\n".to_string(),
            description: Some("the autumn cohort's genome"),
            tags: 3,
        },
        Row {
            case: "lines no index can address",
            key: "listing/uneven.fasta",
            fasta: ">chr1\nACGTACGTAC\nACG\nACGTACGTAC\n".to_string(),
            description: Some("uneven lines"),
            tags: 1,
        },
        Row {
            case: "a genome of many records",
            key: "listing/many-records.fasta",
            fasta: (0..64)
                .map(|n| format!(">contig_{n}\n{}\n", "ACGT".repeat(15)))
                .collect::<String>(),
            description: None,
            tags: 2,
        },
        Row {
            case: "the same bases in lower case",
            key: "listing/lower-case.fasta",
            fasta: ">chr1\nacgtacgtac\n".to_string(),
            description: Some("lower case bases"),
            tags: 0,
        },
    ]
}

/// `POST /referencestore/{store}/references{query}` — `ListReferences`.
async fn list_references(
    emulator: &Emulator,
    store: &str,
    query: &str,
    filter: Option<&Value>,
) -> (u16, Value) {
    let body = match filter {
        Some(filter) => json!({ "filter": filter }),
        None => json!({}),
    };
    emulator
        .call(
            "POST",
            &format!("/referencestore/{store}/references{query}"),
            Some(&body),
        )
        .await
}

/// `GET /referencestore/{store}/reference/{id}/metadata` — `GetReferenceMetadata`.
async fn reference_metadata(emulator: &Emulator, store: &str, id: &str) -> (u16, Value) {
    emulator
        .call(
            "GET",
            &format!("/referencestore/{store}/reference/{id}/metadata"),
            None,
        )
        .await
}

/// `DELETE /referencestore/{store}/reference/{id}` — `DeleteReference`.
async fn delete_reference(emulator: &Emulator, store: &str, id: &str) -> (u16, Value) {
    emulator
        .call(
            "DELETE",
            &format!("/referencestore/{store}/reference/{id}"),
            None,
        )
        .await
}

/// The `references` of a listing page, with the page asserted to have been served at all.
fn listed(case: &str, status: u16, body: &Value) -> Vec<Value> {
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from ListReferences, got {body:?}"
    );
    // A page that produced no item states its `references` member with null rather than with
    // an empty array (the rule `tests/all/collection_member_presence.rs` pins), so a null
    // reads as the page of none it stands for.
    page_of(case, "references", body)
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

/// An emulator holding the bucket, one reference store, and every row of [`rows`] imported
/// into it by ONE import job polled to its terminal status.
///
/// Answers the emulator, the store id, and the reference id each row became, in the order the
/// rows were given.
async fn fixture() -> (Emulator, String, Vec<String>) {
    let emulator = emulator_with_bucket().await;
    let table = rows();
    for row in &table {
        stage(&emulator, row.key, row.fasta.as_bytes()).await;
    }

    let store = create_store(&emulator, "the listed genomes").await;
    let sources: Vec<Value> = table.iter().map(Row::source).collect();
    let body = json!({ "roleArn": ROLE_ARN, "sources": sources });
    let (status, started) = start_import(&emulator, &store, &body).await;
    assert_eq!(
        status, 200,
        "expected 200 from StartReferenceImportJob, got {started:?}"
    );
    let job = started
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the start reported no job id, got {started:?}"))
        .to_string();

    // A source becomes a reference where the job reaches its terminal status, so the
    // CONDITION is polled: a fast machine never waits and a loaded one still settles.
    let settled = settled_job(&emulator, &store, &job, "the listing fixture").await;
    assert_eq!(
        settled.get("status").and_then(Value::as_str),
        Some("COMPLETED"),
        "expected every staged genome to import, got {settled:?}"
    );
    let entries = settled
        .get("sources")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("the job reported no sources, got {settled:?}"))
        .clone();
    let ids: Vec<String> = table
        .iter()
        .zip(&entries)
        .map(|(row, entry)| {
            entry
                .get("referenceId")
                .and_then(Value::as_str)
                .unwrap_or_else(|| {
                    panic!(
                        "case {:?}: an imported source must name the reference it became, got \
                         {entry:?}",
                        row.case
                    )
                })
                .to_string()
        })
        .collect();
    assert_eq!(
        ids.len(),
        table.len(),
        "expected one reference per row, got {entries:?}"
    );
    (emulator, store, ids)
}

/// Walk the listing from the first page to the last at `page_size`, answering every id it
/// reported in order. Follows the token the listing itself issued, so what is asserted is
/// that the pages concatenate to the whole collection.
async fn walk_listing(
    emulator: &Emulator,
    store: &str,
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
        let (status, body) = list_references(emulator, store, &query, None).await;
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
async fn the_listing_reports_every_persisted_reference_and_pages_over_it() {
    let emulator = emulator_with_bucket().await;
    let store = create_store(&emulator, "a store with no references").await;

    // A store holding no reference is an empty page, not a refusal and not a token.
    let (status, body) = list_references(&emulator, &store, "", None).await;
    let page = listed("a store with no references", status, &body);
    assert!(
        page.is_empty(),
        "a store holding no reference must list none, got {body:?}"
    );
    assert!(
        body.get("nextToken").is_none(),
        "an empty page must carry no nextToken, got {body:?}"
    );

    let (emulator, store, imported) = fixture().await;

    // The rule generalises over the page size: the pages concatenate to the whole collection
    // in creation order, whatever size is asked for, and only a page with more behind it
    // carries a nextToken.
    for page_size in [1usize, 2, 3, imported.len(), MAX_RESULTS_RANGE.1 as usize] {
        let case = format!("page size {page_size}");
        let seen = walk_listing(&emulator, &store, &case, page_size, imported.len()).await;
        assert_eq!(
            seen, imported,
            "case {case:?}: expected every reference in creation order, got {seen:?}"
        );
    }

    // A page that exactly exhausts the collection has nothing behind it, so it carries no
    // token to resume from.
    let query = format!("?maxResults={}", imported.len());
    let (status, body) = list_references(&emulator, &store, &query, None).await;
    let page = listed("an exact fit", status, &body);
    assert_eq!(
        page.len(),
        imported.len(),
        "an exact fit must carry every reference, got {body:?}"
    );
    assert!(
        body.get("nextToken").is_none(),
        "a page with nothing behind it must carry no nextToken, got {body:?}"
    );
}

#[tokio::test]
async fn a_listed_reference_is_the_record_the_reader_reports() {
    let (emulator, store, imported) = fixture().await;
    let table = rows();

    let (status, body) = list_references(&emulator, &store, "", None).await;
    let page = listed("the whole collection", status, &body);
    assert_eq!(
        page.len(),
        imported.len(),
        "the listing must report every stored reference, got {body:?}"
    );

    for (row, (id, item)) in table.iter().zip(imported.iter().zip(&page)) {
        let (status, stored) = reference_metadata(&emulator, &store, id).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected 200 from GetReferenceMetadata, got {stored:?}",
            row.case
        );
        for member in LIST_ITEM_MEMBERS {
            assert_eq!(
                item.get(*member),
                stored.get(*member),
                "case {:?}: the listed {member} must be the one GetReferenceMetadata reports, \
                 got {:?} against {stored:?}",
                row.case,
                item.get(*member)
            );
        }
        assert_eq!(
            item.get("name").and_then(Value::as_str),
            Some(row.name().as_str()),
            "case {:?}: expected the imported name, got {item:?}",
            row.case
        );
        assert_absent(row.case, NOT_ON_A_LIST_ITEM, item);
    }

    // Listing reports: a second call over the same collection answers identically, so nothing
    // was moved or restamped by the read.
    let (status, again) = list_references(&emulator, &store, "", None).await;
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
async fn pagination_tokens_and_max_results_follow_their_published_bounds() {
    let (emulator, store, imported) = fixture().await;

    // A token no listing issued, a tag with nothing behind it, and tokens belonging to this
    // crate's OTHER listings: none of them resumes a walk over the references.
    for token in ["not-a-token", "ref_", "run_6a6f", "rij_3130", "rs_3130", "wf_zz"] {
        let query = format!("?nextToken={token}");
        let (status, body) = list_references(&emulator, &store, &query, None).await;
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
    let (status, body) = list_references(&emulator, &store, "?maxResults=2", None).await;
    let first = listed("the first page", status, &body);
    assert_eq!(
        listed_ids(&first),
        imported[..2].to_vec(),
        "the first page must carry the first two stored references, got {body:?}"
    );
    let token = body
        .get("nextToken")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("expected a ListReferences nextToken, got {body:?}"))
        .to_string();
    let query = format!("?nextToken={token}");
    let (status, body) = list_references(&emulator, &store, &query, None).await;
    let resumed = listed("the resumed page", status, &body);
    assert_eq!(
        listed_ids(&resumed),
        imported[2..].to_vec(),
        "a nextToken must resume exactly where the page stopped, got {body:?}"
    );

    // Each published bound of the modelled `maxResults` range is served, bounding the page by
    // the smaller of what was asked for and what the store holds.
    let (min, max) = MAX_RESULTS_RANGE;
    for requested in [min, 2, max] {
        let query = format!("?maxResults={requested}");
        let (status, body) = list_references(&emulator, &store, &query, None).await;
        let page = listed(&format!("maxResults={requested}"), status, &body);
        let expected = (requested as usize).min(imported.len());
        assert_eq!(
            page.len(),
            expected,
            "case maxResults={requested}: expected {expected} items, got {body:?}"
        );
    }

    // One past each bound is outside the modelled range, so it is refused rather than clamped.
    for requested in [min - 1, max + 1] {
        let query = format!("?maxResults={requested}");
        let (status, body) = list_references(&emulator, &store, &query, None).await;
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
    let (emulator, store, imported) = fixture().await;
    let table = rows();

    // A filter that names no member narrows nothing.
    let (status, body) = list_references(&emulator, &store, "", Some(&json!({}))).await;
    let page = listed("a filter naming nothing", status, &body);
    assert_eq!(
        listed_ids(&page),
        imported,
        "a filter naming no member must narrow nothing, got {body:?}"
    );

    // The whole collection, so each row's own digest is read off the record rather than
    // computed here, and the name and md5 filters are asserted over every row.
    let whole = listed("the whole collection", status, &body);

    for (row, (id, item)) in table.iter().zip(imported.iter().zip(&whole)) {
        let md5 = item
            .get("md5")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {:?}: expected an md5, got {item:?}", row.case))
            .to_string();
        for (member, value) in [("name", row.name()), ("md5", md5)] {
            let filter = json!({ member: value });
            let (status, body) = list_references(&emulator, &store, "", Some(&filter)).await;
            let page = listed(row.case, status, &body);
            assert_eq!(
                listed_ids(&page),
                vec![id.clone()],
                "case {:?}: a {member} filter must select exactly the reference carrying it, \
                 got {body:?}",
                row.case
            );
        }
    }

    // A value no reference of this store carries is an empty page, not every reference.
    for filter in [
        json!({ "name": "ref-nothing-imported-this" }),
        json!({ "md5": "0123456789abcdef0123456789abcdef" }),
    ] {
        let case = format!("{filter}");
        let (status, body) = list_references(&emulator, &store, "", Some(&filter)).await;
        let page = listed(&case, status, &body);
        assert!(
            page.is_empty(),
            "case {case:?}: a filter nothing matches must select nothing, got {body:?}"
        );
    }

    // The two instant bounds, over an interval that holds every reference and over one that
    // holds none: each narrows on its own and the two combine.
    let before_everything = "2000-01-01T00:00:00Z";
    let after_everything = "2100-01-01T00:00:00Z";
    for (case, filter, expected) in [
        (
            "createdAfter before every reference",
            json!({ "createdAfter": before_everything }),
            imported.clone(),
        ),
        (
            "createdBefore after every reference",
            json!({ "createdBefore": after_everything }),
            imported.clone(),
        ),
        (
            "an interval holding every reference",
            json!({ "createdAfter": before_everything, "createdBefore": after_everything }),
            imported.clone(),
        ),
        (
            "createdAfter after every reference",
            json!({ "createdAfter": after_everything }),
            Vec::new(),
        ),
        (
            "createdBefore before every reference",
            json!({ "createdBefore": before_everything }),
            Vec::new(),
        ),
        (
            "an interval holding no reference",
            json!({ "createdAfter": before_everything, "createdBefore": before_everything }),
            Vec::new(),
        ),
    ] {
        let (status, body) = list_references(&emulator, &store, "", Some(&filter)).await;
        let page = listed(case, status, &body);
        assert_eq!(
            listed_ids(&page),
            expected,
            "case {case:?}: expected {expected:?}, got {body:?}"
        );
    }

    // Both bounds are INCLUSIVE: a reference's own creation instant, named as either bound,
    // selects that reference rather than excluding it.
    let created = whole[0]
        .get("creationTime")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("expected a creationTime on the first item, got {body:?}"))
        .to_string();
    for (case, filter) in [
        (
            "createdAfter at the reference's own instant",
            json!({ "createdAfter": created }),
        ),
        (
            "createdBefore at the reference's own instant",
            json!({ "createdBefore": created }),
        ),
    ] {
        let (status, body) = list_references(&emulator, &store, "", Some(&filter)).await;
        let page = listed(case, status, &body);
        assert!(
            listed_ids(&page).contains(&imported[0]),
            "case {case:?}: an inclusive bound must select the reference at that instant, \
             got {body:?}"
        );
    }

    // A filter narrows WITHIN a page, so a filter and maxResults compose: an interval holding
    // every reference is still served one page at a time.
    let filter = json!({ "createdAfter": before_everything });
    let (status, body) = list_references(&emulator, &store, "?maxResults=1", Some(&filter)).await;
    let page = listed("one filtered reference at a time", status, &body);
    assert_eq!(
        listed_ids(&page),
        imported[..1].to_vec(),
        "a filtered page must carry only one item when one was asked for, got {body:?}"
    );
    let token = body
        .get("nextToken")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("a filtered page with more behind it must resume, got {body:?}"))
        .to_string();
    let query = format!("?nextToken={token}");
    let (status, body) = list_references(&emulator, &store, &query, Some(&filter)).await;
    let page = listed("the rest of the filtered references", status, &body);
    assert_eq!(
        listed_ids(&page),
        imported[1..].to_vec(),
        "a filtered walk must concatenate to every filtered reference, got {body:?}"
    );
}

#[tokio::test]
async fn the_listing_reflects_an_imported_reference_until_it_is_deleted() {
    let (emulator, store, imported) = fixture().await;

    // The reference a delete retires leaves the collection, and every other one stays where
    // it was: the listing is the state at the instant of the call, not the history of it.
    let mut remaining = imported.clone();
    while let Some(removed) = remaining.first().cloned() {
        let (status, body) = delete_reference(&emulator, &store, &removed).await;
        assert_eq!(
            status, 200,
            "case {removed:?}: expected 200 from DeleteReference, got {body:?}"
        );
        remaining.remove(0);
        let (status, body) = list_references(&emulator, &store, "", None).await;
        let page = listed(&removed, status, &body);
        assert_eq!(
            listed_ids(&page),
            remaining,
            "case {removed:?}: a deleted reference must leave the listing and the rest must \
             stay, got {body:?}"
        );
    }

    // Once every reference is gone the store lists none, rather than a record of what it held.
    let (status, body) = list_references(&emulator, &store, "", None).await;
    let page = listed("every reference deleted", status, &body);
    assert!(
        page.is_empty(),
        "a store whose references were all deleted must list none, got {body:?}"
    );
    assert!(
        body.get("nextToken").is_none(),
        "an empty page must carry no nextToken, got {body:?}"
    );
}

#[tokio::test]
async fn references_are_listed_only_through_the_store_that_holds_them() {
    let (emulator, store, imported) = fixture().await;

    // A reference is held BY a store, so another store of the same registry lists none of
    // them.
    let other = create_store(&emulator, "another store").await;
    let (status, body) = list_references(&emulator, &other, "", None).await;
    let page = listed("another store", status, &body);
    assert!(
        page.is_empty(),
        "one store's references must not be listed under another, got {body:?}"
    );

    // The rule generalises over the id's width and value, across the whole modelled 10..36
    // length: a store id the registry does not hold has no reference collection at all, so
    // the listing is the modelled 404 rather than an empty page.
    let (min, max) = STORE_ID_WIDTH;
    for id in [
        "0".repeat(min),
        "9".repeat(min),
        "1".repeat(max),
        "9".repeat(max),
        imported[0].clone(),
    ] {
        let (status, body) = list_references(&emulator, &id, "", None).await;
        assert_eq!(
            status, 404,
            "case {id:?}: expected 404 from ListReferences, got {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {id:?}: expected ResourceNotFoundException, got {body:?}"
        );
    }

    // A store a delete took away is one the registry no longer holds, so its references —
    // which went with it — are refused the same way rather than listed. The store's own
    // references stand in the way of deleting it, so each goes first.
    for id in &imported {
        let (status, body) = delete_reference(&emulator, &store, id).await;
        assert_eq!(
            status, 200,
            "case {id:?}: expected 200 from DeleteReference, got {body:?}"
        );
    }
    let (status, body) = emulator
        .call("DELETE", &format!("/referencestore/{store}"), None)
        .await;
    assert_eq!(
        status, 200,
        "expected 200 from DeleteReferenceStore, got {body:?}"
    );
    let (status, body) = list_references(&emulator, &store, "", None).await;
    assert_eq!(
        status, 404,
        "a deleted store must have no reference collection, got {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "ResourceNotFoundException",
        "expected ResourceNotFoundException from a deleted store, got {body:?}"
    );
}
