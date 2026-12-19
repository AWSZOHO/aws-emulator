// SPDX-License-Identifier: CC0-1.0

//! The configuration option values that name AMAZON EC2 RESOURCES, resolved
//! against the account's own Amazon EC2 records before a configuration is
//! stored.
//!
//! A configuration option whose value names a resource of another service is a
//! REFERENCE: the environment it configures launches instances in those subnets,
//! inside those security groups, with that key pair and of those instance types.
//! Elastic Beanstalk resolves such a reference when the configuration is written
//! — by `CreateConfigurationTemplate`, `UpdateConfigurationTemplate` or
//! `CreateEnvironment` — and refuses a configuration naming a resource the
//! account does not hold with `ConfigurationValidationException`, leaving
//! nothing behind: no template is created and no environment is launched. A
//! value stored without being resolved would configure an environment that
//! cannot come up, and the negative path every deployment pipeline relies on
//! (catch the validation exception, correct the setting) would never fire.
//!
//! Every verdict here is the OWNING service's: the groups, subnets, key pairs
//! and the architecture an instance type runs on are read out of Amazon EC2's
//! own store, through that service's own accessors, so a reference this service
//! accepts is one Amazon EC2 can resolve and a reference it refuses is one
//! Amazon EC2 holds nothing for. A reference is never refused from silence: an
//! engine carrying no Amazon EC2 store at all has nothing to resolve against, so
//! nothing is refused on it.
//!
//! LOCKING. This service's own store is locked by the handler, and Amazon EC2's
//! is taken here for the one pass that resolves the references and released when
//! it ends; nothing awaits while either is held. Amazon EC2 never reaches this
//! service, so the two locks are never taken in the other order and no cycle
//! exists.

use super::*;

use ::service_com_amazonaws_ec2_amazonec2::state as ec2;

/// The option of the instance-launch namespace naming the key pair the
/// environment's instances are launched with — "the name of an existing Amazon
/// EC2 key pair to enable SSH access to the instances".
pub(super) const OPTION_EC2_KEY_NAME: &str = "EC2KeyName";

/// The prefix an Amazon EC2 security group ID carries. A `SecurityGroups` value
/// names its groups "by id or by name", so only an entry in this form is a value
/// resolved as an ID; a name is resolved inside a VPC, which a configuration that
/// names no VPC does not have. Read by the launch-template writer too, which
/// states an id and a name on the template's two separate members
/// ([`super::environment_capacity`]).
pub(super) const SECURITY_GROUP_ID_PREFIX: &str = "sg-";

/// The refusal the configuration `settings` earns for an option value naming an
/// Amazon EC2 resource the account does not hold, or an instance-type set that
/// spans two processor architectures — `None` where every such reference
/// resolves.
///
/// The message is the whole sentence a write answers with, prefix included
/// ([`CONFIGURATION_VALIDATION_PREFIX`]), so the three writes that resolve these
/// references cannot word one condition differently.
///
/// `settings` is the configuration the write would PUT IN FORCE — the stored
/// settings with the request's over them — because a reference is resolved
/// against the configuration as a whole: the VPC a subnet has to sit in may come
/// from the record the request only partly rewrites.
///
/// `region` is the Region the write was signed for, which is the Region an Amazon EC2 resource
/// it names is resolved in: those resources are Region-scoped, so one of another Region is one
/// the environment could not launch with either.
#[must_use]
pub fn ec2_option_reference_refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    settings: &[ConfigurationOptionSetting],
) -> Option<String> {
    // The architecture check reads no store at all — an instance type's
    // architecture is a fact of the type's own name — so it is asked whether or
    // not this engine carries Amazon EC2 at all.
    if let Some(message) = mixed_architecture_refusal(settings) {
        return Some(format!("{CONFIGURATION_VALIDATION_PREFIX}{message}"));
    }
    // An engine carrying no Amazon EC2 store holds no group, subnet or key pair
    // to resolve against, and a refusal is never grounded in silence.
    let state = ec2::service_state(engine)?;
    let store = state.lock();
    let message = missing_security_group_refusal(&store, settings)
        .or_else(|| missing_key_pair_refusal(&store, region, settings))
        .or_else(|| foreign_subnet_refusal(&store, settings))?;
    Some(format!("{CONFIGURATION_VALIDATION_PREFIX}{message}"))
}

/// The values one comma-separated option value holds, each trimmed, with the
/// empty ones dropped — the form every list-valued option of this catalog is
/// stated in ("a comma-separated list").
fn listed(value: &str) -> Vec<&str> {
    value
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .collect()
}

/// The refusal a `SecurityGroups` value naming a group BY ID that Amazon EC2
/// holds no record of earns.
///
/// Only an entry in the published id form is resolved as an id
/// ([`SECURITY_GROUP_ID_PREFIX`]); an entry naming a group by name is resolved
/// inside the VPC the environment launches into, which is a different question
/// and one this service does not answer here.
fn missing_security_group_refusal(
    store: &ec2::ComAmazonawsEc2Amazonec2State,
    settings: &[ConfigurationOptionSetting],
) -> Option<String> {
    let value = option_value(settings, NAMESPACE_LAUNCH_CONFIGURATION, OPTION_SECURITY_GROUPS)?;
    let missing = listed(value).into_iter().find(|group| {
        group.starts_with(SECURITY_GROUP_ID_PREFIX) && !store.security_groups.contains_key(*group)
    })?;
    Some(invalid_option_value(
        NAMESPACE_LAUNCH_CONFIGURATION,
        OPTION_SECURITY_GROUPS,
        missing,
        &format!("The security group having id '{missing}' does not exist"),
    ))
}

/// The refusal an `EC2KeyName` naming a key pair Amazon EC2 holds no record of
/// in `region` earns — a key pair being a resource of one Amazon EC2 Region.
fn missing_key_pair_refusal(
    store: &ec2::ComAmazonawsEc2Amazonec2State,
    region: &str,
    settings: &[ConfigurationOptionSetting],
) -> Option<String> {
    let key_name = option_value(settings, NAMESPACE_LAUNCH_CONFIGURATION, OPTION_EC2_KEY_NAME)
        .map(str::trim)
        .filter(|key_name| !key_name.is_empty())?;
    if store.key_pair_id_for_name(region, key_name).is_some() {
        return None;
    }
    Some(invalid_option_value(
        NAMESPACE_LAUNCH_CONFIGURATION,
        OPTION_EC2_KEY_NAME,
        key_name,
        &format!("The key pair '{key_name}' does not exist"),
    ))
}

/// The refusal a `Subnets` value naming a subnet that is not in the configured
/// `VPCId` earns.
///
/// Asked only of a configuration that names a VPC: "the ID of the VPC to launch
/// the environment into" is what the subnets have to belong to, and without it
/// there is no VPC to compare a subnet against. A subnet Amazon EC2 holds no
/// record of is in no VPC either, so it fails the same comparison — which is the
/// same answer the real service gives for a deleted subnet.
fn foreign_subnet_refusal(
    store: &ec2::ComAmazonawsEc2Amazonec2State,
    settings: &[ConfigurationOptionSetting],
) -> Option<String> {
    let vpc_id = option_value(settings, NAMESPACE_EC2_VPC, OPTION_VPC_ID)
        .map(str::trim)
        .filter(|vpc_id| !vpc_id.is_empty())?;
    let value = option_value(settings, NAMESPACE_EC2_VPC, OPTION_SUBNETS)?;
    let subnets = listed(value);
    let foreign = subnets.iter().find(|subnet_id| {
        store
            .subnets
            .get(**subnet_id)
            .and_then(|subnet| subnet.vpc_id.as_deref())
            != Some(vpc_id)
    })?;
    // The VALUE the message echoes is the whole option value as a list, which is
    // the form Elastic Beanstalk states a multi-valued option's value in; the
    // rendering is the JSON one, written by the JSON writer rather than spelled
    // by hand.
    let echoed = ::serde_json::to_string(&subnets).unwrap_or_else(|_| value.to_string());
    Some(invalid_option_value(
        NAMESPACE_EC2_VPC,
        OPTION_SUBNETS,
        &echoed,
        &format!("The subnet '{foreign}' is not in VPC '{vpc_id}'."),
    ))
}

/// The refusal an `InstanceTypes` list whose types do not all run on ONE
/// processor architecture earns.
///
/// "Choose instance types that are all part of the same architecture": one Auto
/// Scaling group launches from one machine image, and an image is built for one
/// architecture, so a list spanning two of them names a set no single group could
/// launch. The architecture of a type is Amazon EC2's own reading of its name
/// ([`ec2::architecture_for`]), so this service and that one cannot disagree
/// about which architecture a type runs on.
///
/// Reported as an invalid option SPECIFICATION rather than an invalid option
/// value: the defect is the set the specification names, not any one value in it.
/// The types the message lists are the option's value as the REQUEST wrote it,
/// which is the list the caller has to correct.
fn mixed_architecture_refusal(settings: &[ConfigurationOptionSetting]) -> Option<String> {
    let value = option_value(settings, NAMESPACE_EC2_INSTANCES, OPTION_INSTANCE_TYPES)?;
    let instance_types = listed(value);
    let first = instance_types.first()?;
    let architecture = ec2::architecture_for(first);
    if instance_types
        .iter()
        .all(|instance_type| ec2::architecture_for(instance_type) == architecture)
    {
        return None;
    }
    Some(format!(
        "Invalid option specification (Namespace: '{NAMESPACE_EC2_INSTANCES}', OptionName: \
         '{OPTION_INSTANCE_TYPES}'): The selected instance types ({}) belong to different \
         architectures. Choose instance types that are all part of the same architecture.",
        value.trim()
    ))
}

/// The `Invalid option value: …` sentence this service words a value its option
/// does not accept with, as [`super::configuration_setting_validation`] words it
/// for a value the published description refuses — the one template, so a
/// reference refused here reads like every other refused value.
fn invalid_option_value(
    namespace: &str,
    option_name: &str,
    value: &str,
    requirement: &str,
) -> String {
    format!(
        "Invalid option value: '{value}' (Namespace: '{namespace}', OptionName: \
         '{option_name}'): {requirement}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One option setting, as a request states it.
    fn setting(namespace: &str, option_name: &str, value: &str) -> ConfigurationOptionSetting {
        ConfigurationOptionSetting {
            namespace: Some(namespace.to_string()),
            option_name: Some(option_name.to_string()),
            value: Some(value.to_string()),
            resource_name: None,
        }
    }

    /// RULE: an `InstanceTypes` list is refused exactly when its types do not all
    /// run on one processor architecture — whatever the list's length and
    /// whichever architecture its members are on.
    #[test]
    fn an_instance_type_list_spanning_two_architectures_is_refused() {
        // The rows span what the rule generalises over: the number of types, the
        // architecture they share, which position the foreign one is in, and the
        // spacing the caller wrote the list with. The architectures are Amazon
        // EC2's own reading of a type's family (`ec2::architecture_for`): the `g`
        // capability letter is AWS Graviton, which is `arm64`, and everything
        // else here is `x86_64`.
        let cases: &[(&str, bool)] = &[
            ("t3.micro", true),
            ("t4g.micro", true),
            ("t3.micro,t3.small", true),
            ("t4g.micro,c7g.large", true),
            ("t3.micro,m5.large,c5.xlarge", true),
            ("t3.micro,t4g.micro", false),
            ("t4g.micro,t3.micro", false),
            ("t3.micro, t3.small, c6g.large", false),
            ("", true),
        ];
        for (value, accepted) in cases {
            let refusal = mixed_architecture_refusal(&[setting(
                NAMESPACE_EC2_INSTANCES,
                OPTION_INSTANCE_TYPES,
                value,
            )]);
            assert_eq!(
                refusal.is_none(),
                *accepted,
                "case {value:?}: expected accepted={accepted}, got {refusal:?}"
            );
        }
    }

    /// RULE: the refusal names the option the specification identified and states
    /// the architectures clause, with the types the request listed.
    #[test]
    fn the_mixed_architecture_refusal_is_worded_as_an_invalid_specification() {
        let refusal = mixed_architecture_refusal(&[setting(
            NAMESPACE_EC2_INSTANCES,
            OPTION_INSTANCE_TYPES,
            "t3.small,t4g.small",
        )])
        .expect("a list spanning two architectures is refused");
        assert_eq!(
            refusal,
            "Invalid option specification (Namespace: 'aws:ec2:instances', OptionName: \
             'InstanceTypes'): The selected instance types (t3.small,t4g.small) belong to \
             different architectures. Choose instance types that are all part of the same \
             architecture.",
            "expected the architectures clause, got {refusal:?}"
        );
    }
}
