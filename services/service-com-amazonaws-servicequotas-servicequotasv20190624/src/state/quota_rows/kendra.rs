// SPDX-License-Identifier: CC0-1.0

//! Amazon Kendra's published default-quota catalog.

use super::*;

/// Amazon Kendra's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `kendra` service code (what `aws
/// service-quotas list-aws-default-service-quotas --service-code kendra` reports, which is
/// the "Quotas" page of the Amazon Kendra Developer Guide), and the recorded default-quota
/// listing of that code for which `QuotaCode` publishes which quota, the name AWS words it
/// with, its limit, its `Unit`, its adjustability and the sentence published under it.
///
/// The rows this catalog publishes are the ones that evidence binds to a code: the QUERY TEXT
/// length (`L-7107C1BC`), the suggestions one query-suggestions call returns
/// (`L-4E1777B8`), the THESAURUS file size (`L-C0EA1398`, published in `Megabytes` rather
/// than as a count), the SPELL CORRECTION suggestions of a query (`L-740FA277`), the
/// additional response fields a query-suggestions call may carry (`L-31DA7514`), the
/// EXTRACTED TEXT size (`L-962D0B14`, published in `Megabytes` as well) and the USER GROUP
/// list of a call's query attributes (`L-78CBE960`). The rest of this service's published
/// catalog names no code this catalog can cite for the quota it publishes, so it is left to
/// the default-quota-set gap rather than published under a code this catalog would be
/// guessing at — the index plane this catalog once published under a descriptive stand-in
/// among them, which that evidence reports as a surplus entry and binds to no code of its own.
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
        quota("Characters in query text", 1000.0)
            .code("L-7107C1BC")
            .describe("The maximum number of characters in query text."),
        quota("Query suggestions returned in API", 10.0)
            .code("L-4E1777B8")
            .describe(
                "The maximum number of query suggestions returned in a GetQuerySuggestions API \
                 call.",
            ),
        // The thesaurus file: a SIZE rather than a count, so it is published in megabytes and
        // carries the sentence this service publishes a measured FILE SIZE with — `The maximum
        // <what is measured> in MB.`
        quota("Thesaurus file size", 5.0)
            .code("L-C0EA1398")
            .unit("Megabytes")
            .describe("The maximum thesaurus file size in MB."),
        quota("Spell correction query suggestions", 1.0)
            .code("L-740FA277")
            .describe(
                "The maximum number of spell correction suggestions returned for a query.",
            ),
        // The additional response fields of a query-suggestions call, at the limit the
        // recorded listing states for the row. That listing states the FORM its sentence is
        // published in — the plane worded by the FIELDS/ATTRIBUTES of a `GetQuerySuggestions`
        // call, the pairing the model's own
        // `AttributeSuggestionsGetConfig$AdditionalResponseAttributes` documentation uses for
        // the same list — rather than its text letter for letter, so the clause between them is
        // this catalog's reading of that form and it is replaced the moment the text itself can
        // be sourced.
        quota("Query suggestions max additional response attributes in API", 5.0)
            .code("L-31DA7514")
            .describe(
                "The maximum number of additional fields/attributes that you can include in the \
                 response per GetQuerySuggestions API call.",
            ),
        // The EXTRACTED TEXT of a document: a size, like the thesaurus file above, so it is
        // published in megabytes and carries this service's measured-size sentence around what
        // the row's own name measures.
        quota("Extracted text size", 5.0)
            .code("L-962D0B14")
            .unit("Megabytes")
            .describe("The maximum extracted text size in MB."),
        // The USER GROUP list a call's query attributes may carry. The evidence behind this
        // catalog states the quota this code publishes but no figure of its own for it, so the
        // row carries the bound the service's own model states for that list
        // (`UserContext$Groups`, reached through `AttributeSuggestionsGetConfig$UserContext`,
        // whose `@length` max is this figure) rather than a number chosen here, and it is
        // replaced the moment its own figure can be sourced.
        described(
            "L-78CBE960",
            "Query attributes user group list size",
            "user groups in the query attributes of a GetQuerySuggestions API call",
            2048.0,
        ),
    ]
}
