// SPDX-License-Identifier: CC0-1.0

//! The SHAPE of one account's recommendation roll-up: which members each group's summary
//! carries, and that the whole roll-up is one answer.
//!
//! Every call goes through the shared wire harness (`tests/all/harness.rs`), i.e. the same
//! `MultiServiceRouter::dispatch` the emulator's front door uses, so what these tests prove
//! is what a client sees — never what the state struct holds.
//!
//! Two rules are under test.
//!
//! * A summary carries exactly the members describing the analysis the service makes OF ITS
//!   GROUP. A group whose only analysis is the idle one — the service reads whether anything
//!   is using one of its resources and never how the configuration it runs is sized — is
//!   therefore summarised by its idle finding counts alone: `idleSummaries` plus the two
//!   members naming what the summary is about, and none of the members describing an analysis
//!   of a running configuration (the finding counts, the three savings opportunities, the
//!   performance risk ratings, the inferred-workload savings). The rule generalises over the
//!   group, so the assertion is made over every modelled `RecommendationSourceType`, and over
//!   both states the account's analysis can be in, because the analysis decides the COUNTS and
//!   never which members a row carries.
//! * The resource types are the GROUPS of ONE ACCOUNT's answer, not a sequence a page size
//!   walks: a page is built out of whole account roll-ups, and this service summarises one
//!   account per request, so whatever `maxResults` asks for, the answer carries every group of
//!   that account and hands out no `nextToken`. The rule generalises over the size asked for,
//!   so the rows are the forms `maxResults` can take across its modelled range (`@range min 0
//!   max 1000`), and over how the request names its selection: the account (the three
//!   spellings of `accountIds`) and the regional endpoint it is signed for.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizer_computeoptimizerservice::ops::types::{
    IDLE_FINDING_VALUES, RECOMMENDATION_SOURCE_TYPE_VALUES,
};
use service_com_amazonaws_computeoptimizer_computeoptimizerservice::state::summarised_by_idle_findings_only;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, call_in_region, emulator_with_engine, make_analysis_due, opt_in, ACCOUNT, REGION,
};

/// Every member a `RecommendationSummary` can carry, by its wire name.
///
/// Source: this service's Smithy model —
/// `smithy_query(query="shape",shape="RecommendationSummary")`.
const SUMMARY_MEMBERS: &[&str] = &[
    "summaries",
    "idleSummaries",
    "recommendationResourceType",
    "accountId",
    "savingsOpportunity",
    "idleSavingsOpportunity",
    "aggregatedSavingsOpportunity",
    "currentPerformanceRiskRatings",
    "inferredWorkloadSavings",
];

/// The members a summary of a group whose only analysis is the idle one carries: the idle
/// finding counts, and the two members naming whose roll-up this row is and which group of it.
const IDLE_ONLY_MEMBERS: &[&str] = &["accountId", "recommendationResourceType", "idleSummaries"];

/// One answer of the reader, as a response body.
async fn summaries(router: &MultiServiceRouter, case: &str, request: Value) -> Value {
    let (status, body) = call(router, "GetRecommendationSummaries", request.clone()).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the summaries for {request} must be served, got {status}: {body}"
    );
    body
}

/// The summaries of one answer, as a list.
fn rows(case: &str, body: &Value) -> Vec<Value> {
    body["recommendationSummaries"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case:?}: recommendationSummaries must be a list, got {body}")
        })
        .clone()
}

/// The members one summary actually carries, by name.
fn members_of(case: &str, summary: &Value) -> BTreeSet<String> {
    let object = summary
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: a summary is an object, got {summary}"));
    for name in object.keys() {
        assert!(
            SUMMARY_MEMBERS.contains(&name.as_str()),
            "case {case:?}: {name:?} is not a member of RecommendationSummary, got {summary}"
        );
    }
    object.keys().cloned().collect()
}

/// A group whose only analysis is the idle one is summarised by its idle finding counts alone,
/// whatever the account holds of it — the counts move with the analysis, the member set does
/// not.
#[tokio::test]
async fn a_group_only_ever_found_idle_is_summarised_by_its_idle_counts_alone() {
    // Rows: the two states the account's analysis can be in. The due instant is derived from
    // the stored enrollment record, so it is moved rather than waited for.
    for analysis_is_due in [false, true] {
        let case = if analysis_is_due {
            "the analysis is due"
        } else {
            "nothing analysed yet"
        };
        let (router, engine) = emulator_with_engine();
        opt_in(&router).await;
        if analysis_is_due {
            make_analysis_due(&engine);
        }

        let body = summaries(&router, case, json!({})).await;
        let summarised = rows(case, &body);
        let reported: BTreeSet<&str> = summarised
            .iter()
            .map(|summary| {
                summary["recommendationResourceType"]
                    .as_str()
                    .unwrap_or_default()
            })
            .collect();
        assert_eq!(
            reported,
            RECOMMENDATION_SOURCE_TYPE_VALUES
                .iter()
                .copied()
                .collect::<BTreeSet<&str>>(),
            "case {case:?}: expected a summary per modelled RecommendationSourceType, got \
             {reported:?}"
        );

        let mut idle_only_rows = 0;
        for summary in &summarised {
            let resource_type = summary["recommendationResourceType"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            let row = format!("{case}/{resource_type}");
            let members = members_of(&row, summary);
            if !summarised_by_idle_findings_only(&resource_type) {
                assert!(
                    members.contains("summaries"),
                    "case {row:?}: a group the service classifies or rightsizes counts its \
                     findings, got {summary}"
                );
                continue;
            }
            idle_only_rows += 1;
            let expected: BTreeSet<String> = IDLE_ONLY_MEMBERS
                .iter()
                .map(|member| (*member).to_string())
                .collect();
            assert_eq!(
                members, expected,
                "case {row:?}: expected exactly {IDLE_ONLY_MEMBERS:?}, got {summary}"
            );

            let counts = summary["idleSummaries"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            let findings: Vec<&str> = counts
                .iter()
                .map(|entry| entry["name"].as_str().unwrap_or_default())
                .collect();
            assert_eq!(
                findings,
                IDLE_FINDING_VALUES.to_vec(),
                "case {row:?}: expected a count at each IdleFinding {IDLE_FINDING_VALUES:?}, got \
                 {findings:?}"
            );
            for entry in &counts {
                let count = entry["value"].as_f64().unwrap_or_else(|| {
                    panic!("case {row:?}: an idle count is a number, got {entry}")
                });
                assert!(
                    count >= 0.0 && count.fract() == 0.0,
                    "case {row:?}: an idle count is a whole number of resources, got {entry}"
                );
            }
            assert_eq!(
                summary["accountId"].as_str(),
                Some(ACCOUNT),
                "case {row:?}: a summary reports the account whose resources it covers, got \
                 {summary}"
            );
        }
        assert!(
            idle_only_rows > 0,
            "case {case:?}: the vocabulary must hold a group the service only ever finds idle \
             for this to prove anything, got {summarised:?}"
        );
    }
}

/// One account's roll-up is ONE answer: whatever size the request asks for, every group of the
/// account is reported, in the one order, with no `nextToken` to advance past them.
#[tokio::test]
async fn one_accounts_roll_up_is_one_answer_whatever_size_is_asked_for() {    let (router, engine) = emulator_with_engine();
    opt_in(&router).await;
    make_analysis_due(&engine);

    let whole = rows(
        "no maxResults",
        &summaries(&router, "no maxResults", json!({})).await,
    );
    let groups = RECOMMENDATION_SOURCE_TYPE_VALUES.len();
    assert_eq!(
        whole.len(),
        groups,
        "expected one summary per modelled RecommendationSourceType, got {whole:?}"
    );

    // Rows: the modelled range's lower bound, a size far below the set, one just below it, the
    // set itself, one past it and the range's upper bound — none of which may shorten the one
    // account's answer.
    let set = groups as i64;
    for size in [0, 1, set / 2, set - 1, set, set + 1, 1000] {
        let case = format!("maxResults={size}");
        let body = summaries(&router, &case, json!({ "maxResults": size })).await;
        assert_eq!(
            rows(&case, &body),
            whole,
            "case {case:?}: the size asked for bounds the accounts walked, so one account's \
             answer carries its whole roll-up, in the one order"
        );
        assert!(
            body["nextToken"].is_null(),
            "case {case:?}: the one account summarised is the whole sequence, so no token is \
             handed out, got {body}"
        );
    }
}

/// The SELECTION one answer covers, over the forms a request can name it in: the account whose
/// roll-up it is, and the regional endpoint whose resources that roll-up counts.
///
/// `accountIds` is read defaulted — the member left out, the empty list and the caller's own
/// account name the same selection — so all three answer identically; and Compute Optimizer is
/// regional, so every endpoint answers the same groups of the same account, each counting the
/// resources of its own Region.
#[tokio::test]
async fn one_answer_covers_the_account_and_the_endpoint_the_request_names() {
    let (router, engine) = emulator_with_engine();
    opt_in(&router).await;
    make_analysis_due(&engine);

    // Rows: the three spellings of one selection.
    let own = ACCOUNT.to_string();
    let spellings = [
        ("accountIds left out", json!({})),
        ("accountIds empty", json!({ "accountIds": [] })),
        ("accountIds naming the caller", json!({ "accountIds": [own] })),
    ];
    let mut answers: Vec<Value> = Vec::new();
    for (case, request) in spellings {
        answers.push(summaries(&router, case, request).await);
    }
    for answer in &answers[1..] {
        assert_eq!(
            answer, &answers[0],
            "every spelling of one selection names the same roll-up, so all three answer \
             identically"
        );
    }

    // Rows: regional endpoints. The groups reported are the account's whole vocabulary at each,
    // because a Region decides WHAT a group counts and never which groups are reported.
    for region in [REGION, "eu-west-1", "ap-southeast-2"] {
        let case = format!("endpoint {region}");
        let (status, body) =
            call_in_region(&router, region, "GetRecommendationSummaries", json!({})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the summaries must be served at every endpoint, got {status}: {body}"
        );
        let reported_rows = rows(&case, &body);
        let reported: BTreeSet<&str> = reported_rows
            .iter()
            .map(|summary| {
                summary["recommendationResourceType"]
                    .as_str()
                    .unwrap_or_default()
            })
            .collect();
        assert_eq!(
            reported,
            RECOMMENDATION_SOURCE_TYPE_VALUES
                .iter()
                .copied()
                .collect::<BTreeSet<&str>>(),
            "case {case:?}: expected a summary per modelled RecommendationSourceType, got \
             {reported:?}"
        );
        assert!(
            body["nextToken"].is_null(),
            "case {case:?}: one account's roll-up is one answer at every endpoint, got {body}"
        );
    }
}
