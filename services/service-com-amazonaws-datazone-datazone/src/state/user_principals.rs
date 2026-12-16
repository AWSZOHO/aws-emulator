// SPDX-License-Identifier: CC0-1.0

//! The IAM PRINCIPAL a user profile stands for: the ARN a create of one names, whether this
//! account's IAM holds the role it names, and how a create naming a role IAM does not hold
//! is refused.
//!
//! A DataZone user profile GRANTS a principal access to a domain, so the principal has to be
//! one that can be assumed at all: DataZone validates it against IAM before it creates the
//! profile, and a role of the caller's own account that IAM reports absent is refused rather
//! than registered as a dangling identity. The refusal relays IAM's own sentence about that
//! role ([`failed_to_validate_iam_role_message`]).
//!
//! # Only what IAM ANSWERED is refused
//!
//! The role is resolved the way every other caller-supplied role in this emulator is —
//! over this emulator's own in-process callback, through the shared reading in
//! `service_common` ([`::service_common::iam_role::role_is_absent`]) — so nothing is
//! guessed: a value that names no role of this account, an answer this emulator could not
//! read and an emulator with no IAM mounted to ask all refuse NOTHING. It is awaited with NO
//! store guard held.

/// The ARN of the IAM principal a create of a user profile names.
///
/// `UserIdentifier` is "the user id" of a DataZone user, an IAM principal's ARN or a
/// principal NAME (smithy_query shape="UserIdentifier"), so an ARN is the principal itself
/// and a bare name is the principal of this account that `userType` says it is: a ROLE for
/// the role members, an IAM user otherwise. The one reading of that member, shared by the
/// profile a create stores ([`super::user_profile_details`]) and the IAM question a create
/// settles first, so the principal that is validated is the principal the profile reports.
#[must_use]
pub fn user_profile_principal_arn(user_type: Option<&str>, user_identifier: &str) -> String {
    if user_identifier.starts_with("arn:") {
        return user_identifier.to_string();
    }
    let resource = match user_type {
        Some(super::USER_TYPE_IAM_ROLE) | Some(super::USER_TYPE_IAM_ROLE_SESSION) => {
            format!("role/{user_identifier}")
        }
        _ => format!("user/{user_identifier}"),
    };
    // IAM is a global service, so its ARNs carry no region.
    ::engine::emulator_arn("iam", "", &resource)
}

/// The NAME of the role `principal_arn` names, when this emulator's own IAM ANSWERS that the
/// account holds no role under it — and `None` for every other answer.
///
/// The one question a create of a user profile asks about the principal it was given. The
/// name is the one IAM holds a role under, which is the one the ARN carries, so the refusal
/// names the role the request named and nothing else of the request.
pub async fn absent_iam_role<'arn>(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    principal_arn: &'arn str,
) -> Option<&'arn str> {
    if !::service_common::iam_role::role_is_absent(ctx, region, principal_arn).await {
        return None;
    }
    ::service_common::iam_role::role_name(principal_arn)
}

/// How a create of a user profile words a principal IAM holds no role for: DataZone's own
/// sentence about the validation, carrying IAM's sentence about that role inside single
/// quotes.
///
/// Fixed text apart from the role NAME, which is read off the `userIdentifier` the request
/// sent: the inner sentence is IAM's own wording for an absent role
/// (`iam:GetRole`'s `NoSuchEntity`, "The role with name <name> cannot be found."), relayed
/// as DataZone received it.
#[must_use]
pub fn failed_to_validate_iam_role_message(role_name: &str) -> String {
    format!("Failed to validate IAM role with error: 'The role with name {role_name} cannot be found.'")
}

#[cfg(test)]
mod tests {
    use super::{failed_to_validate_iam_role_message, user_profile_principal_arn};

    /// RULE: the principal a create names is the ARN itself when the request sent one, and
    /// the principal of this account `userType` names when it sent a bare name — a role for
    /// the role members, an IAM user otherwise.
    #[test]
    fn a_user_identifier_resolves_to_the_principal_it_names() {
        let account = ::engine::emulator_account_id();
        // (case, userType, userIdentifier, the ARN it names)
        let rows = [
            (
                "an ARN the request sent",
                Some("IAM_ROLE"),
                "arn:aws:iam::123456789012:role/their-role",
                "arn:aws:iam::123456789012:role/their-role".to_string(),
            ),
            (
                "a bare name with the role type",
                Some("IAM_ROLE"),
                "DataZoneReader",
                format!("arn:aws:iam::{account}:role/DataZoneReader"),
            ),
            (
                "a bare name with the role-session type",
                Some("IAM_ROLE_SESSION"),
                "DataZoneReader",
                format!("arn:aws:iam::{account}:role/DataZoneReader"),
            ),
            (
                "a bare name with the user type",
                Some("IAM_USER"),
                "ada",
                format!("arn:aws:iam::{account}:user/ada"),
            ),
            (
                "a bare name with no type at all",
                None,
                "ada",
                format!("arn:aws:iam::{account}:user/ada"),
            ),
        ];
        for (case, user_type, identifier, expected) in rows {
            let resolved = user_profile_principal_arn(user_type, identifier);
            assert_eq!(
                resolved, expected,
                "case {case:?}: expected {expected:?}, got {resolved:?}"
            );
        }
    }

    /// RULE: the refusal is DataZone's fixed sentence carrying IAM's own sentence about the
    /// role, in single quotes, with the role name as its only variable part.
    #[test]
    fn an_absent_role_is_reported_by_iams_own_sentence() {
        for role in ["DataZoneReader", "service-role/AmazonDataZoneDomain", "r"] {
            let message = failed_to_validate_iam_role_message(role);
            let expected = format!(
                "Failed to validate IAM role with error: 'The role with name {role} cannot \
                 be found.'"
            );
            assert_eq!(
                message, expected,
                "case {role:?}: expected {expected:?}, got {message:?}"
            );
        }
    }
}
