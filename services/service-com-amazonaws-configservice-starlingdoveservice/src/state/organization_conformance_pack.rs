// SPDX-License-Identifier: CC0-1.0

//! One organization conformance pack deployed from this account, and the projection the
//! organization conformance pack read paths report it through.
//!
//! An organization conformance pack is the ORGANIZATION-level record of a conformance
//! pack deployment: it is held by the account that deployed it — "The
//! DescribeOrganizationConfigRules and DescribeOrganizationConformancePacks APIs can only
//! see and interact with the organization-related resource that were deployed from within
//! the account calling those APIs" — and it carries the template, the delivery location,
//! the input parameters and the accounts excluded from it. What it DEPLOYS lives in the
//! organization's member accounts, which one engine's store (ONE account in ONE Region)
//! does not hold, so nothing here reports a member account's own resources.

use super::*;

use crate::ops::types::OrganizationConformancePack;

/// The most organization conformance packs one account can hold, after which
/// `PutOrganizationConformancePack` refuses a NEW one with
/// `MaxNumberOfOrganizationConformancePacksExceededException` ("You have reached the limit
/// of the number of organization conformance packs you can create in an account. For more
/// information, see Service Limits in the Config Developer Guide").
///
/// 50 is the number of organization conformance packs an account may hold, the limit the
/// Config Developer Guide publishes beside the one on the account's own conformance packs
/// ([`CONFORMANCE_PACKS_QUOTA`]). One engine's store stands for ONE account, so the limit
/// is enforced over the whole store, and it is also what bounds how many packs
/// [`ComAmazonawsConfigserviceStarlingdoveserviceState::organization_conformance_packs`]
/// can hold.
pub const ORGANIZATION_CONFORMANCE_PACKS_QUOTA: usize = 50;

/// How many organization conformance packs one `DescribeOrganizationConformancePacks` page
/// carries when the request does not ask for a page size — `Limit` defaults to 0, which is
/// "unspecified" rather than "no results": "The maximum number of organization config packs
/// returned on each page. If you do no specify a number, Config uses the default. The
/// default is 100" (`DescribeOrganizationConformancePacksRequest$Limit`), which is also that
/// member's own maximum (`CosmosPageLimit`, range 0..100).
pub const DESCRIBE_ORGANIZATION_CONFORMANCE_PACKS_PAGE_SIZE: usize = 100;

/// The ARN resource type of an organization conformance pack, as Config spells it in the
/// ARNs it mints (`arn:aws:config:<region>:<account>:organization-conformance-pack/<name>/<id>`),
/// the way a conformance pack's own is spelled ([`CONFORMANCE_PACK_ARN_RESOURCE_TYPE`]).
pub const ORGANIZATION_CONFORMANCE_PACK_ARN_RESOURCE_TYPE: &str = "organization-conformance-pack";

/// The ARN of an organization conformance pack: both the pack's name and the id Config
/// assigned it are part of the ARN, the way a conformance pack's are
/// ([`conformance_pack_arn`]).
pub fn organization_conformance_pack_arn(region: &str, name: &str, id: &str) -> String {
    ::emulator_server::emulator_arn(
        ARN_SERVICE,
        region,
        &format!("{ORGANIZATION_CONFORMANCE_PACK_ARN_RESOURCE_TYPE}/{name}/{id}"),
    )
}

/// How many opaque characters the id Config assigns an organization conformance pack
/// carries after its prefix, for the same reason a conformance pack's id is written short:
/// the whole ARN it is the last segment of has to stay inside the 1..256 length
/// `OrganizationConformancePack$OrganizationConformancePackArn`
/// (`StringWithCharLimit256`) allows, beside a name of up to 128 characters.
const ORGANIZATION_CONFORMANCE_PACK_ID_CHARS: usize = 9;

/// The id Config assigns an organization conformance pack created in this emulator: the
/// resource type the ARN names it under and [`ORGANIZATION_CONFORMANCE_PACK_ID_CHARS`]
/// opaque base-36 characters.
///
/// DRAWN ([`opaque_id`]) rather than derived from how many packs have been created: the
/// model declares no member that reports this id on its own, so the one place a caller
/// reads it is the last segment of the pack's ARN
/// ([`organization_conformance_pack_arn`]).
pub fn mint_organization_conformance_pack_id() -> String {
    format!(
        "{ORGANIZATION_CONFORMANCE_PACK_ARN_RESOURCE_TYPE}-{}",
        opaque_id(ORGANIZATION_CONFORMANCE_PACK_ID_CHARS)
    )
}

/// How Config words `NoSuchOrganizationConformancePackException` ("Config organization
/// conformance pack that you passed in the filter does not exist") for the `missing` names
/// of a request that named organization conformance packs this account does not hold.
///
/// Worded as this service words the same refusal for the account's own conformance packs
/// ([`no_such_conformance_pack_list_message`], whose sentence is recorded behaviour),
/// naming the ORGANIZATION pack the request asked about: the fixed sentence states the
/// class of failure, and what follows it is BUILT FROM THE REQUEST — the names the caller
/// sent that resolved to no pack, in the order they were sent, rendered as the list the
/// request carried them as.
pub fn no_such_organization_conformance_pack_message(missing: &[String]) -> String {
    format!(
        "No such organization conformance pack exists. Organization Conformance Pack(s): [{}]",
        missing.join(", ")
    )
}

/// How Config words `ResourceInUseException` for an organization conformance pack whose
/// deployment workflow has not settled yet, so the call cannot start another one for it:
/// "Config sets the state of a conformance pack to CREATE_IN_PROGRESS and
/// UPDATE_IN_PROGRESS until the conformance pack is created or updated. You cannot update a
/// conformance pack while it is in this state" (`PutOrganizationConformancePack`).
///
/// The message is BUILT FROM THE REQUEST, exactly as the account-level pack's is
/// ([`conformance_pack_workflow_in_progress_message`], whose sentence is recorded
/// behaviour): the fixed sentence states that a workflow holds the pack, and its one
/// variable part is the name the caller named, so a client deploying several packs can tell
/// WHICH one is busy from the refusal alone.
pub fn organization_conformance_pack_workflow_in_progress_message(name: &str) -> String {
    format!(
        "A workflow is currently in progress for the Organization Conformance Pack: {name}. \
         Please try later."
    )
}

/// One organization conformance pack deployed from this account.
///
/// The entry is the pack's stored CONFIGURATION — what the deployment was last requested
/// with — which is what `DescribeOrganizationConformancePacks` reports it back as. Its
/// deployment is NOT finished when `PutOrganizationConformancePack` answers ("Config sets
/// the state of a conformance pack to CREATE_IN_PROGRESS and UPDATE_IN_PROGRESS until the
/// conformance pack is created or updated"), so the entry stores the INSTANT that workflow
/// is due to be over ([`Self::deployment_completes_at`]) and derives whether it is still
/// running from the clock, rather than any read having to move it.
#[derive(Debug, Clone)]
pub struct OrganizationConformancePackEntry {
    /// `OrganizationConformancePackName`, which is unique per account and is what every
    /// organization conformance pack operation names the pack by.
    pub name: String,
    pub arn: String,
    /// The Amazon S3 location Config stores this pack's conformance pack templates at,
    /// where the deployment named one, and the folder structure under it. Both are replaced
    /// by a later `PutOrganizationConformancePack` for the same name.
    pub delivery_s3_bucket: Option<String>,
    pub delivery_s3_key_prefix: Option<String>,
    /// The `ConformancePackInputParameter` objects the pack was last deployed with.
    pub input_parameters: Vec<ConformancePackInputParameter>,
    /// "A comma-separated list of accounts excluded from organization conformance pack"
    /// (`OrganizationConformancePack$ExcludedAccounts`), as the deployment named them.
    pub excluded_accounts: Vec<String>,
    /// The template the pack was last deployed from: the body the call carried, or the
    /// Amazon S3 location it named ("You must specify either the TemplateS3Uri or the
    /// TemplateBody parameter, but not both. If you provide both Config uses the
    /// TemplateS3Uri parameter and ignores the TemplateBody parameter"), so exactly one of
    /// the two is held. No read of this service reports a pack's template back.
    pub template_body: Option<String>,
    pub template_s3_uri: Option<String>,
    /// "Last time when organization conformation pack was updated"
    /// (`OrganizationConformancePack$LastUpdateTime`) — the instant of the call that last
    /// deployed this pack.
    pub last_update_requested_at: SystemTime,
    /// When the deployment that call requested is due to be complete; the span is the one
    /// a conformance pack's deployment takes ([`CONFORMANCE_PACK_DEPLOY_SETTLE_AFTER`]).
    pub deployment_completes_at: SystemTime,
    /// Tags are taken at creation, the way the account-level pack's are, and reached
    /// through [`ComAmazonawsConfigserviceStarlingdoveserviceState::tags_of`].
    pub tags: TagSet,
}

impl OrganizationConformancePackEntry {
    /// Whether the deployment this pack last requested has FINISHED by `now`, as opposed to
    /// still running — the state a further deployment of the same pack is refused in.
    pub fn deployment_finished(&self, now: SystemTime) -> bool {
        now >= self.deployment_completes_at
    }

    /// The modelled `OrganizationConformancePack`, read back out of state: every member
    /// comes from what the pack was last deployed with, never from the request asking for
    /// it.
    pub fn to_organization_conformance_pack(&self) -> OrganizationConformancePack {
        OrganizationConformancePack {
            organization_conformance_pack_name: self.name.clone(),
            organization_conformance_pack_arn: self.arn.clone(),
            delivery_s3_bucket: self.delivery_s3_bucket.clone(),
            delivery_s3_key_prefix: self.delivery_s3_key_prefix.clone(),
            conformance_pack_input_parameters: Some(self.input_parameters.clone()),
            excluded_accounts: Some(self.excluded_accounts.clone()),
            last_update_time: timestamp(self.last_update_requested_at),
        }
    }
}
