// SPDX-License-Identifier: CC0-1.0

//! How many resources one update-action call may name, and how this service refuses a call
//! that names more.
//!
//! `BatchApplyUpdateAction`, `BatchStopUpdateAction` and `DescribeUpdateActions` each take the
//! two id lists an update action is addressed by — `ReplicationGroupIds` and `CacheClusterIds`,
//! both modelled `@length(min: 0, max: 20)` (`smithy_query(query="operation",
//! operation="BatchApplyUpdateAction,BatchStopUpdateAction,DescribeUpdateActions")`). The
//! service's own bound is over the two TOGETHER: a call names at most
//! [`MAX_UPDATE_ACTION_TARGETS`] resources between them, so trimming one list while filling
//! the other does not get a request past it.
//!
//! That is why the rule lives here rather than at the boundary walk, which judges one member
//! at a time and would refuse a long list while passing a long pair: those members carry
//! `skip_validation` on the three operations' inputs, and each handler asks this module
//! instead, before it reads anything else of the request. The sentence is stated once because
//! all three operations state the same one.
//!
//! The FORM of each identifier is the module's other rule, and it belongs to the two batch
//! calls rather than to the report: those calls RESOLVE each id to act on the resource it
//! names, so an id no resource of this service could carry is refused as the bad parameter
//! value it is, while the report FILTERS on the ids it is given and reports the update actions
//! of the resources it finds.

/// The most replication groups and cache clusters one update-action call may name BETWEEN
/// them.
///
/// The maximum each list is modelled with — the combined bound is over the pair, so a call
/// naming the maximum in one list has no room left in the other.
pub const MAX_UPDATE_ACTION_TARGETS: usize = 20;

/// Why a call naming `replication_group_ids` replication groups and `cache_cluster_ids` cache
/// clusters names more resources than one call takes, or `None` when it is within the bound.
///
/// The sentence is fixed text apart from the bound itself, which is the maximum the members
/// are modelled with.
pub fn too_many_targets_refusal(
    replication_group_ids: usize,
    cache_cluster_ids: usize,
) -> Option<String> {
    let named = replication_group_ids.saturating_add(cache_cluster_ids);
    (named > MAX_UPDATE_ACTION_TARGETS).then(|| {
        format!(
            "Too many replication group id/cache cluster id provided. Maximum \
             {MAX_UPDATE_ACTION_TARGETS} in total."
        )
    })
}

/// Why an identifier a batch call names could name no resource of this service, or `None` when
/// every one of them could.
///
/// A batch call RESOLVES each id to act on the resource it names, so an id outside the form
/// every identifier of this service shares names nothing the service could ever have stored:
/// it is the bad parameter value it is, refused before the service update is resolved, rather
/// than one more resource the batch could not process. The rule is the LOOKUP one — the same
/// bound the describe of each resource states while resolving an id of its own
/// (`crate::state::LOOKUP_IDENTIFIER_MAX_LEN`, the service's own identifier bound) — and the
/// subject is the resource in prose for both members, which is how the service states these two
/// lists' rule.
///
/// The members are judged in the order the input shape declares them, so one request earns one
/// refusal whichever ids it got wrong.
pub fn target_identifier_refusal(
    replication_group_ids: &[String],
    cache_cluster_ids: &[String],
) -> Option<String> {
    replication_group_ids
        .iter()
        .find_map(|id| {
            crate::state::identifier_refusal(
                REPLICATION_GROUP_ID_SUBJECT,
                id,
                crate::state::LOOKUP_IDENTIFIER_MAX_LEN,
            )
        })
        .or_else(|| {
            cache_cluster_ids.iter().find_map(|id| {
                crate::state::identifier_refusal(
                    CACHE_CLUSTER_ID_SUBJECT,
                    id,
                    crate::state::LOOKUP_IDENTIFIER_MAX_LEN,
                )
            })
        })
}

/// How the service names a replication group's identifier in the refusal a malformed one earns:
/// the resource in PROSE, the same subject the describe of a replication group states it with.
const REPLICATION_GROUP_ID_SUBJECT: &str = "Replication Group ID";

/// How the service names a cache cluster's identifier HERE: the resource in prose, beside its
/// sibling member rather than under the parameter label the describe of a cache cluster states
/// it with — the two lists of one request are refused in one voice.
const CACHE_CLUSTER_ID_SUBJECT: &str = "Cache Cluster ID";
