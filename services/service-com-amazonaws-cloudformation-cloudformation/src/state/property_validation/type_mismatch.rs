// SPDX-License-Identifier: CC0-1.0

//! How the stage words ONE question of a resource type's schema: the TYPE a property's value
//! has to have.
//!
//! A resource type's schema states a `type` for every property it declares, and a declaration
//! carrying a value of another type is refused by the stage that runs before provisioning with
//! one sentence, whatever type the schema states and whatever type the template wrote: the
//! property's name, the type its schema states, and the type the value actually has
//! ([`type_mismatch_reason`]). The two catalogues that ask the question —
//! [`super::typed_properties`] for the properties whose schema states a SCALAR type and
//! [`super::structured_properties`] for those whose schema states a LIST or an OBJECT — differ
//! in which values they can decide, not in how a decided failure reads, so the sentence and the
//! names of the JSON types it quotes live here, once.
//!
//! The value the declaration carried is deliberately NOT quoted back: it may be a value a
//! template author marked `NoEcho`, and what the author has to act on is the type the property
//! states and the type the template wrote.

use ::serde_json::Value;

/// The type `value` IS, as the validator's sentence names it: the name of the JSON type itself
/// rather than the prose a property reference spells it with — so a list is `JSONArray`, an
/// object (a property type's own structure, or a map) is `JSONObject`, and the two JSON number
/// forms are named apart.
pub fn json_type(value: &Value) -> &'static str {
    match value {
        Value::Null => "Null",
        Value::Bool(_) => "Boolean",
        // A whole number and a fraction are different JSON types, and the sentence names the
        // one the template wrote.
        Value::Number(number) => {
            if number.is_i64() || number.is_u64() {
                "Integer"
            } else {
                "Double"
            }
        }
        Value::String(_) => "String",
        Value::Array(_) => "JSONArray",
        Value::Object(_) => "JSONObject",
    }
}

/// How CloudFormation reports a property value whose type its schema does not state: fixed text
/// around the PROPERTY it is about, the type that property is held to, and the type the value
/// the template wrote has ([`json_type`] names it).
pub fn type_mismatch_reason(property: &str, expected: &str, found: &str) -> String {
    format!("Property [{property}] expected type: {expected}, found: {found}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::serde_json::json;

    /// RULE: the type a value IS is named by its JSON type, the two number forms apart, and the
    /// sentence a type mismatch is reported with names the property, the stated type and that
    /// found type in that order.
    ///
    /// The rows span every JSON type a template can write.
    #[test]
    fn every_json_type_is_named_as_the_validator_names_it() {
        let rows: &[(Value, &str)] = &[
            (json!(null), "Null"),
            (json!(true), "Boolean"),
            (json!(false), "Boolean"),
            (json!(7), "Integer"),
            (json!(-7), "Integer"),
            (json!(1.5), "Double"),
            (json!("text"), "String"),
            (json!([1, 2]), "JSONArray"),
            (json!({"Member": 1}), "JSONObject"),
        ];
        for (value, named) in rows {
            let found = json_type(value);
            assert_eq!(
                found, *named,
                "case {value:?}: expected the JSON type {named:?}, got {found:?}"
            );
            let reason = type_mismatch_reason("P", "Boolean", found);
            assert_eq!(
                reason,
                format!("Property [P] expected type: Boolean, found: {named}"),
                "case {value:?}: expected the sentence to quote {named:?}, got {reason:?}"
            );
        }
    }
}
