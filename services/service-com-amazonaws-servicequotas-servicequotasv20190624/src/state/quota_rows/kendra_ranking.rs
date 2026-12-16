// SPDX-License-Identifier: CC0-1.0

//! Amazon Kendra Intelligent Ranking's published default-quota catalog.

use super::*;

/// Amazon Kendra Intelligent Ranking's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `kendra-ranking` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code kendra-ranking`
/// reports), and the recorded default-quota listing of that code for which `QuotaCode`
/// publishes which quota, the name AWS words it with, its limit, its `Unit` (`None` for every
/// row of this catalog) and its adjustability.
///
/// The rows this catalog publishes are the ones that evidence binds to a code: the tokens one
/// document's BODY (`L-C0B580BB`) and TITLE (`L-B329A296`) may carry, the documents one GROUP
/// of a `Rescore` request may carry (`L-287E18CF`) — the three hard limits of the request
/// shape, which AWS publishes as not adjustable — and the RESCORE CAPACITY UNITS the account
/// may provision (`L-B6E8F579`), the one row of this catalog AWS publishes as adjustable. The
/// rest of this service's published catalog names a code whose own quota that evidence leaves
/// withheld, and a code identifies ONE quota, so those codes are left to the
/// default-quota-set gap rather than bound to a quota this catalog would be guessing at.
pub(in crate::state) fn kendra_ranking_quotas() -> Vec<QuotaRow> {
    // Every row of this catalog carries a published sentence the evidence behind this catalog
    // leaves withheld, so each is described in the wording of its CLASS — the most of a thing
    // one request, one document or one account may carry — built once here with the counted
    // phrase of the row: a choice of this catalog rather than a published fact, replaced the
    // moment the row's own sentence can be sourced.
    let described = |code: &str, name: &str, counted: &str, limit: f64| {
        quota(name, limit)
            .code(code)
            .describe(&format!("{}.", maximum_number_phrase(counted)))
    };
    vec![
        described(
            "L-C0B580BB",
            "Maximum tokens per document body",
            "tokens in the body of a document in a Rescore request",
            200.0,
        )
        .fixed(),
        described(
            "L-B329A296",
            "Maximum tokens per document title",
            "tokens in the title of a document in a Rescore request",
            100.0,
        )
        .fixed(),
        described(
            "L-287E18CF",
            "Maximum documents per group per Rescore request",
            "documents in one group of a Rescore request",
            3.0,
        )
        .fixed(),
        described(
            "L-B6E8F579",
            "Rescore capacity units per account",
            "rescore capacity units that can be provisioned in an account in the current Region",
            50.0,
        ),
    ]
}
