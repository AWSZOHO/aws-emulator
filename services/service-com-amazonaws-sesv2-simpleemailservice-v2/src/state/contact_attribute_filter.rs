// SPDX-License-Identifier: CC0-1.0

//! The `ContactAttributeFilter` of a `ListContacts` request: what it has to satisfy before
//! it can select anything, and which contacts it selects.
//!
//! The filter "selects contacts by the values of their contact attributes", so it is read
//! against the two things that decide what those values are: the list's contact attributes
//! schema, which says which attributes exist and of what type, and each contact's own
//! attribute document, which carries the values. Both halves live here so a filter cannot be
//! checked against one reading of the schema and evaluated against another.
//!
//! Split out of the state module root so this one concern lives in its own file; every item
//! is re-exported from [`crate::state`], so a caller still reaches it as `crate::state::…`.

use super::*;

/// How many expressions one filter may carry across all of its groups: "the filter can have
/// at most 30 expressions across all of its filter groups", and "if the filter contains more
/// than 30 expressions in total across all of its filter groups … Amazon SES API v2 rejects the
/// request with a `BadRequestException`".
pub const MAX_FILTER_EXPRESSIONS: usize = 30;

/// How many `CONTAINS` values one filter may carry across all of its expressions: "or more
/// than 30 `CONTAINS` values in total"; see [`MAX_FILTER_EXPRESSIONS`].
pub const MAX_FILTER_CONTAINS_VALUES: usize = 30;

/// `ContactAttributeLogicalOperator$AND`: "a contact must match every filter group" — and,
/// within a group, every expression.
pub const LOGICAL_OPERATOR_AND: &str = "AND";

/// The sentence a `ListContacts` request carrying `filter` is refused with — or `None` when
/// the filter is one this list can be selected by.
///
/// The conditions are the ones `ContactAttributeExpression` states: an expression may not
/// name an attribute that "isn't in the contact attributes schema of the contact list", one
/// "whose status is `PENDING`" or one "whose type in the schema doesn't match the type of the
/// expression. An `ExistenceExpression` accepts an attribute of any type." An attribute name
/// that starts with `ses:` "is an Amazon SES attribute, and the preceding schema rules don't
/// apply to it. The name must be a supported Amazon SES attribute" — this service records no
/// attribute of its own about a contact, so no such name is one, and naming one is refused by
/// the same sentence. The two totals the filter itself is bounded by are checked first, since
/// neither depends on what any one expression names.
pub fn contact_attribute_filter_refusal(
    filter: &crate::ops::types::ContactAttributeFilter,
    schema: &BTreeMap<String, ContactAttributeSchemaEntry>,
    now: SystemTime,
) -> Option<String> {
    let expressions: Vec<&crate::ops::types::ContactAttributeExpression> = filter
        .filter_groups
        .iter()
        .flat_map(|group| group.expressions.iter())
        .collect();
    if expressions.len() > MAX_FILTER_EXPRESSIONS {
        return Some(too_many_filter_expressions());
    }
    let contains_values: usize = expressions
        .iter()
        .map(|expression| match expression {
            crate::ops::types::ContactAttributeExpression::StringExpression(string)
                if string.operator == CONTAINS || string.operator == NOT_CONTAINS =>
            {
                string.values.len()
            }
            _ => 0,
        })
        .sum();
    if contains_values > MAX_FILTER_CONTAINS_VALUES {
        return Some(too_many_filter_contains_values());
    }
    for expression in expressions {
        let (name, operator, operators) = expression_terms(expression);
        if !operators.contains(&operator) {
            return Some(invalid_filter_operator(name, operator));
        }
        // An expression reads the member its operator is stated with — `Values` for an
        // equality and `Value` for a comparison — so one carrying neither has no operand to
        // read and is refused rather than evaluated against nothing.
        if let crate::ops::types::ContactAttributeExpression::NumberExpression(number) =
            expression
        {
            let states_values = number
                .values
                .as_ref()
                .is_some_and(|values| !values.is_empty());
            let stated = match operator {
                EQUALS | NOT_EQUALS => states_values || number.value.is_some(),
                _ => number.value.is_some(),
            };
            if !stated {
                return Some(filter_expression_has_no_operand(name, operator));
            }
        }
        let Some(entry) = schema.get(name) else {
            // An attribute of Amazon SES's own and one the schema does not declare are
            // refused alike: neither is an attribute this list can be selected by.
            return Some(attribute_not_filterable(name));
        };
        if !entry.is_active(now) {
            return Some(attribute_still_indexing(name));
        }
        if let Some(required) = expression_type(expression) {
            if entry.r#type != required {
                return Some(attribute_filter_type_mismatch(name, &entry.r#type));
            }
        }
    }
    None
}

/// Whether the contact whose attribute document is `attributes_data` is one `filter`
/// selects.
///
/// The operators compose exactly as the two `LogicalOperator` members say: `AND` requires
/// every group, and within a group every expression, to match, and `OR` requires one. A
/// filter is checked before this runs ([`contact_attribute_filter_refusal`]), so what is
/// left here is reading each expression against the document.
pub fn contact_matches_attribute_filter(
    filter: &crate::ops::types::ContactAttributeFilter,
    attributes_data: Option<&str>,
) -> bool {
    let document: ::serde_json::Value = attributes_data
        .and_then(|data| ::serde_json::from_str(data).ok())
        .unwrap_or(::serde_json::Value::Null);
    let matches_group = |group: &crate::ops::types::ContactAttributeFilterGroup| {
        let mut each = group
            .expressions
            .iter()
            .map(|expression| expression_matches(expression, &document));
        match group.logical_operator == LOGICAL_OPERATOR_AND {
            true => each.all(|matched| matched),
            false => each.any(|matched| matched),
        }
    };
    let mut groups = filter.filter_groups.iter().map(matches_group);
    match filter.logical_operator == LOGICAL_OPERATOR_AND {
        true => groups.all(|matched| matched),
        false => groups.any(|matched| matched),
    }
}

/// The attribute one expression names, its operator, and the value set that operator has to
/// be one of.
fn expression_terms(
    expression: &crate::ops::types::ContactAttributeExpression,
) -> (&str, &str, &'static [&'static str]) {
    use crate::ops::types::ContactAttributeExpression as Expression;
    match expression {
        Expression::StringExpression(string) => (
            string.attribute_name.as_str(),
            string.operator.as_str(),
            crate::ops::types::CONTACT_ATTRIBUTE_STRING_OPERATOR_VALUES,
        ),
        Expression::NumberExpression(number) => (
            number.attribute_name.as_str(),
            number.operator.as_str(),
            crate::ops::types::CONTACT_ATTRIBUTE_NUMBER_OPERATOR_VALUES,
        ),
        Expression::BooleanExpression(boolean) => (
            boolean.attribute_name.as_str(),
            boolean.operator.as_str(),
            crate::ops::types::CONTACT_ATTRIBUTE_BOOLEAN_OPERATOR_VALUES,
        ),
        Expression::DateExpression(date) => (
            date.attribute_name.as_str(),
            date.operator.as_str(),
            crate::ops::types::CONTACT_ATTRIBUTE_DATE_OPERATOR_VALUES,
        ),
        Expression::ExistenceExpression(existence) => (
            existence.attribute_name.as_str(),
            existence.operator.as_str(),
            crate::ops::types::CONTACT_ATTRIBUTE_EXISTENCE_OPERATOR_VALUES,
        ),
    }
}

/// The `ContactAttributeType` an expression requires of the attribute it names — `None` for
/// the one that "accepts an attribute of any type".
fn expression_type(
    expression: &crate::ops::types::ContactAttributeExpression,
) -> Option<&'static str> {
    use crate::ops::types::ContactAttributeExpression as Expression;
    match expression {
        Expression::StringExpression(_) => Some(CONTACT_ATTRIBUTE_TYPE_STRING),
        Expression::NumberExpression(_) => Some(CONTACT_ATTRIBUTE_TYPE_NUMBER),
        Expression::BooleanExpression(_) => Some(CONTACT_ATTRIBUTE_TYPE_BOOLEAN),
        Expression::DateExpression(_) => Some(CONTACT_ATTRIBUTE_TYPE_DATE),
        Expression::ExistenceExpression(_) => None,
    }
}

/// Whether one expression matches `document`.
///
/// "Every `Operator` value except `NOT_EXISTS` matches only contacts that have the
/// attribute. This includes `NOT_EQUALS`, `NOT_CONTAINS`, and `IS_FALSE`." So every
/// operator but that one reads the value the document carries, and a document carrying none
/// matches nothing.
fn expression_matches(
    expression: &crate::ops::types::ContactAttributeExpression,
    document: &::serde_json::Value,
) -> bool {
    use crate::ops::types::ContactAttributeExpression as Expression;
    let (name, operator, _) = expression_terms(expression);
    let held = filtered_attribute_at(document, name);
    if let Expression::ExistenceExpression(_) = expression {
        return match operator {
            NOT_EXISTS => held.is_none(),
            _ => held.is_some(),
        };
    }
    let Some(held) = held else {
        return false;
    };
    match expression {
        Expression::StringExpression(string) => {
            let Some(text) = held.as_str() else {
                return false;
            };
            match operator {
                EQUALS => string.values.iter().any(|value| value == text),
                NOT_EQUALS => !string.values.iter().any(|value| value == text),
                CONTAINS => string.values.iter().any(|value| text.contains(value)),
                NOT_CONTAINS => !string.values.iter().any(|value| text.contains(value)),
                _ => false,
            }
        }
        Expression::NumberExpression(number) => {
            let Some(held) = held.as_f64() else {
                return false;
            };
            // `Values` carries the set an equality is read against and `Value` the one
            // number a comparison is made with, so each operator reads the member it is
            // stated with and an equality reads the single value as a set of one.
            let values: Vec<f64> = number
                .values
                .clone()
                .unwrap_or_else(|| number.value.into_iter().collect());
            let value = number.value.or_else(|| values.first().copied());
            match (operator, value) {
                (EQUALS, _) => values.contains(&held),
                (NOT_EQUALS, _) => !values.contains(&held),
                (GREATER_THAN, Some(value)) => held > value,
                (GREATER_THAN_OR_EQUAL, Some(value)) => held >= value,
                (LESS_THAN, Some(value)) => held < value,
                (LESS_THAN_OR_EQUAL, Some(value)) => held <= value,
                _ => false,
            }
        }
        Expression::BooleanExpression(_) => match (operator, held.as_bool()) {
            (IS_TRUE, Some(held)) => held,
            (IS_FALSE, Some(held)) => !held,
            _ => false,
        },
        Expression::DateExpression(date) => {
            let Some(held) = held.as_str().and_then(|text| {
                ::aws_smithy_types::DateTime::from_str(
                    text,
                    ::aws_smithy_types::date_time::Format::DateTime,
                )
                .ok()
            }) else {
                return false;
            };
            let held = held.as_nanos();
            let value = date.value.as_nanos();
            match operator {
                BEFORE => held < value,
                AFTER => held > value,
                _ => false,
            }
        }
        // Answered above, before the attribute's value was read at all: an existence
        // expression is the one kind that reads whether the contact HAS the attribute
        // rather than what its value is.
        Expression::ExistenceExpression(_) => false,
    }
}

/// The value the dotted attribute `name` stands for in `document`, when it carries one that
/// a filter can read: a `null` states no value, so an attribute carrying one is an attribute
/// the contact does not have.
fn filtered_attribute_at<'doc>(
    document: &'doc ::serde_json::Value,
    name: &str,
) -> Option<&'doc ::serde_json::Value> {
    let mut at = document;
    for level in name.split(CONTACT_ATTRIBUTE_NESTING) {
        at = at.get(level)?;
    }
    (!at.is_null()).then_some(at)
}

/// `ContactAttributeStringOperator$EQUALS` and the operators of the other expression kinds,
/// named once so the readings above and the value sets they are checked against agree.
const EQUALS: &str = "EQUALS";

/// `$NOT_EQUALS`; see [`EQUALS`].
const NOT_EQUALS: &str = "NOT_EQUALS";

/// `ContactAttributeStringOperator$CONTAINS`; see [`EQUALS`].
const CONTAINS: &str = "CONTAINS";

/// `ContactAttributeStringOperator$NOT_CONTAINS`; see [`EQUALS`].
const NOT_CONTAINS: &str = "NOT_CONTAINS";

/// `ContactAttributeNumberOperator$GREATER_THAN`; see [`EQUALS`].
const GREATER_THAN: &str = "GREATER_THAN";

/// `ContactAttributeNumberOperator$GREATER_THAN_OR_EQUAL`; see [`EQUALS`].
const GREATER_THAN_OR_EQUAL: &str = "GREATER_THAN_OR_EQUAL";

/// `ContactAttributeNumberOperator$LESS_THAN`; see [`EQUALS`].
const LESS_THAN: &str = "LESS_THAN";

/// `ContactAttributeNumberOperator$LESS_THAN_OR_EQUAL`; see [`EQUALS`].
const LESS_THAN_OR_EQUAL: &str = "LESS_THAN_OR_EQUAL";

/// `ContactAttributeBooleanOperator$IS_TRUE`; see [`EQUALS`].
const IS_TRUE: &str = "IS_TRUE";

/// `ContactAttributeBooleanOperator$IS_FALSE`; see [`EQUALS`].
const IS_FALSE: &str = "IS_FALSE";

/// `ContactAttributeDateOperator$BEFORE`; see [`EQUALS`].
const BEFORE: &str = "BEFORE";

/// `ContactAttributeDateOperator$AFTER`; see [`EQUALS`].
const AFTER: &str = "AFTER";

/// `ContactAttributeExistenceOperator$NOT_EXISTS`; see [`EQUALS`].
const NOT_EXISTS: &str = "NOT_EXISTS";

/// How this service words `BadRequestException` for a filter carrying more expressions than
/// one may.
pub fn too_many_filter_expressions() -> String {
    format!("A contact attribute filter can contain at most {MAX_FILTER_EXPRESSIONS} expressions.")
}

/// How this service words `BadRequestException` for a filter carrying more `CONTAINS` values
/// than one may.
pub fn too_many_filter_contains_values() -> String {
    format!(
        "A contact attribute filter can contain at most {MAX_FILTER_CONTAINS_VALUES} CONTAINS \
         values."
    )
}

/// How this service words `BadRequestException` for an expression naming an attribute no
/// contact of the list can be selected by.
pub fn attribute_not_filterable(name: &str) -> String {
    format!("Attribute: {name} is not in the contact attributes schema of the list.")
}

/// How this service words `BadRequestException` for an expression naming an attribute whose
/// indexing has not fallen due.
pub fn attribute_still_indexing(name: &str) -> String {
    format!("Attribute: {name} has status PENDING and can't be filtered on yet.")
}

/// How this service words `BadRequestException` for an expression whose kind does not match
/// the type the schema declares for the attribute it names.
pub fn attribute_filter_type_mismatch(name: &str, declared: &str) -> String {
    format!("Attribute: {name} has type {declared} in the contact attributes schema of the list.")
}

/// How this service words `BadRequestException` for an operator the expression it arrived in
/// does not admit.
pub fn invalid_filter_operator(name: &str, operator: &str) -> String {
    format!("Attribute: {name} does not support the operator {operator}.")
}

/// How this service words `BadRequestException` for an expression that states no value for
/// its operator to read.
pub fn filter_expression_has_no_operand(name: &str, operator: &str) -> String {
    format!("Attribute: {name} must have a value for the operator {operator}.")
}

/// How this service words `BadRequestException` for a request that filters by attributes and
/// by subscription at once: the attribute filter "can't [be used] together with
/// `FilteredStatus` or `TopicFilter`. If you do, Amazon SES API v2 rejects the request with a
/// `BadRequestException`".
pub fn attribute_filter_is_exclusive() -> String {
    "AttributeFilter can't be used together with FilteredStatus or TopicFilter.".to_string()
}
