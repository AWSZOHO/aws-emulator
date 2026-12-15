// SPDX-License-Identifier: CC0-1.0

//! Where the calling account STANDS in an AWS ORGANIZATION — read out of the service that owns
//! that fact.
//!
//! `UpdateCapacityManagerOrganizationsAccess` "controls whether Capacity Manager can aggregate
//! data from all accounts in your Amazon Web Services Organization or only from the current
//! account", so turning that setting on is a statement about an organization, and about EVERY
//! account in it. An organization is not EC2's resource: "the account whose user is calling the
//! CreateOrganization operation automatically becomes the management account of the new
//! organization", so the fact has ONE owner and one writer, AWS Organizations.
//!
//! BELONGING to an organization is not the standing that setting takes. An organization-wide
//! facility is the MANAGEMENT account's to turn on — every account other than that one (and the
//! administrators it delegates, which this emulator's Organizations control plane serves no
//! registration for: `RegisterDelegatedAdministrator` and `ListDelegatedAdministrators` are
//! unimplemented there) can read and change nothing of the organization, and trusted access for
//! a service is enabled from the management account alone. So a MEMBER account asking Capacity
//! Manager to aggregate across the organization it belongs to is asking for data about accounts
//! it has no standing over, and is refused exactly as an account that belongs to no organization
//! at all is ([`super::capacity_manager_organization_trusted_access_disabled`]) rather than
//! recording a scope it could not aggregate across.
//!
//! This service therefore keeps NO copy of the standing and no flag of its own: it asks AWS
//! Organizations over the in-process callback
//! ([`smithy_server_runtime::OperationContext::callback`]) the framework hands every handler for
//! calling another emulated service, through the one construction of that client this workspace
//! has ([`::service_common::organizations_client`]) — the way [`super::acm_certificates`] asks
//! Certificate Manager about a certificate an EC2 request named. The transport is what makes the
//! call in-process: no socket is opened, no name is resolved, and the endpoint URL is addressing
//! for that transport rather than a host this process connects to. Nothing is cached, so an
//! organization a client creates through Organizations is immediately what this gate sees, one it
//! deletes is immediately gone again, and no state of EC2's has to be seeded for an account to
//! stand anywhere.
//!
//! An answer that is not an organization the caller manages means the caller administers none:
//! Organizations reports `AWSOrganizationsNotInUseException` for an account that belongs to no
//! organization, it reports the MANAGEMENT account of the organization an account merely joined,
//! and an emulator serving no Organizations control plane at all holds no organization the
//! account could manage either. All three are the no-standing case.

use smithy_server_runtime::OperationContext;

/// The Region AWS Organizations' single global endpoint is addressed at.
///
/// Organizations is partition-global: it holds one organization per management account
/// whichever Region it is asked in, so this is this service's own constant rather than anything
/// read off a request — no part of a caller's request becomes a destination.
pub const ORGANIZATIONS_HOME_REGION: &str = super::DEFAULT_REGION;

/// The id of the organization the calling account MANAGES, or `None` when it manages none.
///
/// A READ of another service: it asks `DescribeOrganization`, which "retrieves information
/// about the organization that the user's account belongs to" and writes nothing, and compares
/// the organization's management account with the account this emulator serves — "the account
/// whose user is calling the CreateOrganization operation automatically becomes the management
/// account of the new organization" (`Organization$MasterAccountId` is the member that names
/// it).
///
/// `None` for an account that belongs to no organization, for a MEMBER of an organization
/// another account manages, and for an emulator whose Organizations control plane did not answer
/// at all — the three no-standing cases this module documents.
pub async fn organization_managed_by_the_account(ctx: &OperationContext<'_>) -> Option<String> {
    let organizations = ::service_common::organizations_client::organizations_client(
        ctx.callback(),
        ORGANIZATIONS_HOME_REGION,
    );
    let organization = organizations
        .describe_organization()
        .send()
        .await
        .ok()?
        .organization?;
    if organization.master_account_id.as_deref() != Some(::engine::emulator_account_id()) {
        return None;
    }
    organization.id
}

/// Whether the calling account ADMINISTERS an AWS Organization — the standing a request asking
/// Capacity Manager to aggregate across the organization is judged by.
///
/// One line over [`organization_managed_by_the_account`], so the standing this crate gates on
/// and the organization it reads a path out of ([`super::owning_account_organization_path`]) ask
/// AWS Organizations the same question.
pub async fn account_administers_an_organization(ctx: &OperationContext<'_>) -> bool {
    organization_managed_by_the_account(ctx).await.is_some()
}
