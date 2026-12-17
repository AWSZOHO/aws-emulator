// SPDX-License-Identifier: CC0-1.0

//! What `Ref` returns for one of the three Security Hub V2 types and what `Fn::GetAtt` reads
//! off it — one concern of [`super`], carried here so that family's rows live together and
//! that file stays inside the line bound this project holds a file to.
//!
//! Each of the three publishes the ARN Security Hub answers for the resource, which is also
//! what the type's `Ref` returns: the one `hubv2/default` subscription of the account and
//! Region, the `aggregatorv2/<id>` of the account's cross-Region aggregation, and the
//! `automation-rulev2/<id>` of one rule, the last two carrying an identifier that service
//! MINTS. No create of the three takes an identifier for the resource, so every value here is
//! a STAND-IN of the form that service builds, which the deployment re-points at what the
//! create really answered ([`crate::state::provisioner::securityhub_v2`]).
//!
//! A rule's two INSTANTS are that service's clock, so what the rules give the resource is the
//! stand-in a value only the owning service can produce carries
//! ([`service_assigned_document`]), re-pointed the same way.

use super::*;

use crate::state::provisioner::securityhub_v2 as sh;

/// What `Ref` returns for a resource of one of these types, and what `Fn::GetAtt` reads off
/// it.
///
/// `attributes` is the map the caller is building for the resource, so a row here adds to the
/// one map every row of the table adds to.
pub(super) fn securityhub_v2_return_values(
    resource_type: &str,
    region: &str,
    name: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    match resource_type {
        // The subscription's ARN carries no minted identifier at all: the account holds one
        // per Region, under the single name that resource is published as.
        sh::SECURITYHUB_HUB_V2 => {
            let arn = securityhub_arn(
                region,
                sh::SECURITYHUB_HUB_V2_PATH,
                sh::SECURITYHUB_HUB_V2_NAME,
            );
            attributes.insert(
                sh::SECURITYHUB_HUB_V2_ARN_ATTRIBUTE.to_string(),
                arn.clone(),
            );
            // The instant the account was subscribed is that service's clock, so what the
            // rules give the resource is the stand-in a value only the owning service can
            // produce carries.
            attributes.insert(
                sh::SECURITYHUB_SUBSCRIBED_AT_ATTRIBUTE.to_string(),
                service_assigned_document(name, sh::SECURITYHUB_SUBSCRIBED_AT_ATTRIBUTE),
            );
            (arn, attributes)
        }
        // The aggregator's ARN carries the identifier that service minted for it, and the type
        // publishes the Region it aggregates into beside it — which is the Region the stack is
        // deployed in, that create being signed for it.
        sh::SECURITYHUB_AGGREGATOR_V2 => {
            let arn = securityhub_arn(
                region,
                sh::SECURITYHUB_AGGREGATOR_V2_PATH,
                &generated_uuid(resource_type, name),
            );
            attributes.insert(
                sh::SECURITYHUB_AGGREGATOR_V2_ARN_ATTRIBUTE.to_string(),
                arn.clone(),
            );
            attributes.insert(
                sh::SECURITYHUB_AGGREGATION_REGION_ATTRIBUTE.to_string(),
                region.to_string(),
            );
            (arn, attributes)
        }
        // A rule's ARN carries the identifier that service minted for it, which is also the
        // `RuleId` the type publishes beside the ARN; its two instants are that service's
        // clock.
        sh::SECURITYHUB_AUTOMATION_RULE_V2 => {
            let rule_id = generated_uuid(resource_type, name);
            let arn = securityhub_arn(
                region,
                sh::SECURITYHUB_AUTOMATION_RULE_V2_PATH,
                &rule_id,
            );
            attributes.insert(sh::SECURITYHUB_RULE_ARN_ATTRIBUTE.to_string(), arn.clone());
            attributes.insert(sh::SECURITYHUB_RULE_ID_ATTRIBUTE.to_string(), rule_id);
            for instant in [
                sh::SECURITYHUB_RULE_CREATED_AT_ATTRIBUTE,
                sh::SECURITYHUB_RULE_UPDATED_AT_ATTRIBUTE,
            ] {
                attributes.insert(
                    instant.to_string(),
                    service_assigned_document(name, instant),
                );
            }
            (arn, attributes)
        }
        // A type this family holds no row for is named by its own declaration, which is what
        // every type with no entry in the table gets — so a type added under this namespace
        // later cannot quietly inherit a subscription's ARN path.
        _ => (name.to_string(), attributes),
    }
}

/// One ARN of that service: its own namespace, the resource path the type's ARNs carry and the
/// identity under it.
fn securityhub_arn(region: &str, path: &str, resource: &str) -> String {
    ::emulator_server::emulator_arn(
        sh::SECURITYHUB_ARN_NAMESPACE,
        region,
        &format!("{path}/{resource}"),
    )
}
