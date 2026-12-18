// SPDX-License-Identifier: CC0-1.0

//! Where `ListAutomatedReasoningPolicies` cuts its pages: the rule a client's `nextToken`
//! walk terminates by.
//!
//! One rule, asserted over a table of (policies held, `maxResults`) rows rather than over
//! one request:
//!
//! **A page carries a `nextToken` exactly when it is FULL.** A page holding the `maxResults`
//! rows the caller asked for is not one this listing can call the last — whether a row
//! follows is what the NEXT page answers — so it hands back the position it reached, and a
//! page shorter than `maxResults` ends the walk by carrying none. The walk therefore ends on
//! a short page, which is EMPTY when the rows divide evenly into pages, and the pages still
//! partition the listing: every policy is reported exactly once, in the
//! `(createdAt, policyArn)` order the listing walks.
//!
//! The rows span what the rule generalises over: how many revisions are held, how large a
//! page the caller asks for, and whether the two divide evenly — including the boundary this
//! suite exists for, a page size that exactly exhausts the listing.
//!
//! `maxResults` is modelled `range 1..1000` with default 25
//! (`smithy_query(query="operation",operation="ListAutomatedReasoningPolicies")`), and
//! `nextToken` is `PaginationToken` (`len 1..2048`, `^\S*$`) on both the input and the
//! output, so every token this suite sends back is one the listing itself issued. The
//! requests go through `crate::support` — the ONE harness every suite in this crate drives
//! the emulator with.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::support::{emulator, label, Emulator, Reply, REGION};

/// How many pages a walk may take before this suite calls it non-terminating: one page per
/// revision, the empty page an exact division ends on, and one spare, so a walk that hands
/// out a token forever is reported as a failure rather than hanging the suite.
fn page_budget(policies: usize) -> usize {
    policies + 2
}

/// `GET /automated-reasoning-policies` with `query` appended.
async fn list(emu: &Emulator, query: &str) -> Reply {
    emu.call_in_region(
        REGION,
        "GET",
        &format!("/automated-reasoning-policies?{query}"),
        None,
    )
    .await
}

/// The `policyArn` of each summary a page reports, in the order it reported them.
fn listed_arns(case: &str, reply: &Reply) -> Vec<String> {
    let value = reply.get("automatedReasoningPolicySummaries");
    value
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case}: automatedReasoningPolicySummaries is required and modelled a list, \
                 got {value:?}"
            )
        })
        .iter()
        .map(|summary| {
            summary
                .get("policyArn")
                .and_then(Value::as_str)
                .unwrap_or_else(|| {
                    panic!("case {case}: every summary carries a policyArn, got {summary:?}")
                })
                .to_string()
        })
        .collect()
}

/// Create `count` policies and answer the ARNs they were minted under.
async fn policies(emu: &Emulator, case: &str, count: usize) -> BTreeSet<String> {
    let mut arns = BTreeSet::new();
    for index in 0..count {
        let created = emu
            .call_in_region(
                REGION,
                "POST",
                "/automated-reasoning-policies",
                Some(json!({ "name": format!("paged policy {index}") })),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {case}: CreateAutomatedReasoningPolicy must answer 200, got {} {:?}",
            created.status, created.body
        );
        arns.insert(created.text("policyArn"));
    }
    arns
}

#[tokio::test]
async fn a_full_page_hands_back_a_token_and_a_short_page_ends_the_walk() {
    // (policies held, maxResults): a page size below, at and above the number of revisions,
    // one that divides them evenly, one that does not, and the largest the member admits.
    let rows: [(usize, usize); 8] = [
        (1, 1),
        (2, 1),
        (2, 2),
        (3, 2),
        (4, 2),
        (5, 3),
        (3, 1000),
        (0, 1),
    ];

    for (held, page_size) in rows {
        let case = format!("{held} policies at maxResults={page_size}");
        let emu = emulator();
        let expected = policies(&emu, &case, held).await;

        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages: Vec<usize> = Vec::new();
        loop {
            let query = match &token {
                Some(token) => format!("maxResults={page_size}&nextToken={}", label(token)),
                None => format!("maxResults={page_size}"),
            };
            let page = list(&emu, &query).await;
            assert_eq!(
                page.status, 200,
                "case {case}: page {} must answer 200, got {} {:?}",
                pages.len(),
                page.status,
                page.body
            );
            let rows = listed_arns(&case, &page);
            assert!(
                rows.len() <= page_size,
                "case {case}: page {} must carry at most {page_size} rows, got {} {:?}",
                pages.len(),
                rows.len(),
                page.body
            );
            pages.push(rows.len());
            walked.extend(rows);

            // The rule: the token is present exactly while the page is full.
            let handed_back = match page.get("nextToken") {
                Value::Null => None,
                Value::String(next) => Some(next),
                other => panic!("case {case}: nextToken is modelled a string, got {other:?}"),
            };
            let full = pages.last() == Some(&page_size);
            assert_eq!(
                handed_back.is_some(),
                full,
                "case {case}: page {} carried {} of {page_size} rows, so a nextToken must be \
                 {}, got {handed_back:?}",
                pages.len() - 1,
                pages.last().copied().unwrap_or_default(),
                if full { "present" } else { "absent" }
            );
            assert!(
                pages.len() <= page_budget(held),
                "case {case}: the walk must terminate, pages so far {pages:?} over {walked:?}"
            );
            match handed_back {
                Some(next) => token = Some(next),
                None => break,
            }
        }

        // The pages partition the listing: every policy exactly once, and nothing else.
        assert_eq!(
            walked.len(),
            held,
            "case {case}: the pages must report each policy exactly once, got {walked:?} over \
             {pages:?}"
        );
        assert_eq!(
            walked.iter().cloned().collect::<BTreeSet<String>>(),
            expected,
            "case {case}: the pages must concatenate to the whole listing, got {walked:?}"
        );
        // A walk over rows that divide evenly into pages ends on an EMPTY page, because the
        // last full page could not know it was the last.
        if held > 0 && held % page_size == 0 {
            assert_eq!(
                pages.last(),
                Some(&0),
                "case {case}: the rows divide evenly, so the last full page handed back a \
                 token and the walk ends on an empty page, got {pages:?}"
            );
        }
    }
}

#[tokio::test]
async fn the_token_a_full_page_hands_back_resumes_after_the_row_it_ended_on() {
    // Rows: how many revisions follow the first page — none, one, several — so the rule is
    // asserted where a token does name a further row and where it does not.
    for held in [1_usize, 2, 4] {
        let case = format!("{held} policies at maxResults=1");
        let emu = emulator();
        let expected = policies(&emu, &case, held).await;

        let first = list(&emu, "maxResults=1").await;
        let first_rows = listed_arns(&case, &first);
        assert_eq!(
            first_rows.len(),
            1,
            "case {case}: the first page must carry one row, got {:?}",
            first.body
        );
        let token = first.text("nextToken");

        let second = list(&emu, &format!("maxResults=1&nextToken={}", label(&token))).await;
        assert_eq!(
            second.status, 200,
            "case {case}: a token this listing issued must resume it, got {} {:?}",
            second.status, second.body
        );
        let second_rows = listed_arns(&case, &second);
        assert!(
            !second_rows.contains(&first_rows[0]),
            "case {case}: the next page resumes AFTER the row the first page ended on, got \
             {second_rows:?} after {first_rows:?}"
        );
        assert_eq!(
            second_rows.len(),
            usize::from(held > 1),
            "case {case}: the page after the first must carry {} rows, got {second_rows:?}",
            usize::from(held > 1)
        );
        for arn in &second_rows {
            assert!(
                expected.contains(arn),
                "case {case}: every row the resumed page reports is a policy this account \
                 holds, got {arn}"
            );
        }
    }
}
