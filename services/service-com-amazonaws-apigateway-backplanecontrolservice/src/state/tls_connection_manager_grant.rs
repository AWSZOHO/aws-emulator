// SPDX-License-Identifier: CC0-1.0

//! The KMS grant the TLS connection manager holds for a custom domain name that PRESENTS a
//! Certificate Manager certificate — the ONE statement of that rule, so every call that
//! leaves a domain name presenting a certificate (or stops it presenting one) records the
//! same thing in KMS.
//!
//! # The rule this module implements
//!
//! A custom domain name TERMINATES TLS for the requests it serves, under the certificate its
//! endpoint member names — "the reference to an Amazon Web Services-managed certificate that
//! will be used by edge-optimized endpoint or private endpoint for this domain name"
//! (`certificateArn`) and the same sentence for a regional endpoint
//! (`regionalCertificateArn`). Completing a handshake with that certificate means using its
//! PRIVATE KEY, which Certificate Manager keeps encrypted under the Amazon Web Services
//! managed key of that service — the key `alias/aws/acm` resolves to in the account
//! ([`ACM_MANAGED_KEY_ALIAS`]). The component that runs the handshake is therefore not the
//! caller that configured the domain name: it needs its own standing permission to decrypt
//! that key material, long after the configuring call has returned, and the instrument KMS
//! has for that is a GRANT — "a policy instrument that allows Amazon Web Services principals
//! to use KMS keys in cryptographic operations"
//! (`smithy_query(query="doc",shape="CreateGrant",model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`).
//!
//! So the grant follows the configuration, for every domain name whose handshakes this
//! service's own endpoint terminates:
//!
//! * a domain name presenting a certificate holds exactly ONE grant on that key, whichever
//!   call left it presenting one;
//! * a domain name whose certificate member is patched to ANOTHER certificate holds its grant
//!   for that certificate instead, and the grant for the certificate it no longer presents is
//!   retired;
//! * a domain name that presents no certificate, and one that is gone, hold none.
//!
//! That is what makes the permission AUDITABLE: `kms:ListGrants` on the Certificate Manager
//! managed key is where a key owner reads which resources may decrypt the certificates they
//! present, and revoking the grant is how that permission is taken away.
//!
//! WHICH records hold one is decided by WHO terminates the handshake. A `PRIVATE` or
//! `REGIONAL` domain name is served by an endpoint of this service — the socket this emulator
//! opens for it runs the server side of the handshake itself with the material Certificate
//! Manager holds (`crate::service::custom_domain_socket`) — so the certificate its endpoint
//! member names is one that has to be decrypted for it. An edge-optimized (`EDGE`) record is
//! served by the CloudFront distribution API Gateway puts in front of it
//! (`DomainName$distributionDomainName`), which is another service's endpoint and takes its
//! own permission where it terminates, so no grant is recorded here for it.
//! `ownershipVerificationCertificateArn` is not among them either whichever endpoint serves
//! the record: it is "the ARN of the public certificate issued by ACM to validate ownership
//! of your custom domain", which proves ownership of the name rather than serving its
//! traffic, so nothing decrypts a private key for it.
//!
//! WHO the grant is for is the TLS connection manager, under its REGIONAL service principal
//! ([`tls_connection_manager_principal`]): the handshake it runs is the domain name's, in the
//! Region the domain name and the key both answer at. That principal is not an IAM identity
//! ARN, which is the only form `CreateGrant` takes from a caller
//! (`service_com_amazonaws_kms_trentservice::state::names_a_principal_arn`), so this grant is
//! not one any request could have made: the SERVICE takes it, which is why it is written into
//! the KMS store here rather than through that operation.
//!
//! WHAT it permits is the one use the handshake makes of the key — `Decrypt`
//! ([`GRANT_OPERATIONS`]) — and WHICH material it permits it for is named by the grant's
//! encryption-context constraint: the certificate being decrypted
//! ([`CERTIFICATE_ARN_CONTEXT_KEY`]) and the domain name presenting it
//! ([`DOMAIN_NAME_ARN_CONTEXT_KEY`]), both of which the request must carry EXACTLY —
//! "these encryption context constraints allow the permissions in the grant only when the
//! encryption context in the request matches (EncryptionContextEquals) … the encryption
//! context specified in the constraint"
//! (`smithy_query(query="doc",shape="CreateGrantRequest",member="Constraints",model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`).
//! So the permission reaches ONE certificate presented by ONE domain name and nothing else.
//!
//! The grant is written in the KMS service's own store, reached through the SAME shared
//! engine this service's handlers reach their own store through — the store `kms:CreateGrant`
//! writes and `kms:ListGrants`, `kms:ListRetirableGrants` and `kms:RevokeGrant` report and
//! move. An engine handing out no KMS store records nothing: there is no KMS to hold a grant,
//! and the domain name is created either way, exactly as the certificate-association
//! directory is left unwritten when no engine holds one
//! (`crate::state::certificate_association_directory`).
//!
//! LOCKING: this takes the KMS store's guard and takes no other, and every caller calls it
//! with this service's own store lock RELEASED. No KMS operation reads this service's store,
//! so the two can never be taken in opposite orders, and the work done here is one lookup and
//! one write.

use ::std::collections::HashMap;
use ::std::time::SystemTime;

use ::service_com_amazonaws_kms_trentservice::ops::types::GrantConstraints;
use ::service_com_amazonaws_kms_trentservice::state as kms_store;

use super::DomainNameEntry;

/// The predefined alias of the Amazon Web Services managed key Certificate Manager keeps a
/// certificate's private key encrypted under, which is therefore the key a grant to decrypt
/// that material is taken on.
///
/// `alias/aws/<service-name>` is the form of such an alias, and the service whose material
/// this is is Certificate Manager, under the `acm` namespace its own ARNs and endpoint carry.
/// The alias carries no key until one is asked for — "if you specify a predefined Amazon Web
/// Services alias (an Amazon Web Services alias with no key ID), KMS associates the alias
/// with an Amazon Web Services managed key"
/// (`smithy_query(query="doc",shape="DescribeKeyRequest",member="KeyId",model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`)
/// — and taking this grant is such a call, so the key exists from the first domain name that
/// needs the permission whether or not anything described the alias first.
pub const ACM_MANAGED_KEY_ALIAS: &str = "alias/aws/acm";

/// The service the grant is FOR, as a service principal names it: the TLS connection manager,
/// the component that holds a certificate's key material open to complete the handshakes the
/// resources presenting that certificate serve.
const TLS_CONNECTION_MANAGER_SERVICE: &str = "tlsconnectionmanager";

/// What the grant permits: `Decrypt`, and nothing else.
///
/// The one thing running a handshake needs of the key — the private key of the certificate
/// being presented is held encrypted under it, so it is decrypted to be used. A grant is "a
/// policy instrument that allows Amazon Web Services principals to use KMS keys in
/// cryptographic operations", so nothing that is not that use is in it: no management
/// operation, and neither half of an encrypt, which belongs to the service that ENCRYPTED the
/// material rather than to the one presenting it. The value is one of the KMS model's
/// `GrantOperation` enum
/// (`smithy_query(query="shape",shape="GrantOperation",model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`).
pub const GRANT_OPERATIONS: &[&str] = &["Decrypt"];

/// The encryption-context key the CERTIFICATE whose material is being decrypted is named
/// under, in the `EncryptionContextEquals` constraint that scopes this grant.
///
/// Certificate Manager encrypts each certificate's private key under an encryption context
/// naming that certificate by its own ARN, which is what confines a grant — and a key policy
/// written against it — to ONE certificate.
pub const CERTIFICATE_ARN_CONTEXT_KEY: &str = "aws:acm:arn";

/// The encryption-context key the RESOURCE presenting the certificate is named under, in the
/// same constraint: this service's domain name, by the ARN that identifies it across accounts
/// and Regions (`DomainName$domainNameArn`).
///
/// It is what makes the permission one domain name's rather than the account's: two domain
/// names presenting one certificate hold a grant each, and retiring one leaves the other's.
pub const DOMAIN_NAME_ARN_CONTEXT_KEY: &str = "aws:apigateway:arn";

/// The principal the grant is for: the TLS connection manager, in `region`.
///
/// An AWS service principal is `<service>.amazonaws.com`, and the REGIONAL form
/// `<service>.<region>.amazonaws.com` names the service in ONE Region — which is the Region
/// the grant belongs to, since a custom domain name and the key the certificate it presents
/// is encrypted under both answer at that Region's endpoint.
#[must_use]
pub fn tls_connection_manager_principal(region: &str) -> String {
    format!("{TLS_CONNECTION_MANAGER_SERVICE}.{region}.amazonaws.com")
}

/// The certificate `record`'s own endpoint PRESENTS in the handshakes it terminates, or
/// `None` for a record whose handshakes this service's endpoints do not terminate and for one
/// that presents no Certificate Manager certificate at all.
///
/// WHICH member names that certificate is a fact about the ENDPOINT, read exactly as
/// `CreateDomainName`'s own completeness check reads it: a `REGIONAL` endpoint presents what
/// `regionalCertificateArn` names and a `PRIVATE` one what `certificateArn` names. An
/// edge-optimized record presents its certificate at a CloudFront distribution instead (see
/// this module's documentation), and a record that uploaded certificate MATERIAL rather than
/// referencing a certificate names no ARN, so Certificate Manager holds no key material for
/// it and there is nothing to decrypt.
#[must_use]
pub fn presented_certificate_arn(record: &DomainNameEntry) -> Option<&str> {
    let types = record
        .endpoint_configuration
        .as_ref()
        .and_then(|configuration| configuration.types.as_ref());
    let is = |endpoint_type: &str| {
        types.is_some_and(|types| types.iter().any(|kind| kind == endpoint_type))
    };
    let presented = if is(super::PRIVATE_ENDPOINT_TYPE) {
        record.certificate_arn.as_deref()
    } else if is(super::REGIONAL_ENDPOINT_TYPE) {
        record.regional_certificate_arn.as_deref()
    } else {
        None
    };
    presented.map(str::trim).filter(|arn| !arn.is_empty())
}

/// Bring the grants KMS holds for the domain name `domain_name_arn` into line with the
/// certificate it PRESENTS now: one grant for the certificate `presented` names, and none
/// anywhere else.
///
/// `region` is the Region the domain name answers at, which is the Region its certificate's
/// key is held in and so the Region the grant belongs to. `presented` is the certificate the
/// record presents AFTER the call — `None` for a record that presents none, for one whose
/// handshakes this service does not terminate, and for one that no longer exists
/// ([`presented_certificate_arn`]).
///
/// Idempotent: a call that leaves the domain name presenting the certificate it already
/// presented keeps the grant it already holds rather than taking a second one, so no sequence
/// of updates grows the key's grants.
pub fn settle_domain_name_grant<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    domain_name_arn: &str,
    presented: Option<&str>,
) {
    let Some(state) = kms_store::service_state(engine) else {
        return;
    };
    let mut keys = state.lock();

    // What this domain name already holds. A grant is recognised by what it SAYS — the TLS
    // connection manager's principal, constrained to this domain name — rather than by an id
    // this service would have to remember, so one domain name holds one grant whichever call
    // took it, and a grant a key owner revoked stays revoked.
    let held: Vec<(String, bool)> = keys
        .grants_in(region)
        .into_iter()
        .filter(|grant| grants_this_domain_name(grant, region, domain_name_arn))
        .map(|grant| {
            (
                grant.grant_id.clone(),
                context_value(grant, CERTIFICATE_ARN_CONTEXT_KEY) == presented,
            )
        })
        .collect();
    let mut for_the_presented_certificate = false;
    for (grant_id, names_the_presented_certificate) in held {
        if presented.is_some() && names_the_presented_certificate {
            for_the_presented_certificate = true;
        } else {
            // The domain name no longer presents the certificate this grant was taken for —
            // the member was patched to another certificate, cleared, or the record is gone —
            // so the permission it gave goes back.
            keys.remove_grant(region, &grant_id);
        }
    }

    let Some(presented) = presented else {
        return;
    };
    if for_the_presented_certificate {
        return;
    }
    // The key Certificate Manager's material is encrypted under, which the predefined alias
    // names (see [`ACM_MANAGED_KEY_ALIAS`]). An account whose store cannot hold another key
    // gets no grant rather than one on a key nothing resolves.
    let Some((key_id, key_arn)) = keys
        .associate_predefined_aws_alias(region, ACM_MANAGED_KEY_ALIAS)
        .map(|key| (key.key_id.clone(), key.arn.clone()))
    else {
        return;
    };
    // The KMS store is bounded, by the same bounds its own `CreateGrant` keeps: past them no
    // grant is written, exactly as that operation writes none.
    if !keys.has_room_for_another_grant()
        || keys.grants_for_key(region, &key_id).len() >= kms_store::MAX_GRANTS_PER_KEY
    {
        return;
    }
    // A grant id is drawn from the OS CSPRNG, as every KMS grant id is; a platform that
    // refuses entropy leaves no grant rather than a predictable id.
    let Some(grant_id) = kms_store::mint_grant_id() else {
        return;
    };
    keys.insert_grant(kms_store::Grant {
        grant_id,
        key_id,
        key_arn,
        region: region.to_string(),
        issuing_account: kms_store::issuing_account_arn(),
        // "If a name was provided in the CreateGrant request, that name is returned.
        // Otherwise this value is null"
        // (`smithy_query(query="doc",shape="GrantListEntry",member="Name",model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`):
        // no request made this grant, so it carries no name.
        name: None,
        creation_date: SystemTime::now(),
        grantee_principal: Some(tls_connection_manager_principal(region)),
        grantee_service_principal: None,
        // The grant nominates nobody to retire it: what retires it is the domain name
        // stopping presenting the certificate, which is this service's own doing above, and
        // the account holds `kms:RevokeGrant` on a key Amazon Web Services manages
        // whether or not a principal is nominated.
        retiring_principal: None,
        retiring_service_principal: None,
        operations: GRANT_OPERATIONS
            .iter()
            .map(|operation| (*operation).to_string())
            .collect(),
        constraints: Some(GrantConstraints {
            encryption_context_equals: Some(HashMap::from([
                (
                    CERTIFICATE_ARN_CONTEXT_KEY.to_string(),
                    presented.to_string(),
                ),
                (
                    DOMAIN_NAME_ARN_CONTEXT_KEY.to_string(),
                    domain_name_arn.to_string(),
                ),
            ])),
            ..GrantConstraints::default()
        }),
    });
}

/// Whether `grant` is a grant the TLS connection manager holds for the domain name
/// `domain_name_arn` in `region`: one for that principal, constrained to that domain name
/// ([`DOMAIN_NAME_ARN_CONTEXT_KEY`]).
fn grants_this_domain_name(
    grant: &kms_store::Grant,
    region: &str,
    domain_name_arn: &str,
) -> bool {
    grant.grantee_principal.as_deref() == Some(tls_connection_manager_principal(region).as_str())
        && context_value(grant, DOMAIN_NAME_ARN_CONTEXT_KEY) == Some(domain_name_arn)
}

/// What `grant`'s `EncryptionContextEquals` constraint requires for the context key `key`, or
/// `None` when the grant carries no such requirement.
fn context_value<'grant>(grant: &'grant kms_store::Grant, key: &str) -> Option<&'grant str> {
    grant
        .constraints
        .as_ref()
        .and_then(|constraints| constraints.encryption_context_equals.as_ref())
        .and_then(|context| context.get(key))
        .map(String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::EndpointConfiguration;

    /// A stored record configured for `types` with the two certificate members `certificate`
    /// and `regional_certificate` name.
    fn record(
        types: &[&str],
        certificate: Option<&str>,
        regional_certificate: Option<&str>,
    ) -> DomainNameEntry {
        DomainNameEntry {
            domain_name: "api.example.com".to_string(),
            domain_name_id: types
                .contains(&crate::state::PRIVATE_ENDPOINT_TYPE)
                .then(|| "abcd1234".to_string()),
            certificate_arn: certificate.map(str::to_string),
            regional_certificate_arn: regional_certificate.map(str::to_string),
            endpoint_configuration: Some(EndpointConfiguration {
                types: Some(types.iter().map(|kind| (*kind).to_string()).collect()),
                ..EndpointConfiguration::default()
            }),
            ..DomainNameEntry::default()
        }
    }

    /// WHICH member names the certificate a record's own endpoint presents, over every
    /// endpoint type and both members: the rows differ along the endpoint type, which of the
    /// members is set, and whether the value names a certificate at all.
    #[test]
    fn the_presented_certificate_is_the_endpoints_own_member() {
        let edge = crate::state::DEFAULT_ENDPOINT_TYPE;
        let regional = crate::state::REGIONAL_ENDPOINT_TYPE;
        let private = crate::state::PRIVATE_ENDPOINT_TYPE;
        let cases: Vec<(&str, DomainNameEntry, Option<&str>)> = vec![
            (
                "a private record referencing a certificate",
                record(&[private], Some("arn:aws:acm:us-east-1:1:certificate/p"), None),
                Some("arn:aws:acm:us-east-1:1:certificate/p"),
            ),
            (
                "a regional record referencing a certificate",
                record(&[regional], None, Some("arn:aws:acm:us-east-1:1:certificate/r")),
                Some("arn:aws:acm:us-east-1:1:certificate/r"),
            ),
            (
                "an edge-optimized record, served by a distribution",
                record(&[edge], Some("arn:aws:acm:us-east-1:1:certificate/e"), None),
                None,
            ),
            (
                "a record carrying no endpoint type at all",
                record(&[], Some("arn:aws:acm:us-east-1:1:certificate/d"), None),
                None,
            ),
            (
                "a private record whose certificate member is the regional one",
                record(&[private], None, Some("arn:aws:acm:us-east-1:1:certificate/x")),
                None,
            ),
            (
                "a regional record whose certificate member is the private one",
                record(&[regional], Some("arn:aws:acm:us-east-1:1:certificate/x"), None),
                None,
            ),
            (
                "a private record whose member is blank",
                record(&[private], Some("   "), None),
                None,
            ),
        ];
        for (case, entry, expected) in cases {
            let presented = presented_certificate_arn(&entry);
            assert_eq!(
                presented, expected,
                "case {case:?}: expected {expected:?}, got {presented:?}"
            );
        }
    }

    /// The principal a grant is taken for names the TLS connection manager in the Region the
    /// domain name answers at, so two Regions' grants are told apart by it.
    #[test]
    fn the_grantee_is_the_regional_tls_connection_manager() {
        for region in ["us-east-1", "eu-west-3", "ap-southeast-2"] {
            let principal = tls_connection_manager_principal(region);
            assert_eq!(
                principal,
                format!("tlsconnectionmanager.{region}.amazonaws.com"),
                "case {region:?}: expected the regional service principal, got {principal:?}"
            );
        }
    }
}
