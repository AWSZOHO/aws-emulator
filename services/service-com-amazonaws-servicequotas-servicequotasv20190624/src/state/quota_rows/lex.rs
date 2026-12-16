// SPDX-License-Identifier: CC0-1.0

//! Amazon Lex's published default-quota catalog.

use super::*;

/// Amazon Lex's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `lex` service code (what `aws
/// service-quotas list-aws-default-service-quotas --service-code lex` reports), and the
/// recorded default-quota listing of that code for which `QuotaCode` publishes which quota,
/// the name AWS words it with — which names the API version the quota belongs to, as that
/// listing states it — its limit, its `Unit` (`None` for every row of this catalog) and its
/// adjustability.
///
/// The rows this catalog publishes are the ones that evidence binds to a code: the CUSTOM
/// SLOT TYPE values and synonyms one bot locale may carry (`L-824BBA1D`), the SLOTS one bot
/// locale may carry (`L-9030FC28`), the CHARACTERS one sample utterance may carry
/// (`L-4F321B43`) — the three hard limits of a bot definition, which AWS publishes as not
/// adjustable — and the BOTS the account may hold (`L-36FA8BD2`), the plane this catalog once
/// published under a descriptive stand-in and now publishes under AWS's own code, which AWS
/// publishes as adjustable. The rest of this service's published catalog names no code this
/// catalog can cite for the quota it publishes, so it is left to the default-quota-set gap
/// rather than published under a code this catalog would be guessing at.
pub(in crate::state) fn lex_quotas() -> Vec<QuotaRow> {
    // Every row of this catalog carries a published sentence the evidence behind this catalog
    // leaves withheld, so each is described in the wording of its CLASS — the most of a thing
    // one bot locale, one utterance or the account may carry in the API version the row's own
    // name states — built once here with the counted phrase of the row: a choice of this
    // catalog rather than a published fact, replaced the moment the row's own sentence can be
    // sourced.
    let described = |code: &str, name: &str, counted: &str, limit: f64| {
        quota(name, limit).code(code).describe(&format!(
            "{} in Amazon Lex V2.",
            maximum_number_phrase(counted)
        ))
    };
    vec![
        described(
            "L-824BBA1D",
            "Custom slot type values and synonyms per bot locale (V2)",
            "custom slot type values and synonyms in one bot locale",
            50_000.0,
        )
        .fixed(),
        described(
            "L-9030FC28",
            "Slots per bot locale (V2)",
            "slots in one bot locale",
            2000.0,
        )
        .fixed(),
        described(
            "L-36FA8BD2",
            "Bots per account (V2)",
            "bots in an account in the current Region",
            100.0,
        ),
        described(
            "L-4F321B43",
            "Characters per sample utterance (V2)",
            "characters in one sample utterance",
            500.0,
        )
        .fixed(),
    ]
}
