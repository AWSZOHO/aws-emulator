// SPDX-License-Identifier: CC0-1.0

//! The role PATH and role NAME forms AWS reserves for its own service-linked roles, and the
//! refusal `CreateRole` answers a request that asks for one with.
//!
//! A service-linked role is "a unique type of IAM role that is linked directly to an Amazon
//! Web Services service" and is minted by `CreateServiceLinkedRole` alone — the service, not
//! the account, controls it. Two identifier forms say a role is one of those: the path
//! [`SERVICE_LINKED_ROLE_PATH_PREFIX`] files every such role under, and the name prefix
//! [`SERVICE_LINKED_ROLE_NAME_PREFIX`] every such role's name carries. Both are therefore
//! RESERVED: an ordinary `CreateRole` may not mint a role at that path or under that name
//! prefix, because every operation of this service — and every client — reads those two
//! forms as "this role belongs to a service", and a role minted at one would also collide
//! with the role the linked service later creates for itself.
//!
//! The refusal is the modelled `InvalidInputException` (awsQuery code `InvalidInput`, HTTP
//! 400): "an invalid or out-of-range value was supplied for an input parameter", which is
//! exactly what a reserved identifier supplied for `Path` or `RoleName` is. Both sentences
//! are ENTIRELY fixed text — neither names the path or the name the request carried, because
//! what they report is the reservation and not the value.
//!
//! Split out of the [`crate::state`] module root so each file holds one concern, and
//! re-exported from it, so a handler reaches these as `crate::state::<item>` like every
//! other primitive there.

use super::{name_key, SERVICE_LINKED_ROLE_NAME_PREFIX, SERVICE_LINKED_ROLE_PATH_PREFIX};

/// The PATH prefix AWS reserves, as the refusal states it: the path a service-linked role is
/// filed under ([`SERVICE_LINKED_ROLE_PATH_PREFIX`]) WITHOUT its closing separator, so a path
/// that merely BEGINS in the reserved segment is reserved too — the reservation is over the
/// prefix the sentence quotes, not over one exact path.
///
/// Derived from that path rather than written out again, so the reservation and the path such a
/// role is actually filed under cannot drift apart; this module's suite asserts the refusal
/// quotes it.
#[must_use]
pub fn reserved_role_path_prefix() -> &'static str {
    SERVICE_LINKED_ROLE_PATH_PREFIX.trim_end_matches('/')
}

/// The fixed sentence IAM refuses a `CreateRole` whose `Path` begins in the reserved
/// service-linked-role path with. No part of it comes from the request.
pub const RESERVED_ROLE_PATH_REFUSAL: &str =
    "Paths beginning with '/aws-service-role' are reserved for AWS Service Linked Roles";

/// The fixed sentence IAM refuses a `CreateRole` whose `RoleName` begins with the reserved
/// service-linked-role name prefix with. No part of it comes from the request either: the
/// prefix it quotes is AWS's own.
pub const RESERVED_ROLE_NAME_REFUSAL: &str =
    "Role name prefix AWSServiceRoleFor can only be used for AWS Service Linked Roles";

/// The sentence a `CreateRole` asking for a reserved identifier is refused with, or `None`
/// when neither identifier is reserved.
///
/// `path` is the path the role would be filed under — the request's `Path`, or the default
/// path where it carried none — and `role_name` the name it would be held under. The PATH is
/// decided first: it is what every operation of this service reads to tell a service-linked
/// role from a customer role, so a request reserved on both counts is refused for the path.
///
/// Both are matched without regard to ASCII case, the folding every IAM identifier of this
/// account is keyed under ([`name_key`]): a differently-cased spelling of a reserved path or
/// name prefix addresses the same reserved identifier, so admitting one would hold a role at
/// a name no later create could tell from the reserved form.
#[must_use]
pub fn reserved_role_identifier_refusal(path: &str, role_name: &str) -> Option<&'static str> {
    if name_key(path).starts_with(&name_key(reserved_role_path_prefix())) {
        return Some(RESERVED_ROLE_PATH_REFUSAL);
    }
    if name_key(role_name).starts_with(&name_key(SERVICE_LINKED_ROLE_NAME_PREFIX)) {
        return Some(RESERVED_ROLE_NAME_REFUSAL);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a role path beginning in AWS's reserved service-linked-role segment, and a role
    /// name beginning with AWS's reserved prefix, are both refused; every other path and name
    /// is admitted.
    #[test]
    fn the_reserved_path_and_name_prefix_are_the_only_refused_identifiers() {
        // Rows differ along what the rule generalises over: which identifier is reserved, the
        // casing it is spelled in, how much follows the reserved prefix, and the near misses
        // one character either side of each prefix.
        let rows: [(&str, &str, &str, Option<&str>); 14] = [
            ("the default path and an ordinary name", "/", "Deployer", None),
            ("a nested path and an ordinary name", "/team/tools/", "Deployer", None),
            (
                "the reserved path with a service segment under it",
                "/aws-service-role/sim2real/",
                "Deployer",
                Some(RESERVED_ROLE_PATH_REFUSAL),
            ),
            (
                "the reserved path with nothing under it",
                "/aws-service-role/",
                "Deployer",
                Some(RESERVED_ROLE_PATH_REFUSAL),
            ),
            (
                "the reserved segment spelled in another casing",
                "/AWS-Service-Role/ec2.amazonaws.com/",
                "Deployer",
                Some(RESERVED_ROLE_PATH_REFUSAL),
            ),
            (
                "a path that merely begins in the reserved segment",
                "/aws-service-roles/",
                "Deployer",
                Some(RESERVED_ROLE_PATH_REFUSAL),
            ),
            (
                "a path one character short of the reserved segment",
                "/aws-service-rol/",
                "Deployer",
                None,
            ),
            (
                "the reserved segment below the root rather than at it",
                "/team/aws-service-role/",
                "Deployer",
                None,
            ),
            (
                "the reserved name prefix with a service name behind it",
                "/",
                "AWSServiceRoleForSim2real",
                Some(RESERVED_ROLE_NAME_REFUSAL),
            ),
            (
                "the reserved name prefix with nothing behind it",
                "/",
                "AWSServiceRoleFor",
                Some(RESERVED_ROLE_NAME_REFUSAL),
            ),
            (
                "the reserved name prefix in another casing",
                "/",
                "awsservicerolefordeployment",
                Some(RESERVED_ROLE_NAME_REFUSAL),
            ),
            (
                "a name one character short of the reserved prefix",
                "/",
                "AWSServiceRoleFo",
                None,
            ),
            (
                "a name carrying the reserved prefix after its first character",
                "/",
                "MyAWSServiceRoleForThing",
                None,
            ),
            (
                "both identifiers reserved, which is refused for the path",
                "/aws-service-role/sim2real/",
                "AWSServiceRoleForSim2real",
                Some(RESERVED_ROLE_PATH_REFUSAL),
            ),
        ];

        for (case, path, role_name, expected) in rows {
            let answered = reserved_role_identifier_refusal(path, role_name);
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }

    /// RULE: the reserved path prefix the refusal quotes is the service-linked-role path this
    /// crate files such a role under, minus its closing separator — one source, not two.
    #[test]
    fn the_reserved_prefix_is_the_service_linked_role_path_without_its_separator() {
        let prefix = reserved_role_path_prefix();
        assert_eq!(
            format!("{prefix}/"),
            SERVICE_LINKED_ROLE_PATH_PREFIX,
            "case \"the reserved prefix\": expected the service-linked role path, got {prefix:?}"
        );
        assert!(
            RESERVED_ROLE_PATH_REFUSAL.contains(prefix),
            "case \"the quoted prefix\": the refusal must quote {prefix:?}, got \
             {RESERVED_ROLE_PATH_REFUSAL:?}"
        );
        assert!(
            RESERVED_ROLE_NAME_REFUSAL.contains(SERVICE_LINKED_ROLE_NAME_PREFIX),
            "case \"the quoted name prefix\": the refusal must quote \
             {SERVICE_LINKED_ROLE_NAME_PREFIX:?}, got {RESERVED_ROLE_NAME_REFUSAL:?}"
        );
    }
}
