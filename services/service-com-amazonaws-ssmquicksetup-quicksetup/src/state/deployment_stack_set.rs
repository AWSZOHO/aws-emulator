// SPDX-License-Identifier: CC0-1.0

//! The CloudFormation STACK SET one configuration definition's deployment IS: its own
//! concern, so its own module.
//!
//! ## The rule this module implements
//!
//! Quick Setup does not deploy a configuration definition itself: it deploys it as a
//! CloudFormation STACK SET. That is what the two members of a definition that name IAM
//! roles are for — `LocalDeploymentAdministrationRoleArn`, "The ARN of the IAM role used
//! to administrate local configuration deployments", and
//! `LocalDeploymentExecutionRoleName`, "The name of the IAM role used to deploy local
//! configurations" (`smithy_query(query="shape", shape="ConfigurationDefinition")`) —
//! because those are exactly the two roles a SELF-MANAGED stack set is administered and
//! executed with. So a definition this service reports as deployed is one CloudFormation
//! holds a stack set for, and a manager this service tears down takes its stack sets with
//! it:
//!
//! * a definition deployed LOCALLY ([`super::deploys_locally`]) is a stack set with
//!   self-managed permissions, administered by the role the definition names and executed
//!   under the per-account role name it names;
//! * one deployed through an organization names neither role — the accounts it reaches are
//!   not this account — so it is a stack set with service-managed permissions, whose roles
//!   StackSets owns;
//! * both are the same resource of the same owning service, created, updated and deleted
//!   by calling CloudFormation's own control plane over the in-process callback — so what
//!   a client reads back through `ListStackSets` and `DescribeStackSet` is CloudFormation's
//!   own record and not a second copy of it kept here.
//!
//! That is what makes a deployment this service reports as `SUCCEEDED` falsifiable: a
//! stack set CloudFormation REFUSES is a deployment that did not happen, which the
//! deployment's own status then reports ([`StackSetOutcome::Refused`]) instead of walking
//! on to its success.
//!
//! ## What the stack set deploys
//!
//! The template a Quick Setup configuration type deploys is AWS-owned — Systems Manager
//! publishes it as the `-CFN-*` document beside the `QuickSetup` document that defines the
//! type — and no API of either service publishes its BODY, so nothing here claims to be
//! that body. What the stack set carries instead is the one thing the request itself
//! states: the State Manager association through which the configuration this definition
//! declares is applied to the nodes it targets — the configuration type's own document,
//! under the stack set's own name, over the tag targeting the definition's parameters name
//! ([`template_body`]). A client reading the stack set back therefore sees which
//! configuration was deployed and where, and this service invents no resource it cannot
//! account for.
//!
//! ## An emulator assembled without CloudFormation
//!
//! One case is left unjudged, because it is about this emulator rather than about the
//! deployment: a request reaching an emulator that carries no CloudFormation at all cannot
//! be answered about a stack set either way ([`StackSetOutcome::Unasked`]), so the
//! deployment is left exactly as the clock has it. That is the absence of the asking
//! capability, not evidence that the deployment failed — the same reading
//! [`super::local_administration_role`] gives an engine carrying no IAM store.

use ::aws_sdk_cloudformation::error::ProvideErrorMetadata;
use ::serde_json::{json, Map, Value};

use super::{ConfigurationDefinitionRecord, ConfigurationParameters};

/// CloudFormation's signing name, which is how the callback routes a call to it.
const CLOUDFORMATION_SIGNING_NAME: &str = "cloudformation";

/// The prefix every stack set Quick Setup owns is named with, so the stack sets of one
/// account that belong to this service are recognisable as its own.
pub const STACK_SET_NAME_PREFIX: &str = "AWS-QuickSetup-";

/// The prefix a configuration `Type` carries before the configuration's own name
/// (`AWSQuickSetupType-SSMHostMgmt` and the rest of [`super::QUICK_SETUP_TYPE_CATALOG`]),
/// which the stack set's name carries without it.
const TYPE_NAME_PREFIX: &str = "AWSQuickSetupType-";

/// The longest a stack set name may be, and so the bound the part of it taken from the
/// configuration type is held to.
///
/// `CreateStackSetInput$StackSetName` documents it: "A stack name can contain only
/// alphanumeric characters (case-sensitive) and hyphens. It must start with an alphabetic
/// character and can't be longer than 128 characters." `Type` admits 200 characters
/// (`^[a-zA-Z0-9_\-.:/]{3,200}$`), so the name built from one is held to this.
const MAX_STACK_SET_NAME: usize = 128;

/// The `PermissionModel` a LOCAL deployment's stack set carries: "With self-managed
/// permissions, you must create the administrator and execution roles required to deploy
/// to target accounts", which are the two roles a definition that deploys locally names.
pub const PERMISSION_MODEL_SELF_MANAGED: &str = "SELF_MANAGED";

/// The `PermissionModel` an ORGANIZATION deployment's stack set carries: "With
/// service-managed permissions, StackSets automatically creates the IAM roles required to
/// deploy to accounts managed by Organizations" — which is why such a definition names no
/// role of its own.
pub const PERMISSION_MODEL_SERVICE_MANAGED: &str = "SERVICE_MANAGED";

/// The error code CloudFormation answers a stack set it already holds the name of with,
/// which for this service is the stack set of a definition being deployed AGAIN: the
/// deployment is then applied to that stack set rather than refused.
const NAME_ALREADY_EXISTS: &str = "NameAlreadyExistsException";

/// The `AWSTemplateFormatVersion` a template this service submits declares: the one format
/// version CloudFormation publishes.
const TEMPLATE_FORMAT_VERSION: &str = "2010-09-09";

/// The logical id and type of the one resource the stack set's template declares.
const ASSOCIATION_LOGICAL_ID: &str = "QuickSetupConfiguration";
const ASSOCIATION_RESOURCE_TYPE: &str = "AWS::SSM::Association";

/// The `Parameters` keys naming the tag the configuration's nodes carry: "The tag key
/// assigned to the instances you want to target" and "The value of the tag key assigned to
/// the instances you want to target" (`smithy_query(query="doc",
/// shape="ConfigurationDefinitionInput", member="Parameters")`).
const PARAMETER_TARGET_TAG_KEY: &str = "TargetTagKey";
const PARAMETER_TARGET_TAG_VALUE: &str = "TargetTagValue";

/// How a Systems Manager target names a TAG the nodes it covers carry: the `tag:` prefix
/// before the tag's own key, which is the form `Target$Key` takes for one
/// (`smithy_query(query="doc", shape="Target", member="Key")` of AWS Systems Manager).
const TAG_TARGET_KEY_PREFIX: &str = "tag:";

/// What CloudFormation answered when this service asked it to carry a change of the stack
/// set a deployment is implemented by out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StackSetOutcome {
    /// CloudFormation carried it out: it holds the stack set the deployment asked for, or
    /// no longer holds the one the teardown asked it to remove.
    Carried,
    /// CloudFormation REFUSED it, with the reason it gave — the code it answered and the
    /// message beside it, neither of them worded here.
    Refused(String),
    /// CloudFormation could not be asked at all (see the module docs): nothing is known
    /// about the stack set, so nothing about the deployment is decided by this.
    Unasked,
}

/// The name of the stack set `definition`'s deployment is implemented by.
///
/// Composed of this service's own prefix, the configuration type's name and the id this
/// service assigned the definition, so it names ONE definition's deployment and is the same
/// name every call about that deployment resolves: the create that makes the stack set, the
/// deployment that updates it and the teardown that removes it. Every part comes from the
/// request and from what this service minted for it, and the whole is held to the form
/// CloudFormation documents for a stack set name — only letters, digits and hyphens, after
/// a letter, inside [`MAX_STACK_SET_NAME`].
pub fn stack_set_name(definition: &ConfigurationDefinitionRecord) -> String {
    let id = name_characters(&definition.id);
    // Taken rather than sliced, so the bound holds for whatever the type carries: there is
    // no index into caller-supplied text here to get wrong.
    let room = MAX_STACK_SET_NAME.saturating_sub(STACK_SET_NAME_PREFIX.len() + id.len() + 1);
    let named: String = type_name(&definition.type_).chars().take(room).collect();
    format!("{STACK_SET_NAME_PREFIX}{named}-{id}")
}

/// The configuration type's own name as a stack set name may carry it: the type without the
/// prefix every published type shares, reduced to the characters a stack set name admits.
fn type_name(type_: &str) -> String {
    name_characters(type_.strip_prefix(TYPE_NAME_PREFIX).unwrap_or(type_))
}

/// `value` with every character a stack set name may not carry dropped.
fn name_characters(value: &str) -> String {
    value
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
}

/// The `Description` the stack set carries: which configuration, at which published
/// version, it deploys. Nothing of the request's own beyond the definition's type and
/// version, both of which a read of the definition reports anyway.
pub fn stack_set_description(definition: &ConfigurationDefinitionRecord) -> String {
    match definition.type_version.as_deref() {
        Some(version) => format!(
            "AWS Systems Manager Quick Setup configuration {} {version}",
            definition.type_
        ),
        None => format!(
            "AWS Systems Manager Quick Setup configuration {}",
            definition.type_
        ),
    }
}

/// The template the stack set deploys: the State Manager association that applies this
/// configuration to the nodes the definition targets (see the module docs for why that is
/// what it carries and not an AWS-owned body no API publishes).
///
/// The association runs the configuration type's own document — the document Systems
/// Manager publishes under the very name `Type` carries — under the stack set's own name,
/// and covers the nodes carrying the tag the definition's parameters name. A definition
/// whose parameters name no tag targeting states no target here either: a target this
/// service made up is a target the configuration was never given.
pub fn template_body(definition: &ConfigurationDefinitionRecord) -> String {
    let mut properties = Map::new();
    properties.insert("Name".to_string(), Value::String(definition.type_.clone()));
    properties.insert(
        "AssociationName".to_string(),
        Value::String(stack_set_name(definition)),
    );
    if let Some(targets) = tag_targets(&*definition.parameters) {
        properties.insert("Targets".to_string(), targets);
    }
    json!({
        "AWSTemplateFormatVersion": TEMPLATE_FORMAT_VERSION,
        "Description": stack_set_description(definition),
        "Resources": {
            ASSOCIATION_LOGICAL_ID: {
                "Type": ASSOCIATION_RESOURCE_TYPE,
                "Properties": Value::Object(properties),
            },
        },
    })
    .to_string()
}

/// The Systems Manager targets a definition holding `parameters` names, or `None` when its
/// parameters name no tag targeting at all.
fn tag_targets<P: ConfigurationParameters + ?Sized>(parameters: &P) -> Option<Value> {
    let key = parameters
        .parameter(PARAMETER_TARGET_TAG_KEY)
        .map(str::trim)
        .filter(|key| !key.is_empty())?;
    let values = super::comma_separated(parameters.parameter(PARAMETER_TARGET_TAG_VALUE));
    Some(json!([{
        "Key": format!("{TAG_TARGET_KEY_PREFIX}{key}"),
        "Values": values,
    }]))
}

/// Deploy every definition of `definitions` as its own stack set, answering the reason
/// CloudFormation refused where it refused one of them and `None` where it refused none.
///
/// One definition is one stack set, so a manager carrying several deploys several; a
/// refusal of any of them is a deployment that did not happen, and the first reason given
/// is what the deployment reports. The calls are made with no store lock held (the caller
/// is what releases it), one definition at a time, and the list is bounded where it is
/// written ([`super::MAX_CONFIGURATION_DEFINITIONS`]).
pub async fn deploy_definitions(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    definitions: &[ConfigurationDefinitionRecord],
) -> Option<String> {
    let mut refused: Option<String> = None;
    for definition in definitions {
        if let StackSetOutcome::Refused(why) = deploy(ctx, region, definition).await {
            refused.get_or_insert(why);
        }
    }
    refused
}

/// Remove the stack set of every definition of `definitions`, answering the reason
/// CloudFormation refused where it refused one of them.
///
/// The counterpart of [`deploy_definitions`], under the same bound and with the same lock
/// discipline: a teardown removes exactly the stack sets the deployment created.
pub async fn withdraw_definitions(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    definitions: &[ConfigurationDefinitionRecord],
) -> Option<String> {
    let mut refused: Option<String> = None;
    for definition in definitions {
        if let StackSetOutcome::Refused(why) = withdraw(ctx, region, definition).await {
            refused.get_or_insert(why);
        }
    }
    refused
}

/// Deploy `definition` as its stack set: create it where CloudFormation holds none under
/// that name, and apply the definition's current template and roles to the one it holds
/// where it does — so a definition deployed again is the same stack set brought up to date
/// rather than a second one.
pub async fn deploy(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    definition: &ConfigurationDefinitionRecord,
) -> StackSetOutcome {
    let name = stack_set_name(definition);
    let template = template_body(definition);
    let description = stack_set_description(definition);
    let local = super::deploys_locally(&*definition.parameters);
    let cloudformation = cloudformation(ctx, region);
    let mut request = cloudformation
        .create_stack_set()
        .stack_set_name(&name)
        .description(&description)
        .template_body(&template)
        .permission_model(permission_model(local));
    if local {
        request = request
            .set_administration_role_arn(definition.local_deployment_administration_role_arn.clone())
            .set_execution_role_name(definition.local_deployment_execution_role_name.clone());
    }
    let error = match request.send().await {
        Ok(_) => return StackSetOutcome::Carried,
        Err(error) => error,
    };
    match answered_code(&error) {
        None => unasked(&name, "create the stack set"),
        Some(code) if code != NAME_ALREADY_EXISTS => StackSetOutcome::Refused(refusal(&error)),
        // The stack set is already there, which is what a definition being deployed AGAIN
        // finds: what the deployment now says is applied to it.
        Some(_) => {
            let mut update = cloudformation
                .update_stack_set()
                .stack_set_name(&name)
                .description(&description)
                .template_body(&template)
                .permission_model(permission_model(local));
            if local {
                update = update
                    .set_administration_role_arn(
                        definition.local_deployment_administration_role_arn.clone(),
                    )
                    .set_execution_role_name(
                        definition.local_deployment_execution_role_name.clone(),
                    );
            }
            match update.send().await {
                Ok(_) => StackSetOutcome::Carried,
                Err(error) => match answered_code(&error) {
                    None => unasked(&name, "update the stack set"),
                    Some(_) => StackSetOutcome::Refused(refusal(&error)),
                },
            }
        }
    }
}

/// Remove the stack set `definition`'s deployment was implemented by, which is what tearing
/// that deployment down means: the configuration it deployed is no longer deployed
/// anywhere, so the stack set that deployed it is gone too.
///
/// A stack set CloudFormation no longer holds is already in the state this asks for, which
/// is how its own delete answers one.
pub async fn withdraw(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    definition: &ConfigurationDefinitionRecord,
) -> StackSetOutcome {
    let name = stack_set_name(definition);
    match cloudformation(ctx, region)
        .delete_stack_set()
        .stack_set_name(&name)
        .send()
        .await
    {
        Ok(_) => StackSetOutcome::Carried,
        Err(error) => match answered_code(&error) {
            None => unasked(&name, "delete the stack set"),
            Some(_) => StackSetOutcome::Refused(refusal(&error)),
        },
    }
}

/// The `PermissionModel` a deployment of this kind is carried out under.
fn permission_model(local: bool) -> ::aws_sdk_cloudformation::types::PermissionModels {
    ::aws_sdk_cloudformation::types::PermissionModels::from(if local {
        PERMISSION_MODEL_SELF_MANAGED
    } else {
        PERMISSION_MODEL_SERVICE_MANAGED
    })
}

/// The error CODE CloudFormation answered with, and `None` when the answer carries none at
/// all — which is what an emulator assembled without CloudFormation leaves behind, since
/// nothing of that service answered about the stack set (see the module docs).
fn answered_code<E, R>(error: &::aws_sdk_cloudformation::error::SdkError<E, R>) -> Option<&str>
where
    ::aws_sdk_cloudformation::error::SdkError<E, R>: ProvideErrorMetadata,
{
    ProvideErrorMetadata::code(error).filter(|code| !code.is_empty())
}

/// The reason CloudFormation gave for refusing, as it worded it: the code it answered and
/// the message beside it, neither restated here.
fn refusal<E, R>(error: &::aws_sdk_cloudformation::error::SdkError<E, R>) -> String
where
    ::aws_sdk_cloudformation::error::SdkError<E, R>: ProvideErrorMetadata,
{
    let code = ProvideErrorMetadata::code(error).unwrap_or_default();
    match ProvideErrorMetadata::message(error) {
        Some(message) => format!("{code}: {message}"),
        None => code.to_string(),
    }
}

/// The outcome of a call nothing of CloudFormation answered, reported to an operator
/// because an emulator assembled without that service deploys no stack set for anybody.
fn unasked(stack_set_name: &str, asked_for: &str) -> StackSetOutcome {
    ::tracing::debug!(
        stack_set = stack_set_name,
        asked_for,
        "this emulator answered nothing about the stack set a Quick Setup deployment is \
         implemented by"
    );
    StackSetOutcome::Unasked
}

/// A CloudFormation client over the in-process callback into this same emulator, addressed
/// to `region`'s endpoint — the control plane of the service that OWNS a stack set.
///
/// The transport is in-process, so there is nothing to retry, time out or watch for a
/// stalled stream, and the credentials the callback hands over are used directly rather
/// than cached.
fn cloudformation(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> ::aws_sdk_cloudformation::Client {
    let config = ::aws_sdk_cloudformation::Config::builder()
        .behavior_version(::aws_sdk_cloudformation::config::BehaviorVersion::latest())
        .region(::aws_sdk_cloudformation::config::Region::new(
            region.to_string(),
        ))
        .endpoint_url(format!(
            "https://{CLOUDFORMATION_SIGNING_NAME}.{region}.amazonaws.com"
        ))
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .http_client(ctx.callback().http_client())
        .retry_config(::aws_sdk_cloudformation::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_cloudformation::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_cloudformation::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_cloudformation::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_cloudformation::Client::from_conf(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One definition, as the store holds it.
    fn definition(
        id: &str,
        type_: &str,
        version: Option<&str>,
        parameters: &[(&str, &str)],
    ) -> ConfigurationDefinitionRecord {
        ConfigurationDefinitionRecord {
            id: id.to_string(),
            type_: type_.to_string(),
            type_version: version.map(str::to_string),
            parameters: ::std::sync::Arc::new(
                parameters
                    .iter()
                    .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                    .collect(),
            ),
            local_deployment_execution_role_name: None,
            local_deployment_administration_role_arn: None,
        }
    }

    /// RULE: the stack set a definition's deployment is implemented by is named for this
    /// service, the configuration type and the id this service assigned the definition —
    /// held to the form CloudFormation documents for a stack set name whatever the type
    /// says.
    ///
    /// The rows differ along what the rule generalises over: which published type the
    /// definition deploys, whether the type carries the prefix every published one shares,
    /// which characters outside the admitted set the type carries, and how long it is.
    #[test]
    fn a_deployments_stack_set_is_named_for_its_type_and_definition() {
        struct Row {
            case: &'static str,
            type_: &'static str,
            id: &'static str,
            expected: &'static str,
        }
        let rows = [
            Row {
                case: "a published type of the catalog",
                type_: "AWSQuickSetupType-SSMHostMgmt",
                id: "a1b2c",
                expected: "AWS-QuickSetup-SSMHostMgmt-a1b2c",
            },
            Row {
                case: "another published type",
                type_: "AWSQuickSetupType-PatchPolicy",
                id: "9zzz0",
                expected: "AWS-QuickSetup-PatchPolicy-9zzz0",
            },
            Row {
                case: "a type the published prefix is not part of",
                type_: "SSMHostMgmt",
                id: "a1b2c",
                expected: "AWS-QuickSetup-SSMHostMgmt-a1b2c",
            },
            Row {
                case: "a type carrying characters a stack set name may not",
                type_: "AWSQuickSetupType-CFG_Recording.v2:beta/one",
                id: "a1b2c",
                expected: "AWS-QuickSetup-CFGRecordingv2betaone-a1b2c",
            },
            Row {
                // `Type` admits 200 characters, a stack set name 128.
                case: "a type longer than a stack set name may be",
                type_: "AWSQuickSetupType-ABCDEFGHIJKLMNOPQRSTUVWXYZABCDEFGHIJKLMNOPQRSTUVWXYZ\
                        ABCDEFGHIJKLMNOPQRSTUVWXYZABCDEFGHIJKLMNOPQRSTUVWXYZABCDEFGHIJKLMNOPQRS\
                        TUVWXYZ",
                id: "a1b2c",
                expected: "AWS-QuickSetup-ABCDEFGHIJKLMNOPQRSTUVWXYZABCDEFGHIJKLMNOPQRSTUVWXYZ\
                           ABCDEFGHIJKLMNOPQRSTUVWXYZABCDEFGHIJKLMNOPQRSTUVWXYZABC-a1b2c",
            },
        ];
        for row in rows {
            let actual = stack_set_name(&definition(row.id, row.type_, None, &[]));
            assert_eq!(
                actual, row.expected,
                "case {:?}: expected {:?}, got {actual:?}",
                row.case, row.expected
            );
            assert!(
                actual.len() <= MAX_STACK_SET_NAME
                    && actual.starts_with(|c: char| c.is_ascii_alphabetic())
                    && actual
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '-'),
                "case {:?}: {actual:?} is not a name CloudFormation admits",
                row.case
            );
        }
    }

    /// RULE: the template the stack set deploys declares the State Manager association
    /// that applies the configuration this definition declares — the type's own document,
    /// under the stack set's name — over the tag targeting the definition's parameters
    /// name, and over no target they do not.
    ///
    /// The rows differ along whether the parameters name tag targeting at all, how many
    /// values the tag names, and whether the definition carries a published version.
    #[test]
    fn the_template_declares_the_configurations_association() {
        struct Row {
            case: &'static str,
            parameters: &'static [(&'static str, &'static str)],
            version: Option<&'static str>,
            targets: Option<Value>,
        }
        let rows = [
            Row {
                case: "a definition naming no tag targeting",
                parameters: &[("TargetAccounts", "000000000000")],
                version: Some("5.3"),
                targets: None,
            },
            Row {
                case: "one targeting a single tag value",
                parameters: &[("TargetTagKey", "Env"), ("TargetTagValue", "prod")],
                version: Some("1.0"),
                targets: Some(json!([{"Key": "tag:Env", "Values": ["prod"]}])),
            },
            Row {
                case: "one targeting several values of one tag",
                parameters: &[
                    ("TargetTagKey", "Env"),
                    ("TargetTagValue", "prod, staging ,prod"),
                ],
                version: None,
                targets: Some(json!([{"Key": "tag:Env", "Values": ["prod", "staging"]}])),
            },
            Row {
                case: "one whose tag key is written empty",
                parameters: &[("TargetTagKey", "  "), ("TargetTagValue", "prod")],
                version: Some("2.0"),
                targets: None,
            },
        ];
        for row in rows {
            let record = definition(
                "a1b2c",
                "AWSQuickSetupType-SSMHostMgmt",
                row.version,
                row.parameters,
            );
            let body: Value = ::serde_json::from_str(&template_body(&record))
                .expect("the template this service submits is a JSON document");
            let declared = &body["Resources"][ASSOCIATION_LOGICAL_ID];
            assert_eq!(
                declared["Type"].as_str(),
                Some(ASSOCIATION_RESOURCE_TYPE),
                "case {:?}: expected the association resource, got {body}",
                row.case
            );
            assert_eq!(
                declared["Properties"]["Name"].as_str(),
                Some(record.type_.as_str()),
                "case {:?}: expected the configuration type's own document, got {body}",
                row.case
            );
            assert_eq!(
                declared["Properties"]["AssociationName"].as_str(),
                Some(stack_set_name(&record).as_str()),
                "case {:?}: expected the stack set's own name, got {body}",
                row.case
            );
            let actual = declared["Properties"].get("Targets").cloned();
            assert_eq!(
                actual, row.targets,
                "case {:?}: expected targets {:?}, got {actual:?}",
                row.case, row.targets
            );
            assert_eq!(
                body["Description"].as_str(),
                Some(stack_set_description(&record).as_str()),
                "case {:?}: expected the configuration's own description, got {body}",
                row.case
            );
        }
    }
}
