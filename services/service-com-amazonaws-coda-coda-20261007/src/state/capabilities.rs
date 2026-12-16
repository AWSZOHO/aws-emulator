// SPDX-License-Identifier: CC0-1.0

//! Capabilities: the stored record, the detail shape a response carries, and the rules
//! the model's own documentation states for a capability's members.

use super::*;
use crate::ops::types::{CapabilityDetail, CapabilityParameterDefinition, ParameterValue};

/// `OwnerType$SERVICE_PROVIDER` — "The resource is owned by a service provider." The
/// emulator serves the service-provider surface, so every resource it mints is this.
pub const OWNER_TYPE_SERVICE_PROVIDER: &str = "SERVICE_PROVIDER";

/// `CapabilityType$DELEGATION_AND_ACCESS`: the capability provisions an IAM role.
pub const CAPABILITY_TYPE_DELEGATION_AND_ACCESS: &str = "DELEGATION_AND_ACCESS";

/// `CapabilityType$DELEGATION_ONLY`: the capability provisions no IAM role.
pub const CAPABILITY_TYPE_DELEGATION_ONLY: &str = "DELEGATION_ONLY";

/// `ParameterType$NUMBER` — "The value is a number."
pub const PARAMETER_TYPE_NUMBER: &str = "NUMBER";

/// `ParameterType$BOOLEAN` — "The value is `true` or `false`."
pub const PARAMETER_TYPE_BOOLEAN: &str = "BOOLEAN";

/// The longest a capability's policy document may be once its variables are resolved.
///
/// `CreateCapability$PolicyDocument`: "With its variables resolved, the document must be
/// a valid IAM identity-based policy of at most 10,240 characters, not counting white
/// space."
pub const MAX_RESOLVED_POLICY_CHARACTERS: usize = 10_240;

/// The only bare variable a policy template may use.
///
/// `CreateCapability$PolicyDocument`: "String values can use {{AccountId}}, which
/// resolves to the account that each role is created in".
const ACCOUNT_ID_VARIABLE: &str = "AccountId";

/// The prefix of a policy template's parameter variable: `{{params.<name>}}`, "where
/// <name> is a parameter declared in ParameterDefinitions".
const PARAMS_VARIABLE_PREFIX: &str = "params.";

/// A capability as stored: a permission template a package can bundle and a delegation
/// can offer. "A capability cannot be changed after creation", so only `CreateCapability`
/// writes one.
#[derive(Debug, Clone)]
pub struct Capability {
    pub arn: String,
    pub owner_type: String,
    pub name: String,
    pub description: Option<String>,
    pub r#type: String,
    pub default_role_name: Option<String>,
    pub managed_policy_arns: Vec<String>,
    pub policy_document: Option<String>,
    pub parameter_definitions: Vec<CapabilityParameterDefinition>,
    pub tags: BTreeMap<String, String>,
    pub created_at_millis: i64,
    pub updated_at_millis: i64,
}

impl Capability {
    /// The stored capability in the modelled `CapabilityDetail` shape.
    pub fn detail(&self) -> CapabilityDetail {
        CapabilityDetail {
            capability_arn: self.arn.clone(),
            owner_type: self.owner_type.clone(),
            name: self.name.clone(),
            description: self.description.clone(),
            r#type: self.r#type.clone(),
            default_role_name: self.default_role_name.clone(),
            created_at: to_date_time(self.created_at_millis),
            updated_at: to_date_time(self.updated_at_millis),
            managed_policy_arns: optional_list(&self.managed_policy_arns),
            policy_document: self.policy_document.clone(),
            parameter_definitions: optional_list(&self.parameter_definitions),
            tags: tag_map(&self.tags),
        }
    }

    /// Whether this capability provisions an IAM role in each linked account.
    ///
    /// `CapabilityType`: "A `DELEGATION_AND_ACCESS` capability provisions an IAM role; a
    /// `DELEGATION_ONLY` capability does not."
    pub fn provisions_a_role(&self) -> bool {
        self.r#type == CAPABILITY_TYPE_DELEGATION_AND_ACCESS
    }

    /// The parameter this capability declares under `name`, if it declares one.
    pub fn parameter_definition(&self, name: &str) -> Option<&CapabilityParameterDefinition> {
        self.parameter_definitions
            .iter()
            .find(|definition| definition.name == name)
    }
}

/// Refuse a `CreateCapability` input whose members cannot hold together.
///
/// `CreateCapability$Type`: "A DELEGATION_AND_ACCESS capability must specify
/// ManagedPolicyArns, PolicyDocument, or both. A DELEGATION_ONLY capability cannot
/// specify DefaultRoleName, ManagedPolicyArns, or PolicyDocument." The boundary
/// validator cannot express a rule across members, so it is enforced here.
///
/// `Ok(())`, or the `ValidationException` message naming what is wrong.
pub fn validate_capability_members(
    r#type: &str,
    default_role_name: Option<&str>,
    managed_policy_arns: &[String],
    policy_document: Option<&str>,
    parameter_definitions: &[CapabilityParameterDefinition],
) -> Result<(), String> {
    if r#type == CAPABILITY_TYPE_DELEGATION_AND_ACCESS
        && managed_policy_arns.is_empty()
        && policy_document.is_none()
    {
        return Err(format!(
            "A {CAPABILITY_TYPE_DELEGATION_AND_ACCESS} capability must specify \
             ManagedPolicyArns, PolicyDocument, or both."
        ));
    }
    if r#type == CAPABILITY_TYPE_DELEGATION_ONLY {
        let excluded = [
            ("DefaultRoleName", default_role_name.is_some()),
            ("ManagedPolicyArns", !managed_policy_arns.is_empty()),
            ("PolicyDocument", policy_document.is_some()),
        ];
        if let Some((member, _)) = excluded.into_iter().find(|(_, present)| *present) {
            return Err(format!(
                "A {CAPABILITY_TYPE_DELEGATION_ONLY} capability cannot specify {member}."
            ));
        }
    }

    let mut seen = BTreeMap::new();
    for definition in parameter_definitions {
        if seen.insert(definition.name.clone(), ()).is_some() {
            return Err(format!(
                "ParameterDefinitions declares the parameter {} more than once.",
                definition.name
            ));
        }
    }

    if let Some(document) = policy_document {
        validate_policy_document(document, parameter_definitions)?;
    }
    Ok(())
}

/// Refuse a policy template whose variables or resolved form the model excludes.
///
/// `CreateCapability$PolicyDocument` states three rules: the only variables are
/// `{{AccountId}}` and `{{params.<name>}}` for a declared `<name>`, "If the template
/// contains any other {{...}} text, the request fails"; and with its variables resolved
/// the document "must be a valid IAM identity-based policy of at most 10,240 characters,
/// not counting white space".
fn validate_policy_document(
    document: &str,
    parameter_definitions: &[CapabilityParameterDefinition],
) -> Result<(), String> {
    let resolved = resolve_policy_variables(document, parameter_definitions)?;

    let characters = resolved.chars().filter(|c| !c.is_whitespace()).count();
    if characters > MAX_RESOLVED_POLICY_CHARACTERS {
        return Err(format!(
            "PolicyDocument must be at most {MAX_RESOLVED_POLICY_CHARACTERS} characters \
             with its variables resolved, not counting white space, but it is \
             {characters}."
        ));
    }

    // A policy document is JSON, so it is read with the workspace's JSON parser rather
    // than by inspecting the text: an identity-based policy is a JSON object.
    match ::serde_json::from_str::<::serde_json::Value>(&resolved) {
        Ok(::serde_json::Value::Object(_)) => Ok(()),
        _ => Err(
            "PolicyDocument must be a valid IAM identity-based policy: a JSON object."
                .to_string(),
        ),
    }
}

/// `document` with every `{{…}}` variable resolved, or the message naming the first
/// variable the model does not allow.
///
/// `{{AccountId}}` resolves to the account the roles are created in — the one account
/// this emulator presents. A `{{params.<name>}}` has no value until a delegation supplies
/// one, so it resolves to nothing: the length rule is about the template's fixed text.
fn resolve_policy_variables(
    document: &str,
    parameter_definitions: &[CapabilityParameterDefinition],
) -> Result<String, String> {
    let mut resolved = String::with_capacity(document.len());
    let mut rest = document;
    while let Some(open) = rest.find("{{") {
        let (before, from_open) = rest.split_at(open);
        resolved.push_str(before);
        let Some(close) = from_open.find("}}") else {
            return Err(
                "PolicyDocument contains an unterminated {{ variable: every variable \
                 must be {{AccountId}} or {{params.<name>}}."
                    .to_string(),
            );
        };
        let variable = from_open
            .get("{{".len()..close)
            .unwrap_or_default()
            .trim()
            .to_string();
        if variable == ACCOUNT_ID_VARIABLE {
            resolved.push_str(::engine::emulator_account_id());
        } else if let Some(name) = variable.strip_prefix(PARAMS_VARIABLE_PREFIX) {
            if !parameter_definitions
                .iter()
                .any(|definition| definition.name == name)
            {
                return Err(format!(
                    "PolicyDocument uses the variable {{{{params.{name}}}}}, which names \
                     no parameter declared in ParameterDefinitions."
                ));
            }
        } else {
            return Err(format!(
                "PolicyDocument uses the variable {{{{{variable}}}}}: a variable must be \
                 {{{{AccountId}}}} or {{{{params.<name>}}}}."
            ));
        }
        rest = from_open.get(close + "}}".len()..).unwrap_or_default();
    }
    resolved.push_str(rest);
    Ok(resolved)
}

/// Refuse the parameter values a delegation supplies for one capability.
///
/// `ParameterValue$Name` "must match one of the capability's parameter definitions" and
/// `ParameterValue$Value` "must match the parameter's declared type"; a definition whose
/// `IsRequired` is set needs a value, since `CreateDelegation` is the only call that may
/// supply one ("You can set this member only on CreateDelegation").
pub fn validate_parameter_values(
    capability: &Capability,
    values: &[ParameterValue],
) -> Result<(), String> {
    let mut supplied = BTreeMap::new();
    for value in values {
        let Some(definition) = capability.parameter_definition(&value.name) else {
            return Err(format!(
                "Parameters names the parameter {}, which capability {} does not accept.",
                value.name, capability.arn
            ));
        };
        if supplied.insert(value.name.clone(), ()).is_some() {
            return Err(format!(
                "Parameters supplies a value for the parameter {} more than once.",
                value.name
            ));
        }
        if !value_matches_type(&definition.r#type, &value.value) {
            return Err(format!(
                "The value supplied for the parameter {} is not a {}.",
                value.name, definition.r#type
            ));
        }
    }
    for definition in &capability.parameter_definitions {
        if definition.is_required && !supplied.contains_key(&definition.name) {
            return Err(format!(
                "Parameters must supply a value for the required parameter {} of \
                 capability {}.",
                definition.name, capability.arn
            ));
        }
    }
    Ok(())
}

/// Whether `value` is of the declared `ParameterType`.
fn value_matches_type(declared_type: &str, value: &str) -> bool {
    match declared_type {
        PARAMETER_TYPE_NUMBER => value.parse::<f64>().is_ok_and(f64::is_finite),
        PARAMETER_TYPE_BOOLEAN => value == "true" || value == "false",
        // `STRING` — "The value is a string", which every modelled value already is.
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn definition(name: &str, r#type: &str, is_required: bool) -> CapabilityParameterDefinition {
        CapabilityParameterDefinition {
            name: name.to_string(),
            r#type: r#type.to_string(),
            description: format!("the {name} parameter"),
            is_required,
            source: "SERVICE_PROVIDER".to_string(),
        }
    }

    const POLICY: &str = r#"{"Version":"2012-10-17","Statement":[]}"#;

    /// One `CreateCapability` member combination: the type, `DefaultRoleName`,
    /// `ManagedPolicyArns`, `PolicyDocument`, and whether the request is accepted.
    type MemberCase<'a> = (&'a str, Option<&'a str>, &'a [String], Option<&'a str>, bool);

    /// The cross-member rule `CreateCapability$Type` states, over every combination of
    /// type and the three members the rule names.
    #[test]
    fn capability_member_combinations_follow_the_type_rule() {
        let managed = vec!["arn:aws:iam::aws:policy/ReadOnlyAccess".to_string()];
        let cases: [MemberCase<'_>; 8] = [
            (CAPABILITY_TYPE_DELEGATION_AND_ACCESS, None, &[], None, false),
            (
                CAPABILITY_TYPE_DELEGATION_AND_ACCESS,
                Some("CodaRole"),
                &[],
                None,
                false,
            ),
            (
                CAPABILITY_TYPE_DELEGATION_AND_ACCESS,
                Some("CodaRole"),
                &managed,
                None,
                true,
            ),
            (
                CAPABILITY_TYPE_DELEGATION_AND_ACCESS,
                None,
                &[],
                Some(POLICY),
                true,
            ),
            (
                CAPABILITY_TYPE_DELEGATION_AND_ACCESS,
                None,
                &managed,
                Some(POLICY),
                true,
            ),
            (CAPABILITY_TYPE_DELEGATION_ONLY, None, &[], None, true),
            (
                CAPABILITY_TYPE_DELEGATION_ONLY,
                Some("CodaRole"),
                &[],
                None,
                false,
            ),
            (
                CAPABILITY_TYPE_DELEGATION_ONLY,
                None,
                &[],
                Some(POLICY),
                false,
            ),
        ];
        for (capability_type, role, managed_policy_arns, policy_document, accepted) in cases {
            let outcome = validate_capability_members(
                capability_type,
                role,
                managed_policy_arns,
                policy_document,
                &[],
            );
            assert_eq!(
                outcome.is_ok(),
                accepted,
                "case {capability_type} role={role:?} managed={} policy={}: expected \
                 accepted={accepted}, got {outcome:?}",
                managed_policy_arns.len(),
                policy_document.is_some()
            );
        }
    }

    /// Only `{{AccountId}}` and a declared `{{params.<name>}}` are allowed; anything else
    /// in `{{…}}` fails the request.
    #[test]
    fn policy_template_variables_are_limited_to_the_documented_two() {
        let definitions = [definition("Region", "STRING", false)];
        // (template, accepted)
        let cases: [(&str, bool); 6] = [
            (POLICY, true),
            (r#"{"R":"{{AccountId}}"}"#, true),
            (r#"{"R":"{{params.Region}}"}"#, true),
            (r#"{"R":"{{ params.Region }}"}"#, true),
            (r#"{"R":"{{params.Missing}}"}"#, false),
            (r#"{"R":"{{Partition}}"}"#, false),
        ];
        for (template, accepted) in cases {
            let outcome = validate_capability_members(
                CAPABILITY_TYPE_DELEGATION_AND_ACCESS,
                None,
                &[],
                Some(template),
                &definitions,
            );
            assert_eq!(
                outcome.is_ok(),
                accepted,
                "case {template:?}: expected accepted={accepted}, got {outcome:?}"
            );
        }
    }

    /// An unterminated variable and a document that is not a JSON object are both
    /// refused, and the resolved length is bounded at the documented limit.
    #[test]
    fn policy_documents_are_bounded_and_must_be_json_objects() {
        let unterminated = validate_capability_members(
            CAPABILITY_TYPE_DELEGATION_AND_ACCESS,
            None,
            &[],
            Some(r#"{"R":"{{AccountId"}"#),
            &[],
        );
        assert!(
            unterminated.is_err(),
            "case unterminated: expected a refusal, got {unterminated:?}"
        );

        let not_an_object = validate_capability_members(
            CAPABILITY_TYPE_DELEGATION_AND_ACCESS,
            None,
            &[],
            Some("[]"),
            &[],
        );
        assert!(
            not_an_object.is_err(),
            "case JSON array: expected a refusal, got {not_an_object:?}"
        );

        // One character under the limit, exactly at it, and one over: the fixed text of
        // the document is `{"R":""}`, eight characters around the filler.
        for (filler, accepted) in [
            (MAX_RESOLVED_POLICY_CHARACTERS - 9, true),
            (MAX_RESOLVED_POLICY_CHARACTERS - 8, true),
            (MAX_RESOLVED_POLICY_CHARACTERS - 7, false),
        ] {
            let document = format!("{{\"R\":\"{}\"}}", "a".repeat(filler));
            let outcome = validate_capability_members(
                CAPABILITY_TYPE_DELEGATION_AND_ACCESS,
                None,
                &[],
                Some(&document),
                &[],
            );
            assert_eq!(
                outcome.is_ok(),
                accepted,
                "case filler={filler}: expected accepted={accepted}, got {outcome:?}"
            );
        }
    }

    /// A supplied parameter must name a declared one and match its declared type, and
    /// every required parameter must be supplied.
    #[test]
    fn parameter_values_follow_their_declared_definitions() {
        let capability = Capability {
            arn: capability_arn(1),
            owner_type: OWNER_TYPE_SERVICE_PROVIDER.to_string(),
            name: "read-only".to_string(),
            description: None,
            r#type: CAPABILITY_TYPE_DELEGATION_AND_ACCESS.to_string(),
            default_role_name: None,
            managed_policy_arns: vec!["arn:aws:iam::aws:policy/ReadOnlyAccess".to_string()],
            policy_document: None,
            parameter_definitions: vec![
                definition("Retention", PARAMETER_TYPE_NUMBER, true),
                definition("Verbose", PARAMETER_TYPE_BOOLEAN, false),
                definition("Label", "STRING", false),
            ],
            tags: BTreeMap::new(),
            created_at_millis: 0,
            updated_at_millis: 0,
        };
        let value = |name: &str, value: &str| ParameterValue {
            name: name.to_string(),
            value: value.to_string(),
        };
        // (values, accepted) — one row per way the rule can hold or fail.
        let cases: Vec<(Vec<ParameterValue>, bool)> = vec![
            (vec![value("Retention", "30")], true),
            (
                vec![value("Retention", "30.5"), value("Verbose", "true")],
                true,
            ),
            (
                vec![value("Retention", "30"), value("Label", "anything goes")],
                true,
            ),
            (vec![], false),
            (vec![value("Retention", "thirty")], false),
            (vec![value("Retention", "NaN")], false),
            (
                vec![value("Retention", "30"), value("Verbose", "yes")],
                false,
            ),
            (vec![value("Retention", "30"), value("Unknown", "x")], false),
            (
                vec![value("Retention", "30"), value("Retention", "60")],
                false,
            ),
        ];
        for (values, accepted) in cases {
            let outcome = validate_parameter_values(&capability, &values);
            assert_eq!(
                outcome.is_ok(),
                accepted,
                "case {:?}: expected accepted={accepted}, got {outcome:?}",
                values
                    .iter()
                    .map(|v| format!("{}={}", v.name, v.value))
                    .collect::<Vec<_>>()
            );
        }
    }
}
