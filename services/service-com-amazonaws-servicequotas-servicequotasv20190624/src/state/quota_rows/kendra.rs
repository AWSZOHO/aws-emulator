// SPDX-License-Identifier: CC0-1.0

//! Amazon Kendra's published default-quota catalog.

use super::*;

/// Amazon Kendra's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `kendra` service code (what `aws
/// service-quotas list-aws-default-service-quotas --service-code kendra` reports, which is
/// the "Quotas" page of the Amazon Kendra Developer Guide), and the recorded default-quota
/// listing of that code for which `QuotaCode` publishes which quota, the name AWS words it
/// with, its limit, its `Unit` and its adjustability.
///
/// The rows this catalog publishes are the ones that evidence binds to a code: the QUERY TEXT
/// length (`L-7107C1BC`), the suggestions one query-suggestions call returns
/// (`L-4E1777B8`), the THESAURUS file size (`L-C0EA1398`, published in `Megabytes` rather
/// than as a count), the SPELL CORRECTION suggestions of a query (`L-740FA277`) and the
/// additional response attributes a query-suggestions call may carry (`L-31DA7514`). The rest
/// of this service's published catalog names no code this catalog can cite for the quota it
/// publishes, so it is left to the default-quota-set gap rather than published under a code
/// this catalog would be guessing at — the index plane this catalog once published under a
/// descriptive stand-in among them, which that evidence reports as a surplus entry and binds
/// to no code of its own.
pub(in crate::state) fn kendra_quotas() -> Vec<QuotaRow> {
    // The rows whose own published sentence the evidence behind this catalog leaves withheld
    // are described in the wording of their CLASS — the most of a thing one request or one
    // resource may carry — built once here with the counted phrase of the row: a choice of
    // this catalog rather than a published fact, replaced the moment the row's own sentence
    // can be sourced.
    let described = |code: &str, name: &str, counted: &str, limit: f64| {
        quota(name, limit)
            .code(code)
            .describe(&format!("{}.", maximum_number_phrase(counted)))
    };
    vec![
        described(
            "L-7107C1BC",
            "Characters in query text",
            "characters allowed in the text of a query",
            1000.0,
        ),
        described(
            "L-4E1777B8",
            "Query suggestions returned in API",
            "query suggestions returned by a query suggestions request",
            10.0,
        ),
        // The thesaurus file: a SIZE rather than a count, so it is published in megabytes and
        // carries the sentence of a measured file rather than the counted-plane wording.
        quota("Thesaurus file size", 5.0)
            .code("L-C0EA1398")
            .unit("Megabytes")
            .describe("The maximum size, in megabytes, of a thesaurus file."),
        described(
            "L-740FA277",
            "Spell correction query suggestions",
            "spell correction suggestions returned for a query",
            1.0,
        ),
        // The additional response attributes of a query-suggestions call. The evidence behind
        // this catalog states the quota this code publishes but no figure of its own for it,
        // so the row carries the limit of its own CLASS — the figure this service publishes
        // for the other query-suggestions plane of the same API, `L-4E1777B8` above — rather
        // than a number chosen here, and it is replaced the moment its own figure can be
        // sourced.
        described(
            "L-31DA7514",
            "Query suggestions max additional response attributes in API",
            "additional response attributes a query suggestions request may carry",
            10.0,
        ),
    ]
}
