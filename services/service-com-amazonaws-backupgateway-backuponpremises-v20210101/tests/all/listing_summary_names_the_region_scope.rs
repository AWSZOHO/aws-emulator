// SPDX-License-Identifier: CC0-1.0

//! Every listing of this service DOCUMENTS the scope it serves: `ListGateways`,
//! `ListHypervisors` and `ListVirtualMachines`.
//!
//! RULE: every resource of this service is regional — its region is a segment of the ARN it
//! is minted and keyed under — so a listing reports only the records of the region the
//! request was addressed to, and each listing's `@op` summary, the first thing read to learn
//! what that listing reports, states that scope as what narrows the records it lists.
//!
//! Two of the three summaries used to describe a listing of the whole store while their
//! handlers read the request's region and handed it to the store's page function, so the
//! first test below reads each handler's own source and holds the summary and the code to
//! the one rule: the summary names the region the request was addressed to, and the handler
//! derives that region from the request and passes it into the page it cuts. A listing added
//! for a fourth resource is declared in the same table and held to the same rule.
//!
//! A summary is documentation only — no response, no status and no stored state reads it —
//! so the second test drives all three listings from two regions' endpoints against one
//! store and pins the scope the summaries now claim to the scope actually served: a listing
//! reports its own region's records whole and none of the other region's. (The wider table —
//! five regions, differing record counts, paged and unpaged — is
//! `regional_listing_scope`; this case is the doc sentence measured against the wire.)

use std::collections::BTreeSet;

use serde_json::json;

use crate::gateway_lifecycle::{build_engine, build_router, REGION};
use crate::page_token_provenance::{list, listed_arns, seed, OTHER_REGION};

/// One listing handler of this crate: the operation it serves, its path, its own source
/// text, the records its summary says it lists, and the store function it cuts the page
/// with.
struct Handler {
    operation: &'static str,
    path: &'static str,
    source: &'static str,
    /// The records the listing reports, as its summary names them — the plural noun of the
    /// modelled output member (`Gateways`, `Hypervisors`, `VirtualMachines`,
    /// `smithy_query(query="operation",operation="ListGateways,ListHypervisors,ListVirtualMachines")`).
    records: &'static str,
    /// The store function the handler cuts its page with, which takes the region.
    page_fn: &'static str,
}

/// The three listings the model binds (`smithy_query(query="list_operations")`), one handler
/// each.
const HANDLERS: [Handler; 3] = [
    Handler {
        operation: "ListGateways",
        path: "src/ops/list_gateways.rs",
        source: include_str!("../../src/ops/list_gateways.rs"),
        records: "gateways",
        page_fn: "page_of_gateways",
    },
    Handler {
        operation: "ListHypervisors",
        path: "src/ops/list_hypervisors.rs",
        source: include_str!("../../src/ops/list_hypervisors.rs"),
        records: "hypervisors",
        page_fn: "page_of_hypervisors",
    },
    Handler {
        operation: "ListVirtualMachines",
        path: "src/ops/list_virtual_machines.rs",
        source: include_str!("../../src/ops/list_virtual_machines.rs"),
        records: "virtual machines",
        page_fn: "page_of_virtual_machines",
    },
];

/// How a handler reads the region the request was addressed to.
const REQUEST_REGION_CALL: &str = "crate::state::request_region(ctx.parts())";

/// The `@op` summary of `operation` as one line: the doc lines under `//! @op <Operation>`
/// up to the blank doc line that closes the summary paragraph.
fn op_summary(handler: &Handler) -> String {
    let opening = format!("//! @op {}", handler.operation);
    let lines: Vec<&str> = handler.source.lines().map(str::trim_end).collect();
    let start = lines.iter().position(|line| *line == opening).unwrap_or_else(|| {
        panic!(
            "case {:?}: expected the module doc to open with {opening:?}",
            handler.path
        )
    });
    let summary: Vec<&str> = lines[start + 1..]
        .iter()
        .take_while(|line| line.starts_with("//!") && **line != "//!")
        .map(|line| line.trim_start_matches("//!").trim())
        .collect();
    assert!(
        !summary.is_empty(),
        "case {:?}: expected a summary under {opening:?}, got none",
        handler.path
    );
    summary.join(" ")
}

/// RULE: each listing's summary states the region scope its handler implements — it opens by
/// naming the records of the region the request was addressed to — and the handler really
/// derives that region from the request and cuts its page with it.
#[test]
fn every_listing_summary_states_the_region_it_reports() {
    for handler in &HANDLERS {
        let case = format!("{} ({})", handler.path, handler.operation);
        let summary = op_summary(handler);

        let opening = format!(
            "Lists the {} of the region the request was addressed to",
            handler.records
        );
        assert!(
            summary.starts_with(opening.as_str()),
            "case {case:?}: expected the summary to open with {opening:?}, got {summary:?}"
        );

        // The code half of the same rule: the region comes from the request, and it is what
        // the page is cut under — so the sentence above is a statement about this handler.
        assert!(
            handler.source.contains(REQUEST_REGION_CALL),
            "case {case:?}: expected the handler to read the addressed region with \
             {REQUEST_REGION_CALL:?}, got a handler that does not"
        );
        let from_call = handler.source.find(handler.page_fn).unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the handler to cut its page with {:?}",
                handler.page_fn
            )
        });
        let call = &handler.source[from_call..];
        let end = call.find(");").map_or(call.len(), |offset| offset + 2);
        let call = &call[..end];
        assert!(
            call.contains("&region"),
            "case {case:?}: expected {:?} to be called with the addressed region, got \
             {call:?}",
            handler.page_fn
        );
    }
}

/// RULE (the scope the summaries claim, measured on the wire): one store serves every region
/// a client addresses, so each listing reports the records of the region its request was
/// addressed to, whole, and none of another region's.
#[tokio::test]
async fn every_listing_serves_the_region_scope_its_summary_states() {
    let engine = build_engine();
    let router = build_router(&engine);
    // Two regions' endpoints against one store, seeded with the same number of records of
    // every kind, so a listing that ignored the scope would report twice what it must.
    let here = seed(&engine, &router, REGION, 2).await;
    let there = seed(&engine, &router, OTHER_REGION, 2).await;

    for listing in crate::page_token_provenance::LISTINGS {
        for (region, own, other) in [(REGION, &here, &there), (OTHER_REGION, &there, &here)] {
            let case = format!("{} in {region}", listing.operation);
            let reply = list(&router, region, &listing, &json!({})).await;
            assert_eq!(
                reply.status, 200,
                "case {case:?}: expected 200 for a listing of a seeded region, got {} {:?}",
                reply.status, reply.body
            );
            let listed: Vec<String> = listed_arns(&reply, &listing);
            let served: BTreeSet<&String> = listed.iter().collect();
            let expected: BTreeSet<&String> = own.of(&listing).iter().collect();
            assert_eq!(
                served, expected,
                "case {case:?}: expected exactly that region's records, got {listed:?}"
            );
            for arn in other.of(&listing) {
                assert!(
                    !served.contains(arn),
                    "case {case:?}: expected no record of the other region, got {arn:?} among \
                     {listed:?}"
                );
            }
        }
    }
}
