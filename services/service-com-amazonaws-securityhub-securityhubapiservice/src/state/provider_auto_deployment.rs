// SPDX-License-Identifier: CC0-1.0

//! The Extended plan AUTO DEPLOYMENT plane: the provider tenant `CreateProviderTenant`
//! creates and the provider deployments created inside it.
//!
//! # What the two resources are
//!
//! A provider TENANT registers the organization with the provider of one Extended plan
//! product ("A provider tenant registers your organization with the provider of the
//! product", `smithy_query(query="doc", shape="CreateProviderTenant")`), and the
//! organization holds at most one tenant per product. A provider DEPLOYMENT is "a
//! configuration that you can deploy to the accounts in your organization. It deploys one
//! capability of an Extended plan product" (`smithy_query(query="doc",
//! shape="CreateProviderDeployment")`), and every deployment belongs to one tenant.
//!
//! Both are created by the delegated administrator of the organization in the Region the
//! call is signed for, so both are keyed on that account and Region beside the identifier
//! this service mints for them ([`AutoDeploymentKey`]) — the same account/Region scoping
//! every other resource of this store carries.
//!
//! # The statuses, and who moves them
//!
//! Neither resource is created ready: the PROVIDER provisions a tenant and a capability,
//! and `PutProviderParameters` is the call the provider answers a provisioning request with.
//! Each record therefore carries the instant its CURRENT status was entered
//! ([`ProviderTenant::status_entered_nanos`]), and [`materialise_auto_deployment`] is what
//! moves a status the clock already owes — the transition a create, a start or a delete
//! asked for, due one span after the call that asked for it ([`AUTO_DEPLOYMENT_SPAN_NANOS`]).
//! A deployment waits for its tenant: `CAPABILITY_PROVISIONING_COMPLETED` is where it stands
//! "until the tenant is ready and the provider sends the required provider parameters"
//! (`smithy_query(query="shape", shape="DeploymentStatus")`), so that span is counted from
//! the later of the two.
//!
//! Nothing here reaches outside this store: the emulator provisions no provider tenant and
//! runs no CloudFormation stack, so a deployment reports neither a stack ARN nor the request
//! token of a stack operation — both are optional members the model describes as a
//! CloudFormation stack's own ("The ARN of the CloudFormation stack of a provider
//! deployment"), and this plane creates no stack to name.

use std::collections::HashMap;

use crate::ops::types::{
    DeploymentParameter, DeploymentTargets, ProviderDeploymentSummary, ProviderParameter,
    ProviderTenantSummary, TenantDataItem,
};

use super::*;

/// The resource type a provider tenant's ARN carries
/// (`arn:aws:securityhub:<region>:<account>:providertenant/<id>`), spelled as the model's
/// own URI for the resource spells it (`/providertenants/{TenantId}`), which is how this
/// crate's other minted ARNs are spelled too ([`HUB_V2_RESOURCE`] is `hubv2/default`).
pub const PROVIDER_TENANT_RESOURCE_TYPE: &str = "providertenant";

/// The resource type a provider deployment's ARN carries
/// (`arn:aws:securityhub:<region>:<account>:providerdeployment/<id>`), spelled as the
/// model's own URI for the resource spells it (`/providerdeployments/{DeploymentId}`).
pub const PROVIDER_DEPLOYMENT_RESOURCE_TYPE: &str = "providerdeployment";

/// How long a status transition this plane owes takes to fall due, in whole nanoseconds: one
/// span per level of the chain, so a caller that reads straight after a call still sees the
/// transient status and the refusals that status carries.
pub const AUTO_DEPLOYMENT_SPAN_NANOS: i128 = 3_000_000_000;

// The `TenantStatus` values, in the order `smithy_query(query="shape",
// shape="TenantStatus")` lists them.

/// "The provider is provisioning your tenant."
pub const TENANT_PROVISIONING_IN_PROGRESS: &str = "PROVIDER_PROVISIONING_IN_PROGRESS";
/// "The provider completed the provisioning of your tenant."
pub const TENANT_PROVISIONING_COMPLETED: &str = "PROVIDER_PROVISIONING_COMPLETED";
/// "The provisioning of your tenant failed. `TenantStatusReason` describes the cause."
pub const TENANT_PROVISIONING_FAILED: &str = "PROVIDER_PROVISIONING_FAILED";
/// "You deleted the tenant."
pub const TENANT_DELETED: &str = "DELETED";

// The `DeploymentStatus` values, in the order `smithy_query(query="shape",
// shape="DeploymentStatus")` lists them.

/// "The provider is provisioning the capability."
pub const DEPLOYMENT_CAPABILITY_PROVISIONING_IN_PROGRESS: &str =
    "CAPABILITY_PROVISIONING_IN_PROGRESS";
/// "The provider completed the provisioning of the capability. Security Hub waits until the
/// tenant is ready and the provider sends the required provider parameters."
pub const DEPLOYMENT_CAPABILITY_PROVISIONING_COMPLETED: &str = "CAPABILITY_PROVISIONING_COMPLETED";
/// "The provisioning of the capability failed."
pub const DEPLOYMENT_CAPABILITY_PROVISIONING_FAILED: &str = "CAPABILITY_PROVISIONING_FAILED";
/// "The tenant is ready and the provider sent the required provider parameters. You can
/// start the deployment."
pub const DEPLOYMENT_PENDING_DEPLOYMENT: &str = "PENDING_DEPLOYMENT";
/// "CloudFormation creates or updates the stack and the stack set."
pub const DEPLOYMENT_DEPLOYING: &str = "DEPLOYING";
/// "The stack operation failed, or at least one stack instance failed or was cancelled."
pub const DEPLOYMENT_DEPLOY_FAILED: &str = "DEPLOY_FAILED";
/// "CloudFormation completed the stack, and no stack instance failed or was cancelled."
pub const DEPLOYMENT_DEPLOYED: &str = "DEPLOYED";
/// The deletion a `DeleteProviderDeployment` asked for is running.
pub const DEPLOYMENT_DELETING: &str = "DELETING";
/// The deletion failed.
pub const DEPLOYMENT_DELETE_FAILED: &str = "DELETE_FAILED";
/// The deployment and the resources it deployed are gone.
pub const DEPLOYMENT_DELETED: &str = "DELETED";

/// The `EncryptionKeyType` values (`smithy_query(query="shape", shape="EncryptionKeyType")`).
pub const ENCRYPTION_KEY_AWS_OWNED: &str = "AWS_OWNED_KEY";
/// A customer managed key in KMS, named by `KmsEncryptionKeyId`.
pub const ENCRYPTION_KEY_CUSTOMER_MANAGED: &str = "CUSTOMER_MANAGED_KEY";

/// The `AutoDeploymentMode` values (`smithy_query(query="shape", shape="AutoDeploymentMode")`).
/// "Security Hub starts the deployment after the provider completes the provisioning."
pub const AUTO_DEPLOYMENT_MODE_ENABLED: &str = "ENABLED";
/// "You start the deployment with `StartProviderDeployment`."
pub const AUTO_DEPLOYMENT_MODE_DISABLED: &str = "DISABLED";

/// `CreateProviderDeployment`'s documented default for `AutoDeploymentMode`: the member is
/// optional and the mode that needs no further call is the one Security Hub names when the
/// request names none.
pub const DEFAULT_AUTO_DEPLOYMENT_MODE: &str = AUTO_DEPLOYMENT_MODE_DISABLED;

/// The `DeploymentTargetType` values (`smithy_query(query="shape",
/// shape="DeploymentTargets")`, member `TargetType`): every account of the organization, or
/// the accounts of the organizational units the request names.
pub const DEPLOYMENT_TARGET_ALL_ACCOUNTS: &str = "ALL_ACCOUNTS";
/// The accounts of the OUs the request names.
pub const DEPLOYMENT_TARGET_ORGANIZATIONAL_UNITS: &str = "ORGANIZATIONAL_UNITS";

/// The `ProvisioningStatus` values a provider reports with `PutProviderParameters`
/// (`smithy_query(query="shape", shape="ProvisioningStatus")`).
pub const PROVISIONING_ACKNOWLEDGED: &str = "ACKNOWLEDGED";
/// "The provider provisions the tenant or the capability."
pub const PROVISIONING_IN_PROGRESS: &str = "IN_PROGRESS";
/// "The provider completed the provisioning."
pub const PROVISIONING_COMPLETED: &str = "COMPLETED";
/// "The provisioning failed. `FailedReason` describes the cause."
pub const PROVISIONING_FAILED: &str = "FAILED";

/// The version of the capability template a deployment uses. The emulator publishes no
/// per-product capability catalog, so it serves ONE version of every capability template and
/// every deployment of it reports that version; `CapabilityVersion` is a `@required` output
/// member, so there is a version to report whatever the capability.
pub const CAPABILITY_TEMPLATE_VERSION: &str = "1";

/// How many Regions one deployment may target, and how long one Region name may be: the
/// model bounds `TargetRegions` at 50 entries and puts no bound on an entry, so the length
/// is held to the same figure every other Region list of this store is held to
/// ([`MAX_REGION_NAME_LEN`]) — one stored record must not grow with whatever a caller sends.
pub const MAX_DEPLOYMENT_TARGET_REGIONS: usize = 50;

/// How many provider tenants this store holds for one account and Region, and how many
/// provider deployments.
///
/// The organization holds one tenant per PRODUCT, and a `ProductId` is a caller-chosen string
/// the emulator publishes no catalog of, so the per-product singleton bounds the store only
/// together with a cap on how many products it holds a tenant for at all; the number of
/// deployments is bounded by nothing the model states. Both figures are CHOSEN, not
/// published: a caller signing up for every Extended plan product the Security Hub User Guide
/// lists, and deploying every capability of each, stays far below them, while a caller
/// inventing product ids or repeating a create cannot grow the store without end.
pub const MAX_PROVIDER_TENANTS: usize = 64;

/// The deployments one account and Region may hold — one per capability of each tenant's
/// product, which is why the figure is a small multiple of the tenant cap.
pub const MAX_PROVIDER_DEPLOYMENTS: usize = 256;

// Both caps are small finite figures and stay ones: this fails to COMPILE otherwise, so a
// later edit cannot turn either bound into one a caller can fill the store under.
const _: () = assert!(MAX_PROVIDER_TENANTS <= 64 && MAX_PROVIDER_DEPLOYMENTS <= 256);

/// The message a create is refused with when the account already holds as many resources of
/// this plane as this emulator keeps: the bound and what asked for one more.
#[must_use]
pub fn auto_deployment_ceiling_message(resource: &str, ceiling: usize) -> String {
    format!("this emulator holds at most {ceiling} provider {resource}s per account and Region")
}

/// The `ClientToken` of the last request accepted for one resource of this plane, and the
/// operation that carried it.
///
/// An `@idempotencyToken` makes a repeat of ONE call answer the first call's result; it says
/// nothing about another call that happens to carry the same token, so the operation is held
/// beside the token and a repeat is only a repeat when both match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientRequest {
    /// The operation the token was carried to, as [`smithy_server_runtime::Operation::NAME`]
    /// spells it.
    pub operation: &'static str,
    /// The token that request carried.
    pub token: String,
}

/// The record of `token` carried to `operation`, or `None` when the request carried no token
/// — a call without one is never a repeat of anything.
#[must_use]
pub fn client_request(operation: &'static str, token: Option<String>) -> Option<ClientRequest> {
    token.map(|token| ClientRequest { operation, token })
}

/// Whether a request of `operation` carrying `token` REPEATS the request `held` records: the
/// same operation and the same token, so the first request's result is what it reads.
#[must_use]
pub fn repeats_request(
    held: Option<&ClientRequest>,
    operation: &'static str,
    token: Option<&str>,
) -> bool {
    match (held, token) {
        (Some(held), Some(token)) => held.operation == operation && held.token == token,
        _ => false,
    }
}

/// The identity of a provider tenant or a provider deployment: the account and Region the
/// delegated administrator created it in, plus the identifier this service minted for it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AutoDeploymentKey {
    /// The account the resource belongs to.
    pub account_id: String,
    /// The Region the create was signed for.
    pub region: String,
    /// The `AutoDeploymentResourceId` this service minted.
    pub id: String,
}

/// The provider tenant `CreateProviderTenant` creates and `GetProviderTenant` reports.
#[derive(Debug, Clone)]
pub struct ProviderTenant {
    /// The ARN this tenant answers to ([`provider_tenant_arn`]).
    pub tenant_arn: String,
    /// `ProductId`: the Extended plan product the tenant is for.
    pub product_id: String,
    /// `TenantData`: "The provider sign-up information, as a list of key-value pairs". Fixed
    /// at create time — "You can't change the tenant data after you create the tenant".
    pub tenant_data: Vec<TenantDataItem>,
    /// An `EncryptionKeyType` value.
    pub encryption_key_type: String,
    /// The ARN of the customer managed key that encrypts the tenant data, present only when
    /// `encryption_key_type` is `CUSTOMER_MANAGED_KEY`.
    pub kms_encryption_key_arn: Option<String>,
    /// A `TenantStatus` value.
    pub tenant_status: String,
    /// "Describes why the tenant is in a failed status."
    pub tenant_status_reason: Option<String>,
    /// Whole nanoseconds since the epoch at which [`tenant_status`](Self::tenant_status) was
    /// entered: what the transition the clock owes is counted from.
    pub status_entered_nanos: i128,
    /// When the tenant was created.
    pub created_at: ::aws_smithy_types::DateTime,
    /// When the tenant was last updated.
    pub updated_at: ::aws_smithy_types::DateTime,
    /// The tags `CreateProviderTenant`'s `Tags` carried.
    pub tags: HashMap<String, String>,
    /// The `ClientToken` of the last request accepted for this tenant, with the operation it
    /// was carried to, so a repeat of THAT request "returns the result of the first request
    /// and doesn't perform the operation again".
    pub client_token: Option<ClientRequest>,
    /// The `MessageId` of the provisioning request Security Hub sent the provider for this
    /// tenant — the id the provider answers with `PutProviderParameters`.
    pub provisioning_message_id: String,
    /// The last `ProvisioningStatus` the provider sent for this tenant, or `None` while it
    /// has sent none: what decides whether the next status it sends follows the current one.
    pub provisioning_status: Option<String>,
    /// The `ClientToken` of the last `PutProviderParameters` accepted for this tenant, so a
    /// repeat of that call is answered rather than applied again.
    pub provisioning_client_token: Option<String>,
    /// The provider parameters the provider last sent for this tenant.
    pub provider_parameters: Vec<ProviderParameter>,
}

/// The provider deployment `CreateProviderDeployment` creates and `GetProviderDeployment`
/// reports.
#[derive(Debug, Clone)]
pub struct ProviderDeployment {
    /// The ARN this deployment answers to ([`provider_deployment_arn`]).
    pub deployment_arn: String,
    /// The tenant this deployment belongs to.
    pub tenant_id: String,
    /// The product of that tenant, carried here so a read reports it without the tenant.
    pub product_id: String,
    /// `CapabilityId`: the capability this deployment deploys.
    pub capability_id: String,
    /// The version of the capability template ([`CAPABILITY_TEMPLATE_VERSION`]).
    pub capability_version: String,
    /// "The organizational units (OUs) or the organization root that the deployment targets."
    pub deployment_targets: DeploymentTargets,
    /// "The Amazon Web Services Regions that the deployment targets."
    pub target_regions: Vec<String>,
    /// "The values that you specified for the parameters of the capability template."
    pub deployment_parameters: Vec<DeploymentParameter>,
    /// An `AutoDeploymentMode` value.
    pub auto_deployment_mode: String,
    /// "The ARN of the deployment invoker role."
    pub invoker_role_arn: String,
    /// "The ARN of the management account role", at most one.
    pub cross_account_role_arns: Vec<String>,
    /// A `DeploymentStatus` value.
    pub deployment_status: String,
    /// "Describes why the deployment is in a failed status."
    pub deployment_status_reason: Option<String>,
    /// Whole nanoseconds since the epoch at which
    /// [`deployment_status`](Self::deployment_status) was entered.
    pub status_entered_nanos: i128,
    /// "The date and time when the most recent deployment started", set by the start.
    pub started_at: Option<::aws_smithy_types::DateTime>,
    /// When the deployment was created.
    pub created_at: ::aws_smithy_types::DateTime,
    /// When the deployment was last updated.
    pub updated_at: ::aws_smithy_types::DateTime,
    /// The tags `CreateProviderDeployment`'s `Tags` carried.
    pub tags: HashMap<String, String>,
    /// The `ClientToken` of the last request accepted for this deployment, with the operation
    /// it was carried to, so a repeat of THAT request answers the first one's result rather
    /// than acting twice.
    pub client_token: Option<ClientRequest>,
    /// The `MessageId` of the provisioning request Security Hub sent the provider for this
    /// deployment's capability.
    pub provisioning_message_id: String,
    /// The last `ProvisioningStatus` the provider sent for this deployment, or `None` while
    /// it has sent none.
    pub provisioning_status: Option<String>,
    /// The `ClientToken` of the last `PutProviderParameters` accepted for this deployment.
    pub provisioning_client_token: Option<String>,
    /// The provider parameters the provider last sent for this deployment.
    pub provider_parameters: Vec<ProviderParameter>,
}

/// `arn:aws:securityhub:<region>:<account>:providertenant/<id>`.
#[must_use]
pub fn provider_tenant_arn(region: &str, id: &str) -> String {
    ::engine::emulator_arn(
        ARN_NAMESPACE,
        region,
        &format!("{PROVIDER_TENANT_RESOURCE_TYPE}/{id}"),
    )
}

/// `arn:aws:securityhub:<region>:<account>:providerdeployment/<id>`.
#[must_use]
pub fn provider_deployment_arn(region: &str, id: &str) -> String {
    ::engine::emulator_arn(
        ARN_NAMESPACE,
        region,
        &format!("{PROVIDER_DEPLOYMENT_RESOURCE_TYPE}/{id}"),
    )
}

/// A fresh `AutoDeploymentResourceId`: 32 lowercase hex characters, which is what the shape's
/// own pattern allows (`^[a-z0-9]{1,64}$` — no dashes, so the 8-4-4-4-12 grouping
/// [`mint_resource_id`] renders cannot be used here).
///
/// The bits come from SHA-256 over the account, the Region, the resource kind, the store's
/// monotonic write sequence and the clock, so two creates cannot mint the same id — not even
/// when a deleted resource's fields are used again in the same instant — and no part of the
/// id is derived from caller input.
#[must_use]
pub fn new_auto_deployment_resource_id(
    account_id: &str,
    region: &str,
    kind: &str,
    write_seq: u64,
    now_nanos: i128,
) -> String {
    use ::sha2::{Digest, Sha256};

    let mut hasher = Sha256::new();
    for field in [account_id.as_bytes(), region.as_bytes(), kind.as_bytes()] {
        hasher.update(field);
        // A separator, so two different field splits cannot hash alike.
        hasher.update([0u8]);
    }
    hasher.update(write_seq.to_be_bytes());
    hasher.update(now_nanos.to_be_bytes());
    ::hex::encode(&hasher.finalize()[..16])
}

/// The `MessageId` of a provisioning request Security Hub sends a provider: the 8-4-4-4-12
/// lowercase hex grouping the member's own pattern declares
/// (`^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$`), minted the way every
/// other identifier of this store is ([`mint_resource_id`]).
#[must_use]
pub fn new_provisioning_message_id(resource_id: &str, write_seq: u64, now_nanos: i128) -> String {
    mint_resource_id(&[resource_id.as_bytes()], write_seq, now_nanos)
}

/// The message a provider-tenant operation refuses an id that names no tenant of the
/// caller's account with — the modelled `ResourceNotFoundException`, "The request was
/// rejected because we can't find the specified resource".
///
/// The variable part is the handle the request carried, named by the member it carried it
/// in, exactly as this service words the class for its other resources
/// ([`aggregator_v2_not_found_message`]).
#[must_use]
pub fn provider_tenant_not_found_message(tenant_id: &str) -> String {
    format!("A provider tenant with the provided TenantId: {tenant_id} does not exist.")
}

/// The message a provider-deployment operation refuses an id that names no deployment of the
/// caller's account with.
#[must_use]
pub fn provider_deployment_not_found_message(deployment_id: &str) -> String {
    format!(
        "A provider deployment with the provided DeploymentId: {deployment_id} does not exist."
    )
}

/// The message `CreateProviderTenant` refuses a second tenant for one product with: "Your
/// organization can have only one tenant for each product" (`smithy_query(query="doc",
/// shape="CreateProviderTenant")`), so deleting the tenant it has is what unblocks the
/// create. The variable part is the product the request named.
#[must_use]
pub fn provider_tenant_conflict_message(product_id: &str) -> String {
    format!(
        "A provider tenant already exists for the product ID: {product_id}. Delete the tenant \
         before creating a new one."
    )
}

/// The message an operation refuses a tenant whose current status does not admit it with:
/// the operation's own verb, the tenant it addressed and the status that refuses it.
#[must_use]
pub fn provider_tenant_status_conflict_message(
    action: &str,
    tenant_id: &str,
    tenant_status: &str,
) -> String {
    format!(
        "The provider tenant {tenant_id} can't be {action} while its TenantStatus is \
         {tenant_status}."
    )
}

/// The message an operation refuses a deployment whose current status does not admit it
/// with.
#[must_use]
pub fn provider_deployment_status_conflict_message(
    action: &str,
    deployment_id: &str,
    deployment_status: &str,
) -> String {
    format!(
        "The provider deployment {deployment_id} can't be {action} while its DeploymentStatus \
         is {deployment_status}."
    )
}

/// The message `DeleteProviderTenant` refuses a tenant that still holds deployments with:
/// "Delete all provider deployments of the tenant before you delete the tenant"
/// (`smithy_query(query="doc", shape="DeleteProviderTenant")`). The variable parts are the
/// tenant and how many of its deployments are left.
#[must_use]
pub fn provider_tenant_has_deployments_message(tenant_id: &str, deployments: usize) -> String {
    format!(
        "The provider tenant {tenant_id} has {deployments} provider deployment(s). Delete all \
         provider deployments of the tenant before you delete the tenant."
    )
}

/// Whether `status` is one a provider deployment can be STARTED from: "You can start a
/// deployment if its status is `PENDING_DEPLOYMENT`, `DEPLOYED`, or `DEPLOY_FAILED`"
/// (`smithy_query(query="doc", shape="StartProviderDeployment")`).
#[must_use]
pub fn deployment_status_admits_start(status: &str) -> bool {
    matches!(
        status,
        DEPLOYMENT_PENDING_DEPLOYMENT | DEPLOYMENT_DEPLOYED | DEPLOYMENT_DEPLOY_FAILED
    )
}

/// Whether `status` is one a provider deployment can be UPDATED in: "You can't update a
/// deployment if its status is `CAPABILITY_PROVISIONING_IN_PROGRESS`, `DEPLOYING`,
/// `DELETING`, or `DELETE_FAILED`" (`smithy_query(query="doc",
/// shape="UpdateProviderDeployment")`), and a deleted deployment is no longer there to
/// update.
#[must_use]
pub fn deployment_status_admits_update(status: &str) -> bool {
    !matches!(
        status,
        DEPLOYMENT_CAPABILITY_PROVISIONING_IN_PROGRESS
            | DEPLOYMENT_DEPLOYING
            | DEPLOYMENT_DELETING
            | DEPLOYMENT_DELETE_FAILED
            | DEPLOYMENT_DELETED
    )
}

/// Whether `status` is one a provider deployment can be DELETED in: "You can't delete a
/// deployment if its status is `DEPLOYING` or `DELETING`. If you started the deployment
/// before, you also can't delete it if its status is `CAPABILITY_PROVISIONING_IN_PROGRESS`"
/// (`smithy_query(query="doc", shape="DeleteProviderDeployment")`), and a deleted deployment
/// is already gone.
#[must_use]
pub fn deployment_status_admits_delete(status: &str, has_started: bool) -> bool {
    if matches!(status, DEPLOYMENT_DEPLOYING | DEPLOYMENT_DELETING | DEPLOYMENT_DELETED) {
        return false;
    }
    !(has_started && status == DEPLOYMENT_CAPABILITY_PROVISIONING_IN_PROGRESS)
}

/// Whether `status` is one a provider tenant can be UPDATED in: "You can update a tenant only
/// if its status is `PROVIDER_PROVISIONING_COMPLETED` or `PROVIDER_PROVISIONING_FAILED`"
/// (`smithy_query(query="doc", shape="UpdateProviderTenant")`).
#[must_use]
pub fn tenant_status_admits_update(status: &str) -> bool {
    matches!(
        status,
        TENANT_PROVISIONING_COMPLETED | TENANT_PROVISIONING_FAILED
    )
}

/// Whether `status` is one a provider tenant can be DELETED in: "You can't delete a tenant if
/// its status is `PROVIDER_PROVISIONING_IN_PROGRESS`" (`smithy_query(query="doc",
/// shape="DeleteProviderTenant")`), and a deleted tenant is already gone.
#[must_use]
pub fn tenant_status_admits_delete(status: &str) -> bool {
    !matches!(status, TENANT_PROVISIONING_IN_PROGRESS | TENANT_DELETED)
}

/// Why `targets` cannot be stored, or `None` when it states a target set this plane can hold.
///
/// The rule is the member's own: "If `TargetType` is `ALL_ACCOUNTS`, specify only the ID of
/// the organization root (`r-*`). If `TargetType` is `ORGANIZATIONAL_UNITS`, specify 1–50 OU
/// IDs" (`smithy_query(query="shape", shape="DeploymentTargets")`, member
/// `OrganizationalUnitIds`). The 1–50 bound itself is the model's `@length` trait, which the
/// boundary validator already applies, so what is left to this check is the AGREEMENT
/// between the type and the ids.
#[must_use]
pub fn deployment_targets_violation(targets: &DeploymentTargets) -> Option<String> {
    let target_type = targets.target_type.as_str();
    if !matches!(
        target_type,
        DEPLOYMENT_TARGET_ALL_ACCOUNTS | DEPLOYMENT_TARGET_ORGANIZATIONAL_UNITS
    ) {
        return Some(format!(
            "DeploymentTargets.TargetType {target_type} is not one of \
             {DEPLOYMENT_TARGET_ALL_ACCOUNTS}, {DEPLOYMENT_TARGET_ORGANIZATIONAL_UNITS}"
        ));
    }
    if target_type == DEPLOYMENT_TARGET_ALL_ACCOUNTS {
        let ids = &targets.organizational_unit_ids;
        if ids.len() != 1 || !ids[0].starts_with("r-") {
            return Some(format!(
                "DeploymentTargets.OrganizationalUnitIds must name only the organization root \
                 (r-*) when TargetType is {DEPLOYMENT_TARGET_ALL_ACCOUNTS}, got {ids:?}"
            ));
        }
    }
    None
}

/// Why `target_regions` cannot be stored, or `None` when the list is within the bounds this
/// store holds one to.
///
/// "If the capability supports multiple Regions, specify 1–50 unique Regions"
/// (`smithy_query(query="operation", operation="CreateProviderDeployment")`, member
/// `TargetRegions`): the count is the model's own `@length` trait, so what is left here is
/// the UNIQUENESS it states and the size of one entry, which the model bounds nowhere.
#[must_use]
pub fn target_regions_violation(target_regions: &[String]) -> Option<String> {
    if target_regions.len() > MAX_DEPLOYMENT_TARGET_REGIONS {
        return Some(format!(
            "TargetRegions must name at most {MAX_DEPLOYMENT_TARGET_REGIONS} Regions, got {}",
            target_regions.len()
        ));
    }
    if let Some(blank) = target_regions.iter().find(|region| region.trim().is_empty()) {
        return Some(format!(
            "TargetRegions must not contain an empty Region name (got {blank:?})"
        ));
    }
    if let Some(long) = target_regions
        .iter()
        .find(|region| region.chars().count() > MAX_REGION_NAME_LEN)
    {
        return Some(format!(
            "TargetRegions entries must be at most {MAX_REGION_NAME_LEN} characters, got one of \
             {}",
            long.chars().count()
        ));
    }
    let mut seen: Vec<&str> = Vec::with_capacity(target_regions.len());
    for region in target_regions {
        if seen.contains(&region.as_str()) {
            return Some(format!(
                "TargetRegions must name unique Regions, got {region} more than once"
            ));
        }
        seen.push(region);
    }
    None
}

/// Why the encryption members of a tenant request cannot be taken, or `None` when they agree.
///
/// The rule is `EncryptionKeyType`'s own: "If you specify `CUSTOMER_MANAGED_KEY`, you must
/// also specify `KmsEncryptionKeyId`. If you specify `AWS_OWNED_KEY`, don't specify
/// `KmsEncryptionKeyId`" (`smithy_query(query="doc", shape="CreateProviderTenantRequest",
/// member="EncryptionKeyType")`).
#[must_use]
pub fn encryption_key_violation(
    encryption_key_type: Option<&str>,
    kms_encryption_key_id: Option<&str>,
) -> Option<String> {
    match (encryption_key_type, kms_encryption_key_id) {
        (Some(ENCRYPTION_KEY_CUSTOMER_MANAGED), None) => Some(format!(
            "KmsEncryptionKeyId is required when EncryptionKeyType is \
             {ENCRYPTION_KEY_CUSTOMER_MANAGED}"
        )),
        (Some(ENCRYPTION_KEY_AWS_OWNED), Some(_)) => Some(format!(
            "KmsEncryptionKeyId must not be specified when EncryptionKeyType is \
             {ENCRYPTION_KEY_AWS_OWNED}"
        )),
        (Some(other), _)
            if !matches!(
                other,
                ENCRYPTION_KEY_AWS_OWNED | ENCRYPTION_KEY_CUSTOMER_MANAGED
            ) =>
        {
            Some(format!(
                "EncryptionKeyType {other} is not one of {ENCRYPTION_KEY_CUSTOMER_MANAGED}, \
                 {ENCRYPTION_KEY_AWS_OWNED}"
            ))
        }
        _ => None,
    }
}

/// The `EncryptionKeyType` a tenant request settles on: the one it named, else
/// `CUSTOMER_MANAGED_KEY` when it named a key and no type ("If you don't specify this
/// parameter and you specify `KmsEncryptionKeyId`, Security Hub uses
/// `CUSTOMER_MANAGED_KEY`"), else `AWS_OWNED_KEY` ("If you specify neither parameter,
/// Security Hub uses `AWS_OWNED_KEY`").
#[must_use]
pub fn resolved_encryption_key_type(
    encryption_key_type: Option<&str>,
    kms_encryption_key_id: Option<&str>,
) -> String {
    match encryption_key_type {
        Some(named) => named.to_string(),
        None if kms_encryption_key_id.is_some() => ENCRYPTION_KEY_CUSTOMER_MANAGED.to_string(),
        None => ENCRYPTION_KEY_AWS_OWNED.to_string(),
    }
}

/// The ARN of the customer managed key a tenant's data is encrypted with, from the
/// `KmsEncryptionKeyId` the request named: an id, an alias name, or an ARN that already names
/// the key ("The key ID, … The key ARN, … The alias name, … The alias ARN").
///
/// A key ARN travels as it was given; a bare key id or alias name is the resource part of an
/// ARN in the Region the call is signed for, which is where the key must live ("The key must
/// be in the same Amazon Web Services Region where you call the operation").
#[must_use]
pub fn kms_encryption_key_arn(region: &str, kms_encryption_key_id: &str) -> String {
    if kms_encryption_key_id.starts_with("arn:") {
        return kms_encryption_key_id.to_string();
    }
    let resource = if kms_encryption_key_id.starts_with("alias/") {
        kms_encryption_key_id.to_string()
    } else {
        format!("key/{kms_encryption_key_id}")
    };
    ::engine::emulator_arn("kms", region, &resource)
}

/// The tenants of `hub`'s account and Region that a list reports, in a total order over the
/// identifier every one of them is unique by: created first, then by id, so two calls page
/// the same set the same way.
///
/// Deleted tenants are left out: "The results don't include deleted tenants"
/// (`smithy_query(query="doc", shape="ListProviderTenants")`).
#[must_use]
pub fn provider_tenants_of<'a>(
    store: &'a ComAmazonawsSecurityhubSecurityhubapiserviceState,
    hub: &HubKey,
) -> Vec<(&'a AutoDeploymentKey, &'a ProviderTenant)> {
    let mut tenants: Vec<(&AutoDeploymentKey, &ProviderTenant)> = store
        .provider_tenants
        .iter()
        .filter(|(key, tenant)| {
            key.account_id == hub.0 && key.region == hub.1 && tenant.tenant_status != TENANT_DELETED
        })
        .collect();
    tenants.sort_by(|(left_key, left), (right_key, right)| {
        datetime_nanos(&left.created_at)
            .cmp(&datetime_nanos(&right.created_at))
            .then_with(|| left_key.id.cmp(&right_key.id))
    });
    tenants
}

/// The deployments of `hub`'s account and Region that a list reports, in the same total order
/// the tenants are listed in. Deleted deployments are left out: "The results don't include
/// deleted deployments" (`smithy_query(query="doc", shape="ListProviderDeployments")`).
#[must_use]
pub fn provider_deployments_of<'a>(
    store: &'a ComAmazonawsSecurityhubSecurityhubapiserviceState,
    hub: &HubKey,
) -> Vec<(&'a AutoDeploymentKey, &'a ProviderDeployment)> {
    let mut deployments: Vec<(&AutoDeploymentKey, &ProviderDeployment)> = store
        .provider_deployments
        .iter()
        .filter(|(key, deployment)| {
            key.account_id == hub.0
                && key.region == hub.1
                && deployment.deployment_status != DEPLOYMENT_DELETED
        })
        .collect();
    deployments.sort_by(|(left_key, left), (right_key, right)| {
        datetime_nanos(&left.created_at)
            .cmp(&datetime_nanos(&right.created_at))
            .then_with(|| left_key.id.cmp(&right_key.id))
    });
    deployments
}

/// The tenant of `hub` the create carrying `client_token` made, or `None` when that token has
/// not been carried to a create: "If this token matches a previous request, Security Hub
/// returns the result of the first request and doesn't perform the operation again"
/// (`smithy_query(query="doc", shape="CreateProviderTenantRequest", member="ClientToken")`).
#[must_use]
pub fn provider_tenant_by_client_token<'a>(
    store: &'a ComAmazonawsSecurityhubSecurityhubapiserviceState,
    hub: &HubKey,
    operation: &'static str,
    client_token: &str,
) -> Option<(&'a AutoDeploymentKey, &'a ProviderTenant)> {
    store.provider_tenants.iter().find(|(key, tenant)| {
        key.account_id == hub.0
            && key.region == hub.1
            && repeats_request(tenant.client_token.as_ref(), operation, Some(client_token))
    })
}

/// The deployment of `hub` the create carrying `client_token` made, or `None` when that token
/// has not been carried to a create.
#[must_use]
pub fn provider_deployment_by_client_token<'a>(
    store: &'a ComAmazonawsSecurityhubSecurityhubapiserviceState,
    hub: &HubKey,
    operation: &'static str,
    client_token: &str,
) -> Option<(&'a AutoDeploymentKey, &'a ProviderDeployment)> {
    store.provider_deployments.iter().find(|(key, deployment)| {
        key.account_id == hub.0
            && key.region == hub.1
            && repeats_request(deployment.client_token.as_ref(), operation, Some(client_token))
    })
}

/// How many provider tenants this store HOLDS for `hub`, deleted ones included: a deleted
/// tenant keeps its record so a later read reports what became of it, so it is what the
/// store's own ceiling counts.
#[must_use]
pub fn provider_tenants_held(
    store: &ComAmazonawsSecurityhubSecurityhubapiserviceState,
    hub: &HubKey,
) -> usize {
    store
        .provider_tenants
        .keys()
        .filter(|key| key.account_id == hub.0 && key.region == hub.1)
        .count()
}

/// How many provider deployments this store HOLDS for `hub`, deleted ones included.
#[must_use]
pub fn provider_deployments_held(
    store: &ComAmazonawsSecurityhubSecurityhubapiserviceState,
    hub: &HubKey,
) -> usize {
    store
        .provider_deployments
        .keys()
        .filter(|key| key.account_id == hub.0 && key.region == hub.1)
        .count()
}

/// How many deployments of `hub` still belong to `tenant_id` — what
/// `DeleteProviderTenant` asks before it takes a tenant down.
#[must_use]
pub fn live_deployments_of_tenant(
    store: &ComAmazonawsSecurityhubSecurityhubapiserviceState,
    hub: &HubKey,
    tenant_id: &str,
) -> usize {
    provider_deployments_of(store, hub)
        .iter()
        .filter(|(_, deployment)| deployment.tenant_id == tenant_id)
        .count()
}

/// The key of a provider tenant or deployment of `hub` under `id` — the single definition of
/// how every operation of this plane addresses one.
#[must_use]
pub fn auto_deployment_key(hub: &HubKey, id: &str) -> AutoDeploymentKey {
    AutoDeploymentKey {
        account_id: hub.0.clone(),
        region: hub.1.clone(),
        id: id.to_string(),
    }
}

/// Move every status this plane's clock already owes, as of `now_nanos`.
///
/// This is the ONLY place a status moves without a caller asking for it, and it moves one
/// only once the instant it was owed at has passed — the transition a create, a start or a
/// delete asked for, due one span after that call ([`AUTO_DEPLOYMENT_SPAN_NANOS`]), with each
/// level of the chain counted from the level before it. A reporting operation calls it so a
/// read reports what the clock has already made true; it writes nothing else.
pub fn materialise_auto_deployment(
    store: &mut ComAmazonawsSecurityhubSecurityhubapiserviceState,
    now_nanos: i128,
) {
    // The tenants first: a deployment's own chain waits on the tenant being ready, so the
    // tenant's status has to be current before a deployment is advanced against it.
    for tenant in store.provider_tenants.values_mut() {
        if tenant.tenant_status == TENANT_PROVISIONING_IN_PROGRESS {
            let due = tenant.status_entered_nanos + AUTO_DEPLOYMENT_SPAN_NANOS;
            if now_nanos >= due {
                tenant.tenant_status = TENANT_PROVISIONING_COMPLETED.to_string();
                tenant.status_entered_nanos = due;
                tenant.updated_at = date_time_of_nanos(due);
            }
        }
    }

    // When each tenant of the store became ready, so a deployment can be advanced without
    // borrowing the tenants again while the deployments are being written.
    let tenant_ready: HashMap<AutoDeploymentKey, i128> = store
        .provider_tenants
        .iter()
        .filter(|(_, tenant)| tenant.tenant_status == TENANT_PROVISIONING_COMPLETED)
        .map(|(key, tenant)| (key.clone(), tenant.status_entered_nanos))
        .collect();

    for (key, deployment) in &mut store.provider_deployments {
        let tenant = AutoDeploymentKey {
            account_id: key.account_id.clone(),
            region: key.region.clone(),
            id: deployment.tenant_id.clone(),
        };
        let ready = tenant_ready.get(&tenant).copied();
        // A chain, not one step: a read that comes long after the call that started it sees
        // every status the clock has owed since, in the order they fell due.
        while let Some((due_at, next)) = due_transition(deployment, ready) {
            if now_nanos < due_at {
                break;
            }
            enter_deployment_status(deployment, next, due_at);
        }
    }
}

/// The next status a deployment's clock owes and the instant it falls due, or `None` for a
/// deployment whose status moves only when a caller asks (a terminal status, a deployment
/// waiting for its tenant, or one whose mode leaves the start to the caller).
fn due_transition(
    deployment: &ProviderDeployment,
    tenant_ready_nanos: Option<i128>,
) -> Option<(i128, &'static str)> {
    let entered = deployment.status_entered_nanos;
    let span = AUTO_DEPLOYMENT_SPAN_NANOS;
    match deployment.deployment_status.as_str() {
        DEPLOYMENT_CAPABILITY_PROVISIONING_IN_PROGRESS => Some((
            entered + span,
            DEPLOYMENT_CAPABILITY_PROVISIONING_COMPLETED,
        )),
        // "Security Hub waits until the tenant is ready and the provider sends the required
        // provider parameters": the wait is counted from the later of this status and the
        // tenant becoming ready, so a deployment created against a tenant still being
        // provisioned takes one more span than one created against a ready tenant.
        DEPLOYMENT_CAPABILITY_PROVISIONING_COMPLETED => tenant_ready_nanos
            .map(|ready| (entered.max(ready) + span, DEPLOYMENT_PENDING_DEPLOYMENT)),
        // "If `AutoDeploymentMode` is `ENABLED`, Security Hub starts it for you"; a
        // deployment whose mode is `DISABLED` waits for `StartProviderDeployment`.
        DEPLOYMENT_PENDING_DEPLOYMENT => {
            (deployment.auto_deployment_mode == AUTO_DEPLOYMENT_MODE_ENABLED)
                .then_some((entered + span, DEPLOYMENT_DEPLOYING))
        }
        DEPLOYMENT_DEPLOYING => Some((entered + span, DEPLOYMENT_DEPLOYED)),
        DEPLOYMENT_DELETING => Some((entered + span, DEPLOYMENT_DELETED)),
        _ => None,
    }
}

/// Put `deployment` into `status` as of `at_nanos`, which is what both the clock and a
/// caller's own call go through, so one status change is recorded one way.
pub fn enter_deployment_status(
    deployment: &mut ProviderDeployment,
    status: &str,
    at_nanos: i128,
) {
    deployment.deployment_status = status.to_string();
    deployment.status_entered_nanos = at_nanos;
    deployment.updated_at = date_time_of_nanos(at_nanos);
    // A status that is not a failed one carries no reason: "This parameter is present when
    // `DeploymentStatus` is `CAPABILITY_PROVISIONING_FAILED`, `DEPLOY_FAILED`, or
    // `DELETE_FAILED`".
    if !matches!(
        status,
        DEPLOYMENT_CAPABILITY_PROVISIONING_FAILED
            | DEPLOYMENT_DEPLOY_FAILED
            | DEPLOYMENT_DELETE_FAILED
    ) {
        deployment.deployment_status_reason = None;
    }
    if status == DEPLOYMENT_DEPLOYING {
        deployment.started_at = Some(date_time_of_nanos(at_nanos));
    }
}

/// Put `tenant` into `status` as of `at_nanos`, with the reason a failed status carries.
pub fn enter_tenant_status(
    tenant: &mut ProviderTenant,
    status: &str,
    reason: Option<String>,
    at_nanos: i128,
) {
    tenant.tenant_status = status.to_string();
    tenant.status_entered_nanos = at_nanos;
    tenant.updated_at = date_time_of_nanos(at_nanos);
    // "This parameter is present when `TenantStatus` is `PROVIDER_PROVISIONING_FAILED`."
    tenant.tenant_status_reason = (status == TENANT_PROVISIONING_FAILED).then_some(()).and(reason);
}

/// The modelled `Timestamp` of an instant held in whole nanoseconds since the epoch — the
/// unit this plane counts a due transition in.
#[must_use]
pub fn date_time_of_nanos(nanos: i128) -> ::aws_smithy_types::DateTime {
    let secs = nanos.div_euclid(1_000_000_000);
    let subsec = nanos.rem_euclid(1_000_000_000);
    ::aws_smithy_types::DateTime::from_secs_and_nanos(
        i64::try_from(secs).unwrap_or(i64::MAX),
        u32::try_from(subsec).unwrap_or_default(),
    )
}

/// The summary `ListProviderTenants` reports for one stored tenant: the members of the whole
/// resource that `ProviderTenantSummary` declares, and no others — "The summary doesn't
/// include the tenant data or the encryption settings".
#[must_use]
pub fn provider_tenant_summary(id: &str, tenant: &ProviderTenant) -> ProviderTenantSummary {
    ProviderTenantSummary {
        tenant_id: id.to_string(),
        tenant_arn: tenant.tenant_arn.clone(),
        product_id: tenant.product_id.clone(),
        tenant_status: tenant.tenant_status.clone(),
        tenant_status_reason: tenant.tenant_status_reason.clone(),
        created_at: tenant.created_at,
        updated_at: tenant.updated_at,
    }
}

/// The summary `ListProviderDeployments` reports for one stored deployment.
#[must_use]
pub fn provider_deployment_summary(
    id: &str,
    deployment: &ProviderDeployment,
) -> ProviderDeploymentSummary {
    ProviderDeploymentSummary {
        deployment_id: id.to_string(),
        deployment_arn: deployment.deployment_arn.clone(),
        tenant_id: deployment.tenant_id.clone(),
        product_id: deployment.product_id.clone(),
        capability_id: deployment.capability_id.clone(),
        capability_version: deployment.capability_version.clone(),
        deployment_status: deployment.deployment_status.clone(),
        auto_deployment_mode: deployment.auto_deployment_mode.clone(),
        created_at: deployment.created_at,
        updated_at: deployment.updated_at,
        started_at: deployment.started_at,
    }
}

/// What a provisioning `MessageId` names: the resource of this plane whose provisioning
/// request carried it, which is what `PutProviderParameters` reports a status for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProvisioningRequest {
    /// The provisioning of a provider tenant.
    Tenant(AutoDeploymentKey),
    /// The provisioning of a provider deployment's capability.
    Deployment(AutoDeploymentKey),
}

/// The resource of `hub` whose open provisioning request carries `message_id`, or `None` when
/// no resource of that account and Region is waiting on that id.
///
/// Scoped to the caller's own account and Region, exactly as every other lookup of this plane
/// is: a `MessageId` is a value the request carries, so an id that names another account's
/// provisioning request must resolve to nothing here rather than to that account's record.
///
/// `PutProviderParameters` models no not-found shape, and its own output documents a request
/// Security Hub "ignores", so an id that names nothing is answered rather than refused.
#[must_use]
pub fn provisioning_request_of(
    store: &ComAmazonawsSecurityhubSecurityhubapiserviceState,
    hub: &HubKey,
    message_id: &str,
) -> Option<ProvisioningRequest> {
    let of_this_hub = |key: &AutoDeploymentKey| key.account_id == hub.0 && key.region == hub.1;
    if let Some((key, _)) = store
        .provider_tenants
        .iter()
        .find(|(key, tenant)| of_this_hub(key) && tenant.provisioning_message_id == message_id)
    {
        return Some(ProvisioningRequest::Tenant(key.clone()));
    }
    store
        .provider_deployments
        .iter()
        .find(|(key, deployment)| {
            of_this_hub(key) && deployment.provisioning_message_id == message_id
        })
        .map(|(key, _)| ProvisioningRequest::Deployment(key.clone()))
}

/// Whether `next` is a `ProvisioningStatus` that FOLLOWS `current`, the last one the provider
/// sent: "Send `ACKNOWLEDGED` first, then `IN_PROGRESS` zero or more times, and then
/// `COMPLETED` or `FAILED`. `COMPLETED` and `FAILED` are final, and you can't change one to
/// the other. If you send any other status that doesn't follow the current status, Security
/// Hub ignores the request and returns a successful response" (`smithy_query(query="doc",
/// shape="PutProviderParametersRequest", member="ProvisioningStatus")`).
#[must_use]
pub fn provisioning_status_follows(current: Option<&str>, next: &str) -> bool {
    match current {
        None => next == PROVISIONING_ACKNOWLEDGED,
        Some(PROVISIONING_ACKNOWLEDGED | PROVISIONING_IN_PROGRESS) => matches!(
            next,
            PROVISIONING_IN_PROGRESS | PROVISIONING_COMPLETED | PROVISIONING_FAILED
        ),
        // `COMPLETED` and `FAILED` are final.
        Some(_) => false,
    }
}

/// The tenant status a provider's `ProvisioningStatus` puts a tenant into, or `None` for a
/// status that leaves it where it is (the provider has only acknowledged the request, or is
/// still working on it).
#[must_use]
pub fn tenant_status_for_provisioning(provisioning_status: &str) -> Option<&'static str> {
    match provisioning_status {
        PROVISIONING_COMPLETED => Some(TENANT_PROVISIONING_COMPLETED),
        PROVISIONING_FAILED => Some(TENANT_PROVISIONING_FAILED),
        _ => None,
    }
}

/// The deployment status a provider's `ProvisioningStatus` puts a deployment into, or `None`
/// for a status that leaves it where it is.
#[must_use]
pub fn deployment_status_for_provisioning(provisioning_status: &str) -> Option<&'static str> {
    match provisioning_status {
        PROVISIONING_COMPLETED => Some(DEPLOYMENT_CAPABILITY_PROVISIONING_COMPLETED),
        PROVISIONING_FAILED => Some(DEPLOYMENT_CAPABILITY_PROVISIONING_FAILED),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    //! The statuses of this plane, driven by a clock the test holds rather than by waiting:
    //! [`materialise_auto_deployment`] takes the instant it is asked about, so every row
    //! below is an instant, not a sleep.

    use super::*;

    /// The account and Region the records below belong to — the same pair every request of
    /// this emulator is attributed to.
    const ACCOUNT_ID: &str = "000000000000";
    const REGION: &str = "us-east-1";

    /// The instant the records below are created at, far enough from the epoch that a
    /// transition due before it is still a positive instant.
    const CREATED_NANOS: i128 = 1_700_000_000 * 1_000_000_000;

    /// One span, the unit every level of this plane's chain falls due after.
    const SPAN: i128 = AUTO_DEPLOYMENT_SPAN_NANOS;

    /// A store holding one tenant, and one deployment of it with `mode` as its
    /// `AutoDeploymentMode`, both created at [`CREATED_NANOS`].
    fn store_with_a_deployment(
        mode: &str,
    ) -> (
        ComAmazonawsSecurityhubSecurityhubapiserviceState,
        HubKey,
        AutoDeploymentKey,
        AutoDeploymentKey,
    ) {
        let hub: HubKey = (ACCOUNT_ID.to_string(), REGION.to_string());
        let tenant_key = auto_deployment_key(&hub, "tenant0000000000");
        let deployment_key = auto_deployment_key(&hub, "deployment000000");
        let mut store = ComAmazonawsSecurityhubSecurityhubapiserviceState::default();
        store.provider_tenants.insert(
            tenant_key.clone(),
            ProviderTenant {
                tenant_arn: provider_tenant_arn(REGION, &tenant_key.id),
                product_id: "example-product".to_string(),
                tenant_data: Vec::new(),
                encryption_key_type: ENCRYPTION_KEY_AWS_OWNED.to_string(),
                kms_encryption_key_arn: None,
                tenant_status: TENANT_PROVISIONING_IN_PROGRESS.to_string(),
                tenant_status_reason: None,
                status_entered_nanos: CREATED_NANOS,
                created_at: date_time_of_nanos(CREATED_NANOS),
                updated_at: date_time_of_nanos(CREATED_NANOS),
                tags: HashMap::new(),
                client_token: None,
                provisioning_message_id: new_provisioning_message_id(
                    &tenant_key.id,
                    1,
                    CREATED_NANOS,
                ),
                provisioning_status: None,
                provisioning_client_token: None,
                provider_parameters: Vec::new(),
            },
        );
        store.provider_deployments.insert(
            deployment_key.clone(),
            ProviderDeployment {
                deployment_arn: provider_deployment_arn(REGION, &deployment_key.id),
                tenant_id: tenant_key.id.clone(),
                product_id: "example-product".to_string(),
                capability_id: "EXAMPLE_CAPABILITY".to_string(),
                capability_version: CAPABILITY_TEMPLATE_VERSION.to_string(),
                deployment_targets: DeploymentTargets {
                    target_type: DEPLOYMENT_TARGET_ALL_ACCOUNTS.to_string(),
                    organizational_unit_ids: vec!["r-exam".to_string()],
                },
                target_regions: vec![REGION.to_string()],
                deployment_parameters: Vec::new(),
                auto_deployment_mode: mode.to_string(),
                invoker_role_arn: format!("arn:aws:iam::{ACCOUNT_ID}:role/invoker"),
                cross_account_role_arns: Vec::new(),
                deployment_status: DEPLOYMENT_CAPABILITY_PROVISIONING_IN_PROGRESS.to_string(),
                deployment_status_reason: None,
                status_entered_nanos: CREATED_NANOS,
                started_at: None,
                created_at: date_time_of_nanos(CREATED_NANOS),
                updated_at: date_time_of_nanos(CREATED_NANOS),
                tags: HashMap::new(),
                client_token: None,
                provisioning_message_id: new_provisioning_message_id(
                    &deployment_key.id,
                    2,
                    CREATED_NANOS,
                ),
                provisioning_status: None,
                provisioning_client_token: None,
                provider_parameters: Vec::new(),
            },
        );
        (store, hub, tenant_key, deployment_key)
    }

    /// RULE: a status this plane owes moves exactly when the clock passes the instant it was
    /// owed at — one span after the call that asked for it — and never before.
    ///
    /// The rows span what the rule generalises over: how much of the span has passed (none,
    /// one nanosecond short of it, exactly it, far past it).
    #[test]
    fn a_tenant_becomes_ready_one_span_after_the_create_and_not_before() {
        for (elapsed, expected) in [
            (0, TENANT_PROVISIONING_IN_PROGRESS),
            (SPAN - 1, TENANT_PROVISIONING_IN_PROGRESS),
            (SPAN, TENANT_PROVISIONING_COMPLETED),
            (SPAN * 10, TENANT_PROVISIONING_COMPLETED),
        ] {
            let (mut store, _, tenant_key, _) =
                store_with_a_deployment(AUTO_DEPLOYMENT_MODE_DISABLED);
            materialise_auto_deployment(&mut store, CREATED_NANOS + elapsed);
            let tenant = &store.provider_tenants[&tenant_key];
            assert_eq!(
                tenant.tenant_status, expected,
                "case {elapsed} ns after the create: expected {expected}, got {}",
                tenant.tenant_status
            );
            if elapsed >= SPAN {
                assert_eq!(
                    datetime_nanos(&tenant.updated_at),
                    CREATED_NANOS + SPAN,
                    "case {elapsed} ns after the create: the transition is recorded at the \
                     instant it was owed at, got {:?}",
                    tenant.updated_at
                );
            }
        }
    }

    /// RULE: a deployment reaches its terminal status one span per level of the chain it
    /// depends on, and a level whose dependency is not ready does not fall due at all.
    ///
    /// The rows span the mode the deployment carries (so whether Security Hub starts it) and
    /// how many spans have passed.
    #[test]
    fn a_deployment_advances_one_span_per_level_of_its_chain() {
        let chain = [
            (0, DEPLOYMENT_CAPABILITY_PROVISIONING_IN_PROGRESS),
            (1, DEPLOYMENT_CAPABILITY_PROVISIONING_COMPLETED),
            (2, DEPLOYMENT_PENDING_DEPLOYMENT),
            (3, DEPLOYMENT_DEPLOYING),
            (4, DEPLOYMENT_DEPLOYED),
            (9, DEPLOYMENT_DEPLOYED),
        ];
        for (spans, expected_when_enabled) in chain {
            for mode in [AUTO_DEPLOYMENT_MODE_ENABLED, AUTO_DEPLOYMENT_MODE_DISABLED] {
                let (mut store, _, _, deployment_key) = store_with_a_deployment(mode);
                materialise_auto_deployment(&mut store, CREATED_NANOS + SPAN * spans);
                let deployment = &store.provider_deployments[&deployment_key];
                // A deployment whose mode leaves the start to the caller stops where the
                // caller has to act: "You start the deployment with StartProviderDeployment."
                let expected = if mode == AUTO_DEPLOYMENT_MODE_ENABLED || spans < 2 {
                    expected_when_enabled
                } else {
                    DEPLOYMENT_PENDING_DEPLOYMENT
                };
                assert_eq!(
                    deployment.deployment_status, expected,
                    "case {mode} {spans} span(s) after the create: expected {expected}, got {}",
                    deployment.deployment_status
                );
                // "The date and time when the most recent deployment started": present only
                // once the deployment has actually started.
                assert_eq!(
                    deployment.started_at.is_some(),
                    matches!(
                        deployment.deployment_status.as_str(),
                        DEPLOYMENT_DEPLOYING | DEPLOYMENT_DEPLOYED
                    ),
                    "case {mode} {spans} span(s) after the create: StartedAt is present only \
                     for a deployment that started, got {:?} in {}",
                    deployment.started_at,
                    deployment.deployment_status
                );
            }
        }
    }

    /// RULE: a level of the chain whose dependency never becomes ready never falls due — a
    /// deployment waits for its tenant, however long the clock runs.
    #[test]
    fn a_deployment_waits_for_a_tenant_that_never_becomes_ready() {
        let (mut store, _, tenant_key, deployment_key) =
            store_with_a_deployment(AUTO_DEPLOYMENT_MODE_ENABLED);
        // The provider reported the tenant's provisioning as failed, so the tenant is never
        // ready and the capability has nothing to be deployed under.
        let tenant = store
            .provider_tenants
            .get_mut(&tenant_key)
            .expect("the tenant just inserted");
        enter_tenant_status(
            tenant,
            TENANT_PROVISIONING_FAILED,
            Some("the provider rejected the sign-up".to_string()),
            CREATED_NANOS,
        );

        for spans in [1, 2, 5, 100] {
            materialise_auto_deployment(&mut store, CREATED_NANOS + SPAN * spans);
            let deployment = &store.provider_deployments[&deployment_key];
            assert_eq!(
                deployment.deployment_status, DEPLOYMENT_CAPABILITY_PROVISIONING_COMPLETED,
                "case {spans} span(s) after the create: a deployment whose tenant is not ready \
                 waits, got {}",
                deployment.deployment_status
            );
            assert_eq!(
                deployment.started_at, None,
                "case {spans} span(s) after the create: a deployment that never started \
                 reports no StartedAt, got {:?}",
                deployment.started_at
            );
        }
    }

    /// RULE: the deletion a call asks for is owed exactly like the create's own transition —
    /// one span, after which the resource is gone from the lists but keeps its identity.
    #[test]
    fn a_deleting_deployment_reaches_deleted_one_span_later() {
        for (elapsed, expected) in [
            (0, DEPLOYMENT_DELETING),
            (SPAN - 1, DEPLOYMENT_DELETING),
            (SPAN, DEPLOYMENT_DELETED),
            (SPAN * 4, DEPLOYMENT_DELETED),
        ] {
            let (mut store, hub, _, deployment_key) =
                store_with_a_deployment(AUTO_DEPLOYMENT_MODE_DISABLED);
            let deleted_at = CREATED_NANOS + SPAN * 2;
            let deployment = store
                .provider_deployments
                .get_mut(&deployment_key)
                .expect("the deployment just inserted");
            enter_deployment_status(deployment, DEPLOYMENT_DELETING, deleted_at);

            materialise_auto_deployment(&mut store, deleted_at + elapsed);
            let deployment = &store.provider_deployments[&deployment_key];
            assert_eq!(
                deployment.deployment_status, expected,
                "case {elapsed} ns after the delete: expected {expected}, got {}",
                deployment.deployment_status
            );
            let listed = provider_deployments_of(&store, &hub).len();
            let expected_listed = usize::from(expected == DEPLOYMENT_DELETING);
            assert_eq!(
                listed, expected_listed,
                "case {elapsed} ns after the delete: a deleted deployment is not listed, got \
                 {listed} listed in status {expected}"
            );
        }
    }

    /// RULE: the status a provider sends is taken only when it FOLLOWS the one it last sent;
    /// any other is ignored, and a final status cannot be changed into the other one.
    ///
    /// The rows span every ordered pair of the published value set (`smithy_query(query =
    /// "shape", shape = "ProvisioningStatus")`), including the first status of all, so the
    /// rule is pinned on pairs no recording covers.
    #[test]
    fn a_provisioning_status_is_taken_only_when_it_follows_the_last_one() {
        let statuses = [
            PROVISIONING_ACKNOWLEDGED,
            PROVISIONING_IN_PROGRESS,
            PROVISIONING_COMPLETED,
            PROVISIONING_FAILED,
        ];
        for next in statuses {
            let follows_nothing = provisioning_status_follows(None, next);
            assert_eq!(
                follows_nothing,
                next == PROVISIONING_ACKNOWLEDGED,
                "case first {next}: the provider sends ACKNOWLEDGED first, got \
                 {follows_nothing}"
            );
            for current in statuses {
                let expected = match current {
                    PROVISIONING_ACKNOWLEDGED | PROVISIONING_IN_PROGRESS => !matches!(
                        next,
                        PROVISIONING_ACKNOWLEDGED
                    ),
                    _ => false,
                };
                let actual = provisioning_status_follows(Some(current), next);
                assert_eq!(
                    actual, expected,
                    "case {current} -> {next}: expected {expected}, got {actual}"
                );
            }
        }
    }

    /// RULE: a tenant request's encryption members have to agree — a customer managed key
    /// needs a key named, an Amazon Web Services owned key admits none — and what the request
    /// leaves out is settled by the documented defaults.
    ///
    /// The rows span every combination of the two members, including the two the model
    /// documents a default for.
    #[test]
    fn the_encryption_members_of_a_tenant_request_have_to_agree() {
        let key_id = Some("1234abcd-12ab-34cd-56ef-1234567890ab");
        for (key_type, named_key, refused, resolved) in [
            (None, None, false, ENCRYPTION_KEY_AWS_OWNED),
            (None, key_id, false, ENCRYPTION_KEY_CUSTOMER_MANAGED),
            (
                Some(ENCRYPTION_KEY_AWS_OWNED),
                None,
                false,
                ENCRYPTION_KEY_AWS_OWNED,
            ),
            (Some(ENCRYPTION_KEY_AWS_OWNED), key_id, true, ""),
            (Some(ENCRYPTION_KEY_CUSTOMER_MANAGED), None, true, ""),
            (
                Some(ENCRYPTION_KEY_CUSTOMER_MANAGED),
                key_id,
                false,
                ENCRYPTION_KEY_CUSTOMER_MANAGED,
            ),
        ] {
            let violation = encryption_key_violation(key_type, named_key);
            assert_eq!(
                violation.is_some(),
                refused,
                "case {key_type:?} with {named_key:?}: expected refused={refused}, got \
                 {violation:?}"
            );
            if !refused {
                let actual = resolved_encryption_key_type(key_type, named_key);
                assert_eq!(
                    actual, resolved,
                    "case {key_type:?} with {named_key:?}: expected {resolved}, got {actual}"
                );
            }
        }
    }

    /// RULE: a `KmsEncryptionKeyId` the caller gave in any of the four documented forms names
    /// one key ARN in the Region the call is signed for, and an ARN the caller already gave
    /// travels as it is.
    ///
    /// The rows are the four forms the member's own documentation lists, plus an alias ARN,
    /// which the issue's own example does not carry.
    #[test]
    fn a_named_kms_key_resolves_to_one_arn() {
        let account = ::engine::emulator_account_id();
        for (named, expected) in [
            (
                "1234abcd-12ab-34cd-56ef-1234567890ab",
                format!(
                    "arn:aws:kms:{REGION}:{account}:key/1234abcd-12ab-34cd-56ef-1234567890ab"
                ),
            ),
            (
                "alias/ExampleAlias",
                format!("arn:aws:kms:{REGION}:{account}:alias/ExampleAlias"),
            ),
            (
                "arn:aws:kms:aa-example-1:111122223333:key/1234abcd",
                "arn:aws:kms:aa-example-1:111122223333:key/1234abcd".to_string(),
            ),
            (
                "arn:aws:kms:aa-example-1:111122223333:alias/ExampleAlias",
                "arn:aws:kms:aa-example-1:111122223333:alias/ExampleAlias".to_string(),
            ),
        ] {
            let actual = kms_encryption_key_arn(REGION, named);
            assert_eq!(
                actual, expected,
                "case {named}: expected {expected}, got {actual}"
            );
        }
    }

    /// RULE: a deployment's target set has to state one thing — every account of the
    /// organization under its root, or 1–50 organizational units — and a minted identifier
    /// satisfies the shape its own pattern declares.
    #[test]
    fn a_target_set_and_a_minted_id_are_what_the_model_declares() {
        for (target_type, ids, refused) in [
            (DEPLOYMENT_TARGET_ALL_ACCOUNTS, vec!["r-exam"], false),
            (DEPLOYMENT_TARGET_ALL_ACCOUNTS, vec!["ou-exam-00000000"], true),
            (DEPLOYMENT_TARGET_ALL_ACCOUNTS, vec!["r-exam", "r-two"], true),
            (
                DEPLOYMENT_TARGET_ORGANIZATIONAL_UNITS,
                vec!["ou-exam-00000000"],
                false,
            ),
            (
                DEPLOYMENT_TARGET_ORGANIZATIONAL_UNITS,
                vec!["ou-exam-00000000", "ou-exam-00000001"],
                false,
            ),
            ("EVERY_ACCOUNT", vec!["r-exam"], true),
        ] {
            let targets = DeploymentTargets {
                target_type: target_type.to_string(),
                organizational_unit_ids: ids.iter().map(|id| (*id).to_string()).collect(),
            };
            let violation = deployment_targets_violation(&targets);
            assert_eq!(
                violation.is_some(),
                refused,
                "case {target_type} with {ids:?}: expected refused={refused}, got {violation:?}"
            );
        }

        // `AutoDeploymentResourceId` is `^[a-z0-9]{1,64}$`: no dashes, so the id this plane
        // mints is bare hex.
        for kind in [
            PROVIDER_TENANT_RESOURCE_TYPE,
            PROVIDER_DEPLOYMENT_RESOURCE_TYPE,
        ] {
            let id = new_auto_deployment_resource_id(ACCOUNT_ID, REGION, kind, 7, CREATED_NANOS);
            assert!(
                !id.is_empty()
                    && id.len() <= 64
                    && id
                        .bytes()
                        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit()),
                "case {kind}: the id must satisfy ^[a-z0-9]{{1,64}}$, got {id:?}"
            );
            let other =
                new_auto_deployment_resource_id(ACCOUNT_ID, REGION, kind, 8, CREATED_NANOS);
            assert_ne!(
                id, other,
                "case {kind}: two creates mint different ids, got {id:?} twice"
            );
        }
    }

    /// RULE: a `TargetRegions` list this plane stores names unique, non-empty Regions, no
    /// more than the model's own ceiling of them.
    #[test]
    fn a_target_region_list_names_unique_regions() {
        let many: Vec<String> = (0..=MAX_DEPLOYMENT_TARGET_REGIONS)
            .map(|n| format!("aa-example-{n}"))
            .collect();
        for (case, regions, refused) in [
            ("one Region", vec!["us-east-1".to_string()], false),
            (
                "two Regions",
                vec!["us-east-1".to_string(), "eu-west-2".to_string()],
                false,
            ),
            (
                "a repeated Region",
                vec!["us-east-1".to_string(), "us-east-1".to_string()],
                true,
            ),
            ("an empty name", vec![String::new()], true),
            ("a name past the cap", vec!["r".repeat(65)], true),
            ("one past the ceiling", many, true),
        ] {
            let violation = target_regions_violation(&regions);
            assert_eq!(
                violation.is_some(),
                refused,
                "case {case}: expected refused={refused}, got {violation:?}"
            );
        }
    }
}
