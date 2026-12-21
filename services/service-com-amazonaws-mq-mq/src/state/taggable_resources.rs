// SPDX-License-Identifier: CC0-1.0

//! Which ARNs address a record this service holds a tag set for.
//!
//! `ListTags`, `CreateTags` and `DeleteTags` resolve their `ResourceArn` against the
//! records this service holds ([`super::ComAmazonawsMqMqState::tags_of`]), which answers
//! "is this resource here" — an ARN naming something of a kind this service tags nothing
//! of and an ARN naming a resource of a taggable kind that is simply not held both fail
//! that lookup. A caller that must tell the two apart — to report the second as a resource
//! of THIS service that was not found, rather than as a value of some other kind — asks
//! [`addresses_taggable_resource`] first.
//!
//! The ARN itself is read by the one shared parse (`service_common::arn`), held to this
//! service's own namespace, so both resource forms AWS writes (`<type>:<id>` and
//! `<type>/<id>`) read alike here and nothing re-splits an ARN by hand.

use super::ARN_VENDOR;
use super::ARN_RESOURCE_TYPE_BROKER;

/// The resource type a configuration's ARN names, as this service mints one
/// (`configuration:<id>`) — the companion of [`ARN_RESOURCE_TYPE_BROKER`].
pub const ARN_RESOURCE_TYPE_CONFIGURATION: &str = "configuration";

/// The resource types this service holds a tag set for: a broker and a configuration, the
/// two records [`super::ComAmazonawsMqMqState::tags_of`] resolves a `ResourceArn` to.
pub const TAGGABLE_RESOURCE_TYPES: &[&str] =
    &[ARN_RESOURCE_TYPE_BROKER, ARN_RESOURCE_TYPE_CONFIGURATION];

/// Whether `resource_arn` is ADDRESSED to one of [`TAGGABLE_RESOURCE_TYPES`] of this
/// service's own namespace, carrying an id, whether or not such a resource is held.
#[must_use]
pub fn addresses_taggable_resource(resource_arn: &str) -> bool {
    if !::service_common::arn::is_resource_arn_of(resource_arn, ARN_VENDOR) {
        return false;
    }
    TAGGABLE_RESOURCE_TYPES.iter().any(|kind| {
        ::service_common::arn::resource_id_of_type(resource_arn, kind)
            .is_some_and(|id| !id.is_empty())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: an ARN addresses a taggable record of this service when it is a well-formed
    /// resource ARN of this service's own namespace whose resource field names a broker or
    /// a configuration and carries an id — in either separator form AWS writes — and no
    /// other value does.
    #[test]
    fn only_an_mq_broker_or_configuration_arn_with_an_id_addresses_a_taggable_record() {
        // Rows span what the rule generalises over: both taggable kinds, both resource
        // separators, the resource forms this service mints, a kind it tags nothing of, an
        // id-less and an empty-id resource field, another vendor, another partition, and a
        // value that is no ARN at all.
        let rows: &[(&str, &str, bool)] = &[
            (
                "a configuration, colon form",
                "arn:aws:mq:eu-west-2:123456789012:configuration:c-1111",
                true,
            ),
            (
                "a configuration, slash form",
                "arn:aws:mq:eu-west-2:123456789012:configuration/c-1111",
                true,
            ),
            (
                "a broker, colon form",
                "arn:aws:mq:us-east-1:123456789012:broker:b-2222",
                true,
            ),
            (
                "a broker, slash form",
                "arn:aws:mq:us-east-1:123456789012:broker/b-2222",
                true,
            ),
            (
                "the broker resource form this service mints",
                "arn:aws:mq:us-east-1:123456789012:broker:primary:b-3333",
                true,
            ),
            (
                "another partition",
                "arn:aws-us-gov:mq:us-gov-west-1:123456789012:broker:b-4444",
                true,
            ),
            (
                "a kind this service holds no tag set for",
                "arn:aws:mq:us-east-1:123456789012:user:b-2222:admin",
                false,
            ),
            (
                "a resource field naming a kind with no id",
                "arn:aws:mq:us-east-1:123456789012:configuration",
                false,
            ),
            (
                "a resource field whose id is empty",
                "arn:aws:mq:us-east-1:123456789012:configuration:",
                false,
            ),
            (
                "another vendor's broker",
                "arn:aws:somethingelse:us-east-1:123456789012:broker:b-2222",
                false,
            ),
            ("a value that is no ARN", "c-1111", false),
            (
                "an ARN missing its resource field",
                "arn:aws:mq:us-east-1:123456789012",
                false,
            ),
        ];
        for (case, value, want) in rows {
            let got = addresses_taggable_resource(value);
            assert_eq!(
                got, *want,
                "case {case:?}: expected addresses_taggable_resource({value:?}) to be {want}, \
                 got {got}"
            );
        }
    }
}
