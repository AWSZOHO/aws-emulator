// SPDX-License-Identifier: CC0-1.0

//! The V2 cross-Region aggregator: the resource `CreateAggregatorV2` creates and
//! `GetAggregatorV2` / `ListAggregatorsV2` report.
//!
//! Cross-Region aggregation is ONE account-wide setting, exactly as it is on the CSPM
//! side ([`super::StoredFindingAggregator`]): the Region the create is signed for
//! becomes the aggregation Region, the Regions it links are the ones the request names,
//! and the account holds one such aggregator at a time. The record below is therefore
//! keyed on the account alone and holds what a read of the aggregator reports — the ARN,
//! the aggregation Region, the linking mode and the linked Regions — beside the tags the
//! create carried.

use std::collections::HashMap;

use super::*;

/// The resource type a V2 aggregator's ARN carries
/// (`arn:aws:securityhub:<aggregation-region>:<account>:aggregatorv2/<id>`).
///
/// The `v2` suffix is glued onto the resource type the way this service's other V2
/// resource spells it ([`super::HUB_V2_RESOURCE`] is `hubv2/default`, the spelling an
/// Amazon Web Services document in this checkout quotes for a Security Hub V2 resource
/// ARN), so one account's V2 resources are addressed under one naming.
pub const AGGREGATOR_V2_RESOURCE_TYPE: &str = "aggregatorv2";

/// The aggregator `CreateAggregatorV2` creates and `GetAggregatorV2` reports.
#[derive(Debug, Clone)]
pub struct AggregatorV2 {
    /// The ARN this aggregator answers to, [`aggregator_v2_arn`] of the Region it
    /// aggregates in and the id this service minted for it.
    pub aggregator_v2_arn: String,
    /// `CreateAggregatorV2Response$AggregationRegion`: the Region findings are
    /// aggregated into, which is the Region the create was signed for.
    pub aggregation_region: String,
    /// `RegionLinkingMode`: "Determines how Regions are linked to an Aggregator V2".
    pub region_linking_mode: String,
    /// `LinkedRegions`: "The list of Regions that are linked to the aggregation
    /// Region". Empty for a request that named none.
    pub linked_regions: Vec<String>,
    /// The tags `CreateAggregatorV2`'s `Tags` carried.
    pub tags: HashMap<String, String>,
}

/// `arn:aws:securityhub:<aggregation-region>:<account>:aggregatorv2/<id>`.
pub fn aggregator_v2_arn(region: &str, id: &str) -> String {
    ::engine::emulator_arn(
        ARN_NAMESPACE,
        region,
        &format!("{AGGREGATOR_V2_RESOURCE_TYPE}/{id}"),
    )
}

/// A fresh V2 aggregator id, in the 8-4-4-4-12 hex grouping every identifier this
/// service mints carries ([`mint_resource_id`]): SHA-256 over the account, the
/// aggregation Region, the store's monotonic write sequence and the clock, so two
/// creates cannot mint the same id and no part of it is derived from caller input.
pub fn new_aggregator_v2_id(
    account_id: &str,
    region: &str,
    write_seq: u64,
    now_nanos: i128,
) -> String {
    mint_resource_id(
        &[account_id.as_bytes(), region.as_bytes()],
        write_seq,
        now_nanos,
    )
}

/// The message `CreateAggregatorV2` refuses a second aggregator with.
///
/// Cross-Region aggregation is one account-wide setting, so an account that already
/// aggregates cannot create a second aggregator: deleting the one it has is what
/// unblocks the create. The variable part is the account the aggregator belongs to,
/// read from the request's own credentials.
pub fn aggregator_v2_conflict_message(account_id: &str) -> String {
    format!(
        "An aggregator already exists for the account ID: {account_id}. Delete the \
         aggregator before creating a new one."
    )
}

/// The message a V2 aggregator operation refuses an ARN that names no aggregator of
/// the caller's account with — the modelled `ResourceNotFoundException`, "The request
/// was rejected because we can't find the specified resource".
///
/// The sentence is the one Security Hub words for that class: the member the request
/// carried the handle in and the handle itself, which is the one variable part.
pub fn aggregator_v2_not_found_message(aggregator_v2_arn: &str) -> String {
    format!(
        "An AggregatorV2 with the provided AggregatorV2Arn: {aggregator_v2_arn} does not exist."
    )
}

/// Why `linked_regions` cannot be stored for a V2 aggregator, or `None` when the list
/// is within the bounds this store holds one to.
///
/// `LinkedRegions` is a `StringList` the model puts no `@length` trait on, so the
/// bounds are this crate's doctrine for an unmodelled member — one stored record must
/// not grow with whatever a caller sends — and they are the same figures the CSPM
/// aggregator's own Region list is held to ([`MAX_AGGREGATOR_REGIONS`],
/// [`MAX_REGION_NAME_LEN`]).
///
/// The AGREEMENT between the mode and the list that the CSPM `CreateFindingAggregator`
/// enforces is deliberately not asked here: that refusal is documented on that
/// operation's own `Regions` member ("An InvalidInputException error results if you
/// populate this field while RegionLinkingMode is NO_REGIONS") and this operation's
/// `LinkedRegions` documents no such rule, so a list beside any mode is stored as the
/// request states it.
pub fn linked_regions_violation(linked_regions: &[String]) -> Option<String> {
    if linked_regions.len() > MAX_AGGREGATOR_REGIONS {
        return Some(format!(
            "LinkedRegions must name at most {MAX_AGGREGATOR_REGIONS} Regions, got {}",
            linked_regions.len()
        ));
    }
    if let Some(blank) = linked_regions
        .iter()
        .find(|region| region.trim().is_empty())
    {
        return Some(format!(
            "LinkedRegions must not contain an empty Region name (got {blank:?})"
        ));
    }
    linked_regions
        .iter()
        .find(|region| region.chars().count() > MAX_REGION_NAME_LEN)
        .map(|long| {
            format!(
                "LinkedRegions entries must be at most {MAX_REGION_NAME_LEN} characters, got one \
                 of {}",
                long.chars().count()
            )
        })
}

/// The aggregator of `key`'s account whose AGGREGATION Region is `key`'s, or `None` when
/// the account holds none there.
///
/// The account holds at most one aggregator, in the Region its create was signed for, so
/// this is what asks whether the subscription of one Region is the one that aggregator
/// lives in — the question `DisableSecurityHubV2` settles when it takes a subscription's
/// resources down with it.
pub fn aggregator_v2_by_region<'a>(
    store: &'a ComAmazonawsSecurityhubSecurityhubapiserviceState,
    key: &HubKey,
) -> Option<&'a AggregatorV2> {
    store
        .aggregators_v2
        .get(&key.0)
        .filter(|aggregator| aggregator.aggregation_region == key.1)
}

/// The aggregator of `account_id` whose ARN is `aggregator_v2_arn`, or `None` when the
/// account holds no aggregator under that ARN.
///
/// The account holds at most one aggregator, so this is the one comparison every read,
/// update and delete of one addresses it by: an ARN that is not that aggregator's names
/// no resource of this account.
pub fn aggregator_v2_by_arn<'a>(
    store: &'a ComAmazonawsSecurityhubSecurityhubapiserviceState,
    account_id: &str,
    aggregator_v2_arn: &str,
) -> Option<&'a AggregatorV2> {
    store
        .aggregators_v2
        .get(account_id)
        .filter(|aggregator| aggregator.aggregator_v2_arn == aggregator_v2_arn)
}
