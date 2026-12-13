// SPDX-License-Identifier: CC0-1.0

//! `ListLocations`, over the wire: the SEQUENCE a caller reads the locations of this store
//! from, and what a filter, a page boundary and an unrelated write do to it.
//!
//! The rule under test: **`ListLocations` reports this store's own location set — the
//! service's published Amazon Web Services catalog and the account's custom locations,
//! narrowed by `Filters` — as a SET read through a paged list: each location appears
//! exactly once under a name the model admits, the sequence is the service's own and is
//! STABLE (one call reports what the next call reports, whatever page size it is read at,
//! and a write that adds or removes another location moves none of the others), a filter
//! narrows that sequence without reordering it, and paging over it is a pure read — a
//! `NextToken` is an offset into the one sequence, so replaying it serves the same page
//! again, and the pages concatenated are the unpaged sequence.** The ORDER the published
//! catalog itself is enumerated in is the service's, not the caller's: the model gives
//! `LocationModelList` no ordering and the operation documents none, so what a client may
//! rely on is that the sequence it reads does not shift under it — which is exactly what
//! `Limit`/`NextToken` paging over the catalog needs.
//!
//! The rows differ along what the rule generalises over: every `Filters` form the modelled
//! `LocationFilterList` admits (each kind alone, each kind named twice, both kinds, and the
//! member absent), page sizes at both bounds of the modelled `Limit` range and several in
//! between, how many custom locations the store holds (none, three, two after a delete),
//! and whether the sequence is read whole, re-read, or walked page by page.
//!
//! Every call goes through the crate's own harness ([`crate::hosting_loop::GameLift`]),
//! which mounts this service on one shared engine exactly as the production router mounts
//! it — so each assertion exercises the real wire path (route matching, model constraint
//! validation, serialization) rather than calling a handler directly. The suite needs this
//! one service and nothing else, so it lives in this crate's own test target rather than in
//! the router's, which links every service crate of the workspace at once.
//!
//! `locations.rs` beside it owns the CREATE half of the custom-location contract (what a
//! create persists, refuses and stores nothing for); this suite owns the sequence the
//! listing reports.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::hosting_loop::GameLift;

/// The page sizes the walks below read the sequence at: both bounds of the modelled
/// `ListLocationsLimit` range (1..200) and several sizes in between, so a page boundary
/// falls at a different place in every walk.
const PAGE_SIZES: [usize; 6] = [1, 2, 3, 17, 46, 200];

/// The custom locations the store below holds. Each name satisfies the create's own member
/// (`CreateLocation$LocationName`, `CustomInputLocationStringModel`: len 8..64, pattern
/// `^custom-[A-Za-z0-9\-]+$`).
const CUSTOM_LOCATIONS: [&str; 3] = ["custom-rack-a", "custom-floor-2", "custom-rack-b"];

/// One `Filters` form a call may name, with the label its case is reported under.
///
/// `Filters` is modelled `LocationFilterList`, a list of `LocationFilter` (values `AWS` and
/// `CUSTOM`: `smithy_query(query="shape", shape="LocationFilter")`) with length 1..2, so
/// these are every form the member admits: each kind alone, each kind named twice, both
/// kinds, and the member absent.
const FILTER_FORMS: &[(&str, &[&str])] = &[
    ("no Filters member at all", &[]),
    ("the Amazon Web Services locations", &["AWS"]),
    ("the Amazon Web Services locations, named twice", &["AWS", "AWS"]),
    ("the custom locations", &["CUSTOM"]),
    ("the custom locations, named twice", &["CUSTOM", "CUSTOM"]),
    ("both kinds", &["AWS", "CUSTOM"]),
];

/// How many pages one walk below may read before the walk is taken to be endless: far more
/// than the smallest page size needs for a store this size, so no walk that terminates is
/// cut short by it.
const MOST_PAGES: usize = 1024;

/// The modelled bounds of a reported location's name (`LocationModel$LocationName`,
/// `LocationStringModel`: len 1..64, pattern `^[A-Za-z0-9\-]+$`).
const NAME_LENGTH: (usize, usize) = (1, 64);

/// The body of a call that must be served, named by the case that made it.
async fn served(gamelift: &GameLift, case: &str, operation: &str, body: Value) -> Value {
    let (status, parsed) = gamelift.call(operation, &body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} {body} to be served with HTTP 200, got {status} \
         with {parsed}"
    );
    parsed
}

/// One `ListLocations` request as a body: the filter form, and `Limit`/`NextToken` where the
/// case reads a page rather than the whole sequence.
fn list_request(filters: &[&str], limit: Option<usize>, token: Option<&str>) -> Value {
    let mut body = json!({});
    if !filters.is_empty() {
        body["Filters"] = json!(filters);
    }
    if let Some(limit) = limit {
        body["Limit"] = json!(limit);
    }
    if let Some(token) = token {
        body["NextToken"] = json!(token);
    }
    body
}

/// The locations `ListLocations` reports for one request, whole: no `Limit`, so the answer
/// is the one sequence rather than a page of it.
async fn whole_list(gamelift: &GameLift, case: &str, filters: &[&str]) -> Vec<Value> {
    let listed = served(
        gamelift,
        case,
        "ListLocations",
        list_request(filters, None, None),
    )
    .await;
    assert!(
        listed["NextToken"].is_null(),
        "case {case:?}: a list read with no Limit is the whole sequence, so it carries no \
         NextToken, got {listed}"
    );
    listed["Locations"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: ListLocations must report a list, got {listed}"))
}

/// The `LocationName`s of `locations`, in the order they were reported.
fn names_of(case: &str, locations: &[Value]) -> Vec<String> {
    locations
        .iter()
        .map(|location| {
            location["LocationName"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: every reported location names itself, got {location}")
                })
                .to_string()
        })
        .collect()
}

/// The `LocationName`s `ListLocations` reports for one filter form, whole.
async fn whole_names(gamelift: &GameLift, case: &str, filters: &[&str]) -> Vec<String> {
    let locations = whole_list(gamelift, case, filters).await;
    names_of(case, &locations)
}

/// Walk the whole sequence `Limit` by `Limit`, answering the pages as they were served.
async fn walk(
    gamelift: &GameLift,
    case: &str,
    filters: &[&str],
    page_size: usize,
) -> Vec<Vec<Value>> {
    let mut pages: Vec<Vec<Value>> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let listed = served(
            gamelift,
            case,
            "ListLocations",
            list_request(filters, Some(page_size), token.as_deref()),
        )
        .await;
        let page = listed["Locations"].as_array().cloned().unwrap_or_default();
        assert!(
            page.len() <= page_size,
            "case {case:?}: a page holds at most Limit locations, got {} for Limit {page_size}",
            page.len()
        );
        pages.push(page);
        match listed["NextToken"].as_str() {
            Some(next) => token = Some(next.to_string()),
            None => break,
        }
        assert!(
            pages.len() <= MOST_PAGES,
            "case {case:?}: a walk at Limit {page_size} must end, got {} pages",
            pages.len()
        );
    }
    pages
}

/// Whether `part` appears in `whole` in the same relative order — what "narrows without
/// reordering" means for a filtered read of one sequence.
fn is_subsequence(part: &[String], whole: &[String]) -> bool {
    let mut rest = whole.iter();
    part.iter()
        .all(|name| rest.any(|candidate| candidate == name))
}

/// Add the custom locations `CUSTOM_LOCATIONS` names to the store, in order.
async fn create_custom_locations(gamelift: &GameLift, case: &str) {
    for name in CUSTOM_LOCATIONS {
        served(
            gamelift,
            case,
            "CreateLocation",
            json!({"LocationName": name}),
        )
        .await;
    }
}

/// Every reported location is reported ONCE, under a name the model admits — the list is a
/// set, whichever kinds it holds and however many custom locations the store carries.
#[tokio::test]
async fn every_location_is_reported_once_under_a_modelled_name() {
    let gamelift = GameLift::new();
    let (minimum, maximum) = NAME_LENGTH;

    for (stage, prepare) in [("an empty store", false), ("three custom locations", true)] {
        if prepare {
            create_custom_locations(&gamelift, stage).await;
        }
        for (label, filters) in FILTER_FORMS {
            let case = format!("{stage}, {label}");
            let names = whole_names(&gamelift, &case, filters).await;
            let distinct: BTreeSet<&String> = names.iter().collect();
            assert_eq!(
                distinct.len(),
                names.len(),
                "case {case:?}: a location is reported once, got {names:?}"
            );
            for name in &names {
                assert!(
                    (minimum..=maximum).contains(&name.chars().count())
                        && name
                            .chars()
                            .all(|character| character.is_ascii_alphanumeric() || character == '-'),
                    "case {case:?}: {name:?} is outside the modelled LocationStringModel \
                     (len {minimum}..{maximum}, ^[A-Za-z0-9\\-]+$)"
                );
            }
        }
    }
}

/// The sequence is the service's own and does not shift under the caller: re-reading it
/// reports it again, and a write that adds or removes ANOTHER location leaves every
/// position of the published catalog where it was.
#[tokio::test]
async fn the_sequence_a_caller_reads_is_stable_across_calls_and_unrelated_writes() {
    let gamelift = GameLift::new();
    let published = whole_names(&gamelift, "an empty store", &["AWS"]).await;
    assert!(
        published.len() > PAGE_SIZES[0],
        "the published catalog must be long enough for a page boundary to fall inside it, \
         got {published:?}"
    );

    // Re-reading the same request reports the same sequence: a read of the catalog changes
    // nothing a later caller sees.
    for attempt in 1..=3 {
        let case = format!("re-read {attempt}");
        let again = whole_names(&gamelift, &case, &["AWS"]).await;
        assert_eq!(
            again, published,
            "case {case:?}: expected the sequence the first read reported, got {again:?}"
        );
    }

    // A write that adds locations of the OTHER kind moves none of the published ones, and
    // the custom ones are appended in the order they were created.
    create_custom_locations(&gamelift, "three custom locations").await;
    let after_create = whole_names(&gamelift, "after the creates", &["AWS"]).await;
    assert_eq!(
        after_create, published,
        "case \"after the creates\": the published catalog must be unmoved, got {after_create:?}"
    );
    let custom = whole_names(&gamelift, "after the creates", &["CUSTOM"]).await;
    assert_eq!(
        custom,
        CUSTOM_LOCATIONS.map(String::from).to_vec(),
        "case \"after the creates\": expected the custom locations oldest first, got {custom:?}"
    );

    // And a write that removes one of them moves neither the published catalog nor the
    // custom locations around it.
    served(
        &gamelift,
        "after the delete",
        "DeleteLocation",
        json!({"LocationName": CUSTOM_LOCATIONS[1]}),
    )
    .await;
    let after_delete = whole_names(&gamelift, "after the delete", &["AWS"]).await;
    assert_eq!(
        after_delete, published,
        "case \"after the delete\": the published catalog must be unmoved, got {after_delete:?}"
    );
    let custom = whole_names(&gamelift, "after the delete", &["CUSTOM"]).await;
    assert_eq!(
        custom,
        vec![
            CUSTOM_LOCATIONS[0].to_string(),
            CUSTOM_LOCATIONS[2].to_string()
        ],
        "case \"after the delete\": expected the surviving custom locations in order, got \
         {custom:?}"
    );
}

/// Paging is a PURE READ of the one sequence: the pages concatenated are the unpaged
/// sequence at every page size, a `NextToken` replayed serves the same page again (it is an
/// offset into the sequence, not a cursor a read consumes), and the sequence is the same
/// after the walks as before them.
#[tokio::test]
async fn paging_reads_the_one_sequence_and_consumes_nothing() {
    let gamelift = GameLift::new();
    create_custom_locations(&gamelift, "a walked store").await;
    let whole = whole_list(&gamelift, "a walked store", &[]).await;

    for page_size in PAGE_SIZES {
        let case = format!("page size {page_size}");
        let pages = walk(&gamelift, &case, &[], page_size).await;
        let walked: Vec<Value> = pages.iter().flatten().cloned().collect();
        assert_eq!(
            walked, whole,
            "case {case:?}: a paged walk must report every location once, in the order the \
             unpaged list reports, got {:?}",
            names_of(&case, &walked)
        );
        let expected_pages = whole.len().div_ceil(page_size).max(1);
        assert_eq!(
            pages.len(),
            expected_pages,
            "case {case:?}: expected {expected_pages} pages over {} locations, got {}",
            whole.len(),
            pages.len()
        );
    }

    // A token replayed serves the page it named again: nothing about the first read of it
    // moved the boundary on.
    for page_size in [1_usize, 3, 17] {
        let case = format!("replayed token at page size {page_size}");
        let first = served(
            &gamelift,
            &case,
            "ListLocations",
            list_request(&[], Some(page_size), None),
        )
        .await;
        let Some(token) = first["NextToken"].as_str().map(str::to_string) else {
            panic!(
                "case {case:?}: a page short of the whole sequence carries a NextToken, got \
                 {first}"
            );
        };
        let mut replayed: Vec<Value> = Vec::new();
        for attempt in 1..=3 {
            let page = served(
                &gamelift,
                &case,
                "ListLocations",
                list_request(&[], Some(page_size), Some(&token)),
            )
            .await;
            let locations = page["Locations"].as_array().cloned().unwrap_or_default();
            if attempt == 1 {
                replayed = locations;
                continue;
            }
            assert_eq!(
                locations, replayed,
                "case {case:?}: reading attempt {attempt} of the same token must serve the \
                 same page, got {locations:?}"
            );
        }
        assert_eq!(
            replayed,
            whole[page_size..(2 * page_size).min(whole.len())].to_vec(),
            "case {case:?}: the token must name the page after the first one, got {:?}",
            names_of(&case, &replayed)
        );
    }

    // After every walk and every replay, the sequence reads exactly as it did before them.
    let after = whole_list(&gamelift, "after the walks", &[]).await;
    assert_eq!(
        after, whole,
        "case \"after the walks\": a paged read changes nothing a later caller sees, got {:?}",
        names_of("after the walks", &after)
    );
}

/// A filter NARROWS the sequence without reordering it: each filtered read is a subsequence
/// of the unfiltered one, the two kinds partition it, and naming one kind twice narrows to
/// the same locations as naming it once.
#[tokio::test]
async fn a_filter_narrows_the_sequence_without_reordering_it() {
    let gamelift = GameLift::new();
    create_custom_locations(&gamelift, "a filtered store").await;

    let unfiltered = whole_names(&gamelift, "no Filters member at all", &[]).await;
    let mut by_form: Vec<(String, Vec<String>)> = Vec::new();
    for (label, filters) in FILTER_FORMS {
        let case = (*label).to_string();
        let names = whole_names(&gamelift, &case, filters).await;
        assert!(
            is_subsequence(&names, &unfiltered),
            "case {case:?}: a filter narrows the sequence without reordering it, got {names:?} \
             out of {unfiltered:?}"
        );
        by_form.push((case, names));
    }

    let named = |label: &str| -> Vec<String> {
        by_form
            .iter()
            .find(|(case, _)| case == label)
            .map(|(_, names)| names.clone())
            .unwrap_or_else(|| panic!("case {label:?} was read above"))
    };

    // Naming one kind twice is naming it once.
    for (once, twice) in [
        (
            "the Amazon Web Services locations",
            "the Amazon Web Services locations, named twice",
        ),
        ("the custom locations", "the custom locations, named twice"),
    ] {
        assert_eq!(
            named(twice),
            named(once),
            "case {twice:?}: expected the locations {once:?} reports, got {:?}",
            named(twice)
        );
    }

    // The two kinds partition the unfiltered sequence: no location is of both kinds, and
    // together they are every location reported.
    let aws = named("the Amazon Web Services locations");
    let custom = named("the custom locations");
    let shared: Vec<&String> = aws.iter().filter(|name| custom.contains(name)).collect();
    assert!(
        shared.is_empty(),
        "a location belongs to one kind, got {shared:?} under both"
    );
    let partitioned: BTreeSet<&String> = aws.iter().chain(custom.iter()).collect();
    let reported: BTreeSet<&String> = unfiltered.iter().collect();
    assert_eq!(
        partitioned, reported,
        "the two kinds together are every location reported, got {partitioned:?} against \
         {reported:?}"
    );
    // Naming both kinds reads the same sequence as naming no filter at all.
    assert_eq!(
        named("both kinds"),
        unfiltered,
        "case \"both kinds\": expected the unfiltered sequence, got {:?}",
        named("both kinds")
    );
}
