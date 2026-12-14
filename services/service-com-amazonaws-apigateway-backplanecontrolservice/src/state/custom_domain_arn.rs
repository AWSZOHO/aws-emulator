// SPDX-License-Identifier: CC0-1.0

//! The ARNs this service PUBLISHES for its custom-domain records — a custom domain name and
//! a domain name access association of one — which name the ACCOUNT that owns the record.
//!
//! # The rule this module implements
//!
//! Two members of this service's surface report a record's own ARN back to the caller:
//! `DomainName$domainNameArn`, "The ARN of the domain name", and
//! `DomainNameAccessAssociation$domainNameAccessAssociationArn`, "The ARN of the domain name
//! access association resource"
//! (`smithy_query(query="shape",shape="DomainName,DomainNameAccessAssociation")`). Both are
//! IDENTITIES carried between accounts rather than addresses inside one:
//!
//! * `CreateDomainNameAccessAssociation` names the domain name an association is for by that
//!   very ARN, and `RejectDomainNameAccessAssociation` is defined on whether the pair of ARNs
//!   it is given names ONE account or TWO — "to reject a domain name access association with
//!   an access association source in another Amazon Web Services account, use this operation"
//!   — a decision nothing else in the request carries
//!   ([`super::arn_account`]);
//! * the same value is what another service reports as the resource holding a certificate of
//!   this account open (an ACM certificate's `InUseBy`), where the owner is the only thing
//!   saying whose resource it is.
//!
//! So an ARN of one of these records carries the owning account in the ARN's fifth field —
//! `arn:aws:apigateway:{region}:{account}:/domainnames/{domainName}+{domainNameId}` for a
//! private custom domain name, and the pair's own portion for an association of it — written
//! through [`::emulator_server::emulator_arn`], the one account this emulator serves.
//!
//! That is NOT the account-less form of [`super::service_arn`]
//! (`arn:aws:apigateway:{region}::/restapis/{id}`), which stays what it is: that form is API
//! Gateway's TAGGING ARN and the resource an authorization decision is taken on — an ARN that
//! ADDRESSES a record of this account rather than naming its owner — so the tag operations,
//! the cross-service tag index and the control-plane authorization gate keep it.
//!
//! Reading either ARN back is unchanged and account-INSENSITIVE
//! ([`super::parse_tagged_resource`] matches on the resource portion alone), so a caller may
//! still address a record by the account-less spelling and the ARN this service hands out
//! resolves to the record it was built from.

use super::{access_association_path, tagged_resource_path, TaggedResource, ARN_SERVICE};

/// The ARN, in `region`, that NAMES the custom-domain resource `resource` and the account
/// that owns it.
///
/// The resource portion is [`tagged_resource_path`]'s — the read URI of the record's own
/// operation, which is what [`super::parse_tagged_resource`] reads back — and the other five
/// fields are [`::emulator_server::emulator_arn`]'s, so the account is this emulator's one
/// account and never a literal.
fn owner_named_arn(region: &str, resource: &TaggedResource) -> String {
    ::emulator_server::emulator_arn(ARN_SERVICE, region, &tagged_resource_path(resource))
}

/// The ARN of the stored custom domain name addressed by `key` (a [`super::domain_name_key`]).
pub fn domain_name_arn(region: &str, key: &str) -> String {
    owner_named_arn(
        region,
        &TaggedResource::DomainName {
            domain_name_key: key.to_string(),
        },
    )
}

/// The ARN of the stored domain name access association of `access_association_source` with
/// the private custom domain name `domain_name_key`.
///
/// The resource portion is the one [`super::parse_tagged_resource`] reads back, so the ARN
/// this service REPORTS from a create is the ARN its readers, its tag operations,
/// `DeleteDomainNameAccessAssociation` and `RejectDomainNameAccessAssociation` resolve again.
pub fn domain_name_access_association_arn(
    region: &str,
    domain_name_key: &str,
    access_association_source: &str,
) -> String {
    owner_named_arn(
        region,
        &TaggedResource::DomainNameAccessAssociation {
            access_association_path: access_association_path(
                domain_name_key,
                access_association_source,
            ),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every ARN this module mints names the emulator's account, whatever the Region, the
    /// domain name and the association source are — and is read back into the record it was
    /// built from.
    ///
    /// Rows differ along the Region, the FORM of the domain name key (a plain name, a private
    /// record's `name+id`, a wildcard, a long multi-label name) and the width of the source
    /// identifier.
    #[test]
    fn a_published_custom_domain_arn_names_the_owning_account() {
        let account = ::emulator_server::emulator_account_id();
        let rows: Vec<(&str, &str, &str, &str)> = vec![
            ("a plain name", "us-east-1", "api.example.com", "vpce-0a1b2c3d"),
            (
                "a private record's name and id",
                "us-west-2",
                "api.example.com+abcd1234",
                "vpce-0123456789abcdef0",
            ),
            (
                "a wildcard name",
                "eu-west-3",
                "*.example.net+zzzzz99999",
                "vpce-00000000000000009",
            ),
            (
                "a long multi-label name",
                "ap-southeast-2",
                "deeply.nested.private.api.example.co.uk",
                "vpce-00000000000000001",
            ),
        ];
        for (case, region, key, source) in rows {
            let domain = domain_name_arn(region, key);
            assert_eq!(
                domain,
                format!("arn:aws:apigateway:{region}:{account}:/domainnames/{key}"),
                "case {case:?}: expected the owner-named domain name ARN, got {domain:?}"
            );
            let association = domain_name_access_association_arn(region, key, source);
            assert_eq!(
                association,
                format!(
                    "arn:aws:apigateway:{region}:{account}:/domainnameaccessassociations/\
                     domainname/{key}/vpcesource/{source}"
                ),
                "case {case:?}: expected the owner-named association ARN, got {association:?}"
            );
            // Both ARNs name this account, which is what makes a pair of them a SAME-account
            // pair for `RejectDomainNameAccessAssociation`.
            for arn in [&domain, &association] {
                assert_eq!(
                    crate::state::arn_account(arn),
                    Some(account),
                    "case {case:?}: expected the account field {account:?}, got {arn:?}"
                );
            }
            // And each still reads back into the record it was built from.
            assert_eq!(
                crate::state::parse_tagged_resource(&domain),
                Some(TaggedResource::DomainName {
                    domain_name_key: key.to_string(),
                }),
                "case {case:?}: expected {domain:?} to resolve to its own record"
            );
            assert_eq!(
                crate::state::parse_tagged_resource(&association),
                Some(TaggedResource::DomainNameAccessAssociation {
                    access_association_path: access_association_path(key, source),
                }),
                "case {case:?}: expected {association:?} to resolve to its own record"
            );
        }
    }
}
