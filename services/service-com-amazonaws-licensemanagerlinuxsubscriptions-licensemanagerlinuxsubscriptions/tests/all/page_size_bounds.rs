// SPDX-License-Identifier: CC0-1.0

//! The page size each paged list admits is the bound ITS OWN model declares, driven over
//! the real wire path: every call goes through the router's `dispatch`, so a request is
//! deserialized, constraint-checked, handled and serialized exactly as a client's would
//! be — which is the only way a suite can observe the refusal the framework states for a
//! modelled numeric bound, before any handler runs.
//!
//! The rule under test: a numeric request member is held to the `@range` its model
//! declares for THAT member — a value outside it is refused with this service's constraint
//! envelope, whose clause names the member path, the value the request carried and the
//! bound that was crossed, and every value inside it is served — while a member the model
//! declares no `@range` for carries no such ceiling and is held only to this service's own
//! rule that a page must make progress.
//!
//! Of this service's three paged lists only `ListRegisteredSubscriptionProviders` bounds
//! its page size: `ListRegisteredSubscriptionProvidersRequest$MaxResults` carries
//! `@range(min: 1, max: 100)`
//! (`smithy_query(query="shape",shape="ListRegisteredSubscriptionProvidersRequest")`),
//! while the `MaxResults` of `ListLinuxSubscriptionInstancesRequest` and of
//! `ListLinuxSubscriptionsRequest` carries none — which is why the rule is about the
//! member that declares the bound rather than about "a page size".
//!
//! The rows span what the rule generalises over: which list is asked, each published bound
//! of the one that has them, one value past each of those bounds, a negative value, and —
//! on the two lists the model leaves unbounded — page sizes at and past the OTHER list's
//! ceiling, which they serve because that ceiling is not theirs.

use serde_json::{json, Value};

use crate::harness::{
    call, enable_discovery, harness, seed_discovered_instance, seed_provider, Harness, Reply,
};
use service_com_amazonaws_licensemanagerlinuxsubscriptions_licensemanagerlinuxsubscriptions::state::DiscoveredInstanceRecord;

/// The Region the fixture records were found in, and the Region the account's settings
/// discover, so the seeded records are the inventory the two discovery lists project.
const REGION: &str = "us-west-2";

/// The discovered instances the lists below report: three instances carrying three
/// subscription names, so each of the three lists holds the same small number of elements
/// and no row depends on a particular one of them.
const DISCOVERED: &[(&str, &str)] = &[
    ("i-0a1", "RHEL"),
    ("i-0b2", "SUSE Linux Enterprise Server"),
    ("i-0c3", "Ubuntu Pro"),
];

/// How many elements each list holds in the seeded emulator.
const ELEMENTS: usize = DISCOVERED.len();

/// One paged list of this service, as a case drives it.
struct Listing {
    /// What a case prints for this list.
    label: &'static str,
    path: &'static str,
    /// The output member its page is reported in.
    items: &'static str,
    /// The `@range` the model declares for this list's `MaxResults`, as
    /// `(minimum, maximum)` — `None` where the model declares none.
    page_size_range: Option<(i32, i32)>,
}

/// The three paged lists, each with the page-size bound its own request shape declares.
/// SOURCE: `smithy_query(query="shape",shape="ListRegisteredSubscriptionProvidersRequest")`
/// gives its `MaxResults` `"range": {"min": 1, "max": 100}`; the same query on
/// `ListLinuxSubscriptionInstancesRequest` and `ListLinuxSubscriptionsRequest` gives their
/// `MaxResults` no `range` at all.
const LISTINGS: &[Listing] = &[
    Listing {
        label: "ListLinuxSubscriptionInstances",
        path: "/subscription/ListLinuxSubscriptionInstances",
        items: "Instances",
        page_size_range: None,
    },
    Listing {
        label: "ListLinuxSubscriptions",
        path: "/subscription/ListLinuxSubscriptions",
        items: "Subscriptions",
        page_size_range: None,
    },
    Listing {
        label: "ListRegisteredSubscriptionProviders",
        path: "/subscription/ListRegisteredSubscriptionProviders",
        items: "RegisteredSubscriptionProviders",
        page_size_range: Some((1, 100)),
    },
];

/// An emulator holding what all three lists page over: three discovered instances carrying
/// three subscription names, and three registrations.
async fn seeded() -> Harness {
    let h = harness();
    enable_discovery(&h, &[REGION]).await;
    for (index, (instance_id, subscription_name)) in DISCOVERED.iter().enumerate() {
        seed_discovered_instance(
            &h,
            DiscoveredInstanceRecord {
                instance_id: (*instance_id).to_string(),
                account_id: "000000000000".to_string(),
                ami_id: format!("ami-000{index}"),
                instance_type: "t3.micro".to_string(),
                status: "running".to_string(),
                region: REGION.to_string(),
                usage_operation: "RunInstances:0010".to_string(),
                product_codes: vec!["pc-linux".to_string()],
                subscription_name: (*subscription_name).to_string(),
                subscription_type: "Subscription-included (Amazon EC2)".to_string(),
                ..DiscoveredInstanceRecord::default()
            },
        );
        seed_provider(
            &h,
            &format!("00000000-0000-4000-8000-{:012x}", 0x6000 + index),
            &format!("arn:aws:secretsmanager:{REGION}:000000000000:secret:rhel-{index}"),
            &[],
        );
    }
    h
}

/// Ask `listing` for one page of `max_results` elements.
async fn page(h: &Harness, listing: &Listing, max_results: i32) -> Reply {
    call(h, listing.path, &json!({ "MaxResults": max_results })).await
}

/// How many elements a 200 page of `listing` reports.
fn reported(reply: &Reply, listing: &Listing, case: &str) -> usize {
    let body = reply.ok(case);
    body.get(listing.items)
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: no {} in {body:?}", listing.items))
        .len()
}

/// The refusal the shared front door states for a page size BELOW a modelled `@range`
/// minimum: this service's constraint envelope over one clause naming the member path, the
/// value the request carried and the bound it crossed.
fn below_minimum(value: i32, min: i32) -> (u16, &'static str, String) {
    (
        400,
        "ValidationException",
        format!(
            "1 validation error detected: Value '{value}' at 'maxResults' failed to satisfy \
             constraint: Member must have value greater than or equal to {min}"
        ),
    )
}

/// The same for a page size ABOVE a modelled `@range` maximum.
fn above_maximum(value: i32, max: i32) -> (u16, &'static str, String) {
    (
        400,
        "ValidationException",
        format!(
            "1 validation error detected: Value '{value}' at 'maxResults' failed to satisfy \
             constraint: Member must have value less than or equal to {max}"
        ),
    )
}

/// The refusal a list whose `MaxResults` the model leaves unbounded states for a page size
/// that would make no progress (`crate::state::paginate`).
fn no_progress(value: i32) -> (u16, &'static str, String) {
    (
        400,
        "ValidationException",
        format!("MaxResults must be at least 1, got {value}"),
    )
}

/// Assert `reply` is the refusal `expected` states, by its status, its wire code and its
/// whole message.
fn assert_refused(reply: &Reply, case: &str, expected: &(u16, &'static str, String)) {
    let (status, code, message) = expected;
    reply.refused(case, (*status, code, message.as_str()));
}

/// Every page size INSIDE a list's own admissible set is served: both published bounds of
/// the list the model bounds, and — on the two it leaves unbounded — sizes at and past the
/// other list's ceiling.
#[tokio::test]
async fn a_page_size_a_list_admits_is_served() {
    let h = seeded().await;

    for listing in LISTINGS {
        // Rows: the published bounds and a size between them where the model declares a
        // range; where it declares none, 1, the other list's ceiling, one past it, and a
        // size far beyond every element of the list.
        let sizes: Vec<i32> = match listing.page_size_range {
            Some((min, max)) => vec![min, (min + max) / 2, max],
            None => vec![1, 100, 101, 10_000],
        };
        for size in sizes {
            let case = format!("{}: MaxResults {size}", listing.label);
            let reply = page(&h, listing, size).await;
            let held = reported(&reply, listing, &case);
            // A page holds the smaller of the page size and what the list holds; every size
            // this test admits is at least one.
            let expected = ELEMENTS.min(size as usize);
            assert_eq!(
                held, expected,
                "case {case:?}: expected {expected} of the {ELEMENTS} elements, got {held} in \
                 {:?}",
                reply.body
            );
        }
    }
}

/// A page size outside the `@range` a list's own `MaxResults` declares is refused before
/// the handler runs, with the clause naming the bound that was crossed — on each published
/// bound's far side and on a negative value.
#[tokio::test]
async fn a_page_size_outside_the_modelled_range_is_refused_naming_the_bound() {
    let h = seeded().await;

    for listing in LISTINGS {
        let Some((min, max)) = listing.page_size_range else {
            continue;
        };
        // Rows: one below the published minimum, a negative value far below it, and one
        // above the published maximum.
        let rows = [
            (min - 1, below_minimum(min - 1, min)),
            (-1, below_minimum(-1, min)),
            (max + 1, above_maximum(max + 1, max)),
        ];
        for (size, expected) in rows {
            let case = format!("{}: MaxResults {size}", listing.label);
            assert_refused(&page(&h, listing, size).await, &case, &expected);
        }
    }
}

/// A list whose `MaxResults` the model leaves unbounded is held only to the progress rule:
/// a page size below one is refused, with the sentence the store words it with, and
/// nothing stands in for a ceiling it was never given.
#[tokio::test]
async fn an_unbounded_page_size_is_held_only_to_the_progress_rule() {
    let h = seeded().await;

    for listing in LISTINGS {
        if listing.page_size_range.is_some() {
            continue;
        }
        for size in [0, -1, i32::MIN] {
            let case = format!("{}: MaxResults {size}", listing.label);
            assert_refused(&page(&h, listing, size).await, &case, &no_progress(size));
        }
    }
}
