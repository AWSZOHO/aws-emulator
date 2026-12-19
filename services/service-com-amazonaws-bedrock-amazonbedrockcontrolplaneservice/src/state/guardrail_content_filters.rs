// SPDX-License-Identifier: CC0-1.0

//! The cross-member rule a guardrail's CONTENT policy is held to: which harmful categories
//! Amazon Bedrock Guardrails evaluates on PROMPTS only, and what a filter for one of them
//! may carry as its response-side strength.
//!
//! `GuardrailContentFilterConfig` declares `type`, `inputStrength` and `outputStrength` all
//! three as required members, and constrains each of them only to its own enum —
//! `GuardrailContentFilterType` is `[SEXUAL, VIOLENCE, HATE, INSULTS, MISCONDUCT,
//! PROMPT_ATTACK]` and `GuardrailFilterStrength` is `[NONE, LOW, MEDIUM, HIGH]`
//! (`smithy_query(query="shape",shape="GuardrailContentFilterConfig,GuardrailContentFilterType,GuardrailFilterStrength")`).
//! No modelled trait relates one member of that structure to another, so the rule below is
//! a service-side PRE-CONDITION the model cannot express, in the class every other one of
//! this service's pre-conditions sits in ([`super::kms_key`]): a well-formed request whose
//! members do not go together.
//!
//! The rule is RECORDED behaviour: a category Guardrails scores on the prompt alone has no
//! response side to apply a strength on, so a filter for it is configurable only with the
//! response-side strength that applies nothing — `NONE` — and a request naming any other
//! strength for it is refused with the modelled `ValidationException` (HTTP 400) rather
//! than stored. The refusal happens before the guardrail is written, so nothing is minted
//! for it and the name the request carried names no guardrail afterwards.
//!
//! Only the content policy's own `filtersConfig` is read: the contextual grounding policy's
//! filters carry a `threshold` rather than a pair of strengths, and no other policy block
//! models a direction-specific strength at all, so none of them can break this rule.

use super::*;

/// `GuardrailFilterStrength` — the strength a content filter carries in a direction it is
/// not applied in.
///
/// The enum's weakest value, and the only one that filters nothing
/// (`smithy_query(query="shape",shape="GuardrailFilterStrength")`), so it is what a filter
/// evaluated on one direction alone carries for the other.
pub const FILTER_STRENGTH_NONE: &str = "NONE";

/// The `GuardrailContentFilterType` values Amazon Bedrock Guardrails evaluates on PROMPTS
/// only, each beside the sentence a request that configures a response-side strength for
/// one is refused with.
///
/// `PROMPT_ATTACK` is the prompt-injection category: the value of
/// `GuardrailContentFilterType` that classifies an attempt to override the model's
/// INSTRUCTIONS, which exist in the prompt. The other five values of the enum — `SEXUAL`,
/// `VIOLENCE`, `HATE`, `INSULTS` and `MISCONDUCT` — name harmful content a model response
/// can carry as readily as a prompt can
/// (`smithy_query(query="doc",shape="GuardrailContentFilterConfig")` describes each of them
/// over "user inputs and FM-generated outputs" alike), so each of those is configurable in
/// both directions and none of them is listed here.
///
/// The sentence is carried BESIDE the category rather than built from it: each is the FIXED
/// text of its own refusal, so a category added to this catalogue brings the wording Amazon
/// Bedrock states for it instead of one invented from the enum value's spelling.
pub const PROMPT_ONLY_CONTENT_FILTERS: &[(&str, &str)] = &[(
    "PROMPT_ATTACK",
    "PROMPT ATTACK content filter strength for response must be NONE.",
)];

/// The refusal a request earns for configuring a response-side strength on a content filter
/// Amazon Bedrock Guardrails evaluates on prompts only, or `None` when every filter the
/// request configured goes together — and when it configured no content policy at all,
/// which is the optional member being absent.
///
/// The first offending entry decides the sentence: one request earns one refusal, and the
/// member order the caller sent is what picks which.
#[must_use]
pub fn invalid_content_filter_strength(
    content_policy: Option<&GuardrailContentPolicyConfig>,
) -> Option<&'static str> {
    content_policy?.filters_config.iter().find_map(|filter| {
        let (_, refusal) = PROMPT_ONLY_CONTENT_FILTERS
            .iter()
            .find(|(category, _)| *category == filter.r#type)?;
        (filter.output_strength != FILTER_STRENGTH_NONE).then_some(*refusal)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One content filter entry.
    fn filter(category: &str, input: &str, output: &str) -> GuardrailContentFilterConfig {
        GuardrailContentFilterConfig {
            r#type: category.to_string(),
            input_strength: input.to_string(),
            output_strength: output.to_string(),
            ..GuardrailContentFilterConfig::default()
        }
    }

    /// A content policy carrying `filters`.
    fn policy(filters: Vec<GuardrailContentFilterConfig>) -> GuardrailContentPolicyConfig {
        GuardrailContentPolicyConfig {
            filters_config: filters,
            tier_config: None,
        }
    }

    /// The rule holds over every value of both enums: a prompt-only category is refused for
    /// each strength that is not `NONE`, and accepted for `NONE`; every other category is
    /// accepted at every strength, in either direction.
    ///
    /// The value lists are the model's
    /// (`smithy_query(query="shape",shape="GuardrailContentFilterType,GuardrailFilterStrength")`),
    /// taken from the catalogue this crate publishes them through.
    #[test]
    fn only_a_prompt_only_category_bounds_its_response_strength() {
        let prompt_only: Vec<&str> = PROMPT_ONLY_CONTENT_FILTERS
            .iter()
            .map(|(category, _)| *category)
            .collect();
        for category in crate::ops::types::GUARDRAIL_CONTENT_FILTER_TYPE_VALUES {
            for strength in crate::ops::types::GUARDRAIL_FILTER_STRENGTH_VALUES {
                let case = format!("{category} at outputStrength {strength}");
                let refusal =
                    invalid_content_filter_strength(Some(&policy(vec![filter(
                        category, "HIGH", strength,
                    )])));
                let refused = prompt_only.contains(category) && *strength != FILTER_STRENGTH_NONE;
                assert_eq!(
                    refusal.is_some(),
                    refused,
                    "case {case:?}: expected refused={refused}, got {refusal:?}"
                );

                // The INPUT side bounds nothing: no category of this enum is evaluated on
                // model responses alone, so every input strength is configurable.
                let input_side =
                    invalid_content_filter_strength(Some(&policy(vec![filter(
                        category, strength, "NONE",
                    )])));
                assert!(
                    input_side.is_none(),
                    "case {case:?}: an inputStrength bounds nothing, got {input_side:?}"
                );
            }
        }
    }

    /// A request with no content policy, and one whose policy carries no filters, breaks no
    /// rule: there is nothing to refuse.
    #[test]
    fn an_unconfigured_content_policy_is_no_violation() {
        for (case, configured) in [
            ("no contentPolicyConfig", None),
            ("an empty filtersConfig", Some(policy(Vec::new()))),
        ] {
            let refusal = invalid_content_filter_strength(configured.as_ref());
            assert!(
                refusal.is_none(),
                "case {case:?}: expected no refusal, got {refusal:?}"
            );
        }
    }

    /// The offending entry is found wherever it sits in the list, and the sentence is the
    /// one the catalogue carries for its category.
    #[test]
    fn the_offending_entry_is_found_at_any_position() {
        let benign = filter("HATE", "LOW", "LOW");
        let offending = filter("PROMPT_ATTACK", "HIGH", "MEDIUM");
        let cases = [
            ("first of two", vec![offending.clone(), benign.clone()]),
            ("last of two", vec![benign.clone(), offending.clone()]),
            (
                "between two",
                vec![benign.clone(), offending.clone(), benign.clone()],
            ),
        ];
        for (case, filters) in cases {
            let refusal = invalid_content_filter_strength(Some(&policy(filters)));
            assert_eq!(
                refusal,
                Some(PROMPT_ONLY_CONTENT_FILTERS[0].1),
                "case {case:?}: expected the catalogued sentence, got {refusal:?}"
            );
        }
    }
}
