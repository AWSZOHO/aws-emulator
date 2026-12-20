// SPDX-License-Identifier: CC0-1.0

//! The IAM role an appliance runs as, judged against the IAM records of the account the
//! create was made in.
//!
//! `CreateApplianceInput$ApplianceIamRoleArn` is "The Amazon Resource Name (ARN) of the AWS
//! Identity and Access Management (IAM) role used by the appliance": the appliance ACTS under
//! that role, so the role has to be one this service can take on and one whose permissions
//! cover the appliance platform's own work. Both are evaluated before anything is minted, and
//! a create that fails either stores nothing.
//!
//! Each half is the tree's shared reading of the question rather than a second one here:
//!
//! * whether this service can assume the role at all is the stored TRUST document's answer
//!   ([`::service_common::iam_role::held_role_is_unassumable`]);
//! * whether the role's own permissions let the appliance platform act is IAM's own
//!   simulation of the policies in force on it
//!   ([`::service_common::iam_role::role_withholds_action`]).
//!
//! Where nothing is KNOWN about the role the create is SERVED, which is the deliberate
//! non-refusal both readings take: a value naming no role of this account, a role this
//! account's IAM holds nothing under (an appliance role is routinely provisioned out of
//! band), an answer this emulator could not read, and an emulator with no IAM mounted to ask.

use super::*;

/// The service principal an appliance role's trust policy has to admit: this service's own,
/// built from the ARN namespace the model publishes for it.
#[must_use]
pub fn service_principal() -> String {
    format!("{ARN_NAMESPACE}.amazonaws.com")
}

/// The action an appliance role's permissions have to allow for the appliance platform to act
/// under it, in the `<service>:<Action>` form an IAM policy names one by.
pub const APPLIANCE_PLATFORM_ACTION: &str = "backup-external:AppliancePlatform";

/// How a create naming a role this service cannot assume is refused.
///
/// FIXED text: what the caller has to correct is the role's own trust policy, not a value of
/// the request, so neither the role ARN nor anything else of the request is interpolated. It
/// closes by naming the retry the propagation handshake expects, because a trust policy just
/// written takes a moment to be in force.
pub const ROLE_CANNOT_BE_ASSUMED_MESSAGE: &str =
    "Appliance IAM Role cannot be assumed by AWS Backup External. Update its trust policy and \
     retry in a few seconds.";

/// How a create naming a role whose permissions withhold the appliance platform's action is
/// refused. FIXED text, for the reason [`ROLE_CANNOT_BE_ASSUMED_MESSAGE`] gives, and naming
/// the permission that has to be granted.
pub const ROLE_WITHOUT_PLATFORM_PERMISSION_MESSAGE: &str =
    "Appliance IAM Role does not have the backup-external:AppliancePlatform permission. Grant \
     it and retry in a few seconds.";

/// The `ValidationException` a create naming `role_arn` is refused with, and `None` for a
/// role this service can act as — and for every role nothing is known about.
///
/// The two halves are asked in the order the handshake repairs them in: a role that cannot be
/// assumed is reported as that, because its permissions cannot be acted on until it can be.
pub async fn appliance_role_refusal(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    role_arn: &str,
) -> Option<crate::ops::types::ValidationException> {
    let principal = service_principal();
    if ::service_common::iam_role::held_role_is_unassumable(ctx, region, role_arn, &principal).await
    {
        return Some(crate::ops::types::ValidationException {
            message: ROLE_CANNOT_BE_ASSUMED_MESSAGE.to_string(),
        });
    }
    if ::service_common::iam_role::role_withholds_action(
        ctx,
        region,
        role_arn,
        APPLIANCE_PLATFORM_ACTION,
        &appliance_platform_resource(region),
    )
    .await
    {
        return Some(crate::ops::types::ValidationException {
            message: ROLE_WITHOUT_PLATFORM_PERMISSION_MESSAGE.to_string(),
        });
    }
    None
}

/// The resource the appliance platform's action is exercised on: this account's appliances in
/// the Region the create was signed for, as the ARN form the model publishes for one names
/// them.
///
/// The appliance does not exist yet when the role is evaluated — nothing is minted before the
/// role is accepted — so the permission is asked about the appliances of that Region rather
/// than about one appliance.
#[must_use]
fn appliance_platform_resource(region: &str) -> String {
    appliance_arn(region, APPLIANCE_RESOURCE_WILDCARD)
}

/// What stands in the identifier position of the resource a role's permissions are asked
/// about: every appliance of the Region.
const APPLIANCE_RESOURCE_WILDCARD: &str = "*";

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the principal a trust policy has to admit is this service's own, built from the
    /// namespace the model publishes rather than written out.
    #[test]
    fn the_principal_is_this_services_own() {
        assert_eq!(
            service_principal(),
            "backup-external.amazonaws.com",
            "expected this service's principal, got {:?}",
            service_principal()
        );
        assert!(
            APPLIANCE_PLATFORM_ACTION.starts_with(&format!("{ARN_NAMESPACE}:")),
            "the action is this service's own, got {APPLIANCE_PLATFORM_ACTION:?}"
        );
    }

    /// RULE: both refusals state fixed text, naming neither the role nor any other value of
    /// the request.
    #[test]
    fn both_refusals_name_nothing_of_the_request() {
        let role_arn = "arn:aws:iam::000000000000:role/BackupExternalRole";
        for (case, message) in [
            ("the assume", ROLE_CANNOT_BE_ASSUMED_MESSAGE),
            ("the permission", ROLE_WITHOUT_PLATFORM_PERMISSION_MESSAGE),
        ] {
            assert!(
                !message.contains(role_arn),
                "case {case:?}: the refusal names nothing of the request, got {message:?}"
            );
            assert!(
                message.ends_with("retry in a few seconds."),
                "case {case:?}: the refusal names the retry the handshake expects, got \
                 {message:?}"
            );
        }
    }

    /// RULE: the resource a role's permissions are asked about is an appliance ARN of the
    /// Region the create was signed for.
    #[test]
    fn the_resource_is_an_appliance_of_the_region() {
        for region in [DEFAULT_REGION, "us-west-2", "eu-central-1"] {
            let resource = appliance_platform_resource(region);
            assert!(
                resource.contains(&format!(":{region}:"))
                    && resource.ends_with(&format!(
                        ":{APPLIANCE_RESOURCE_TYPE}:{APPLIANCE_RESOURCE_WILDCARD}"
                    )),
                "case {region:?}: expected the Region's appliances, got {resource:?}"
            );
        }
    }
}
