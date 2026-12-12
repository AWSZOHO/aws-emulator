// SPDX-License-Identifier: CC0-1.0

//! What a POINT-IN-TIME reader answers after the live index it was opened over has MOVED ON,
//! driven over the real wire path: a signed data-plane request through the multi-service
//! router into the mounted service, so what is asserted is what a client walking a reader
//! sees.
//!
//! ONE rule:
//!
//! > a reader is a FROZEN view — every document a search of the index saw when the reader was
//! > opened stays answerable through that reader, at the revision it was frozen at, for as
//! > long as the reader lives, whatever the live index does to that document afterwards, and a
//! > document written after the open is in no page of it. So a `search_after` walk of a reader
//! > over an index holding N documents at open time answers exactly those N documents, in the
//! > order's own order, each exactly once, in full pages and then one empty page.
//!
//! The rows span what the rule generalises over — WHAT the live index takes after the open
//! (one document deleted, a whole page of them deleted, documents overwritten with another
//! revision, documents written the index did not hold, and all three at once) and WHEN it
//! takes it (before the walk starts, and between two of its pages) — because a frozen view is
//! frozen against every later write and not only against the one a recording happened to
//! take. Every row also reads the LIVE index back, so a row cannot pass by failing to make
//! the change it is about.
//!
//! The scroll half of the paging surface, and the half of this one that keeps a LATER WRITE
//! out of the walk, are [`super::search_paging_contexts`]'. The harness comes from
//! [`super::domain_lifecycle`] and the data-plane request helper from
//! [`super::domain_rest_data_plane`]; this suite adds no second copy of either.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use super::domain_lifecycle::{Answer, Emulator};
use super::domain_rest_data_plane::rest_prefixed;

/// The domain whose data plane every request below is addressed to.
const DOMAIN: &str = "frozen-reader-domain";

/// How many documents the index holds when the reader is opened — the whole of what the walk
/// must answer.
const SEEDED: usize = 12;

/// How many hits one page of the walk asks for. Not a divisor of [`SEEDED`], so the walk ends
/// with a partial page and then an empty one.
const PAGE: usize = 5;

/// The value every seeded document carries when the reader is opened, and the value the live
/// index is moved to afterwards — so the revision a hit reports says which of the two views
/// answered it.
const FROZEN_VALUE: &str = "frozen";
const LATER_VALUE: &str = "moved-on";

/// The id of the document at `ordinal`, zero-padded so the id order and the ordinal order
/// agree.
fn doc_id(ordinal: usize) -> String {
    format!("d{ordinal:02}")
}

/// One thing the live index takes after the reader was opened.
#[derive(Debug, Clone, Copy)]
enum Change {
    /// Delete the documents at these ordinals.
    Deleted(&'static [usize]),
    /// Write another revision of the documents at these ordinals.
    Overwritten(&'static [usize]),
    /// Write documents at these ordinals, which the index did not hold when the reader was
    /// opened.
    Written(&'static [usize]),
}

/// One walk: the index it is taken over, what the live index takes meanwhile, and whether it
/// takes it before the walk or between two of its pages.
struct Row {
    case: &'static str,
    index: &'static str,
    changes: Vec<Change>,
    mid_walk: bool,
}

/// The rows: what the live index takes after the open, and when.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a document deleted after the open",
            index: "frozen-one-deleted",
            changes: vec![Change::Deleted(&[3])],
            mid_walk: false,
        },
        Row {
            case: "a whole page of documents deleted after the open",
            index: "frozen-page-deleted",
            changes: vec![Change::Deleted(&[0, 1, 2, 3, 4])],
            mid_walk: false,
        },
        Row {
            case: "documents overwritten after the open",
            index: "frozen-overwritten",
            changes: vec![Change::Overwritten(&[2, 11])],
            mid_walk: false,
        },
        Row {
            case: "documents written after the open",
            index: "frozen-written",
            changes: vec![Change::Written(&[SEEDED, SEEDED + 1])],
            mid_walk: false,
        },
        Row {
            case: "documents deleted, overwritten and written between two pages of the walk",
            index: "frozen-mid-walk",
            changes: vec![
                Change::Deleted(&[5, 6, 7, 8, 9, 10, 11]),
                Change::Overwritten(&[0, 1]),
                Change::Written(&[SEEDED]),
            ],
            mid_walk: true,
        },
        Row {
            case: "every document of the index deleted after the open",
            index: "frozen-all-deleted",
            changes: vec![Change::Deleted(&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11])],
            mid_walk: false,
        },
    ]
}

/// The ordinals a row's changes DELETE from the live index.
fn deleted(changes: &[Change]) -> BTreeSet<usize> {
    ordinals(changes, |change| match change {
        Change::Deleted(ordinals) => Some(*ordinals),
        _ => None,
    })
}

/// The ordinals a row's changes write ANOTHER REVISION of.
fn overwritten(changes: &[Change]) -> BTreeSet<usize> {
    ordinals(changes, |change| match change {
        Change::Overwritten(ordinals) => Some(*ordinals),
        _ => None,
    })
}

/// The ordinals a row's changes write that the reader never saw.
fn written(changes: &[Change]) -> BTreeSet<usize> {
    ordinals(changes, |change| match change {
        Change::Written(ordinals) => Some(*ordinals),
        _ => None,
    })
}

/// The ordinals `select` picks out of a row's changes.
fn ordinals(
    changes: &[Change],
    select: impl Fn(&Change) -> Option<&'static [usize]>,
) -> BTreeSet<usize> {
    changes
        .iter()
        .filter_map(select)
        .flatten()
        .copied()
        .collect()
}

/// `CreateDomain` for the one domain this suite addresses.
async fn given_domain(emulator: &Emulator) {
    let created = emulator
        .create(json!({
            "DomainName": DOMAIN,
            "ClusterConfig": { "InstanceType": "t3.small.search", "InstanceCount": 1 },
            "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10 },
        }))
        .await;
    assert_eq!(
        created.status, 200,
        "case CreateDomain({DOMAIN:?}): expected 200, got {} with {:?}",
        created.status, created.body
    );
}

/// One index of one shard, holding [`SEEDED`] documents a search of it sees.
async fn given_index(emulator: &Emulator, index: &str) {
    let created = rest_prefixed(
        emulator,
        DOMAIN,
        "PUT",
        &format!("/{index}"),
        Some(json!({
            "settings": { "index": { "number_of_shards": 1, "number_of_replicas": 0 } },
            "mappings": {
                "properties": {
                    "ordinal": { "type": "integer" },
                    "payload": { "type": "keyword" },
                },
            },
        })),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case \"PUT /{index}\": expected 200, got {} with {:?}",
        created.status, created.body
    );
    for ordinal in 0..SEEDED {
        write_document(emulator, index, ordinal, FROZEN_VALUE).await;
    }
}

/// Write the document at `ordinal` and publish it to search at once.
async fn write_document(emulator: &Emulator, index: &str, ordinal: usize, payload: &str) {
    let id = doc_id(ordinal);
    let answer = rest_prefixed(
        emulator,
        DOMAIN,
        "PUT",
        &format!("/{index}/_doc/{id}?refresh=true"),
        Some(json!({ "ordinal": ordinal, "payload": payload })),
    )
    .await;
    assert!(
        answer.status == 200 || answer.status == 201,
        "case \"write {index}/{id}\": expected 200 or 201, got {} with {:?}",
        answer.status,
        answer.body
    );
}

/// Delete the document at `ordinal` from the live index and publish the deletion.
async fn delete_document(emulator: &Emulator, index: &str, ordinal: usize) {
    let id = doc_id(ordinal);
    let answer = rest_prefixed(
        emulator,
        DOMAIN,
        "DELETE",
        &format!("/{index}/_doc/{id}?refresh=true"),
        None,
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case \"delete {index}/{id}\": expected 200, got {} with {:?}",
        answer.status, answer.body
    );
}

/// Take `changes` on the live index.
async fn apply(emulator: &Emulator, index: &str, changes: &[Change]) {
    for change in changes {
        match change {
            Change::Deleted(ordinals) => {
                for ordinal in *ordinals {
                    delete_document(emulator, index, *ordinal).await;
                }
            }
            Change::Overwritten(ordinals) | Change::Written(ordinals) => {
                for ordinal in *ordinals {
                    write_document(emulator, index, *ordinal, LATER_VALUE).await;
                }
            }
        }
    }
}

/// Open a reader over `index`, answering the id a search names it by.
async fn open_reader(emulator: &Emulator, index: &str) -> String {
    let opened = rest_prefixed(
        emulator,
        DOMAIN,
        "POST",
        &format!("/{index}/_search/point_in_time?keep_alive=5m"),
        None,
    )
    .await;
    assert_eq!(
        opened.status, 200,
        "case \"open a reader over {index}\": expected 200, got {} with {:?}",
        opened.status, opened.body
    );
    let pit_id = opened.body["pit_id"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        !pit_id.is_empty(),
        "case \"open a reader over {index}\": expected a pit_id to search with, got {:?}",
        opened.body
    );
    pit_id
}

/// The hits of an answer, as the `_id`, `_source.payload` and `_version` each carries.
fn hits(answer: &Answer) -> Vec<(String, String, u64)> {
    answer.body["hits"]["hits"]
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .map(|hit| {
            (
                hit["_id"].as_str().unwrap_or_default().to_string(),
                hit["_source"]["payload"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                hit["_version"].as_u64().unwrap_or_default(),
            )
        })
        .collect()
}

/// How many documents a search of the live `index` sees now.
async fn live_total(emulator: &Emulator, index: &str) -> u64 {
    let answer = rest_prefixed(
        emulator,
        DOMAIN,
        "POST",
        &format!("/{index}/_search"),
        Some(json!({ "query": { "match_all": {} }, "size": 0 })),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case \"search {index} as it stands\": expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["hits"]["total"]["value"].as_u64().unwrap_or(0)
}

/// What the live `index` holds for the document at `ordinal`: the status of a read by id, and
/// the `payload` it answered.
async fn live_document(emulator: &Emulator, index: &str, ordinal: usize) -> (u16, String) {
    let id = doc_id(ordinal);
    let answer = rest_prefixed(
        emulator,
        DOMAIN,
        "GET",
        &format!("/{index}/_doc/{id}"),
        None,
    )
    .await;
    (
        answer.status,
        answer.body["_source"]["payload"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
    )
}

/// The page sizes a walk of [`SEEDED`] documents in pages of [`PAGE`] reports: full pages, the
/// remainder, and the empty page that ends it.
fn expected_page_sizes() -> Vec<usize> {
    let mut sizes = vec![PAGE; SEEDED / PAGE];
    if !SEEDED.is_multiple_of(PAGE) {
        sizes.push(SEEDED % PAGE);
    }
    sizes.push(0);
    sizes
}

/// RULE: a reader answers the documents it froze, at the revision it froze them at, however
/// the live index moves on under it — and a `search_after` walk of it reports each of them
/// exactly once in the order's own order, ending with one empty page.
#[tokio::test]
async fn a_walk_of_a_reader_answers_what_it_froze_however_the_index_moves_on() {
    let emulator = Emulator::new();
    given_domain(&emulator).await;

    for row in rows() {
        let case = row.case;
        let index = row.index;
        given_index(&emulator, index).await;
        let pit_id = open_reader(&emulator, index).await;
        if !row.mid_walk {
            apply(&emulator, index, &row.changes).await;
        }

        // The walk itself: pages of PAGE hits, each asked for after the order values the last
        // hit of the page before carried, until one page comes back empty.
        let mut sizes: Vec<usize> = Vec::new();
        let mut walked: Vec<String> = Vec::new();
        let mut answered: BTreeMap<String, (String, u64)> = BTreeMap::new();
        let mut after: Option<Value> = None;
        for page in 0..SEEDED / PAGE + 3 {
            // The changes a row takes MID-WALK land between the first page and the second,
            // which is the position the walk is most exposed at: the pages still to come are
            // the ones a live delete would take out from under it.
            if row.mid_walk && page == 1 {
                apply(&emulator, index, &row.changes).await;
            }
            let mut body = json!({
                "pit": { "id": pit_id, "keep_alive": "5m" },
                "query": { "match_all": {} },
                "sort": [{ "ordinal": "asc" }],
                "size": PAGE,
                // The revision each hit was frozen at, which is how a page says WHICH view
                // answered it: the live index holds a later one for every overwritten
                // document.
                "version": true,
            });
            if let Some(after) = &after {
                body["search_after"] = after.clone();
            }
            let answer = rest_prefixed(&emulator, DOMAIN, "POST", "/_search", Some(body)).await;
            assert_eq!(
                answer.status, 200,
                "case {case} (page {page}): expected 200, got {} with {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.body["hits"]["total"]["value"].as_u64(),
                Some(SEEDED as u64),
                "case {case} (page {page}): expected the reader's own total of {SEEDED}, got {:?}",
                answer.body["hits"]["total"]
            );
            // Every page of a walk through a reader echoes the view it was answered from, so a
            // client reads the id its next page must name off the page it holds.
            assert_eq!(
                answer.body["pit_id"].as_str(),
                Some(pit_id.as_str()),
                "case {case} (page {page}): expected the page to echo the reader it was \
                 answered from, got {:?}",
                answer.body["pit_id"]
            );
            let page_hits = hits(&answer);
            sizes.push(page_hits.len());
            if page_hits.is_empty() {
                break;
            }
            after = answer.body["hits"]["hits"]
                .as_array()
                .and_then(|hits| hits.last())
                .and_then(|hit| hit["sort"].as_array().cloned())
                .map(Value::Array);
            assert!(
                after.is_some(),
                "case {case} (page {page}): expected the hits to carry the values the order was \
                 taken on, got {:?}",
                answer.body
            );
            for (id, payload, version) in page_hits {
                walked.push(id.clone());
                answered.insert(id, (payload, version));
            }
        }

        assert_eq!(
            sizes,
            expected_page_sizes(),
            "case {case}: expected the walk to page the {SEEDED} frozen documents and then end, \
             got page sizes {sizes:?} over {} hits",
            walked.len()
        );
        let frozen: Vec<String> = (0..SEEDED).map(doc_id).collect();
        assert_eq!(
            walked, frozen,
            "case {case}: expected every document the reader froze, once, in the order's order, \
             got {walked:?}"
        );
        for ordinal in 0..SEEDED {
            let id = doc_id(ordinal);
            assert_eq!(
                answered.get(&id),
                Some(&(FROZEN_VALUE.to_string(), 1)),
                "case {case}: expected the revision the reader froze for {id}, got {:?}",
                answered.get(&id)
            );
        }

        // The live index really did move on, which is what makes the isolation above the
        // rule's doing rather than a change that never happened.
        let gone = deleted(&row.changes);
        let added = written(&row.changes);
        assert_eq!(
            live_total(&emulator, index).await,
            (SEEDED - gone.len() + added.len()) as u64,
            "case {case}: expected the live index to hold what the changes left it, with {} \
             deleted and {} written",
            gone.len(),
            added.len()
        );
        for ordinal in &gone {
            let (status, _) = live_document(&emulator, index, *ordinal).await;
            assert_eq!(
                status,
                404,
                "case {case}: expected the live index to answer nothing for the deleted {}, got \
                 {status}",
                doc_id(*ordinal)
            );
        }
        for ordinal in overwritten(&row.changes) {
            let (status, payload) = live_document(&emulator, index, ordinal).await;
            assert_eq!(
                (status, payload.as_str()),
                (200, LATER_VALUE),
                "case {case}: expected the live index to hold the later revision of {}, got \
                 {status} with {payload:?}",
                doc_id(ordinal)
            );
        }
    }
}
