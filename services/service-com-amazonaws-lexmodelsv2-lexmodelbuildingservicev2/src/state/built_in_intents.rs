// SPDX-License-Identifier: CC0-1.0

//! The BUILT-IN intents Amazon Lex V2 publishes, which are the only intents an authored
//! intent may be based on.
//!
//! `parentIntentSignature` is "a unique identifier for the built-in intent to base this
//! intent on" (`smithy_query(query="doc",shape="CreateIntentRequest",member="parentIntentSignature")`),
//! so the value has to name an intent Amazon Lex itself publishes: the signatures below are
//! that catalogue, as the Amazon Lex V2 documentation of its built-in intents lists them,
//! and they belong to Amazon Lex rather than to any bot, which is why they are stated here
//! instead of being read out of a record this control plane holds. A signature outside the
//! catalogue names no intent to base anything on, so there is nothing to create.

/// Every `parentIntentSignature` Amazon Lex V2 publishes a built-in intent under, in the
/// `AMAZON.<name>Intent` form every one of them carries.
///
/// Source: the Amazon Lex V2 documentation of its built-in intents — the same catalogue
/// `ListBuiltInIntents` reads back. The entries are sorted by signature, which is the order
/// that listing's own `IntentSignature` sort attribute names.
pub const BUILT_IN_INTENT_SIGNATURES: &[&str] = &[
    "AMAZON.CancelIntent",
    "AMAZON.FallbackIntent",
    "AMAZON.HelpIntent",
    "AMAZON.KendraSearchIntent",
    "AMAZON.NextIntent",
    "AMAZON.NoIntent",
    "AMAZON.PauseIntent",
    "AMAZON.PreviousIntent",
    "AMAZON.QInConnectIntent",
    "AMAZON.QnAIntent",
    "AMAZON.RepeatIntent",
    "AMAZON.ResumeIntent",
    "AMAZON.StartOverIntent",
    "AMAZON.StopIntent",
    "AMAZON.YesIntent",
];

/// Does `signature` name a built-in intent this service publishes
/// ([`BUILT_IN_INTENT_SIGNATURES`])?
///
/// The comparison is exact: the signatures are published values, not a shape a caller's
/// value is matched against, so a near miss — another case, another suffix, a name Amazon
/// Lex publishes no intent under — names no built-in intent.
#[must_use]
pub fn is_built_in_intent_signature(signature: &str) -> bool {
    BUILT_IN_INTENT_SIGNATURES.contains(&signature)
}

/// What this service states when an intent is to be based on a signature naming no built-in
/// intent of [`BUILT_IN_INTENT_SIGNATURES`].
///
/// The modelled `ValidationException` ("One of the input parameters in your request isn't
/// valid", HTTP 400) is what carries it. The only variable part is the signature the
/// request sent, taken verbatim from it; the rest is fixed text.
#[must_use]
pub fn unknown_parent_intent_signature_message(signature: &str) -> String {
    format!(
        "The {signature} in parent intent signature is invalid. Unknown parent intent \
         signature."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a `parentIntentSignature` resolves only when it names a built-in intent this
    /// service publishes, and the refusal for one that does not names the signature the
    /// request sent and nothing else of it.
    #[test]
    fn only_a_published_built_in_intent_signature_resolves() {
        // (case, the signature, whether Amazon Lex publishes a built-in intent under it)
        let rows: [(&str, &str, bool); 8] = [
            // Entries of the catalogue the issue's traces do not cite.
            ("the pause intent", "AMAZON.PauseIntent", true),
            ("the Q in Connect intent", "AMAZON.QInConnectIntent", true),
            ("the fallback intent", "AMAZON.FallbackIntent", true),
            ("a name no built-in intent carries", "AMAZON.HelperIntent", false),
            ("the AMAZON namespace alone", "AMAZON.", false),
            // A built-in SLOT TYPE signature is not an intent signature.
            ("a built-in slot type", "AMAZON.Number", false),
            ("a custom name", "OrderFlowers", false),
            ("another case of a published signature", "amazon.helpintent", false),
        ];

        for (case, signature, published) in rows {
            assert_eq!(
                is_built_in_intent_signature(signature),
                published,
                "case {case:?}: expected published={published}, got {:?}",
                is_built_in_intent_signature(signature)
            );
        }

        let message = unknown_parent_intent_signature_message("AMAZON.HelperIntent");
        assert_eq!(
            message,
            "The AMAZON.HelperIntent in parent intent signature is invalid. Unknown parent \
             intent signature.",
            "the refusal interpolates the signature the request sent, got {message:?}"
        );
    }

    /// RULE: every published signature is in the `AMAZON.<name>Intent` form Amazon Lex
    /// publishes its built-in intents under, and the catalogue lists each of them once.
    #[test]
    fn the_catalogue_holds_each_published_signature_once() {
        let mut seen: Vec<&str> = Vec::new();
        for signature in BUILT_IN_INTENT_SIGNATURES {
            assert!(
                signature.starts_with("AMAZON.") && signature.ends_with("Intent"),
                "case {signature:?}: expected the published AMAZON.<name>Intent form, got \
                 {signature:?}"
            );
            assert!(
                !seen.contains(signature),
                "case {signature:?}: expected one entry per signature, got a second"
            );
            seen.push(signature);
        }
    }
}
