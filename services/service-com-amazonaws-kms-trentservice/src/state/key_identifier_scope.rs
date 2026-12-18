// SPDX-License-Identifier: CC0-1.0

//! Whose namespace a caller-supplied key identifier is in: the ARN FIELDS that have to
//! be this endpoint's before the identifier can name any key it holds.
//!
//! # The rule
//!
//! A key identifier given as an ARN addresses one key of one partition, one service and
//! one Region. An ARN naming any of those other than this endpoint's can never be served
//! here, whatever its resource part says, so it resolves to NO KEY — the not-found path —
//! rather than being read as a KMS key ARN with a bad body, and the refusal names the
//! FIELD that places it outside rather than the whole identifier.
//!
//! The fields are read in the order they appear in an ARN, so the first one that is not
//! this endpoint's is the one named: `arn:<partition>:<service>:<region>:…`. The Region is
//! the third of them and is judged where the lookup is scoped to a Region
//! ([`super::key_not_found_message`]); the partition and the service are judged here,
//! because they are settled by the identifier alone.
//!
//! What this does NOT decide is the ACCOUNT: a cross-account ARN of this partition,
//! service and Region names a key another account may well hold, so it is reported as a
//! resource that was not found rather than as an ARN outside this endpoint.
//!
//! One concern of [`super`]'s store, in its own file: everything here is reached as
//! `crate::state::…`, because the parent re-exports it.

use super::*;

/// The ARN field that places an identifier outside this endpoint's own namespace — its
/// `partition` when that is not the one this emulator serves ([`serves_partition`]),
/// otherwise its `service` when that is not this service's ARN namespace
/// ([`ARN_SERVICE`]) — or `None` when both are this endpoint's.
///
/// Read in ARN field order, so the value returned is the FIRST field that is not this
/// endpoint's: that is the one a refusal names.
#[must_use]
pub fn foreign_arn_field<'a>(partition: &'a str, service: &'a str) -> Option<&'a str> {
    if !serves_partition(partition) {
        return Some(partition);
    }
    if service != ARN_SERVICE {
        return Some(service);
    }
    None
}

/// Whether `partition` is the partition this emulator serves.
///
/// Read off an ARN this service MINTS ([`key_arn`]), through the tree's one ARN parse
/// ([`::service_common::arn::parse`]), so this reading and the ARNs the emulator hands out
/// cannot disagree — and nothing here states a partition of its own. The reading is made
/// ONCE for the process, because what the emulator's own ARNs carry does not change while
/// it runs, so a request carrying a `KeyId` mints nothing to answer this.
///
/// A minted ARN that did not parse would leave no partition to compare against, and the
/// answer is then `false` for every partition: an ARN-form identifier resolves to no key at
/// all rather than to a key of a partition this endpoint may not serve, which is the
/// direction this rule exists to hold. That the minted ARN does parse, and carries one
/// partition, is what
/// [`the_partition_served_is_the_one_every_arn_of_this_service_carries`] pins.
#[must_use]
pub fn serves_partition(partition: &str) -> bool {
    static SERVED: ::std::sync::OnceLock<String> = ::std::sync::OnceLock::new();
    let served = SERVED.get_or_init(|| {
        let minted = key_arn(DEFAULT_REGION, "minted");
        ::service_common::arn::parse(&minted)
            .map(|arn| arn.partition.to_string())
            .unwrap_or_default()
    });
    !served.is_empty() && served == partition
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The partition this endpoint serves is the one its own ARNs carry, and no other.
    #[test]
    fn the_partition_served_is_the_one_every_arn_of_this_service_carries() {
        for (case, arn) in [
            ("a key ARN", key_arn("us-east-1", "a-key-id")),
            ("an alias ARN", alias_arn("us-east-1", "alias/an-alias")),
        ] {
            let parsed = ::service_common::arn::parse(&arn)
                .unwrap_or_else(|| panic!("case {case:?}: {arn} is not a well-formed ARN"));
            assert!(
                serves_partition(parsed.partition),
                "case {case:?}: expected {:?} to be the partition served, from {arn}",
                parsed.partition
            );
        }
        // Every other partition AWS publishes is another endpoint's.
        for partition in ["aws-cn", "aws-us-gov", "aws-iso", "aws-iso-b", "", "AWS"] {
            assert!(
                !serves_partition(partition),
                "case {partition:?}: expected another partition than the one served"
            );
        }
    }

    /// The first ARN field that is not this endpoint's is the one reported, in ARN field
    /// order: the partition, then the service namespace.
    #[test]
    fn the_first_field_that_is_not_this_endpoints_is_the_one_reported() {
        // (case, partition, service, the field that places the ARN outside)
        let cases: [(&str, &str, &str, Option<&str>); 7] = [
            ("this endpoint's own", "aws", "kms", None),
            ("another partition", "aws-cn", "kms", Some("aws-cn")),
            (
                "the GovCloud partition",
                "aws-us-gov",
                "kms",
                Some("aws-us-gov"),
            ),
            ("another service", "aws", "iam", Some("iam")),
            ("another service with storage", "aws", "s3", Some("s3")),
            // Both wrong: the partition comes first in an ARN, so it is the one named.
            ("another partition and service", "aws-cn", "iam", Some("aws-cn")),
            (
                "a service that merely starts the same",
                "aws",
                "kmsx",
                Some("kmsx"),
            ),
        ];

        for (case, partition, service, expected) in cases {
            let field = foreign_arn_field(partition, service);
            assert_eq!(
                field, expected,
                "case {case:?}: expected {expected:?}, got {field:?}"
            );
        }
    }
}
