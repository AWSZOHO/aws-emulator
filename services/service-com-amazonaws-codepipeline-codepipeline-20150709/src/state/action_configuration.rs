// SPDX-License-Identifier: CC0-1.0

//! What the CONFIGURATION of one declared action is held to, and which pipeline type that
//! action's type can run in.
//!
//! Split out of [`super::action_type_resolution`] so one file holds one concern (and so
//! neither file grows past the project's file-length limit); every name stays re-exported
//! from `crate::state`, which is where the handlers reach it. Both rules below are applied
//! by the ONE declaration validator every operation that takes a `PipelineDeclaration`
//! runs ([`super::validate_declaration`]), so `CreatePipeline` and `UpdatePipeline` judge a
//! declaration alike.
//!
//! # The parameter table an action type publishes IS its configuration
//!
//! `ActionConfigurationProperty$name` is "[t]he name of the action configuration
//! property", the key an action's `configuration` map carries it under, and `$required` is
//! "[w]hether the configuration property is a required value"
//! (`smithy_query query="shape" shape="ActionConfigurationProperty"`). For an action type
//! the SERVICE publishes, that table is closed — it is what `ListActionTypes` and
//! `GetActionType` report for the provider ([`super::BUILT_IN_ACTION_TYPES`]) — so a
//! declaration of such an action:
//!
//! * may name only keys the table carries: a key it does not is a parameter the provider
//!   has no meaning for, which the action would silently ignore
//!   ([`unknown_action_configuration_message`]);
//! * must name every key the table marks required: a parameter the provider cannot run
//!   without ([`super::missing_action_configuration_message`], the sentence a stage
//!   condition's rule declaration is judged by too).
//!
//! The same two laws are already stated over a stage condition's rules
//! ([`super::validate_rule_declarations`]); this is them over the action declarations
//! themselves.
//!
//! Neither law touches an action type whose catalog is OPEN — a `Custom` registration of
//! this account or a `ThirdParty` partner's, which a declaration may name before the
//! registration is read back — nor one of the few published providers the catalog carries
//! no parameter table for (see [`super::built_in_catalog`]'s note on
//! `ActionConfigurationPropertyList`'s `@length(max: 10)`): a table this service does not
//! hold states nothing about which keys the provider documents, so no key is judged
//! against it.
//!
//! # An action type published only for V2 pipelines
//!
//! `PipelineDeclaration$pipelineType` documents the two types a pipeline is created as,
//! and the provider reference page "Valid action types and providers in CodePipeline"
//! (<https://docs.aws.amazon.com/codepipeline/latest/userguide/reference-pipeline-structure.html#actions-valid-providers>)
//! documents, for a few of the providers it lists, that the action is available only to
//! pipelines of the newer type ([`V2_ONLY_ACTION_PROVIDERS`]). Declaring one while
//! declaring `V1` describes a pipeline carrying an action its own type cannot run, which is
//! the contradiction the V2-only FEATURE rules state one level up
//! ([`super::v2_only_feature_message`]) — refused by naming the provider the caller has to
//! drop (or upgrade the pipeline for).
//!
//! Both are defects of ONE action declaration rather than of the stage holding it or of the
//! pipeline as a whole, so both are refused as `InvalidActionDeclarationException`
//! ([`super::DeclarationProblem::Action`]).

use super::*;

/// The message `InvalidActionDeclarationException` carries for an action whose
/// configuration names a key its action type does not publish: the declaration that named
/// it and the key itself, both taken from the request.
///
/// The subject is the declaration's own name, quoted, and the sentence names the offending
/// key as an unknown ACTION configuration — the same subject and the same clause order as
/// the missing-parameter sentence beside it
/// ([`super::missing_action_configuration_message`]), because the two state one law from
/// its two ends.
pub fn unknown_action_configuration_message(action_name: &str, key: &str) -> String {
    format!(
        "Action configuration for action '{action_name}' contains unknown configuration \
         '{key}'"
    )
}

/// The message `InvalidActionDeclarationException` carries for an action whose type is
/// published only for V2 pipelines, declared in a pipeline that states `V1`.
///
/// Entirely fixed text but for the PROVIDER, which is the action type the pipeline cannot
/// run and the one thing the caller has to change: the provider is read off the
/// declaration's own `actionTypeId`.
pub fn v2_only_action_type_message(provider: &str) -> String {
    format!("{provider} Action can only be used with V2 pipelines.")
}

/// The `AWS`-owned providers the reference page documents as available only to pipelines of
/// type `V2` (see this module's note for the page).
///
/// `Commands` is published in three categories and `ECRBuildAndPublish` in two, and the
/// restriction is the PROVIDER's in each of them: the action is the same action whichever
/// category it is declared in, so one entry per provider states it.
pub const V2_ONLY_ACTION_PROVIDERS: [&str; 2] = ["Commands", "ECRBuildAndPublish"];

/// Whether the service publishes this action type only for V2 pipelines.
///
/// Only an `AWS`-owned identity can be one: the catalogs of the other two owners are the
/// account's and a partner's registrations, which this service publishes nothing about.
pub fn action_type_is_v2_only(id: &ActionTypeId) -> bool {
    id.owner == ACTION_OWNER_AWS
        && V2_ONLY_ACTION_PROVIDERS
            .iter()
            .any(|provider| *provider == id.provider)
}

/// Refuse an action whose type is published only for V2 pipelines in a pipeline declared
/// `V1`.
///
/// `pipeline_type` is the type the declaration RESOLVES to
/// ([`super::resolved_pipeline_type`]), so a declaration that states no type is judged as
/// the type it is created as rather than as the restricted one.
pub fn validate_action_pipeline_type(
    action: &ActionDeclaration,
    pipeline_type: &str,
) -> Result<(), DeclarationProblem> {
    if pipeline_type == PIPELINE_TYPES[0] && action_type_is_v2_only(&action.action_type_id) {
        return Err(DeclarationProblem::Action(v2_only_action_type_message(
            &action.action_type_id.provider,
        )));
    }
    Ok(())
}

/// Refuse an action whose configuration does not match the parameter table its action type
/// publishes: a key the table does not carry, or a key it marks required that the
/// declaration leaves out.
///
/// `Ok(())` for an action type the catalog carries no table for: see this module's note on
/// why an absent table judges no key.
///
/// The declared keys are walked in SORTED order, so a declaration carrying two unknown keys
/// is refused by naming the same one on every call — an action's `configuration` is a map,
/// whose iteration order comes from a per-process hash seed. The walk is bounded by the
/// model: a table carries at most ten properties (`ActionConfigurationPropertyList`) and an
/// action's configuration at most [`super::MAX_CONFIGURATION_ENTRIES_PER_ACTION`] entries,
/// which the validator holds a declaration to before this rule is reached.
pub fn validate_action_configuration(
    action: &ActionDeclaration,
    action_type: &BuiltInActionType,
) -> Result<(), DeclarationProblem> {
    if action_type.configuration_properties.is_empty() {
        return Ok(());
    }
    let declared: BTreeSet<&str> = action
        .configuration
        .iter()
        .flatten()
        .map(|(key, _)| key.as_str())
        .collect();
    for key in &declared {
        if !action_type
            .configuration_properties
            .iter()
            .any(|property| property.name == *key)
        {
            return Err(DeclarationProblem::Action(
                unknown_action_configuration_message(&action.name, key),
            ));
        }
    }
    for property in action_type
        .configuration_properties
        .iter()
        .filter(|property| property.required)
    {
        if !declared.contains(property.name) {
            return Err(DeclarationProblem::Action(
                missing_action_configuration_message(&action.name, property.name),
            ));
        }
    }
    Ok(())
}
