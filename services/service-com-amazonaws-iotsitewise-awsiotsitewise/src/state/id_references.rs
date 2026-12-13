// SPDX-License-Identifier: CC0-1.0

//! The REFERENCE FORM an identifying member has to be written in, and the
//! request-validation refusal a value outside it is answered with.
//!
//! An identifier this service takes from a caller to NAME an existing resource
//! targets one of two shapes, and both spell their form with a `@pattern`:
//!
//! * `CustomID` — an asset, an asset model, a hierarchy, a property: `@length
//!   13..139` plus a `@pattern` admitting exactly two spellings, a non-nil
//!   lowercase-hexadecimal UUID or `externalId:` followed by an external id
//!   (`smithy_query(query="shape", shape="CustomID")`);
//! * `ID` — a dataset, a job, a computation model: `@length 36..36` plus the
//!   first of those two spellings alone
//!   (`smithy_query(query="shape", shape="ID")`).
//!
//! The value's SYNTAX is therefore decided by the request validator, ahead of
//! every lookup: a value that is not a reference at all names no resource in any
//! account, so the answer is "this request is malformed" rather than "that
//! resource is missing".
//!
//! The framework's constraint walk cannot state that half of the rule. Its
//! `@pattern` check compiles the expression with the `regex` crate, whose syntax
//! has no negative lookahead — the one both shapes open with, to exclude the nil
//! UUID — and an expression it cannot compile is treated as matching. The BOUNDARY
//! applies it anyway, over the members the input shape declares directly
//! (`crate::service::unapplied_patterns`), so a request it refuses for another
//! reason states this requirement beside that one; what the boundary cannot reach
//! is a request carrying NO other fault, since a clause is applied to the value a
//! violation already captured, and a member nested inside a structure or a
//! collection element, whose constraints codegen does not put on the input shape's
//! schema. So the operations that resolve such a label ask [`custom_id_clause`] or
//! [`modelled_id_clause`] for themselves.
//!
//! The refusal is the framework's own request-validation report, assembled
//! through `service_common::validation_message` so this service's clauses and
//! envelope are the ones every other member's refusal carries: the clause names
//! the member and the expression it had to satisfy, and states no value (the
//! dialect IoT SiteWise refuses in, `crate::service::validation`).
//!
//! The STRUCTURAL fix is at the boundary rather than here: the walk fails OPEN
//! for every member whose `@pattern` it cannot compile, and
//! `crate::service::unapplied_patterns` applies the model's own expression there
//! instead, for every member of an input shape at once. What is left here is the
//! reference form of a member the boundary cannot see and of a request carrying no
//! other fault, which the operations below ask for themselves.

use ::aws_smithy_schema_server::{Violation, ViolationKind};
use ::service_common::validation_message::{envelope_over, valueless_clause};

use super::EXTERNAL_ID_PREFIX;

/// The `@pattern` the model declares on `CustomID`, verbatim
/// (`smithy_query(query="shape", shape="CustomID")`).
///
/// Transcribed rather than read off the schema at runtime because the boundary
/// walk cannot apply it (see the module docs), and the CHECK below reads the two
/// branches it spells; this constant is what a refusal QUOTES.
pub const CUSTOM_ID_PATTERN: &str = r"^(?!00000000-0000-0000-0000-000000000000)[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$|^externalId:[a-zA-Z0-9_][a-zA-Z_\-0-9.:]*[a-zA-Z0-9_]+$";

/// The `@pattern` the model declares on `ID`, verbatim
/// (`smithy_query(query="shape", shape="ID")`) — the first branch of the
/// [`CUSTOM_ID_PATTERN`] above on its own: a lowercase-hexadecimal UUID that is
/// not the nil one, with no `externalId:` form admitted.
///
/// Transcribed for the same reason that one is: the boundary walk compiles a
/// `@pattern` with an engine that has no look-around, so the requirement this
/// expression opens with never reaches a request, and this constant is what a
/// refusal QUOTES.
pub const ID_PATTERN: &str = r"^(?!00000000-0000-0000-0000-000000000000)[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$";

/// The group lengths of the modelled `ID` form, as the model fixes it:
/// `@length 36..36` and five groups of lowercase hexadecimal digits separated by
/// hyphens (`smithy_query(query="shape", shape="ID")`).
const ID_GROUP_LENGTHS: [usize; 5] = [8, 4, 4, 4, 12];

/// The one UUID the `ID` and `CustomID` patterns exclude with their leading
/// negative lookahead, so it is no resource's id and no id spelling either.
const NIL_ID: &str = "00000000-0000-0000-0000-000000000000";

/// Whether `label` is written in the modelled `ID` form: five lowercase
/// hexadecimal groups of [`ID_GROUP_LENGTHS`], and not the [`NIL_ID`] the
/// pattern's lookahead excludes.
#[must_use]
pub fn names_modelled_id(label: &str) -> bool {
    if label == NIL_ID {
        return false;
    }
    let mut groups = label.split('-');
    let shaped = ID_GROUP_LENGTHS.iter().all(|length| {
        groups.next().is_some_and(|group| {
            group.len() == *length
                && group
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        })
    });
    shaped && groups.next().is_none()
}

/// Whether `label` is written in one of the two forms the `CustomID`
/// `@pattern` admits: the `ID` form ([`names_modelled_id`]), or
/// [`EXTERNAL_ID_PREFIX`] followed by an external id the pattern's second branch
/// admits.
///
/// The LENGTH half of the member's constraints (13..139) is not asked here: the
/// boundary walk enforces it, so a label that reaches a handler already satisfies
/// it.
#[must_use]
pub fn names_custom_id(label: &str) -> bool {
    match label.strip_prefix(EXTERNAL_ID_PREFIX) {
        Some(external_id) => names_external_id(external_id),
        None => names_modelled_id(label),
    }
}

/// Whether `external_id` is what the pattern's `externalId:` branch admits:
/// `[a-zA-Z0-9_]` first, `[a-zA-Z0-9_]` last, and `[a-zA-Z_\-0-9.:]` throughout
/// — so at least two characters, neither end a separator.
fn names_external_id(external_id: &str) -> bool {
    let mut characters = external_id.chars();
    let Some(first) = characters.next() else {
        return false;
    };
    let Some(last) = characters.next_back() else {
        return false;
    };
    word_character(first)
        && word_character(last)
        && external_id.chars().all(interior_character)
}

/// `[a-zA-Z0-9_]`: what the external-id branch admits at either end.
fn word_character(character: char) -> bool {
    character.is_ascii_alphanumeric() || character == '_'
}

/// `[a-zA-Z_\-0-9.:]`: what it admits anywhere.
fn interior_character(character: char) -> bool {
    word_character(character) || matches!(character, '-' | '.' | ':')
}

/// The request-validation CLAUSE a `CustomID` member outside its reference form
/// is refused with, or `None` for a label in one of the two admitted forms.
///
/// `member_path` is the member as the framework's own walk spells it, so a clause
/// this states and one the boundary states name a member the same way:
/// `assetModelId` for a top-level member, and
/// `assetModelHierarchies.1.member.childAssetModelId` for a member of a list's
/// element ([`element_member_path`]).
///
/// ONE wording for every operation that resolves such a label; the whole report
/// it goes into is [`custom_id_report`]'s.
#[must_use]
pub fn custom_id_clause(member_path: &str, label: &str) -> Option<String> {
    if names_custom_id(label) {
        return None;
    }
    expression_clause(member_path, label, CUSTOM_ID_PATTERN)
}

/// The request-validation CLAUSE a member targeting the modelled `ID` shape is
/// refused with when its value is outside that shape's expression
/// ([`names_modelled_id`]), or `None` for a value inside it.
///
/// The same rule as [`custom_id_clause`] on the narrower shape: `ID`'s expression
/// opens with the negative lookahead that excludes the nil UUID, so the boundary
/// walk fails OPEN for it and the value's SYNTAX is decided by whoever reads the
/// member — ahead of every lookup, because a value the shape admits no spelling of
/// names no resource in any account.
///
/// `member_path` is the member as the framework's own walk spells it, so a clause
/// this states and one the boundary states name a member the same way; the whole
/// report it goes into is [`modelled_id_report`]'s.
#[must_use]
pub fn modelled_id_clause(member_path: &str, id: &str) -> Option<String> {
    if names_modelled_id(id) {
        return None;
    }
    expression_clause(member_path, id, ID_PATTERN)
}

/// The clause the member at `member_path` is refused with for holding `value`,
/// which is outside the expression `declared` its shape publishes.
///
/// One builder for both shapes above, so a reference's syntax and an id's are
/// stated in one dialect.
fn expression_clause(member_path: &str, value: &str, declared: &str) -> Option<String> {
    let violation = Violation {
        path: member_path.to_string(),
        // A `@pattern` is a FIND rather than a whole-value match, and the
        // expression a refusal quotes is the one this service PUBLISHES for the
        // member's shape — `crate::service::validation::published_expression`, the
        // one home for that rendering, so a clause this states and one the boundary
        // states quote the same expression.
        kind: ViolationKind::Pattern(crate::service::validation::published_expression(declared)),
        // The clause states no value; the echo is what `valueless_clause` strips.
        value: Some(value.to_string()),
        sensitive: false,
    };
    valueless_clause(&violation)
}

/// The request-validation report EVERY `CustomID` member of one request that is
/// outside its reference form is refused with, or `None` when all of them are
/// references.
///
/// Over the members TOGETHER, not one at a time, because that is what the
/// framework's own walk does: it collects the violations of the whole request and
/// states them in one report (`N validation errors detected: …`,
/// `service_common::validation_message::envelope_over`), so which member a
/// request broke first cannot change the answer. A caller that resolves these
/// references then asks this ONCE, before it resolves any of them, so a request
/// carrying both a malformed reference and a well-formed one that names nothing
/// is answered the same way whichever order they arrive in.
///
/// Each member is given as `(the member path, the label the request carried)`,
/// and the clauses are stated in the order the members are given — the order the
/// walk itself reports them in, which for a list is its element order. The path
/// of a member of a list ELEMENT is spelled by
/// `service_common::validation::element_member_path`, the shared home of that
/// plumbing, which each caller asks directly.
#[must_use]
pub fn custom_id_report<'m, M>(members: M) -> Option<String>
where
    M: IntoIterator<Item = (String, &'m str)>,
{
    let clauses: Vec<String> = members
        .into_iter()
        .filter_map(|(member_path, label)| custom_id_clause(&member_path, label))
        .collect();
    if clauses.is_empty() {
        return None;
    }
    envelope_over(&clauses)
}

/// The request-validation report EVERY member targeting the modelled `ID` shape of
/// one request that is outside that shape's expression is refused with, or `None`
/// when all of them are inside it.
///
/// Over the members TOGETHER and in the order they are given, for the reason
/// [`custom_id_report`] is: the framework's own walk collects the violations of the
/// whole request and states them in one report, so which member a request broke
/// first cannot change the answer. Each member is given as `(the member path, the
/// value the request carried)`.
#[must_use]
pub fn modelled_id_report<'m, M>(members: M) -> Option<String>
where
    M: IntoIterator<Item = (String, &'m str)>,
{
    let clauses: Vec<String> = members
        .into_iter()
        .filter_map(|(member_path, id)| modelled_id_clause(&member_path, id))
        .collect();
    if clauses.is_empty() {
        return None;
    }
    envelope_over(&clauses)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::DATASET_ID_MEMBER;

    /// RULE: a member targeting the modelled `ID` shape is held to that shape's
    /// expression, and a value outside it is stated in this service's own report —
    /// the member and the expression the shape publishes, with no value.
    ///
    /// The rows walk the spellings the expression decides between
    /// (`smithy_query(query="shape", shape="ID")`): a non-nil UUID, the nil UUID its
    /// lookahead excludes, an upper-case UUID, a 36-character run that is no UUID at
    /// all, and the `externalId:` form the WIDER `CustomID` admits but this shape
    /// does not.
    #[test]
    fn a_modelled_id_outside_its_expression_is_reported_at_its_member() {
        let refused = format!(
            "1 validation error detected: Value at 'datasetId' failed to satisfy constraint: \
             Member must satisfy regular expression pattern: {ID_PATTERN}"
        );
        let rows: [(&str, &str, Option<&str>); 6] = [
            ("a non-nil UUID", "5c2e1f30-8b4d-4f6e-a071-82b142f038a9", None),
            ("another non-nil UUID", "ffffffff-ffff-ffff-ffff-ffffffffffff", None),
            (
                "the nil UUID the lookahead excludes",
                "00000000-0000-0000-0000-000000000000",
                Some(&refused),
            ),
            (
                "an upper-case UUID, outside the alphabet the expression admits",
                "5C2E1F30-8B4D-4F6E-A071-82B142F038A9",
                Some(&refused),
            ),
            (
                "a 36-character run that is no UUID",
                "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                Some(&refused),
            ),
            (
                "the externalId: form the wider reference shape admits",
                "externalId:kiln_floor",
                Some(&refused),
            ),
        ];
        for (case, sent, expected) in rows {
            let actual = modelled_id_report([(DATASET_ID_MEMBER.to_string(), sent)]);
            assert_eq!(
                actual.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the report is over the members TOGETHER — one clause each, counted by
    /// the envelope — so which member a request broke first cannot change it.
    #[test]
    fn every_broken_member_of_one_request_is_reported_together() {
        let nil = "00000000-0000-0000-0000-000000000000";
        let held = "5c2e1f30-8b4d-4f6e-a071-82b142f038a9";
        let stated = modelled_id_report([
            (DATASET_ID_MEMBER.to_string(), nil),
            ("sourceDatasetId".to_string(), held),
            ("jobId".to_string(), "kiln-floor"),
        ]);
        let expected = format!(
            "2 validation errors detected: Value at 'datasetId' failed to satisfy constraint: \
             Member must satisfy regular expression pattern: {ID_PATTERN}; Value at 'jobId' \
             failed to satisfy constraint: Member must satisfy regular expression pattern: \
             {ID_PATTERN}"
        );
        assert_eq!(
            stated.as_deref(),
            Some(expected.as_str()),
            "expected {expected:?}, got {stated:?}"
        );
    }
}

