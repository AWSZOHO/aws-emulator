// SPDX-License-Identifier: CC0-1.0

//! The RULE TYPES this service publishes — the catalog `ListRuleTypes` reports and the
//! set a stage condition's `RuleDeclaration` may name — with the per-provider detail a
//! `RuleType` carries for each one: the configuration properties a declaration of it
//! fills in, and how many input artifacts the rule reads.
//!
//! Split out of [`super`] so one file holds one concern (and so the module root stays
//! within the project's file-length limit); every name stays re-exported from
//! `crate::state`, which is where the handlers reach it.
//!
//! # Where the entries come from
//!
//! `RuleTypeId$provider` documents a rule's provider as one of "the rules listed in the
//! CodePipeline rule reference", the page it links to, which documents for each rule its
//! provider name and its configuration parameters together with which of them are
//! required and what each one is ([`BuiltInRuleType::configuration_properties`]). The
//! `Commands` rule is the one entry the MODEL itself attests beside that page:
//! `RuleDeclaration$commands` is "[t]he shell commands to run with your commands rule in
//! CodePipeline", and its shell commands are declared on the rule rather than in its
//! configuration, so that entry publishes no configuration property at all.
//!
//! # What every entry of this catalog states
//!
//! `RuleOwner` declares the single value `AWS` and the service publishes no operation
//! that registers a rule type, so this table IS the set of rule types in existence: an
//! entry here is what `ListRuleTypes` reports and what a condition's rule may name
//! ([`published_rule_type`]). Three members are therefore the same on every entry:
//!
//! * `key` — `RuleConfigurationProperty$key` ("[w]hether the configuration property is a
//!   key") is false on every row, because no rule reference documents one of these
//!   parameters as a key of the rule's configuration;
//! * `secret` — none of these parameters is a credential the caller hands a provider,
//!   so no value of one is hidden from a read of the pipeline;
//! * `queryable` — `ActionConfigurationProperty$queryable`, the member this one mirrors,
//!   "is used with `PollForJobs`", and no rule is run by a job worker of the caller's
//!   account.
//!
//! `type` is reported by no entry: the rule reference documents what each parameter MEANS
//! rather than which `RuleConfigurationPropertyType` a console is to render it as, and a
//! type stated here would be this emulator's guess at the rendering rather than the
//! service's own.

use crate::ops::types::{ActionTypeId, RuleConfigurationProperty, RuleType, RuleTypeId};

use super::*;

/// The `RuleCategory` every rule type carries, from the model's enum
/// (`crate::ops::types::RULE_CATEGORY_VALUES` -> the single value `Rule`).
pub const RULE_CATEGORY: &str = crate::ops::types::RULE_CATEGORY_VALUES[0];

/// The `RuleOwner` every published rule type carries, from the model's enum
/// (`crate::ops::types::RULE_OWNER_VALUES` -> the single value `AWS`): the service
/// provides every rule itself, so the catalog is closed.
pub const RULE_OWNER_AWS: &str = crate::ops::types::RULE_OWNER_VALUES[0];

/// The version every published rule type carries: `1`, the only version the rule
/// reference publishes for these rules.
pub const PUBLISHED_RULE_TYPE_VERSION: &str = "1";

/// One configuration property of a published rule: the members
/// `RuleConfigurationProperty` carries that the rule reference states.
///
/// `key`, `secret` and `queryable` are not here — they are the same for every entry of
/// this catalog; see this module's note on them.
#[derive(Debug, Clone, Copy)]
pub struct BuiltInRuleConfigurationProperty {
    /// `RuleConfigurationProperty$name`: the parameter's name, as a rule's
    /// `configuration` map keys it.
    pub name: &'static str,
    /// `RuleConfigurationProperty$description`: what this parameter is, as the rule's
    /// reference entry states it, for a console to display beside the field.
    pub description: &'static str,
    /// Whether the rule reference documents the parameter as required — which is what
    /// makes a declaration omitting it one the rule could not be evaluated from.
    pub required: bool,
}

/// Declare one configuration property the rule reference documents as REQUIRED.
const fn required_property(
    name: &'static str,
    description: &'static str,
) -> BuiltInRuleConfigurationProperty {
    BuiltInRuleConfigurationProperty {
        name,
        description,
        required: true,
    }
}

/// Declare one configuration property the rule reference documents as optional.
const fn optional_property(
    name: &'static str,
    description: &'static str,
) -> BuiltInRuleConfigurationProperty {
    BuiltInRuleConfigurationProperty {
        required: false,
        ..required_property(name, description)
    }
}

/// One entry of the catalog of rule types this service publishes: the provider that
/// identifies it, plus everything else `RuleType` reports for it.
///
/// The other three `RuleTypeId` members are the same on every entry ([`RULE_CATEGORY`],
/// [`RULE_OWNER_AWS`], [`PUBLISHED_RULE_TYPE_VERSION`]), so an entry states only its
/// provider.
#[derive(Debug, Clone, Copy)]
pub struct BuiltInRuleType {
    /// The rule's provider, as the rule reference names it.
    pub provider: &'static str,
    /// `(minimumCount, maximumCount)` of the artifacts the rule READS
    /// (`RuleDeclaration$inputArtifacts`, "the input artifacts fields for the rule, such
    /// as specifying an input file for the rule").
    pub input_artifacts: (i32, i32),
    /// The rule's documented configuration parameters, in the order its reference entry
    /// lists them, bounded by `RuleConfigurationPropertyList`'s `@length(max: 10)`.
    pub configuration_properties: &'static [BuiltInRuleConfigurationProperty],
}

impl BuiltInRuleType {
    /// This entry's identity, as a `RuleTypeId` names it.
    pub fn id(&self) -> RuleTypeId {
        RuleTypeId {
            category: RULE_CATEGORY.to_string(),
            owner: Some(RULE_OWNER_AWS.to_string()),
            provider: self.provider.to_string(),
            version: Some(PUBLISHED_RULE_TYPE_VERSION.to_string()),
        }
    }

    /// Whether a caller in `region` can use this rule type.
    ///
    /// Every rule the service publishes it publishes everywhere, so `ListRuleTypes`'s
    /// `regionFilter` ("[t]he rule Region to filter on") takes none of them away —
    /// unlike an action type, which belongs to the Region its registration was made in
    /// ([`ActionTypeRecord::available_in`], the member this one answers for a rule).
    pub fn available_in(&self, _region: &str) -> bool {
        true
    }

    /// This rule type as `ListRuleTypes` reports it.
    ///
    /// `settings` is absent: `RuleTypeSettings` carries the URL templates a console
    /// follows to the resource a rule acts on and the sign-up page of a third-party
    /// integration, and the rule reference publishes neither for a rule the service runs
    /// itself, so an empty structure here would claim a console link this service does
    /// not publish. `ruleConfigurationProperties` is reported even when the rule
    /// documents no parameter, because a client reads the parameters it must fill in off
    /// that list and an absent member is not a list it can read as "none" — the same
    /// reason the member is modelled `@length(min: 0)` rather than as one that may be
    /// missing.
    pub fn to_rule_type(&self) -> RuleType {
        RuleType {
            id: self.id(),
            settings: None,
            rule_configuration_properties: Some(
                self.configuration_properties
                    .iter()
                    .map(|property| RuleConfigurationProperty {
                        name: property.name.to_string(),
                        required: property.required,
                        key: false,
                        secret: false,
                        queryable: false,
                        description: Some(property.description.to_string()),
                        r#type: None,
                    })
                    .collect(),
            ),
            input_artifact_details: ArtifactDetails {
                minimum_count: self.input_artifacts.0,
                maximum_count: self.input_artifacts.1,
            },
        }
    }
}

/// Declare one catalog entry that reads no artifact, so an entry below states only what
/// it has.
const fn entry(
    provider: &'static str,
    configuration_properties: &'static [BuiltInRuleConfigurationProperty],
) -> BuiltInRuleType {
    BuiltInRuleType {
        provider,
        input_artifacts: (0, 0),
        configuration_properties,
    }
}

/// The most input artifacts a rule that READS the caller's artifacts may declare.
///
/// `ArtifactDetails$maximumCount` is modelled `@range(min: 0, max: 5)`, so five is the
/// largest count a `RuleType` can even publish; the two rules below that read artifacts
/// are published at that bound rather than at a lower one this emulator would be
/// inventing.
const MAX_RULE_INPUT_ARTIFACTS: i32 = 5;

/// The rule types this service publishes — the ones no caller created, and (because
/// `RuleOwner` declares `AWS` alone and no operation registers a rule type) the only
/// ones there are — as `ListRuleTypes` ("[l]ists the rules for the condition") reports
/// them.
///
/// See this module's note for where every member of every entry comes from. The order is
/// the catalog's own, which a listing reports as this table holds it.
pub const BUILT_IN_RULE_TYPES: [BuiltInRuleType; 5] = [
    entry(
        "CloudWatchAlarm",
        &[
            required_property(
                "AlarmName",
                "The name of the CloudWatch alarm the rule reads the state of",
            ),
            optional_property(
                "WaitTime",
                "How long, in minutes, the rule waits for the alarm before it reports its state",
            ),
            optional_property(
                "TreatMissingData",
                "How the rule treats an alarm that reports no data for the wait",
            ),
        ],
    ),
    BuiltInRuleType {
        // The commands rule runs shell commands against the artifact it is given, so it
        // is one of the two entries that READ artifacts, and the commands themselves are
        // declared on the rule (`RuleDeclaration$commands`) rather than configured.
        input_artifacts: (0, MAX_RULE_INPUT_ARTIFACTS),
        ..entry("Commands", &[])
    },
    entry(
        "DeploymentWindow",
        &[
            required_property(
                "Cron",
                "The cron expression stating the window the stage may be entered in",
            ),
            optional_property(
                "TimeZone",
                "The time zone the rule reads the cron expression in",
            ),
        ],
    ),
    BuiltInRuleType {
        // The Lambda rule hands the artifacts it is given to the function it invokes,
        // which is the other entry that reads them.
        input_artifacts: (0, MAX_RULE_INPUT_ARTIFACTS),
        ..entry(
            "LambdaInvoke",
            &[
                required_property("FunctionName", "The AWS Lambda function the rule invokes"),
                optional_property(
                    "UserParameters",
                    "Extra parameters for the AWS Lambda function",
                ),
            ],
        )
    },
    entry(
        // The provider the condition plane evaluates itself, with the three configuration
        // keys that plane reads (`super::rules`): what this table publishes a client must
        // fill in and what the evaluation looks up are named once, so they cannot drift.
        super::rules::PROVIDER_VARIABLE_CHECK,
        &[
            required_property(
                super::rules::CONFIG_VARIABLE,
                "The variable the rule checks",
            ),
            required_property(
                super::rules::CONFIG_VALUE,
                "The value the variable is checked against",
            ),
            // Not required: the rule reference publishes the operator as a parameter a
            // declaration may leave out (what `ListRuleTypes` reports as required for
            // this provider is `Value` and `Variable` alone), and a check that states
            // none is a comparison this service reaches no verdict for rather than a
            // declaration it refuses (`super::rules::evaluate_rule`).
            optional_property(
                super::rules::CONFIG_OPERATOR,
                "The comparison the rule applies between the variable and the value",
            ),
        ],
    ),
];

/// The catalog entry a `RuleTypeId` names, or `None` when the service publishes no rule
/// type with that identity.
///
/// `RuleTypeId$owner` and `$version` are OPTIONAL members, and the catalog publishes one
/// owner and one version, so an id that states neither still names the entry its
/// `category` and `provider` do — which is how a declaration that leaves them out is
/// resolved (`RuleTypeId$provider` is what the rule reference identifies a rule by).
pub fn published_rule_type(id: &RuleTypeId) -> Option<&'static BuiltInRuleType> {
    if id.category != RULE_CATEGORY
        || id.owner.as_deref().is_some_and(|owner| owner != RULE_OWNER_AWS)
        || id
            .version
            .as_deref()
            .is_some_and(|version| version != PUBLISHED_RULE_TYPE_VERSION)
    {
        return None;
    }
    BUILT_IN_RULE_TYPES
        .iter()
        .find(|entry| entry.provider == id.provider)
}

/// A declared rule type's identity as an `ActionTypeId`: the four members it names, with
/// the one owner and the one version the catalog publishes filling the optional ones.
///
/// A condition's rule declaration is an ACTION declaration in this API's own terms —
/// `RuleDeclaration$configuration` is "[t]he action configuration fields for the rule" and
/// `$timeoutInMinutes` "[t]he action timeout for the rule" — so the service judges one
/// through its action-declaration path, and every refusal of one is built from this
/// identity and worded for an action ([`action_type_identity`]).
///
/// `owner` and `version` are OPTIONAL members, and a declaration that leaves one out is
/// resolved against the one owner and the one version the catalog publishes
/// ([`published_rule_type`]), so the refusal states the identity as that resolution read
/// it rather than leaving a member blank.
fn as_action_type_id(id: &RuleTypeId) -> ActionTypeId {
    ActionTypeId {
        category: id.category.clone(),
        owner: id
            .owner
            .clone()
            .unwrap_or_else(|| RULE_OWNER_AWS.to_string()),
        provider: id.provider.clone(),
        version: id
            .version
            .clone()
            .unwrap_or_else(|| PUBLISHED_RULE_TYPE_VERSION.to_string()),
    }
}

/// The message a rule naming a rule type the service does not publish is refused with.
///
/// A rule type is published per Region, so the refusal states the identity the request
/// named, the declaration that named it and the Region it was not available in — the Region
/// the request was signed for. It is the ACTION sentence
/// ([`unknown_action_type_message`]), with the rule's name in the slot the action's name
/// fills: the service judges a condition's rule declaration as an action declaration, so
/// one sentence states both.
pub fn unknown_rule_type_message(id: &RuleTypeId, rule_name: &str, region: &str) -> String {
    unknown_action_type_message(&as_action_type_id(id), rule_name, region)
}

impl super::ComAmazonawsCodepipelineCodepipeline20150709State {
    /// Every rule type a caller in `region` can use, in the order the service PUBLISHES
    /// them ([`BUILT_IN_RULE_TYPES`], in the order that table declares).
    ///
    /// The catalog is read through the store, like the action-type catalog beside it
    /// ([`Self::action_type_catalog`]), so one read path answers what this account may
    /// use however the set is made up; a rule type is not account state, because no
    /// operation of this service registers one.
    pub fn rule_type_catalog(&self, region: &str) -> Vec<&'static BuiltInRuleType> {
        BUILT_IN_RULE_TYPES
            .iter()
            .filter(|entry| entry.available_in(region))
            .collect()
    }
}

/// The message a rule declaration that leaves out one of its rule type's REQUIRED
/// configuration properties is refused with.
///
/// Built from the request and the catalog: the declaration that left the parameter out and
/// the parameter it did not fill in. It is the ACTION sentence
/// ([`missing_action_configuration_message`]) — `RuleDeclaration$configuration` is "[t]he
/// action configuration fields for the rule", so what is missing is an action
/// configuration, stated once for both.
pub fn missing_rule_configuration_message(rule_name: &str, property: &str) -> String {
    missing_action_configuration_message(rule_name, property)
}

/// Refuse a declaration whose stage conditions declare a rule the service could not
/// evaluate: one naming a rule type it does not publish, or one whose configuration
/// leaves out a parameter that rule REQUIRES.
///
/// Two rules, both read from the catalog `ListRuleTypes` publishes
/// ([`BUILT_IN_RULE_TYPES`]):
///
/// * `RuleOwner` declares the single value `AWS` and no operation of this service
///   registers a rule type, so the published set is CLOSED: a `ruleTypeId` the catalog
///   does not carry names no rule type at all, and the condition could never be
///   evaluated ([`unknown_rule_type_message`]). That is the action-type law one level
///   across ([`super::validate_action_type`]), with no open-catalog owner to exempt.
/// * `RuleConfigurationProperty$required` is "[w]hether the configuration property is a
///   required value", so a rule type's required parameters are exactly the ones every
///   declaration of that rule fills in, and `ListRuleTypes` is where a client reads them
///   ([`missing_rule_configuration_message`]).
///
/// The three sites a stage declares conditions at (`StageDeclaration$beforeEntry`,
/// `$onSuccess`, `$onFailure`) are walked alike, because both laws are properties of the
/// RULE rather than of the site it gates. The declaration is judged in the Region the
/// request was signed for, as an action's action type is, because a type is published per
/// Region.
///
/// Both defects belong to the rule's own DECLARATION, which this API words as an action's
/// (`RuleDeclaration$configuration` is "[t]he action configuration fields for the rule",
/// `$timeoutInMinutes` "[t]he action timeout for the rule"), rather than to the structure
/// of the stage carrying it: so both are refused as `InvalidActionDeclarationException`,
/// "[t]he action declaration was specified in an invalid format"
/// ([`DeclarationProblem::Action`]).
///
/// The walk is bounded by the MODEL: a condition site carries at most one `Condition`
/// (`ConditionList`, `@length(min: 1, max: 1)`), a condition at most five rules
/// (`RuleDeclarationList`) and a rule type at most ten configuration properties
/// (`RuleConfigurationPropertyList`), so the work is linear in the declared stage count.
pub fn validate_rule_declarations(
    declaration: &PipelineDeclaration,
    region: &str,
) -> Result<(), DeclarationProblem> {
    for stage in &declaration.stages {
        let before_entry = stage
            .before_entry
            .as_ref()
            .map_or(&[][..], |site| site.conditions.as_slice());
        let on_success = stage
            .on_success
            .as_ref()
            .map_or(&[][..], |site| site.conditions.as_slice());
        let on_failure = stage
            .on_failure
            .as_ref()
            .and_then(|site| site.conditions.as_deref())
            .unwrap_or_default();
        for condition in [before_entry, on_success, on_failure].into_iter().flatten() {
            for rule in condition.rules.iter().flatten() {
                let Some(rule_type) = published_rule_type(&rule.rule_type_id) else {
                    return Err(DeclarationProblem::Action(unknown_rule_type_message(
                        &rule.rule_type_id,
                        &rule.name,
                        region,
                    )));
                };
                for property in rule_type
                    .configuration_properties
                    .iter()
                    .filter(|property| property.required)
                {
                    let declared = rule
                        .configuration
                        .as_ref()
                        .is_some_and(|configuration| configuration.contains_key(property.name));
                    if !declared {
                        return Err(DeclarationProblem::Action(
                            missing_rule_configuration_message(&rule.name, property.name),
                        ));
                    }
                }
            }
        }
    }
    Ok(())
}
