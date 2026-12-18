// SPDX-License-Identifier: CC0-1.0

//! What a product version's TEMPLATE declares, as the configuration a launch is read for.
//!
//! A provisioning artifact NAMES its CloudFormation template — by URL, or by the physical id
//! of the stack that contains it — rather than holding one, so everything
//! `DescribeProvisioningParameters` reports about that template is read from the template
//! itself: the parameters it declares and the constraints each declaration states, the
//! outputs a launch from it will produce, the format version it conforms to and the
//! description it carries.
//!
//! Both the FETCH and the READING are the owning service's: the body is read out of this
//! emulator's own Amazon S3 (or off the stack that carries it) and parsed with
//! CloudFormation's own reader of that format, so what Service Catalog reports a version
//! declares cannot disagree with what the service that deploys it reads. Nothing here parses
//! a template format of its own, and nothing opens a socket: every hop is the framework's
//! in-process callback.

use ::service_com_amazonaws_cloudformation_cloudformation::state as cloudformation_state;

use cloudformation_state::template as cloudformation_template;

use crate::ops::types::{
    ParameterConstraints, ProvisioningArtifactOutput, ProvisioningArtifactParameter,
    UsageInstruction,
};

use super::cloudformation::{in_process_cloudformation, TemplateSource};
use super::Constraint;

/// The template of one product version, as the service that owns the format read it.
pub type DeclaredTemplate = cloudformation_template::Template;

/// The BODY of the template `template` addresses, read where that template LIVES.
///
/// A URL names an object in this account's object store, read out of it exactly as the
/// service that deploys the template reads one
/// (`cloudformation_state::template_url::fetch`); a physical id names a stack, whose own
/// template that service serves. A version that addresses no template has no body, and so
/// has one whose address resolves to nothing readable: the launch's own answer — its
/// constraints, its TagOptions, its preferences — is still this service's to give, so such a
/// read reports nothing of the template rather than refusing the call.
pub async fn provisioning_artifact_template_body<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    template: &TemplateSource,
) -> Option<String> {
    match template {
        TemplateSource::Url(url) => {
            match cloudformation_state::template_url::fetch(engine, ctx, region, url).await {
                Ok(body) => Some(body),
                Err(reason) => {
                    ::tracing::debug!(
                        %reason,
                        "the staged template this product version names could not be read"
                    );
                    None
                }
            }
        }
        TemplateSource::Stack(physical_id) => {
            match in_process_cloudformation(ctx, region)
                .get_template()
                .stack_name(physical_id)
                .send()
                .await
            {
                Ok(answered) => answered.template_body,
                Err(error) => {
                    ::tracing::debug!(
                        error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                        "the stack this product version names carries no readable template"
                    );
                    None
                }
            }
        }
        TemplateSource::Unaddressed => None,
    }
}

/// `body` as the service that owns the format reads it, or `None` for a body that service
/// will not read at all.
pub fn declared_template(body: &str) -> Option<DeclaredTemplate> {
    cloudformation_state::declared_template(body)
}

/// "Information about the parameters used to provision the product": one
/// `ProvisioningArtifactParameter` per parameter the template declares, in the order the
/// template BODY declares them.
///
/// Every member is the one that parameter's own DECLARATION states, the whole
/// `ParameterConstraints` shape included: Service Catalog reads the template itself, so the
/// constraints a client validates input against before calling `ProvisionProduct` are the
/// ones the template really declares — the allowed values and pattern, the constraint
/// description, and the length and value bounds — and a member the declaration does not
/// state is left unstated rather than guessed at. `IsNoEcho` is `false` where the
/// declaration states nothing, which is that member's own modelled default.
///
/// `body` is the template's own text, which is what carries the DECLARED order: a template is
/// read into a document whose object members are held sorted, so the order is read back off
/// the body through the owning service's own reading of it
/// (`cloudformation_state::declaration_order`) rather than taken from the parsed sections.
pub fn provisioning_artifact_parameters(
    body: &str,
    declared: &DeclaredTemplate,
) -> Vec<ProvisioningArtifactParameter> {
    cloudformation_state::declaration_order::as_declared(
        body,
        PARAMETERS_SECTION,
        &declared.parameters,
        |parameter| parameter.key.as_str(),
    )
    .into_iter()
    .map(|parameter| ProvisioningArtifactParameter {
            parameter_key: Some(parameter.key.clone()),
            default_value: parameter.default.clone(),
            parameter_type: parameter.declared_type.clone(),
            is_no_echo: parameter.no_echo,
            description: parameter.description.clone(),
            parameter_constraints: Some(ParameterConstraints {
                // "The values that the administrator has allowed for the parameter" — the
                // EMPTY list for a declaration that permits any value of its type.
                allowed_values: Some(parameter.allowed_values.clone()),
                allowed_pattern: parameter.allowed_pattern.clone(),
                constraint_description: parameter.constraint_description.clone(),
                // The bounds are "an integer value" and "a numeric value" in the template
                // and strings in this model, so each is reported as the number it states:
                // the declaration's own value, rendered without a spelling of its own.
                min_length: parameter.min_length.map(|bound| bound.to_string()),
                max_length: parameter.max_length.map(|bound| bound.to_string()),
                min_value: parameter.min_value.map(declared_number),
                max_value: parameter.max_value.map(declared_number),
            }),
        })
        .collect()
}

/// The template section whose entries are the parameters a launch takes; the sections the
/// owning service's reading of a declared order names itself are used by their own names
/// (`cloudformation_state::declaration_order::OUTPUTS`).
const PARAMETERS_SECTION: &str = "Parameters";

/// One numeric constraint as this response states it: the value the declaration states,
/// without a trailing fraction for one that is whole — `MinValue`/`MaxValue` are "a numeric
/// value" in the template and a string here, so the string is the number.
fn declared_number(bound: f64) -> String {
    if bound.fract() == 0.0 && bound.is_finite() {
        return format!("{bound:.0}");
    }
    bound.to_string()
}

/// "A list of the keys and descriptions of the outputs. These outputs can be referenced from
/// a provisioned product launched from this provisioning artifact": one entry per output the
/// template declares, in the order the template BODY declares them
/// ([`provisioning_artifact_parameters`] says where that order is read from).
///
/// `ProvisioningArtifactOutput$Key` is "the provisioning artifact output key" and
/// `$Description` "description of the provisioning artifact output key", so each entry is
/// the output's own name and the description its declaration carries — the same pair a
/// launch's record reports for that output once the stack holds it.
pub fn provisioning_artifact_output_keys(
    body: &str,
    declared: &DeclaredTemplate,
) -> Vec<ProvisioningArtifactOutput> {
    cloudformation_state::declaration_order::as_declared(
        body,
        cloudformation_state::declaration_order::OUTPUTS,
        &declared.outputs,
        |output| output.key.as_str(),
    )
    .into_iter()
    .map(|output| ProvisioningArtifactOutput {
        key: Some(output.key.clone()),
        description: output.description.clone(),
    })
    .collect()
}

/// "The output of the provisioning artifact": the deprecated member, whose deprecation note
/// says it "returns the Id and Description of the Provisioning Artifact".
///
/// So the one entry it carries is the VERSION itself — its id as the key and its own
/// description — rather than the template's outputs, which is what the member that replaced
/// it reports ([`provisioning_artifact_output_keys`]).
pub fn provisioning_artifact_outputs(
    artifact: &super::ProvisioningArtifact,
) -> Vec<ProvisioningArtifactOutput> {
    vec![ProvisioningArtifactOutput {
        key: Some(artifact.id.clone()),
        description: artifact.description.clone(),
    }]
}

/// The `InstructionType` under which a launch reports the `Rules` the template states for
/// its parameters, as the JSON document that section is.
///
/// The four instruction types a launch reports are recorded behavior: `InstructionType` is
/// an open string in the model (`smithy_query query="shape" shape="UsageInstruction"`) and
/// the vocabulary of its values is not modelled, so these are the ones Service Catalog
/// answers a launch with — and every VALUE is read from the version's own template or from
/// the constraints stored on the launch.
const INSTRUCTION_TYPE_RULES: &str = "rules";

/// The `InstructionType` under which a launch reports the template format version the
/// version's template conforms to; see [`INSTRUCTION_TYPE_RULES`].
const INSTRUCTION_TYPE_VERSION: &str = "version";

/// The `InstructionType` under which a launch reports the template's own `Description`.
const INSTRUCTION_TYPE_DESCRIPTION: &str = "description";

/// The `InstructionType` under which a launch reports whether a provisioned product of it
/// may have its tags updated ([`tag_update_on_provisioned_product`]).
const INSTRUCTION_TYPE_TAG_UPDATE: &str = "tagUpdateOnProvisionedProduct";

/// The `Rules` section of a template that declares none: the empty JSON object, which is
/// what "no rules" is as the document that section is.
const NO_DECLARED_RULES: &str = "{}";

/// "Any additional metadata specifically related to the provisioning of the product. For
/// example, see the Version field of the CloudFormation template": what a launch reports
/// about the version it would launch.
///
/// `body` is the template's own text, read for the one section this answer reports that the
/// template reader does not keep — the `Rules` the template states for its parameters, which
/// Service Catalog is what evaluates — and `declared` is that same body as the reader read
/// it. `tag_update` is whether the launch's constraints allow a provisioned product's tags
/// to be updated ([`tag_update_on_provisioned_product`]).
///
/// A template that declares no description reports no description instruction: an
/// instruction's value is the metadata itself, so there is nothing to state for one the
/// template does not carry.
pub fn usage_instructions(
    body: &str,
    declared: &DeclaredTemplate,
    tag_update: &str,
) -> Vec<UsageInstruction> {
    let instructions = [
        (INSTRUCTION_TYPE_RULES, Some(declared_rules(body))),
        (
            INSTRUCTION_TYPE_VERSION,
            Some(cloudformation_template::format_version_in_force(declared)),
        ),
        (INSTRUCTION_TYPE_DESCRIPTION, declared.description.clone()),
        (INSTRUCTION_TYPE_TAG_UPDATE, Some(tag_update.to_string())),
    ];
    instructions
        .into_iter()
        .filter_map(|(instruction_type, value)| {
            value.map(|value| UsageInstruction {
                r#type: Some(instruction_type.to_string()),
                value: Some(value),
            })
        })
        .collect()
}

/// The `Rules` section `body` states, as the JSON document that section is, and
/// [`NO_DECLARED_RULES`] for a template that states none.
///
/// Read off the template document with the SAME reader the declarations are read with — a
/// body is JSON or YAML, and the section is the same section either way — so the rules a
/// launch reports are the ones the template really states.
fn declared_rules(body: &str) -> String {
    let rules = cloudformation_template::document_within(body, cloudformation_state::TEMPLATE_MAX_BYTES)
        .as_ref()
        .and_then(|document| document.get(RULES_SECTION))
        .map(::serde_json::Value::to_string);
    rules.unwrap_or_else(|| NO_DECLARED_RULES.to_string())
}

/// The template section the rules a launch reports live in.
const RULES_SECTION: &str = "Rules";

/// The `ConstraintType` whose parameters say whether a provisioned product's tags may be
/// updated: "to allow tag updates on a provisioned product, the product must have a
/// RESOURCE_UPDATE constraint with TagUpdatesOnProvisionedProduct set to ALLOWED"
/// (`smithy_query query="doc" shape="UpdateProvisionedProduct"`).
pub const CONSTRAINT_TYPE_RESOURCE_UPDATE: &str = "RESOURCE_UPDATE";

/// The `TagUpdateOnProvisionedProduct` value that allows those updates.
pub const TAG_UPDATE_ALLOWED: &str = "ALLOWED";

/// The value that does not, which is what a launch carrying no such constraint reports:
/// tag updates are allowed only where a constraint says so.
pub const TAG_UPDATE_NOT_ALLOWED: &str = "NOT_ALLOWED";

/// Whether a provisioned product launched through the launch `constraints` govern may have
/// its tags updated: [`TAG_UPDATE_ALLOWED`] where a `RESOURCE_UPDATE` constraint of the
/// launch says so, and [`TAG_UPDATE_NOT_ALLOWED`] otherwise.
///
/// The constraint's `Parameters` document is the administrator's own, stored as the create
/// supplied it, and the value is read out of the `Properties` member every versioned
/// parameter document carries its values under — the same reading a `STACKSET` constraint's
/// accounts and Regions are read through.
pub fn tag_update_on_provisioned_product<'a>(
    constraints: impl IntoIterator<Item = &'a Constraint>,
) -> &'static str {
    let allowed = constraints
        .into_iter()
        .filter(|constraint| constraint.constraint_type == CONSTRAINT_TYPE_RESOURCE_UPDATE)
        .filter_map(|constraint| {
            ::serde_json::from_str::<::serde_json::Value>(&constraint.parameters).ok()
        })
        .filter_map(|document| {
            document
                .get(super::constraint_parameters::PROPERTIES_MEMBER)
                .and_then(|properties| properties.get(TAG_UPDATE_MEMBER))
                .and_then(::serde_json::Value::as_str)
                .map(str::to_string)
        })
        .any(|stated| stated == TAG_UPDATE_ALLOWED);
    if allowed {
        TAG_UPDATE_ALLOWED
    } else {
        TAG_UPDATE_NOT_ALLOWED
    }
}

/// The member of a `RESOURCE_UPDATE` constraint's `Properties` that carries the value.
const TAG_UPDATE_MEMBER: &str = "TagUpdateOnProvisionedProduct";

#[cfg(test)]
mod tests {
    use super::*;

    /// A template declaring one parameter per CONSTRAINT the declaration can state, one
    /// output with a description and one without, a description and a format version.
    fn template() -> &'static str {
        r#"{
            "AWSTemplateFormatVersion": "2010-09-09",
            "Description": "A product version under test",
            "Parameters": {
                "Size": {"Type": "Number", "MinValue": 1, "MaxValue": 5, "Default": "2"},
                "Name": {
                    "Type": "String",
                    "MinLength": 3,
                    "MaxLength": 12,
                    "AllowedPattern": "[a-z]+",
                    "ConstraintDescription": "lowercase letters only"
                },
                "Tier": {"Type": "String", "AllowedValues": ["gold", "silver"]},
                "Plain": {"Type": "String", "NoEcho": true}
            },
            "Resources": {"Data": {"Type": "AWS::S3::Bucket"}},
            "Outputs": {
                "MarkerName": {"Value": "name", "Description": "Name of the stored parameter"},
                "MarkerKind": {"Value": "kind"}
            }
        }"#
    }

    /// RULE: every `ParameterConstraints` member a declaration states is reported, as the
    /// value the template states for it, and the parameters are reported in the order the
    /// template BODY declares them.
    #[test]
    fn a_parameters_constraints_are_the_ones_its_declaration_states() {
        let body = template();
        let declared = declared_template(body).expect("the template reads");
        let reported = provisioning_artifact_parameters(body, &declared);
        // The template declares its parameters OUT of alphabetical order, so a projection
        // that reports them in the order the parsed document holds them (sorted) fails this.
        let order: Vec<&str> = reported
            .iter()
            .filter_map(|parameter| parameter.parameter_key.as_deref())
            .collect();
        assert_eq!(
            order,
            vec!["Size", "Name", "Tier", "Plain"],
            "case \"a template declaring its parameters out of alphabetical order\": expected \
             the declared order, got {order:?}"
        );
        // One row per parameter of the template, differing along WHICH constraints the
        // declaration states: numeric bounds, string bounds with a pattern and a clause,
        // allowed values, and none at all.
        /// What one parameter's declaration states, as the launch must report it.
        struct Row {
            case: &'static str,
            key: &'static str,
            allowed_values: &'static [&'static str],
            allowed_pattern: Option<&'static str>,
            constraint_description: Option<&'static str>,
            min_length: Option<&'static str>,
            max_length: Option<&'static str>,
            min_value: Option<&'static str>,
            max_value: Option<&'static str>,
        }
        let rows = [
            Row {
                case: "a numeric parameter with value bounds",
                key: "Size",
                allowed_values: &[],
                allowed_pattern: None,
                constraint_description: None,
                min_length: None,
                max_length: None,
                min_value: Some("1"),
                max_value: Some("5"),
            },
            Row {
                case: "a string parameter with length bounds, a pattern and a clause",
                key: "Name",
                allowed_values: &[],
                allowed_pattern: Some("[a-z]+"),
                constraint_description: Some("lowercase letters only"),
                min_length: Some("3"),
                max_length: Some("12"),
                min_value: None,
                max_value: None,
            },
            Row {
                case: "a parameter stating allowed values",
                key: "Tier",
                allowed_values: &["gold", "silver"],
                allowed_pattern: None,
                constraint_description: None,
                min_length: None,
                max_length: None,
                min_value: None,
                max_value: None,
            },
            Row {
                case: "a parameter stating no constraint at all",
                key: "Plain",
                allowed_values: &[],
                allowed_pattern: None,
                constraint_description: None,
                min_length: None,
                max_length: None,
                min_value: None,
                max_value: None,
            },
        ];
        for Row {
            case,
            key,
            allowed_values,
            allowed_pattern,
            constraint_description,
            min_length,
            max_length,
            min_value,
            max_value,
        } in rows
        {
            let parameter = reported
                .iter()
                .find(|parameter| parameter.parameter_key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("case {case:?}: no parameter {key} in {reported:?}"));
            let constraints = parameter
                .parameter_constraints
                .as_ref()
                .unwrap_or_else(|| panic!("case {case:?}: no constraints on {parameter:?}"));
            let expected: Vec<String> =
                allowed_values.iter().map(|value| value.to_string()).collect();
            assert_eq!(
                constraints.allowed_values.as_deref().unwrap_or_default(),
                expected.as_slice(),
                "case {case:?}: expected allowed values {expected:?}, got {constraints:?}"
            );
            let stated = (
                constraints.allowed_pattern.as_deref(),
                constraints.constraint_description.as_deref(),
                constraints.min_length.as_deref(),
                constraints.max_length.as_deref(),
                constraints.min_value.as_deref(),
                constraints.max_value.as_deref(),
            );
            assert_eq!(
                stated,
                (
                    allowed_pattern,
                    constraint_description,
                    min_length,
                    max_length,
                    min_value,
                    max_value
                ),
                "case {case:?}: expected the constraints the declaration states, got \
                 {constraints:?}"
            );
        }
    }

    /// RULE: a launch reports one output key per output the template declares, with the
    /// description that declaration carries, in the order the template BODY declares them.
    ///
    /// The template under test declares its outputs OUT of alphabetical order, so a
    /// projection that reports them in the order the parsed document holds them (sorted)
    /// fails this rather than agreeing with itself.
    #[test]
    fn the_output_keys_are_the_templates_own_outputs_in_declaration_order() {
        let body = template();
        let declared = declared_template(body).expect("the template reads");
        let reported: Vec<(Option<String>, Option<String>)> =
            provisioning_artifact_output_keys(body, &declared)
                .into_iter()
                .map(|output| (output.key, output.description))
                .collect();
        let expected = vec![
            (
                Some("MarkerName".to_string()),
                Some("Name of the stored parameter".to_string()),
            ),
            (Some("MarkerKind".to_string()), None),
        ];
        assert_eq!(
            reported, expected,
            "case \"a template declaring two outputs out of alphabetical order\": expected \
             {expected:?}, got {reported:?}"
        );

        // The same rule for a YAML body, whose declared order is read off the event stream
        // rather than the JSON reading: the spelling of the body does not change the order.
        let yaml = "Outputs:\n  Zone:\n    Value: one\n    Description: the zone\n  \
                    Bucket:\n    Value: two\nResources:\n  Data:\n    Type: AWS::S3::Bucket\n";
        let declared = declared_template(yaml).expect("the YAML template reads");
        let reported: Vec<Option<String>> = provisioning_artifact_output_keys(yaml, &declared)
            .into_iter()
            .map(|output| output.key)
            .collect();
        assert_eq!(
            reported,
            vec![Some("Zone".to_string()), Some("Bucket".to_string())],
            "case \"a YAML template declaring two outputs out of alphabetical order\": got \
             {reported:?}"
        );
    }

    /// RULE: a launch's usage instructions are read from the version's own template and
    /// from the constraints stored on the launch — the rules it states, the format version
    /// in force, its description, and whether tag updates are allowed.
    #[test]
    fn the_usage_instructions_are_read_from_the_template() {
        let body = template();
        let declared = declared_template(body).expect("the template reads");
        let reported: Vec<(String, String)> =
            usage_instructions(body, &declared, TAG_UPDATE_NOT_ALLOWED)
                .into_iter()
                .map(|instruction| {
                    (
                        instruction.r#type.unwrap_or_default(),
                        instruction.value.unwrap_or_default(),
                    )
                })
                .collect();
        let expected = vec![
            ("rules".to_string(), "{}".to_string()),
            ("version".to_string(), "2010-09-09".to_string()),
            (
                "description".to_string(),
                "A product version under test".to_string(),
            ),
            (
                "tagUpdateOnProvisionedProduct".to_string(),
                "NOT_ALLOWED".to_string(),
            ),
        ];
        assert_eq!(
            reported, expected,
            "case \"a template stating no rules\": expected {expected:?}, got {reported:?}"
        );

        // A template that states rules reports THOSE rules, and one that carries no
        // description reports no description instruction.
        let ruled = r#"{"Rules": {"Small": {"Assertions": []}}, "Resources": {}}"#;
        let declared = declared_template(ruled).expect("the template reads");
        let reported: Vec<(String, String)> = usage_instructions(ruled, &declared, TAG_UPDATE_ALLOWED)
            .into_iter()
            .map(|instruction| {
                (
                    instruction.r#type.unwrap_or_default(),
                    instruction.value.unwrap_or_default(),
                )
            })
            .collect();
        let types: Vec<&str> = reported.iter().map(|(kind, _)| kind.as_str()).collect();
        assert_eq!(
            types,
            vec!["rules", "version", "tagUpdateOnProvisionedProduct"],
            "case \"a template with rules and no description\": expected no description \
             instruction, got {reported:?}"
        );
        let rules = reported
            .iter()
            .find(|(kind, _)| kind == "rules")
            .map(|(_, value)| value.clone())
            .unwrap_or_default();
        assert!(
            rules.contains("Small") && rules.contains("Assertions"),
            "case \"a template with rules\": expected the stated rules, got {rules:?}"
        );
        let tag_update = reported
            .iter()
            .find(|(kind, _)| kind == "tagUpdateOnProvisionedProduct")
            .map(|(_, value)| value.clone())
            .unwrap_or_default();
        assert_eq!(
            tag_update, TAG_UPDATE_ALLOWED,
            "case \"a launch whose constraint allows tag updates\": expected \
             {TAG_UPDATE_ALLOWED}, got {tag_update:?}"
        );
    }

    /// RULE: tag updates are allowed exactly where a `RESOURCE_UPDATE` constraint of the
    /// launch says so.
    #[test]
    fn tag_updates_are_allowed_only_where_a_constraint_says_so() {
        /// One constraint of a launch, as the store holds it.
        fn constraint(constraint_type: &str, parameters: &str) -> Constraint {
            Constraint {
                id: "cons-1".to_string(),
                constraint_type: constraint_type.to_string(),
                description: None,
                parameters: parameters.to_string(),
                portfolio_id: "port-1".to_string(),
                product_id: "prod-1".to_string(),
                available_at: ::std::time::SystemTime::now(),
            }
        }
        let allowed = r#"{"Version":"2.0","Properties":{"TagUpdateOnProvisionedProduct":"ALLOWED"}}"#;
        let refused =
            r#"{"Version":"2.0","Properties":{"TagUpdateOnProvisionedProduct":"NOT_ALLOWED"}}"#;
        // Rows differ along which constraints the launch carries and what each states.
        let rows: &[(&str, Vec<Constraint>, &str)] = &[
            ("no constraints at all", Vec::new(), TAG_UPDATE_NOT_ALLOWED),
            (
                "a resource-update constraint allowing updates",
                vec![constraint(CONSTRAINT_TYPE_RESOURCE_UPDATE, allowed)],
                TAG_UPDATE_ALLOWED,
            ),
            (
                "a resource-update constraint refusing updates",
                vec![constraint(CONSTRAINT_TYPE_RESOURCE_UPDATE, refused)],
                TAG_UPDATE_NOT_ALLOWED,
            ),
            (
                "another constraint type stating the member",
                vec![constraint("LAUNCH", allowed)],
                TAG_UPDATE_NOT_ALLOWED,
            ),
            (
                "a document that is not a parameter document",
                vec![constraint(CONSTRAINT_TYPE_RESOURCE_UPDATE, "not json")],
                TAG_UPDATE_NOT_ALLOWED,
            ),
            (
                "one refusing constraint beside one allowing it",
                vec![
                    constraint(CONSTRAINT_TYPE_RESOURCE_UPDATE, refused),
                    constraint(CONSTRAINT_TYPE_RESOURCE_UPDATE, allowed),
                ],
                TAG_UPDATE_ALLOWED,
            ),
        ];
        for (case, constraints, expected) in rows {
            let answered = tag_update_on_provisioned_product(constraints.iter());
            assert_eq!(
                answered, *expected,
                "case {case:?}: expected {expected}, got {answered}"
            );
        }
    }
}
