// SPDX-License-Identifier: CC0-1.0

//! The template parameters a managed permission DECLARES, the values a resource share
//! BINDS to them, and how a policy template is rendered with those values.
//!
//! A customer managed permission may be a TEMPLATE: its policy document carries named
//! placeholders written `@{parameterName}`, and the permission declares each of them with
//! a name, a type and a description
//! (`PermissionTemplateParameterDeclaration`). The declarations belong to the VERSION
//! they were written with — every operation that writes a version takes its own
//! `permissionTemplateParameters` — so a read of one version reports the parameters that
//! version declares and a read of another reports that one's
//! ([`super::PermissionVersionRecord::template_parameters`]).
//!
//! A permission is only half of the relation: the VALUES live on the association between
//! a permission and a resource share, because "the template parameter values provided
//! when the permission was associated with this resource share"
//! (`AssociatedPermission$permissionTemplateParameters`) are what that share bound. They
//! are therefore stored on the attachment ([`super::SharePermissionRecord`]) and reported
//! by every read of it, while a read of the permission in its own right reports the
//! declarations alone.
//!
//! Three things follow from the declarations, all of them here so that one rule serves
//! every operation that takes a value set:
//!
//! * a supplied value set is judged against them — the names must be exactly the declared
//!   ones, no value may be empty, and a parameter declared [`TEMPLATE_PARAMETER_TYPE_STRING`]
//!   takes exactly one value ([`template_parameter_values_rejection`]);
//! * a value set is stored as a map from parameter name to its values
//!   ([`template_parameter_value_map`]);
//! * a policy template is RENDERED by substituting each placeholder with the values bound
//!   to it ([`render_policy_template`]), which is what a caller previewing the policy a
//!   share will grant is answered with. Rendering never writes: the stored template keeps
//!   its placeholders.

use std::collections::{BTreeMap, BTreeSet};

use ::serde_json::Value;

use super::FIELD_SEPARATOR;
use crate::ops::types::{
    PermissionTemplateParameter, PermissionTemplateParameterDeclaration,
    PermissionTemplateParameterInput, PERMISSION_TEMPLATE_PARAMETER_TYPE_VALUES,
};

/// The `PermissionTemplateParameterType` of a parameter that takes "a single string
/// value that is substituted directly into the template"
/// (`PermissionTemplateParameterDeclaration$type`), which is what holds such a parameter
/// to exactly one value.
pub const TEMPLATE_PARAMETER_TYPE_STRING: &str = "STRING";

/// What opens a placeholder in a policy template: a parameter "name is used as the
/// placeholder in the policy template using the syntax `@{parameterName}`"
/// (`PermissionTemplateParameterDeclaration$name`).
const PLACEHOLDER_PREFIX: &str = "@{";

/// What closes a placeholder in a policy template (see [`PLACEHOLDER_PREFIX`]).
const PLACEHOLDER_SUFFIX: char = '}';

/// What separates the values of a multi-valued parameter where a placeholder stands
/// inside a longer string and the result has to stay one string — a condition key, or a
/// resource path — so every value the caller bound is still carried.
const VALUE_SEPARATOR: &str = ",";

/// One template parameter one version of a managed permission declares.
///
/// The declaration is stored exactly as the request wrote it, so a read reports the name,
/// type and description that were declared.
#[derive(Debug, Clone, Default)]
pub struct TemplateParameterRecord {
    /// The parameter's name, which is also the placeholder it stands for in the policy
    /// template.
    pub name: String,
    /// A `PermissionTemplateParameterType`, or `None` for a declaration that named none.
    pub parameter_type: Option<String>,
    /// The description the declaration carried, or `None` for one that carried none.
    pub description: Option<String>,
}

/// The declarations to store for a version of a permission created with `declared`.
///
/// A declaration that names no parameter declares no placeholder — there is no name for a
/// value set to supply or for a template to carry — so it is not one of the parameters the
/// version declares.
pub fn template_parameter_records(
    declared: &[PermissionTemplateParameterDeclaration],
) -> Vec<TemplateParameterRecord> {
    declared
        .iter()
        .filter_map(|declaration| {
            let name = declaration.name.clone().filter(|name| !name.is_empty())?;
            Some(TemplateParameterRecord {
                name,
                parameter_type: declaration.r#type.clone(),
                description: declaration.description.clone(),
            })
        })
        .collect()
}

/// `records` as the modelled `PermissionTemplateParameterDeclarationList`, or `None` when
/// the permission declares none: the member "is present only if the permission is a
/// template with declared parameters"
/// (`ResourceSharePermissionDetail$permissionTemplateParameters`).
pub fn declared_template_parameters(
    records: &[TemplateParameterRecord],
) -> Option<Vec<PermissionTemplateParameterDeclaration>> {
    (!records.is_empty()).then(|| {
        records
            .iter()
            .map(|record| PermissionTemplateParameterDeclaration {
                name: Some(record.name.clone()),
                r#type: record.parameter_type.clone(),
                description: record.description.clone(),
            })
            .collect()
    })
}

/// `records` as the modelled `PermissionTemplateParameterList`, carrying the values
/// `bound` holds for each of them, or `None` when the permission declares none.
///
/// "The list of template parameters defined for this permission, including their names,
/// types, descriptions, and values … When returned in the context of a permission
/// association, the values are also included"
/// (`ResourceSharePermissionSummary$permissionTemplateParameters`): a read of the
/// permission in its own right passes `None` for `bound` and reports the declarations
/// alone, and a read through an association passes the values that association bound. A
/// declared parameter the association bound nothing for carries no values rather than an
/// empty list, so "bound nothing" is told from "bound an empty set".
pub fn template_parameters_view(
    records: &[TemplateParameterRecord],
    bound: Option<&BTreeMap<String, Vec<String>>>,
) -> Option<Vec<PermissionTemplateParameter>> {
    (!records.is_empty()).then(|| {
        records
            .iter()
            .map(|record| PermissionTemplateParameter {
                name: Some(record.name.clone()),
                r#type: record.parameter_type.clone(),
                description: record.description.clone(),
                values: bound.and_then(|bound| bound.get(&record.name)).cloned(),
            })
            .collect()
    })
}

/// A supplied value set as the map a share's attachment stores: parameter name to the
/// values bound to it.
///
/// An entry naming no parameter binds nothing, and the last entry naming one parameter is
/// the value set for it, so one name is carried once however many times the request wrote
/// it.
pub fn template_parameter_value_map(
    supplied: &[PermissionTemplateParameterInput],
) -> BTreeMap<String, Vec<String>> {
    supplied
        .iter()
        .filter_map(|parameter| {
            let name = parameter.name.clone().filter(|name| !name.is_empty())?;
            Some((name, parameter.values.clone().unwrap_or_default()))
        })
        .collect()
}

/// Why the value set `supplied` cannot be bound to the parameters `declared` by the
/// permission `permission_arn`, or `None` when it can.
///
/// Rendered as `InvalidParameterException` by every operation that takes a value set.
/// Three rules, from the members' own documentation: "you must provide values for all
/// parameters declared in the permission template", and "you can specify this parameter
/// only for permissions that declare template parameters"
/// (`GetPermissionRequest$permissionTemplateParameters`), so the names supplied are
/// exactly the names declared and each of them once; a value is a string a condition is
/// evaluated against, so an empty one binds nothing a policy could match; and "for STRING
/// type parameters, provide a single value. For STRING_LIST type parameters, provide one
/// or more values" (`PermissionTemplateParameterInput$values`), so a parameter declared
/// [`TEMPLATE_PARAMETER_TYPE_STRING`] takes exactly one.
pub fn template_parameter_values_rejection(
    permission_arn: &str,
    declared: &[TemplateParameterRecord],
    supplied: &[PermissionTemplateParameterInput],
) -> Option<String> {
    let supplied_names: BTreeSet<&str> = supplied
        .iter()
        .filter_map(|parameter| parameter.name.as_deref())
        .filter(|name| !name.is_empty())
        .collect();
    let declared_names: BTreeSet<&str> = declared.iter().map(|record| record.name.as_str()).collect();
    if supplied_names != declared_names || supplied_names.len() != supplied.len() {
        return Some(template_parameter_names_mismatch_message(permission_arn));
    }
    for parameter in supplied {
        let name = parameter.name.as_deref().unwrap_or_default();
        let values = parameter.values.as_deref().unwrap_or_default();
        if values.iter().any(String::is_empty) {
            return Some(empty_template_parameter_value_message(name));
        }
        let takes_one_value = declared.iter().any(|record| {
            record.name == name
                && record.parameter_type.as_deref() == Some(TEMPLATE_PARAMETER_TYPE_STRING)
        });
        if takes_one_value && values.len() != 1 {
            return Some(string_template_parameter_arity_message(name, values.len()));
        }
    }
    None
}

/// The message of the `InvalidParameterException` an operation renders when the value set
/// it was given does not name exactly the parameters the permission declares — one
/// declared name left out, or a name the permission never declared.
///
/// Fixed text around one value: the permission the value set was supplied for, taken from
/// the request that named it. Which names disagreed is not part of the sentence.
pub fn template_parameter_names_mismatch_message(permission_arn: &str) -> String {
    format!(
        "The specified managed permission template parameter names do not match for \
         {permission_arn}"
    )
}

/// The message of the `InvalidParameterException` an operation renders when a value
/// supplied for a declared parameter is the empty string.
///
/// Fixed text around one value: the parameter the empty value was supplied for, taken
/// from the request.
pub fn empty_template_parameter_value_message(name: &str) -> String {
    format!(
        "Empty or null value is not allowed for template parameter: {name}. All values must be \
         non-empty strings."
    )
}

/// The message of the `InvalidParameterException` an operation renders when a parameter
/// declared [`TEMPLATE_PARAMETER_TYPE_STRING`] is given a number of values other than one.
///
/// Fixed text around two values, both from the request: the parameter's name and how many
/// values were supplied for it.
pub fn string_template_parameter_arity_message(name: &str, values: usize) -> String {
    format!(
        "Parameter '{name}' is declared as {TEMPLATE_PARAMETER_TYPE_STRING} and must contain \
         exactly one value, but {values} values were provided."
    )
}

/// Why a list of template parameter DECLARATIONS cannot be declared, or `None` when every
/// declaration in it can.
///
/// Rendered as `InvalidParameterException` by every operation that writes a version of a
/// managed permission. A declaration's type "can be one of the following values: STRING …
/// STRING_LIST" (`PermissionTemplateParameterDeclaration$type`, whose target
/// `PermissionTemplateParameterType` admits exactly those two values —
/// [`PERMISSION_TEMPLATE_PARAMETER_TYPE_VALUES`], the service's one reading of that value
/// set), so a declaration typed outside that set declares nothing this service can
/// substitute. The refusal names the offending DECLARATION, so a request declaring several
/// parameters says which one is at fault
/// ([`invalid_template_parameter_type_message`]); the FIRST such declaration is the one
/// stated, the way every other rule over a list of this service's refuses at the first
/// entry that breaks it ([`template_parameter_values_rejection`]).
///
/// A declaration that names no type declares no type to judge: the member is optional, so
/// its absence is not a value outside the set.
pub fn declared_template_parameter_types_rejection(
    declared: &[PermissionTemplateParameterDeclaration],
) -> Option<String> {
    declared.iter().find_map(|declaration| {
        let parameter_type = declaration.r#type.as_deref()?;
        (!PERMISSION_TEMPLATE_PARAMETER_TYPE_VALUES.contains(&parameter_type)).then(|| {
            invalid_template_parameter_type_message(
                declaration.name.as_deref().unwrap_or_default(),
                parameter_type,
            )
        })
    })
}

/// The message of the `InvalidParameterException` an operation renders for a declaration
/// typed outside the value set `PermissionTemplateParameterType` admits.
///
/// Fixed text around three values: the declaration's own name and the type it named, both
/// taken from the request as it wrote them, and the types that ARE admitted, taken from the
/// model's own value set ([`PERMISSION_TEMPLATE_PARAMETER_TYPE_VALUES`]) rather than
/// written out here, so the sentence cannot list a set the service does not enforce.
///
/// Both request values are quoted through the shortening every refusal of this service
/// quotes caller text through ([`super::truncate`]): the model bounds neither member, so a
/// sentence that carried them whole would be sized by the request.
pub fn invalid_template_parameter_type_message(name: &str, parameter_type: &str) -> String {
    format!(
        "Parameter '{}' has invalid type '{}'. Allowed types: [{}]",
        super::truncate(name),
        super::truncate(parameter_type),
        PERMISSION_TEMPLATE_PARAMETER_TYPE_VALUES.join(", ")
    )
}

/// One list of template parameter DECLARATIONS, rendered for [`super::fingerprint`] in
/// the order they were declared: a create that declares other parameters is a different
/// request from one that declares these, so a `clientToken` reused across the two is the
/// mismatch it is.
pub fn fingerprint_declared_template_parameters(records: &[TemplateParameterRecord]) -> String {
    records
        .iter()
        .map(|record| {
            format!(
                "{}{FIELD_SEPARATOR}{}{FIELD_SEPARATOR}{}",
                record.name,
                record.parameter_type.as_deref().unwrap_or_default(),
                record.description.as_deref().unwrap_or_default()
            )
        })
        .collect::<Vec<_>>()
        .join(&FIELD_SEPARATOR.to_string())
}

/// One bound value set, rendered for [`super::fingerprint`] in parameter-name order: an
/// attach that binds other values is a different request from one that binds these.
pub fn fingerprint_template_parameter_values(values: &BTreeMap<String, Vec<String>>) -> String {
    values
        .iter()
        .map(|(name, bound)| format!("{name}{FIELD_SEPARATOR}{}", bound.join(VALUE_SEPARATOR)))
        .collect::<Vec<_>>()
        .join(&FIELD_SEPARATOR.to_string())
}

/// The message of the `InvalidParameterException` a preview renders when substituting the
/// supplied values would take the policy past the length this service accepts for one.
///
/// Fixed text around the bound itself, worded the way this service already words the
/// length refusal of a policy template a request wrote
/// ([`super::policy_template_rejection`]): a rendered policy is a policy document, so one
/// that does not fit is refused rather than answered.
pub fn rendered_policy_too_long_message() -> String {
    format!(
        "the policy rendered from the supplied permissionTemplateParameters is longer than the \
         {} characters this service accepts",
        super::MAX_POLICY_TEMPLATE_LEN
    )
}

/// `template` with every placeholder substituted by the values `bound` holds for it, or
/// `None` when the substitution would run past [`super::MAX_POLICY_TEMPLATE_LEN`].
///
/// "The response contains the rendered policy with the specified values in place of the
/// template parameter placeholders" (`GetPermissionRequest$permissionTemplateParameters`),
/// so what is substituted is the VALUE and not its spelling: a placeholder that is a whole
/// JSON string becomes the single value bound to it, or the JSON array of them when more
/// than one was bound, and one standing as an element of an array expands INTO that array
/// rather than nesting a second one inside it. A placeholder standing inside a longer
/// string — a condition key, a resource path — is substituted textually, because the
/// result there has to stay one string.
///
/// A rendered policy is a policy document, so it is held to the same length every policy
/// document of this service is ([`super::MAX_POLICY_TEMPLATE_LEN`]), counted over the text
/// the substitution produces. The bound is what keeps one request from asking for an
/// arbitrarily large answer: a template may repeat one placeholder many times, so without
/// it a short request would render a document as large as the product of the repeats and
/// the values bound. Nesting needs no separate bound: the document is read by
/// `serde_json`, whose own recursion limit caps how deep a document it will build.
///
/// A template this does not recognise as JSON is substituted textually throughout: what a
/// caller gets back is still the document with its placeholders resolved. The stored
/// template is untouched either way — this renders a response.
pub fn render_policy_template(
    template: &str,
    bound: &BTreeMap<String, Vec<String>>,
) -> Option<String> {
    let mut budget = super::MAX_POLICY_TEMPLATE_LEN;
    let Ok(document) = ::serde_json::from_str::<Value>(template) else {
        return charged(substitute_text(template, bound, budget)?, &mut budget);
    };
    let rendered = render_value(&document, bound, &mut budget)?;
    ::serde_json::to_string(&rendered).ok()
}

/// `text`, with its length taken out of `budget`; `None` once the budget is spent.
///
/// Only the TEXT a rendering produces is counted — the document's own punctuation is what
/// the template already carried — so a template that substitutes nothing always fits.
fn charged(text: String, budget: &mut usize) -> Option<String> {
    *budget = budget.checked_sub(text.len())?;
    Some(text)
}

/// One node of a policy document with every placeholder under it substituted, or `None`
/// when the substitution ran past what is left of `budget`.
fn render_value(
    value: &Value,
    bound: &BTreeMap<String, Vec<String>>,
    budget: &mut usize,
) -> Option<Value> {
    match value {
        Value::String(text) => render_string(text, bound, budget),
        Value::Array(items) => {
            let mut rendered = Vec::with_capacity(items.len());
            for item in items {
                match render_value(item, bound, budget)? {
                    // A placeholder standing for several values expands into the list it
                    // is an element of; a list the template itself wrote stays one list.
                    Value::Array(expanded) if matches!(item, Value::String(_)) => {
                        rendered.extend(expanded)
                    }
                    other => rendered.push(other),
                }
            }
            Some(Value::Array(rendered))
        }
        // A placeholder in a condition KEY is substituted as well: the key is a string of
        // the document like any other, and it has to stay one.
        Value::Object(members) => {
            let mut rendered = ::serde_json::Map::new();
            for (key, member) in members {
                let key = charged(substitute_text(key, bound, *budget)?, budget)?;
                rendered.insert(key, render_value(member, bound, budget)?);
            }
            Some(Value::Object(rendered))
        }
        other => Some(other.clone()),
    }
}

/// One string node of a policy document, substituted: the values themselves when the whole
/// string is one placeholder, and the string with its placeholders filled in otherwise.
/// `None` once `budget` is spent (see [`render_policy_template`]).
fn render_string(
    text: &str,
    bound: &BTreeMap<String, Vec<String>>,
    budget: &mut usize,
) -> Option<Value> {
    if let Some(values) = whole_placeholder(text).and_then(|name| bound.get(name)) {
        let produced: usize = values.iter().map(String::len).sum();
        *budget = budget.checked_sub(produced)?;
        return Some(match values.as_slice() {
            [single] => Value::String(single.clone()),
            many => Value::Array(many.iter().cloned().map(Value::String).collect()),
        });
    }
    charged(substitute_text(text, bound, *budget)?, budget).map(Value::String)
}

/// The parameter name `text` is a placeholder for, when the WHOLE string is one
/// placeholder and nothing else.
fn whole_placeholder(text: &str) -> Option<&str> {
    let name = text
        .strip_prefix(PLACEHOLDER_PREFIX)?
        .strip_suffix(PLACEHOLDER_SUFFIX)?;
    (!name.is_empty() && !name.contains(PLACEHOLDER_PREFIX)).then_some(name)
}

/// `text` with each `@{name}` occurrence replaced by the values bound to `name`, joined by
/// [`VALUE_SEPARATOR`] where more than one was bound. A placeholder nothing is bound for
/// is left as it stands.
///
/// `budget` is the most the result may run to; `None` when a substitution would pass it.
/// Each replacement is MEASURED before it is made, because a string may repeat one
/// placeholder any number of times: what the bound has to stop is the product, so it
/// cannot be checked after the fact.
fn substitute_text(
    text: &str,
    bound: &BTreeMap<String, Vec<String>>,
    budget: usize,
) -> Option<String> {
    let mut rendered = text.to_string();
    for (name, values) in bound {
        let placeholder = format!("{PLACEHOLDER_PREFIX}{name}{PLACEHOLDER_SUFFIX}");
        let occurrences = rendered.matches(&placeholder).count();
        if occurrences == 0 {
            continue;
        }
        let replacement = values.join(VALUE_SEPARATOR);
        let grown = rendered
            .len()
            .saturating_sub(occurrences.saturating_mul(placeholder.len()))
            .saturating_add(occurrences.saturating_mul(replacement.len()));
        if grown > budget {
            return None;
        }
        rendered = rendered.replace(&placeholder, &replacement);
    }
    Some(rendered)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One bound value set, built the way a request's one is.
    fn bound(pairs: &[(&str, &[&str])]) -> BTreeMap<String, Vec<String>> {
        pairs
            .iter()
            .map(|(name, values)| {
                (
                    (*name).to_string(),
                    values.iter().map(|value| (*value).to_string()).collect(),
                )
            })
            .collect()
    }

    /// One rendering row: the template, what is bound to its placeholders, and the
    /// document that must come out.
    struct RenderCase {
        case: &'static str,
        template: &'static str,
        bound: &'static [(&'static str, &'static [&'static str])],
        expected: &'static str,
    }

    /// One value-set row: what was supplied, and the refusal it earns or `None`.
    struct ValueSetCase {
        case: &'static str,
        supplied: &'static [(&'static str, &'static [&'static str])],
        expected: Option<String>,
    }

    /// The rendering rule over the shapes a placeholder can stand in: a whole string, an
    /// element of a list, part of a longer string, and an object key.
    #[test]
    fn renders_every_placeholder_position() {
        let cases: &[RenderCase] = &[
            RenderCase {
                case: "a whole string bound to one value renders that value",
                template: r#"{"k":"@{tier}"}"#,
                bound: &[("tier", &["gold"])],
                expected: r#"{"k":"gold"}"#,
            },
            RenderCase {
                case: "a whole string bound to several values renders the list",
                template: r#"{"k":"@{teams}"}"#,
                bound: &[("teams", &["amber", "birch"])],
                expected: r#"{"k":["amber","birch"]}"#,
            },
            RenderCase {
                case: "a list element expands into the list it stands in",
                template: r#"{"k":["@{teams}"]}"#,
                bound: &[("teams", &["amber", "birch"])],
                expected: r#"{"k":["amber","birch"]}"#,
            },
            RenderCase {
                case: "a placeholder in an object key is substituted",
                template: r#"{"aws:PrincipalTag/@{tagkey}":"x"}"#,
                bound: &[("tagkey", &["unit"])],
                expected: r#"{"aws:PrincipalTag/unit":"x"}"#,
            },
            RenderCase {
                case: "a placeholder inside a longer string is substituted in place",
                template: r#"{"k":"arn:aws:s3:::@{bucket}/*"}"#,
                bound: &[("bucket", &["logs"])],
                expected: r#"{"k":"arn:aws:s3:::logs/*"}"#,
            },
            RenderCase {
                case: "a placeholder nothing is bound for is left as it stands",
                template: r#"{"k":"@{tier}"}"#,
                bound: &[("other", &["gold"])],
                expected: r#"{"k":"@{tier}"}"#,
            },
        ];
        for row in cases {
            let case = row.case;
            let actual = render_policy_template(row.template, &bound(row.bound));
            assert_eq!(
                actual.as_deref(),
                Some(row.expected),
                "case {case:?}: expected {}, got {actual:?}",
                row.expected
            );
        }
    }

    /// A substitution that would run past the length a policy document of this service may
    /// carry is refused rather than answered, however the template spends the budget: one
    /// huge value, many repeats of one placeholder, or many values on one placeholder.
    #[test]
    fn a_substitution_past_the_policy_length_is_refused() {
        let huge = "v".repeat(super::super::MAX_POLICY_TEMPLATE_LEN + 1);
        let many: Vec<&str> = vec!["value"; super::super::MAX_POLICY_TEMPLATE_LEN];
        let repeats = format!("{{\"k\":\"{}\"}}", "@{x}".repeat(1_000));
        let cases: &[(&str, &str, Vec<String>)] = &[
            (
                "one value longer than a policy may be",
                r#"{"k":"@{x}"}"#,
                vec![huge.clone()],
            ),
            (
                "one placeholder repeated until the product passes the bound",
                repeats.as_str(),
                vec!["v".repeat(64)],
            ),
            (
                "more values than a policy has room for",
                r#"{"k":"@{x}"}"#,
                many.iter().map(|value| (*value).to_string()).collect(),
            ),
        ];
        for (case, template, values) in cases {
            let bound: BTreeMap<String, Vec<String>> =
                [("x".to_string(), values.clone())].into_iter().collect();
            let actual = render_policy_template(template, &bound);
            assert!(
                actual.is_none(),
                "case {case:?}: expected the substitution to be refused, got {actual:?}"
            );
        }
        // The same template with a value set that fits is still rendered, so the bound is
        // about the size and not about the shape.
        let fits: BTreeMap<String, Vec<String>> = [("x".to_string(), vec!["small".to_string()])]
            .into_iter()
            .collect();
        assert_eq!(
            render_policy_template(r#"{"k":"@{x}"}"#, &fits).as_deref(),
            Some(r#"{"k":"small"}"#),
            "a value set that fits is rendered"
        );
    }

    /// The value-set rules, each over a value set that breaks exactly one of them.
    #[test]
    fn judges_a_supplied_value_set_against_the_declarations() {
        let declared = vec![
            TemplateParameterRecord {
                name: "owner".to_string(),
                parameter_type: Some(TEMPLATE_PARAMETER_TYPE_STRING.to_string()),
                description: None,
            },
            TemplateParameterRecord {
                name: "teams".to_string(),
                parameter_type: Some("STRING_LIST".to_string()),
                description: None,
            },
        ];
        let supplied = |pairs: &[(&str, &[&str])]| -> Vec<PermissionTemplateParameterInput> {
            pairs
                .iter()
                .map(|(name, values)| PermissionTemplateParameterInput {
                    name: Some((*name).to_string()),
                    values: Some(values.iter().map(|value| (*value).to_string()).collect()),
                })
                .collect()
        };
        let arn = "arn:aws:ram:us-west-2:000000000000:permission/example";
        let cases: &[ValueSetCase] = &[
            ValueSetCase {
                case: "a complete, well-formed value set is accepted",
                supplied: &[("owner", &["a"]), ("teams", &["x", "y"])],
                expected: None,
            },
            ValueSetCase {
                case: "a declared name left out",
                supplied: &[("owner", &["a"])],
                expected: Some(template_parameter_names_mismatch_message(arn)),
            },
            ValueSetCase {
                case: "a name the permission never declared",
                supplied: &[("owner", &["a"]), ("teams", &["x"]), ("extra", &["z"])],
                expected: Some(template_parameter_names_mismatch_message(arn)),
            },
            ValueSetCase {
                case: "an empty value",
                supplied: &[("owner", &[""]), ("teams", &["x"])],
                expected: Some(empty_template_parameter_value_message("owner")),
            },
            ValueSetCase {
                case: "two values for a parameter declared STRING",
                supplied: &[("owner", &["a", "b"]), ("teams", &["x"])],
                expected: Some(string_template_parameter_arity_message("owner", 2)),
            },
            ValueSetCase {
                case: "no value at all for a parameter declared STRING",
                supplied: &[("owner", &[]), ("teams", &["x"])],
                expected: Some(string_template_parameter_arity_message("owner", 0)),
            },
            ValueSetCase {
                case: "several values for a parameter declared STRING_LIST",
                supplied: &[("owner", &["a"]), ("teams", &["x", "y", "z"])],
                expected: None,
            },
        ];
        for row in cases {
            let case = row.case;
            let actual =
                template_parameter_values_rejection(arn, &declared, &supplied(row.supplied));
            assert_eq!(
                actual, row.expected,
                "case {case:?}: expected {:?}, got {actual:?}",
                row.expected
            );
        }
    }

    /// The declared-type rule, over the forms a type can take: every value the model admits
    /// and a declaration naming none are accepted, anything else is refused naming that
    /// declaration, and a request-sized name or type is quoted only up to what every refusal
    /// of this service quotes.
    #[test]
    fn judges_the_type_each_declaration_names() {
        let declaration = |name: &str, parameter_type: Option<&str>| {
            PermissionTemplateParameterDeclaration {
                name: Some(name.to_string()),
                r#type: parameter_type.map(str::to_string),
                description: None,
            }
        };
        let admitted: Vec<PermissionTemplateParameterDeclaration> =
            PERMISSION_TEMPLATE_PARAMETER_TYPE_VALUES
                .iter()
                .enumerate()
                .map(|(position, value)| declaration(&format!("p{position}"), Some(value)))
                .collect();
        let long_name = "n".repeat(200);
        let long_type = "T".repeat(200);
        let cases: Vec<(&str, Vec<PermissionTemplateParameterDeclaration>, Option<String>)> = vec![
            (
                "every value the model admits",
                admitted.clone(),
                None,
            ),
            (
                "a declaration that names no type at all",
                vec![declaration("untyped", None)],
                None,
            ),
            (
                "no declarations at all",
                Vec::new(),
                None,
            ),
            (
                "a type of another kind",
                vec![declaration("team", Some("NUMBER"))],
                Some(invalid_template_parameter_type_message("team", "NUMBER")),
            ),
            (
                "a case variant of an admitted value",
                vec![declaration("team", Some("string"))],
                Some(invalid_template_parameter_type_message("team", "string")),
            ),
            (
                "the first bad declaration of several, after well-typed ones",
                admitted
                    .iter()
                    .cloned()
                    .chain([
                        declaration("bad", Some("BOOLEAN")),
                        declaration("worse", Some("INTEGER")),
                    ])
                    .collect(),
                Some(invalid_template_parameter_type_message("bad", "BOOLEAN")),
            ),
            (
                "a name and a type the request sized itself",
                vec![declaration(&long_name, Some(&long_type))],
                Some(invalid_template_parameter_type_message(&long_name, &long_type)),
            ),
        ];

        for (case, declared, expected) in &cases {
            let actual = declared_template_parameter_types_rejection(declared);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }

        // What that sentence quotes is bounded whatever the request carried: the shortened
        // forms stand in it and the whole values do not.
        let sized = invalid_template_parameter_type_message(&long_name, &long_type);
        assert!(
            !sized.contains(&long_name) && !sized.contains(&long_type),
            "case a request-sized declaration: expected the quoted values to be shortened, got \
             {sized:?}"
        );
    }
}
