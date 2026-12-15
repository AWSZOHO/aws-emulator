// SPDX-License-Identifier: CC0-1.0

//! WHAT ONE ANSWER of `GetRecommendationSummaries` holds, end to end over the wire.
//!
//! Every call goes through the shared wire harness (`tests/all/harness.rs`), i.e. the same
//! `MultiServiceRouter::dispatch` the emulator's front door uses, so what these tests prove
//! is what a client sees — never what the state struct holds.
//!
//! Two rules are under test.
//!
//! * THE SUMMARIES THEMSELVES ARE THE PAGED SEQUENCE. The summary set is the resource-type
//!   vocabulary — one row per `RecommendationSourceType` the service reports on, whatever the
//!   account holds of it — and the model pages this operation over that very list (`@paginated`
//!   with `items: recommendationSummaries`, `pageSize: maxResults`), so `maxResults` is "The
//!   maximum number of recommendation summaries to return with a single request" and "to
//!   retrieve the remaining results" a client makes "another request with the returned nextToken
//!   value". So a page carries at most the size asked for, a walk at any size reports the same
//!   rows in the same order, and a `nextToken` comes with a page exactly while summaries remain:
//!   it is "null when there are no more pages of recommendation summaries to return". The
//!   rule generalises over the size asked for, so the rows below are the forms `maxResults`
//!   can take: absent, every size at the bottom of the modelled range (`@range min 0 max
//!   1000`), a stride across the rest of it and its upper bound. A value no walk of this
//!   service minted names no page of the sequence, so a request carrying one is refused.
//! * A summary row counts the account's resources at the finding vocabulary of THAT resource
//!   type's own recommendations, which is not narrowed to the values the model's `Finding`
//!   enum lists: a commercial software license is counted at the three `LicenseFinding`
//!   classifications the operation documents for one ("Commercial software licenses in an
//!   account that are InsufficientMetrics, NotOptimized or Optimized"), and each count is the
//!   number of licenses `GetLicenseRecommendations` reports at that classification — so a
//!   count the summary states and the licenses behind it can never disagree. The rule
//!   generalises over the classification, so the rows are every `LicenseFinding` value,
//!   crossed with the states the account's analysis can be in.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizer_computeoptimizerservice::state::{
    INVALID_NEXT_TOKEN_MESSAGE, MAX_PAGE_SIZE, TRACKED_SOURCE_TYPES,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, emulator, emulator_with_engine, error_code, make_analysis_due, opt_in,
    summary_of, summary_resource_types, summary_set,
};

/// The `LicenseFinding` classifications a license summary counts at, in the order the summary
/// reports them: the model's `LicenseFinding` value set
/// (`crate::ops::types::LICENSE_FINDING_VALUES` = InsufficientMetrics | NotOptimized |
/// Optimized), which is the vocabulary `GetLicenseRecommendations` reports a license's own
/// `finding` from.
const LICENSE_FINDINGS: &[&str] = &["Optimized", "NotOptimized", "InsufficientMetrics"];

/// The resource types a list of summaries covers, in the order reported.
fn summary_types(case: &str, summaries: &[Value]) -> Vec<String> {
    summaries
        .iter()
        .map(|summary| {
            summary["recommendationResourceType"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: a summary names its resource type, got {summary}")
                })
                .to_string()
        })
        .collect()
}

/// One reading of the summaries, `max_results` at a time, walking the `nextToken` to the last
/// page: every summary reported, in order, and the size of each page that reported them.
///
/// `max_results` is `None` for a request that names no size at all, so the row that asks for
/// none drives exactly the same walk as the rows that do.
async fn walk(
    router: &MultiServiceRouter,
    case: &str,
    max_results: Option<i64>,
) -> (Vec<Value>, Vec<usize>) {
    let mut summaries: Vec<Value> = Vec::new();
    let mut page_sizes: Vec<usize> = Vec::new();
    let mut next_token: Option<String> = None;
    loop {
        let mut request = json!({});
        if let Some(size) = max_results {
            request["maxResults"] = json!(size);
        }
        if let Some(token) = &next_token {
            request["nextToken"] = json!(token);
        }
        let body = summary_set(router, case, request).await;
        let page = body["recommendationSummaries"]
            .as_array()
            .cloned()
            .unwrap_or_else(|| {
                panic!("case {case:?}: recommendationSummaries must be a list, got {body}")
            });
        page_sizes.push(page.len());
        summaries.extend(page);
        next_token = body["nextToken"].as_str().map(ToString::to_string);
        if next_token.is_none() {
            return (summaries, page_sizes);
        }
        assert!(
            summaries.len() <= TRACKED_SOURCE_TYPES.len(),
            "case {case:?}: a token is handed out only while summaries remain, so a walk \
             cannot report more than the {} the service reports on, got {} over pages {:?}",
            TRACKED_SOURCE_TYPES.len(),
            summaries.len(),
            page_sizes
        );
    }
}

/// `maxResults` sizes the PAGE, and walking the `nextToken` reports one account's whole
/// roll-up: whatever size a request asks for, the walk reports every group of the account
/// summarised, in the reported order, over pages of at most that size — the same rows, in the
/// same order, a request that asks for no size reads.
#[tokio::test]
async fn max_results_sizes_the_page_and_a_walk_reports_the_whole_roll_up() {
    let router = emulator();
    opt_in(&router).await;

    let (whole, unsized_pages) = walk(&router, "no maxResults", None).await;
    assert_eq!(
        summary_types("no maxResults", &whole),
        TRACKED_SOURCE_TYPES.to_vec(),
        "expected one summary per resource type the service reports on, got {whole:?}"
    );
    // A request naming no size gets the service's own default page, which holds this whole set
    // in one answer.
    assert_eq!(
        unsized_pages,
        vec![whole.len()],
        "case \"no maxResults\": expected one default-sized answer carrying the whole set"
    );

    // Rows: the forms `maxResults` can take. `0` is the modelled range's lower bound, which the
    // service documents no meaning for, so it reads as "no size asked for"; `1000` is its upper
    // bound, which holds the whole set in one page.
    let set = TRACKED_SOURCE_TYPES.len() as i64;
    let rows: [Option<i64>; 8] = [
        None,
        Some(0),
        Some(1),
        Some(3),
        Some(set - 1),
        Some(set),
        Some(set + 1),
        Some(MAX_PAGE_SIZE as i64),
    ];
    for max_results in rows {
        let case = format!("maxResults={max_results:?}");
        let (walked, pages) = walk(&router, &case, max_results).await;
        // How the size asked for splits the set: pages of that size, the last holding what is
        // left; a size that asks for none, and one past the set, hold it in one page.
        let per_page = max_results
            .filter(|asked| *asked > 0)
            .map_or(whole.len(), |asked| asked as usize)
            .min(whole.len());
        let expected_pages: Vec<usize> = whole.chunks(per_page).map(<[Value]>::len).collect();
        assert_eq!(
            pages, expected_pages,
            "case {case:?}: expected the set of {} to be reported over pages \
             {expected_pages:?}, got {pages:?}",
            whole.len()
        );
        assert_eq!(
            walked, whole,
            "case {case:?}: the size asked for changes neither which summaries a walk reports \
             nor in what order"
        );
    }
}

/// A size smaller than the vocabulary is answered with exactly that many summaries and a
/// `nextToken` to advance past them, and asking for the same page again reads the same answer —
/// so paging the roll-up changes nothing a later caller sees.
#[tokio::test]
async fn a_size_smaller_than_the_vocabulary_pages_the_roll_up() {
    let router = emulator();
    opt_in(&router).await;

    let first = summary_set(&router, "a page of one", json!({"maxResults": 1})).await;
    assert_eq!(
        summary_resource_types("a page of one", &first),
        TRACKED_SOURCE_TYPES[..1].to_vec(),
        "case \"a page of one\": expected the first summary of the roll-up alone, got {first}"
    );
    assert!(
        first["nextToken"].as_str().is_some(),
        "case \"a page of one\": the sequence continues past this page, so a token advances to \
         the next, got {first}"
    );

    let again = summary_set(&router, "the first page again", json!({"maxResults": 1})).await;
    assert_eq!(
        again, first,
        "case \"the first page again\": reading a page must not change what a later caller sees"
    );
}

/// The last page of a walk hands out no token — "This value is null when there are no more
/// pages of recommendation summaries to return" — and every page before it does, whichever
/// size the walk uses to reach it.
#[tokio::test]
async fn a_token_is_handed_out_exactly_while_summaries_remain() {
    let router = emulator();
    opt_in(&router).await;

    // Rows: a size that divides the set unevenly, one that divides it evenly, one short of it,
    // exactly it, and one past it.
    let set = TRACKED_SOURCE_TYPES.len() as i64;
    for max_results in [3, 4, set - 1, set, set + 1] {
        let case = format!("maxResults={max_results}");
        let mut next_token: Option<String> = None;
        let mut reported = 0usize;
        loop {
            let mut request = json!({"maxResults": max_results});
            if let Some(token) = &next_token {
                request["nextToken"] = json!(token);
            }
            let body = summary_set(&router, &case, request).await;
            reported += body["recommendationSummaries"]
                .as_array()
                .map(Vec::len)
                .unwrap_or_default();
            next_token = body["nextToken"].as_str().map(ToString::to_string);
            let remaining = TRACKED_SOURCE_TYPES.len().saturating_sub(reported);
            assert_eq!(
                next_token.is_some(),
                remaining > 0,
                "case {case:?}: a token is handed out exactly while summaries remain \
                 ({remaining} left after {reported}), got {body}"
            );
            if next_token.is_none() {
                break;
            }
        }
        assert_eq!(
            reported,
            TRACKED_SOURCE_TYPES.len(),
            "case {case:?}: a walk reports every summary exactly once, got {reported}"
        );
    }
}

/// Every size the modelled range admits sizes the page BY THAT SIZE: the range is
/// `MaxResults @range min 0 max 1000`, so the rows are every size at the bottom of it, a stride
/// across the rest and its upper bound — each answered with the leading summaries of the one
/// order the roll-up is reported in, and with a token exactly while the sequence continues.
#[tokio::test]
async fn every_size_the_modelled_range_admits_pages_the_roll_up_by_that_size() {
    let router = emulator();
    opt_in(&router).await;

    let whole = summary_set(&router, "no maxResults", json!({})).await;
    assert_eq!(
        summary_resource_types("no maxResults", &whole),
        TRACKED_SOURCE_TYPES.to_vec(),
        "expected one summary per resource type the service reports on, got {whole}"
    );
    let rows = whole["recommendationSummaries"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("recommendationSummaries must be a list, got {whole}"));

    // Rows: 0..=20 (the sizes around and below the vocabulary, where a page bound shows up
    // first), then a stride of 37 to the top of the range, and the bound itself.
    let sizes = (0..=20)
        .chain((21..MAX_PAGE_SIZE as i64).step_by(37))
        .chain(std::iter::once(MAX_PAGE_SIZE as i64));
    for size in sizes {
        let case = format!("maxResults={size}");
        let answer = summary_set(&router, &case, json!({"maxResults": size})).await;
        // `0` asks for no size, so it reads the default page, which holds the whole set; any
        // other size bounds the page, and a size past the set holds it whole.
        let bound = if size == 0 {
            rows.len()
        } else {
            (size as usize).min(rows.len())
        };
        let page = answer["recommendationSummaries"]
            .as_array()
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: expected a list of summaries, got {answer}"));
        assert_eq!(
            page,
            rows[..bound].to_vec(),
            "case {case:?}: expected the leading {bound} summaries of the roll-up"
        );
        assert_eq!(
            answer["nextToken"].as_str().is_some(),
            bound < rows.len(),
            "case {case:?}: a token comes with a page exactly while summaries remain, got \
             {answer}"
        );
    }
}

/// A `nextToken` names a page of this walk only when it is the value the walk HANDED OUT — the
/// rule every reader of this service reads one by — so a value no walk of it minted is refused
/// with the modelled `InvalidParameterValueException` (HTTP 400) and the one sentence the whole
/// crate refuses an unresumable token with, rather than answered with a page of some other
/// sequence.
#[tokio::test]
async fn no_value_this_service_did_not_mint_names_a_page_of_the_summaries() {
    let router = emulator();
    opt_in(&router).await;

    // Rows: the class of values a `nextToken` can arrive as — the empty string, a value that is
    // not hex, one that is hex but carries no JSON, one that is hex and decodes to JSON naming
    // no position, a resource type a client can read off the answer, and the hex-wrapped group
    // names a cursor over the vocabulary would have carried (one group of the answer, and a
    // string that is no group at all): no walk of this service minted any of them.
    let group_cursor = |group: &str| ::hex::encode(json!({ "summariesFrom": group }).to_string());
    let tokens = [
        String::new(),
        "not-a-token".to_string(),
        "6e6f742d612d746f6b656e".to_string(),
        "7b7d".to_string(),
        "Ec2Instance".to_string(),
        group_cursor(TRACKED_SOURCE_TYPES[0]),
        group_cursor(TRACKED_SOURCE_TYPES[TRACKED_SOURCE_TYPES.len() - 1]),
        group_cursor("NotAResourceType"),
    ];

    // Crossed with the size asked for, because the size never makes a page boundary either:
    // the member left out, the smallest size, and the top of the modelled range.
    for token in &tokens {
        for size in [None, Some(1), Some(MAX_PAGE_SIZE as i64)] {
            let case = format!("nextToken={token:?} maxResults={size:?}");
            let mut request = json!({"nextToken": token});
            if let Some(size) = size {
                request["maxResults"] = json!(size);
            }
            let (status, body) = call(&router, "GetRecommendationSummaries", request).await;
            assert_eq!(
                status, 400,
                "case {case:?}: a value this service never minted names no page, got \
                 {status}: {body}"
            );
            assert_eq!(
                error_code(&body),
                "InvalidParameterValueException",
                "case {case:?}: expected InvalidParameterValueException, got {body}"
            );
            assert_eq!(
                body["message"].as_str().unwrap_or_default(),
                INVALID_NEXT_TOKEN_MESSAGE,
                "case {case:?}: expected the crate's one sentence for an unresumable token, got \
                 {body}"
            );
            assert!(
                body["recommendationSummaries"].is_null(),
                "case {case:?}: a refused request summarises nothing, got {body}"
            );
        }
    }

    // The control: the same reader with no token at all still answers the whole roll-up in one
    // default-sized page, so what is pinned above is the refusal of a value that names no page
    // and not a reader that refuses every request.
    let whole = summary_set(&router, "no token", json!({})).await;
    assert_eq!(
        summary_resource_types("no token", &whole),
        TRACKED_SOURCE_TYPES.to_vec(),
        "case \"no token\": expected the whole roll-up, got {whole}"
    );
    assert!(
        whole["nextToken"].is_null(),
        "case \"no token\": the last page of a walk hands out no token, got {whole}"
    );
}

/// How many licenses `GetLicenseRecommendations` reports at each `LicenseFinding`.
async fn licenses_by_finding(router: &MultiServiceRouter, case: &str) -> BTreeMap<String, f64> {
    let (status, body) = call(router, "GetLicenseRecommendations", json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the licenses must be served, got {status}: {body}"
    );
    let mut counted: BTreeMap<String, f64> = LICENSE_FINDINGS
        .iter()
        .map(|finding| ((*finding).to_string(), 0.0))
        .collect();
    for reported in body["licenseRecommendations"]
        .as_array()
        .cloned()
        .unwrap_or_default()
    {
        let finding = reported["finding"].as_str().unwrap_or_default().to_string();
        assert!(
            counted.contains_key(&finding),
            "case {case:?}: {finding:?} is not a LicenseFinding value, got {reported}"
        );
        *counted.entry(finding).or_insert(0.0) += 1.0;
    }
    counted
}

/// The license summary counts the account's licenses at every `LicenseFinding` — including
/// `InsufficientMetrics`, the classification of a license whose metrics the analysis could not
/// read — and each count is exactly what the per-license reader reports at it.
#[tokio::test]
async fn the_license_summary_counts_the_licenses_at_each_license_finding() {
    let (router, engine) = emulator_with_engine();
    opt_in(&router).await;

    // Rows: the states the account's analysis can be in — the analysis the enrollment started
    // is not due yet, so every count is zero; and it is due, so the counts are the licenses
    // the per-license reader reports. The classification set is the same in both.
    for case in ["nothing analysed yet", "the analysis is due"] {
        if case == "the analysis is due" {
            make_analysis_due(&engine);
        }
        let answer = summary_set(&router, case, json!({})).await;
        let row = summary_of(case, &answer, "License");
        let counts = row["summaries"].as_array().cloned().unwrap_or_else(|| {
            panic!("case {case:?}: a license is counted at each finding, got {row}")
        });
        let reported: Vec<&str> = counts
            .iter()
            .map(|entry| entry["name"].as_str().unwrap_or_default())
            .collect();
        assert_eq!(
            reported, *LICENSE_FINDINGS,
            "case {case:?}: expected a count at each LicenseFinding {LICENSE_FINDINGS:?}, got \
             {reported:?}"
        );

        let expected = licenses_by_finding(&router, case).await;
        let total: f64 = expected.values().sum();
        assert_eq!(
            total > 0.0,
            case == "the analysis is due",
            "case {case:?}: this fixture must analyse licenses exactly once the analysis is \
             due for these rows to prove anything, got {expected:?}"
        );
        for entry in &counts {
            let finding = entry["name"].as_str().unwrap_or_default().to_string();
            let counted = entry["value"].as_f64().unwrap_or_else(|| {
                panic!("case {case:?}: a finding count is a number, got {entry}")
            });
            let want = expected.get(&finding).copied().unwrap_or_default();
            assert_eq!(
                counted, want,
                "case {case:?}/{finding:?}: expected the {want} licenses the per-license \
                 reader reports at that finding, got {counted}"
            );
            // A reason code, a saving and a performance risk describe a RECOMMENDED
            // CONFIGURATION, and a license's analysis reaches a classification only
            // (`LicenseRecommendation` declares no performance risk and no saving of its
            // own), so a license summary is its counts alone.
            assert!(
                entry["reasonCodeSummaries"].is_null(),
                "case {case:?}/{finding:?}: a group the service only classifies states no \
                 reason for a finding, got {entry}"
            );
        }
        for block in [
            "savingsOpportunity",
            "idleSavingsOpportunity",
            "aggregatedSavingsOpportunity",
            "currentPerformanceRiskRatings",
            "idleSummaries",
        ] {
            assert!(
                row[block].is_null(),
                "case {case:?}: a group the service only classifies reports no {block}, got \
                 {row}"
            );
        }
    }

    // At least one of the account's licenses is classified `InsufficientMetrics`, so the
    // count at that classification is backed by stored licenses rather than fixed at zero.
    let insufficient = licenses_by_finding(&router, "InsufficientMetrics")
        .await
        .get("InsufficientMetrics")
        .copied()
        .unwrap_or_default();
    assert!(
        insufficient > 0.0,
        "this fixture must hold a license the analysis could not read for the count at \
         InsufficientMetrics to be observable, got {insufficient}"
    );
}
