// SPDX-License-Identifier: CC0-1.0

//! The FINDINGS a payload earns against the `Model`'s JSON Schema, in the words a request
//! validator states them in.
//!
//! A validator reports what it found as a LIST of findings, one per rule the payload broke,
//! and each finding names the rule and the values it was decided from — the bound the schema
//! declares, the type it admits, the properties it requires — and nothing about the schema
//! document itself. The sentences are not written here: they are the ones every emulated
//! service that reports a schema finding states
//! ([`::service_common::validation_message`]), so one rule broken in two services is
//! reported with one wording.
//!
//! A rule class that writer states no sentence for is reported with the evaluator's own
//! finding: a sentence invented per keyword here would be wording no validator produced.

/// The findings `failed` reports, as the validator lists them: `[<finding>, <finding>]`.
///
/// The report is a TREE — a rule that failed under a reference or a combinator carries the
/// rule that actually failed beneath it — and what a caller has to change is named by the
/// LEAVES, so the list holds one finding per leaf, in the order the evaluation reports them.
///
/// `instance` is the payload the schema was applied to, which is where a finding that quotes
/// the value it is about reads that value from: the report names the node by its JSON pointer
/// rather than carrying the value itself.
pub(super) fn stated_findings(
    failed: &::boon::ValidationError,
    instance: &::serde_json::Value,
) -> String {
    let mut findings: Vec<String> = Vec::new();
    // Iterative rather than recursive: the depth of the report follows the nesting of a
    // stored schema and the payload under it, so walking it must not grow the stack with it.
    let mut pending: Vec<&::boon::ValidationError> = vec![failed];
    while let Some(error) = pending.pop() {
        if error.causes.is_empty() {
            let at = error.instance_location.to_string();
            findings.push(finding(&error.kind, instance.pointer(&at)));
        } else {
            // Reversed, so the stack yields the causes in the order the report states them.
            pending.extend(error.causes.iter().rev());
        }
    }
    ::service_common::validation_message::bracketed_findings(&findings)
}

/// The ONE finding stated about the rule `kind` reports, with `node` the payload node that
/// rule was applied to where the report's pointer resolves to one.
fn finding(kind: &::boon::ErrorKind, node: Option<&::serde_json::Value>) -> String {
    use ::service_common::validation_message as words;
    match kind {
        // The node's own JSON type beside every type the schema admits.
        ::boon::ErrorKind::Type { got, want } => words::instance_type_mismatch(
            &got.to_string(),
            &want
                .iter()
                .map(|admitted| admitted.to_string())
                .collect::<Vec<String>>(),
        ),
        // The properties the schema requires of the object and the payload left out.
        ::boon::ErrorKind::Required { want } => words::missing_required_properties(want),
        // A number outside a bound the schema declares: the bound as the schema writes it
        // and the value as the payload carried it.
        ::boon::ErrorKind::Maximum { got, want } => {
            words::numeric_above_maximum(&got.to_string(), &want.to_string())
        }
        ::boon::ErrorKind::Minimum { got, want } => {
            words::numeric_below_minimum(&got.to_string(), &want.to_string())
        }
        // A string outside a length the schema declares, which quotes the string itself: the
        // report carries the LENGTH it counted, and the string is read off the payload.
        ::boon::ErrorKind::MaxLength { got, want } => match text(node) {
            Some(value) => words::string_too_long(value, *got, bound(*want)),
            None => kind.to_string(),
        },
        ::boon::ErrorKind::MinLength { got, want } => match text(node) {
            Some(value) => words::string_too_short(value, *got, bound(*want)),
            None => kind.to_string(),
        },
        // The expression the schema declares and the string the payload carried.
        ::boon::ErrorKind::Pattern { got, want } => {
            words::pattern_mismatch(want, got.as_ref())
        }
        // The value the payload carried and every value the schema enumerates.
        ::boon::ErrorKind::Enum { want } => match text(node) {
            Some(value) => words::enum_value_not_found(
                value,
                &want
                    .iter()
                    .map(enumerated_value)
                    .collect::<Vec<String>>(),
            ),
            None => kind.to_string(),
        },
        // An array outside the element count the schema declares, which has no scalar
        // rendering to quote: the two counts and no value.
        ::boon::ErrorKind::MaxItems { got, want } => words::array_too_long(*got, bound(*want)),
        ::boon::ErrorKind::MinItems { got, want } => words::array_too_short(*got, bound(*want)),
        // A rule about the array AS A WHOLE, which names neither the repeated element nor
        // where it repeated.
        ::boon::ErrorKind::UniqueItems { .. } => words::array_contains_duplicates(),
        // An object carrying more properties than the schema admits: the count it carries
        // and that maximum.
        ::boon::ErrorKind::MaxProperties { got, want } => {
            words::too_many_properties(*got, bound(*want))
        }
        other => other.to_string(),
    }
}

/// `node` as a finding quotes a string value, or `None` for a node that is no string (or one
/// the report's pointer resolved to nothing): a finding that quotes a value states the value
/// the payload carried and invents none.
fn text(node: Option<&::serde_json::Value>) -> Option<&str> {
    node?.as_str()
}

/// One enumerated value as a finding lists it: the text of a string value, and the JSON
/// rendering of anything else — the quotes around it are the finding's own
/// ([`::service_common::validation_message::enum_value_not_found`]).
fn enumerated_value(value: &::serde_json::Value) -> String {
    value
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| value.to_string())
}

/// A count the report states as a bound, as a finding states it. The counts a schema declares
/// are unsigned and a finding states them as numbers, so one past what a finding can state is
/// stated as the largest it can.
fn bound(declared: usize) -> i64 {
    i64::try_from(declared).unwrap_or(i64::MAX)
}
