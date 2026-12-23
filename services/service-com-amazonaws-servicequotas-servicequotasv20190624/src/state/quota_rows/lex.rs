// SPDX-License-Identifier: CC0-1.0

//! Amazon Lex's published default-quota catalog.

use super::*;

/// The sentence this service publishes for a plane counted on ONE PART of a bot definition,
/// with what the plane counts and the part it is counted on named in it.
///
/// SOURCE: the recorded default-quota listing of this service code, which words the custom
/// slot type values and the sample-utterance characters of a bot definition as exactly this
/// sentence around that plane's own counted phrase and its own scope — a plane of the account
/// in the current Region, counted per part of the bot. The sentence published under the
/// SLOT, SAMPLE-UTTERANCE and VERSION codes is not among the data available here, so those
/// rows carry this class form around the plane and the scope their own names state — marked
/// at each of them — and are replaced the moment their own sentence can be sourced (see the
/// module header).
fn per_bot_part_description(counted: &str, scope: &str) -> String {
    format!(
        "The maximum number of {counted} that you can have per {scope} in this account in the \
         current Region."
    )
}

/// Amazon Lex's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `lex` service code (what `aws
/// service-quotas list-aws-default-service-quotas --service-code lex` reports), and the
/// recorded default-quota listing of that code for which `QuotaCode` publishes which quota,
/// the name AWS words it with — which names the API version the quota belongs to, as that
/// listing states it — its limit, its `Unit` (`None` for every row of this catalog), its
/// adjustability and the sentence published under it.
///
/// The rows this catalog publishes are the ones that evidence binds to a code: the CUSTOM
/// SLOT TYPE values and synonyms one bot locale may carry (`L-824BBA1D`), the SLOTS one bot
/// locale may carry (`L-9030FC28`), the CHARACTERS one sample utterance may carry
/// (`L-4F321B43`), the SAMPLE UTTERANCES one intent may carry (`L-ED50DA7C`) and the VERSIONS
/// one bot may have (`L-BCD96794`) — the hard limits of a bot definition, which AWS publishes
/// as not adjustable — and the BOTS the account may hold (`L-36FA8BD2`), which AWS publishes
/// as adjustable and words by what the account may CREATE. The rest of this service's
/// published catalog names no code this catalog can cite for the quota it publishes, so it is
/// left to the default-quota-set gap rather than published under a code this catalog would be
/// guessing at.
pub(in crate::state) fn lex_quotas() -> Vec<QuotaRow> {
    vec![
        quota(
            "Custom slot type values and synonyms per bot locale (V2)",
            50_000.0,
        )
        .code("L-824BBA1D")
        .fixed()
        .describe(&per_bot_part_description(
            "custom slot type values and synonyms",
            "locale per bot",
        )),
        quota("Slots per bot locale (V2)", 2000.0)
            .code("L-9030FC28")
            .fixed()
            .describe(&per_bot_part_description("slots", "locale per bot")),
        // The BOTS of the account, the one row of this catalog AWS publishes as adjustable:
        // its sentence words the plane by what the account may CREATE rather than by what one
        // part of a bot may hold.
        quota("Bots per account (V2)", 100.0)
            .code("L-36FA8BD2")
            .describe("The maximum number of bots that you can create in this account in the current Region."),
        quota("Characters per sample utterance (V2)", 500.0)
            .code("L-4F321B43")
            .fixed()
            .describe(&per_bot_part_description(
                "characters",
                "intent or slot sample utterance",
            )),
        // The SAMPLE UTTERANCES one intent may carry and the VERSIONS one bot may have, at the
        // limits the recorded listing states for the rows: hard limits of a bot definition,
        // like the three above, so both are published as not adjustable. Their own sentences
        // are not among the data available here, so each carries this service's per-part class
        // sentence around the plane and the scope its own name states.
        quota("Sample utterances per intent (V2)", 1500.0)
            .code("L-ED50DA7C")
            .fixed()
            .describe(&per_bot_part_description("sample utterances", "intent")),
        quota("Versions per bot (V2)", 100.0)
            .code("L-BCD96794")
            .fixed()
            .describe(&per_bot_part_description("versions", "bot")),
    ]
}
