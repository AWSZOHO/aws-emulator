// SPDX-License-Identifier: CC0-1.0

//! The programming LANGUAGES this service's code generators accept, and the clause a value
//! outside them is refused with.
//!
//! One statement of that value set, because it belongs to the enumerated TYPE
//! (`com.amazonaws.glue#Language`) and not to a member or an operation: both calls that
//! generate code — the one that transforms a graph and the one that plans a mapping — name
//! their language at a member targeting it, so both are judged against one set and refuse a
//! value outside it in one wording.
//!
//! WHY THE SET IS STATED HERE. The live service accepts a value the model snapshot this crate
//! ships does not declare ([`ACCEPTED_LANGUAGES`]), and the two halves of a value set move
//! together: the set a refusal LISTS is the set the member ACCEPTS, so a caller reading
//! `Member must satisfy enum value set: [...]` to pick a usable value is never offered a value
//! the service refuses, nor refused one the list offered. The members carrying a language are
//! therefore taken off the boundary's value-set check (`skip_validation` on them in
//! `src/ops/types/`) and judged by the operation that read them.
//!
//! Only the admitted SET lives here. The ORDER a set is listed in, the clause and the envelope
//! around it stay where every other Glue refusal gets them (`as_glue_clause` and
//! `glue_constraint_refusal` in this module's parent), so one rejected value reads alike
//! whichever layer refused it.

use ::smithy_server_runtime::{Refusal, Violation, ViolationKind};

/// `com.amazonaws.glue#Language` as this checkout's model declares it: the GENERATED,
/// model-derived value set, so a value the model gains reaches this set with the model and
/// nothing of the model is re-typed here.
pub const MODEL_DECLARED_LANGUAGES: &[&str] = crate::ops::types::LANGUAGE_VALUES;

/// Every language the live service accepts at a member targeting that type, in the order it
/// declares them.
///
/// RECORDED: the service's own refusal of a value outside the type lists the query language
/// beside the two the snapshot declares (corpus `simparity-wire-aws-v1`, fixture
/// `glue-create-script-refuses-malformed-dag` step `task#4`), and a value set a refusal lists
/// is the set the member accepts — so the third value is accepted here too. The declaration
/// order is written out because it is what settles two values that share a bucket of the
/// enumerating layer's table (see [`super::worker_types`] for that table); these three sit in
/// buckets of their own.
pub const ACCEPTED_LANGUAGES: &[&str] = &["PYTHON", "SCALA", "SQL"];

/// Every language this service accepts, each value ONCE: the accepted set above, then any
/// value the model declares that it does not hold ([`MODEL_DECLARED_LANGUAGES`], the drift
/// guard).
///
/// The two are a union and not a concatenation, so a value both state is accepted once and,
/// where a refusal enumerates the set, listed once.
#[must_use]
pub fn accepted_languages() -> Vec<&'static str> {
    let mut accepted: Vec<&'static str> =
        Vec::with_capacity(ACCEPTED_LANGUAGES.len() + MODEL_DECLARED_LANGUAGES.len());
    for value in ACCEPTED_LANGUAGES
        .iter()
        .chain(MODEL_DECLARED_LANGUAGES.iter())
        .copied()
    {
        if !accepted.contains(&value) {
            accepted.push(value);
        }
    }
    accepted
}

/// Whether `value` names a language this service generates code in.
///
/// Compared exactly, as a value set is: an enumerated value differs from a value of another
/// case.
#[must_use]
pub fn is_accepted_language(value: &str) -> bool {
    ACCEPTED_LANGUAGES.contains(&value) || MODEL_DECLARED_LANGUAGES.contains(&value)
}

/// The constraint refusal a language outside [`accepted_languages`] earns at `member_path`,
/// or `None` for a request that named none or named one this service generates code in.
///
/// AWS's own validation-error envelope over the one clause that fired, naming the value the
/// caller submitted, the member path it was sent at and the value set it had to come from —
/// built through this module's parent `glue_constraint_refusal`, exactly as the sibling check
/// [`super::worker_types::worker_type_refusal`] is, so a clause this service states itself
/// reads like one the boundary states for a constraint it does check.
///
/// The value is quoted back under the ceiling every clause of this emulator quotes one under
/// (`service_common::validation::quoted_echo`), so no refusal is sized by the request; the
/// CHECK itself is always made against the bytes the caller sent.
#[must_use]
pub fn script_language_refusal(member_path: &str, language: Option<&str>) -> Option<String> {
    let value = language?;
    if is_accepted_language(value) {
        return None;
    }
    super::glue_constraint_refusal(&Refusal::Invalid(vec![Violation {
        path: member_path.to_string(),
        kind: ViolationKind::EnumValue(
            accepted_languages().into_iter().map(str::to_string).collect(),
        ),
        value: Some(::service_common::validation::quoted_echo(value).into_owned()),
        sensitive: false,
    }]))
    .map(|refused| refused.message)
}
