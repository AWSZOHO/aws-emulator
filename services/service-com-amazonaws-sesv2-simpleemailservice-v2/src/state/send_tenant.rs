// SPDX-License-Identifier: CC0-1.0

//! The tenant a SEND names, resolved against the account's tenants.
//!
//! `SendEmailRequest$TenantName` and `SendBulkEmailRequest$TenantName` are "the name of
//! the tenant through which this email will be sent": the member NAMES a resource of the
//! account, so a send carrying one is weighed against the account's tenant table, and a
//! value naming no tenant of it addresses nothing to send through. That resolution is
//! part of reading the REQUEST's own resources, so it happens before the message is
//! weighed against the account's sending identities: a send through a tenant that is not
//! there is refused for the tenant, whatever the state of the identity it would have sent
//! from.
//!
//! A tenant that DOES resolve then gates the send twice, because a tenant is what a
//! resource is granted to and what a sending decision is taken about: every resource the
//! send references has to be associated with that tenant, and the tenant's own sending
//! capability has to be on ([`send_tenant_refusal`]).
//!
//! Stated once here for both send paths, so the single and the bulk send cannot come to
//! disagree about which tenant a name resolves to, which sends that tenant admits, or how
//! a refusal reads; each handler wraps the sentence in the error its own model binds. Every
//! item is re-exported from [`crate::state`], so a handler reaches it as `crate::state::…`.

use super::ComAmazonawsSesv2SimpleemailserviceV2State;

/// How the SEND path words `NotFoundException` for a tenant the account does not hold.
///
/// The send path names the tenant AND the account it was looked for in, because a tenant
/// name is unique within one account and a send is scoped to the caller's — the same two
/// facts the create of an already-taken name reports ([`super::tenant_already_exists`]).
/// So this is a sentence of its own rather than the one the tenant's own surface answers
/// with ([`super::tenant_not_found`]): the fixed text is `Tenant ` + ` for AwsAccountId `
/// + ` not found.`, and the variable parts are the `TenantName` as the request spelled it
/// and the caller's account id.
pub fn send_tenant_not_found(tenant_name: &str, account_id: &str) -> String {
    format!("Tenant {tenant_name} for AwsAccountId {account_id} not found.")
}

/// The refusal a send that names the tenant `tenant_name` has to answer while the account
/// `account_id` holds no tenant under that name, and `None` when it holds one — or when
/// the send names no tenant at all, which is a send of the account itself.
///
/// Reporting only: the tenant table is read and nothing is written, so the resolution
/// leaves every later caller seeing exactly what it saw.
pub fn unresolved_send_tenant(
    store: &ComAmazonawsSesv2SimpleemailserviceV2State,
    tenant_name: Option<&str>,
    account_id: &str,
) -> Option<String> {
    let name = tenant_name?;
    (!store.tenants.contains_key(name)).then(|| send_tenant_not_found(name, account_id))
}

/// How the SEND path words the refusal of a send through a tenant the resources it
/// references are not associated with.
///
/// A tenant is the container a resource is granted to: `CreateTenantResourceAssociation`
/// binds "email identities, configuration sets, or email templates" to one, so a send that
/// names a tenant may use only the resources that tenant holds, and one naming any other is
/// refused the tenant's resources rather than being sent. The fixed text is `Tenant not
/// associated with resources [` … `].`, with `, ` between entries; the one variable part is
/// the ARN of each resource the send referenced that the tenant holds no association to, in
/// the order the send references them ([`send_referenced_resources`]).
pub fn tenant_resources_not_associated(resource_arns: &[&str]) -> String {
    format!(
        "Tenant not associated with resources [{}].",
        resource_arns.join(", ")
    )
}

/// How the SEND path words the refusal of a send through a tenant whose sending is off.
///
/// `Tenant$SendingStatus` is "the status of sending capability for the tenant", which the
/// reputation surface writes (`UpdateReputationEntityCustomerManagedStatus` over the
/// tenant's own entity) and every tenant read reports: while that status is
/// [`super::SENDING_STATUS_DISABLED`] the tenant has no ability to send, so a message
/// through it is rejected. The fixed text is `Sending disabled for <` … `>. For more
/// information, please check the resource configuration and status.` — the angle brackets
/// that delimit the resource are part of it, so a client reading the sentence finds the ARN
/// between them. The one variable part is the ARN of the tenant, which is the resource whose
/// status the sentence is about.
pub fn tenant_sending_disabled(tenant_arn: &str) -> String {
    format!(
        "Sending disabled for <{tenant_arn}>. For more information, please check the resource \
         configuration and status."
    )
}

/// What a send THROUGH a tenant is refused for, once the tenant itself has resolved.
///
/// Two conditions of the tenant, each reported in the error its own recording carries, which
/// is why this is an enum rather than one sentence: the handler wraps each in the shape its
/// own model binds.
pub enum SendTenantRefusal {
    /// A resource the send references is not one this tenant holds: the caller is not
    /// permitted the tenant's resources, which is `AccessDeniedException`.
    ResourcesNotAssociated(String),
    /// The tenant's own sending capability is switched off: the message is rejected, which
    /// is `MessageRejected`.
    SendingDisabled(String),
}

/// The refusal a send that names the tenant `tenant_name` and references
/// `referenced_resources` has to answer, and `None` when the tenant admits the send — or
/// when the send names no tenant at all, which is a send of the account itself.
///
/// The two gates of the TENANT, in the order a client has to act on them: every resource the
/// send references has to be associated with the tenant
/// ([`tenant_resources_not_associated`]), and the tenant's own sending capability has to be
/// on ([`tenant_sending_disabled`]). A tenant the account does not hold is settled before
/// this ([`unresolved_send_tenant`]), so a name this does not resolve admits the send.
///
/// Stated once here for both send paths, so the single and the bulk send cannot come to
/// disagree about which sends a tenant admits.
///
/// Reporting only: the tenant and association tables are read and nothing is written, so a
/// refused send leaves every later caller seeing exactly what it saw.
pub fn send_tenant_refusal(
    store: &ComAmazonawsSesv2SimpleemailserviceV2State,
    tenant_name: Option<&str>,
    referenced_resources: &[String],
) -> Option<SendTenantRefusal> {
    let tenant = store.tenants.get(tenant_name?)?;
    let unassociated: Vec<&str> = referenced_resources
        .iter()
        .map(String::as_str)
        .filter(|resource_arn| !super::tenant_holds_resource(store, tenant, resource_arn))
        .collect();
    if !unassociated.is_empty() {
        return Some(SendTenantRefusal::ResourcesNotAssociated(
            tenant_resources_not_associated(&unassociated),
        ));
    }
    (tenant.aggregate_sending_status() == super::SENDING_STATUS_DISABLED).then(|| {
        SendTenantRefusal::SendingDisabled(tenant_sending_disabled(&tenant.arn))
    })
}

/// The identity a send from `sender` RESOLVES to in `region` — the identity whose grants a
/// send from that mailbox is weighed against — as the name the identity is held under, and
/// `None` when the account holds no identity that answers for the mailbox at all.
///
/// A send names a MAILBOX and SES answers it with an IDENTITY, and the identity it answers
/// with is the one whose verification proves the mailbox: verifying a domain is what
/// authorises every address under it
/// ([`ComAmazonawsSesv2SimpleemailserviceV2State::verified_covering_domain`]), so an address
/// a verified domain identity of the account covers resolves to THAT DOMAIN, whether or not
/// the account also holds a record for the address itself. Only an address no verified domain
/// identity covers is its own authority and resolves to its own record.
///
/// Which is why a grant made over the address identity does not stand in for one over the
/// domain: the send is sent as the domain, so the domain is the resource the tenant has to
/// hold ([`send_referenced_resources`]) — and the refusal names the domain, which is the
/// association the caller still has to make.
///
/// Reporting only: the identity table is read and nothing is written.
pub fn resolved_sending_identity(
    store: &ComAmazonawsSesv2SimpleemailserviceV2State,
    region: &str,
    sender: &str,
) -> Option<String> {
    let identity = store.sending_identity_in(region, super::addr_spec(sender))?;
    let resolved = store.verified_covering_domain(identity).unwrap_or(identity);
    Some(resolved.name.clone())
}

/// The identity the send of `sender` is made UNDER, as the name the identity is held under:
/// the one the request NOMINATES when it names a `…IdentityArn` that authorises the sender
/// ([`super::nominated_identity_in`]), and otherwise the identity the sender resolves to
/// ([`resolved_sending_identity`]).
///
/// `None` where the send names no identity of this account at all. The ONE answer to "which
/// identity authorised this send", so the resource a tenant has to hold
/// ([`send_referenced_resources`]) and the identity an archived copy of the message reports
/// (`Metadata$SourceIdentity`, "the identity name used to authorize the sending action when sent
/// through a configuration set with archiving enabled") cannot differ.
///
/// Reporting only: the identity table is read and nothing is written.
pub fn sending_identity_name(
    store: &ComAmazonawsSesv2SimpleemailserviceV2State,
    region: &str,
    sender: &str,
    sender_identity_arn: Option<&str>,
) -> Option<String> {
    match sender_identity_arn {
        // The identity the request NOMINATES is the one the send is made under — and a value
        // naming no identity that authorises the sender names no resource of the account at all.
        Some(identity_arn) => super::nominated_identity_in(store, region, sender, identity_arn)
            .map(|record| record.name.clone()),
        None => resolved_sending_identity(store, region, sender),
    }
}

/// Every resource of this account a send REFERENCES, as the ARN each is addressed by, in the
/// order SES names them: the configuration set it is sent through, the identity it is sent
/// from, and the stored template its messages are rendered from.
///
/// These are the resources a tenant has to hold for a send through it to be served
/// ([`send_tenant_refusal`]) — the three kinds a tenant association may name
/// ([`super::TENANT_RESOURCE_TYPES`]), of which a send can reference one of each. The
/// SENDING IDENTITY is the identity the send is sent UNDER rather than the address it
/// spells: the one its `FromEmailAddressIdentityArn` names when the request nominates one
/// ([`super::nominated_identity_in`]), and otherwise the identity the sender resolves to
/// ([`resolved_sending_identity`]) — a verified domain identity authorises every address
/// under it, and it is that domain the association is held against.
///
/// Only a resource the account HOLDS is referenced: a configuration set or a template the
/// account holds nothing under is reported as not found by the gate that resolves it, so it
/// is not weighed here and that refusal keeps its place.
pub fn send_referenced_resources(
    store: &ComAmazonawsSesv2SimpleemailserviceV2State,
    region: &str,
    sender: &str,
    sender_identity_arn: Option<&str>,
    configuration_set_name: Option<&str>,
    template_name: Option<&str>,
) -> Vec<String> {
    let mut referenced = Vec::new();
    if let Some(name) = configuration_set_name
        .filter(|name| store.configuration_sets.contains_key(*name))
    {
        referenced.push(super::configuration_set_arn(region, name));
    }
    let sending_identity = sending_identity_name(store, region, sender, sender_identity_arn);
    if let Some(identity) = sending_identity {
        referenced.push(super::identity_arn(region, &identity));
    }
    if let Some(name) = template_name.filter(|name| store.email_templates.contains_key(*name)) {
        referenced.push(super::email_template_arn(region, name));
    }
    referenced
}
