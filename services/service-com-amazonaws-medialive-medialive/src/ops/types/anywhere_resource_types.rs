// SPDX-License-Identifier: CC0-1.0

//! The MediaLive Anywhere resource responses: the per-operation output shapes
//! that answer with a Network, a Cluster or a ChannelPlacementGroup.
//!
//! These twelve types are the ones every operation of this crate reports one of
//! those three resources through — the create, the describe, the update and the
//! delete of each — so what they declare is what the wire carries.
//!
//! They are declared here rather than beside their own operation's types because
//! AWS answers every one of them with one member the published model snapshot
//! does not declare, and that snapshot is kept as shipped (see
//! `smithy-model/LOCAL-ADDITIONS.md`):
//!
//! * `Tags` — the resource's tag set, which the recorded create, describe,
//!   update and delete bodies of the `simparity-wire-aws-v1` wire fixtures all
//!   carry as `tags` (the empty map for a resource created with no tags). The
//!   snapshot declares seven or eight members on each of these shapes and no
//!   `Tags` among them.
//!
//! So the types are generated, like every other modelled shape, from a model
//! file — the small overlay `smithy-model/local-additions.json`, which restates
//! the members the snapshot declares, with their own targets so every enum and
//! list constraint is captured exactly as the snapshot spells it, and adds
//! `Tags`. Nothing about the wire is hand-written: the member names, their
//! `jsonName`s, the shape ids and the constraints all come from that file.
//!
//! `tests/all/anywhere_resource_tags.rs` pins the member on the wire for all
//! three resources, and `tests/all/overlay_model_follows_the_snapshot.rs` pins
//! the overlay against the snapshot it restates.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/local-additions.json");

/// The overlay, read again here so cargo knows this module depends on it.
///
/// `smithy_model!` reads that file during macro expansion, and a file a proc macro reads is
/// invisible to cargo's change detection: without this, an edit to the overlay would leave
/// the already-compiled declarations — and the value sets they validate against — in place.
/// `include_str!` is the read cargo does see.
const _OVERLAY_MODEL: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/local-additions.json"
));

#[smithy_macros::smithy(shape = "com.amazonaws.medialive#CreateNetworkResponse")]
#[derive(Debug, Clone, Default)]
pub struct CreateNetworkOutput {
    pub arn: Option<String>,
    pub associated_cluster_ids: Option<Vec<String>>,
    pub id: Option<String>,
    pub ip_pools: Option<Vec<IpPool>>,
    pub name: Option<String>,
    pub routes: Option<Vec<Route>>,
    pub state: Option<String>,
    /// The member the snapshot does not declare: the tag set the network
    /// carries, always reported as a map — the empty map for one carrying none.
    pub tags: Option<std::collections::HashMap<String, String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.medialive#DescribeNetworkResponse")]
#[derive(Debug, Clone, Default)]
pub struct DescribeNetworkOutput {
    pub arn: Option<String>,
    pub associated_cluster_ids: Option<Vec<String>>,
    pub id: Option<String>,
    pub ip_pools: Option<Vec<IpPool>>,
    pub name: Option<String>,
    pub routes: Option<Vec<Route>>,
    pub state: Option<String>,
    /// The member the snapshot does not declare; see [`CreateNetworkOutput`].
    pub tags: Option<std::collections::HashMap<String, String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.medialive#UpdateNetworkResponse")]
#[derive(Debug, Clone, Default)]
pub struct UpdateNetworkOutput {
    pub arn: Option<String>,
    pub associated_cluster_ids: Option<Vec<String>>,
    pub id: Option<String>,
    pub ip_pools: Option<Vec<IpPool>>,
    pub name: Option<String>,
    pub routes: Option<Vec<Route>>,
    pub state: Option<String>,
    /// The member the snapshot does not declare; see [`CreateNetworkOutput`].
    pub tags: Option<std::collections::HashMap<String, String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.medialive#DeleteNetworkResponse")]
#[derive(Debug, Clone, Default)]
pub struct DeleteNetworkOutput {
    pub arn: Option<String>,
    pub associated_cluster_ids: Option<Vec<String>>,
    pub id: Option<String>,
    pub ip_pools: Option<Vec<IpPool>>,
    pub name: Option<String>,
    pub routes: Option<Vec<Route>>,
    pub state: Option<String>,
    /// The member the snapshot does not declare; see [`CreateNetworkOutput`].
    pub tags: Option<std::collections::HashMap<String, String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.medialive#CreateClusterResponse")]
#[derive(Debug, Clone, Default)]
pub struct CreateClusterOutput {
    pub arn: Option<String>,
    pub channel_ids: Option<Vec<String>>,
    pub cluster_type: Option<String>,
    pub id: Option<String>,
    pub instance_role_arn: Option<String>,
    pub name: Option<String>,
    pub network_settings: Option<ClusterNetworkSettings>,
    pub state: Option<String>,
    /// The member the snapshot does not declare: the tag set the cluster
    /// carries, always reported as a map — the empty map for one carrying none.
    pub tags: Option<std::collections::HashMap<String, String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.medialive#DescribeClusterResponse")]
#[derive(Debug, Clone, Default)]
pub struct DescribeClusterOutput {
    pub arn: Option<String>,
    pub channel_ids: Option<Vec<String>>,
    pub cluster_type: Option<String>,
    pub id: Option<String>,
    pub instance_role_arn: Option<String>,
    pub name: Option<String>,
    pub network_settings: Option<ClusterNetworkSettings>,
    pub state: Option<String>,
    /// The member the snapshot does not declare; see [`CreateClusterOutput`].
    pub tags: Option<std::collections::HashMap<String, String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.medialive#DeleteClusterResponse")]
#[derive(Debug, Clone, Default)]
pub struct DeleteClusterOutput {
    pub arn: Option<String>,
    pub channel_ids: Option<Vec<String>>,
    pub cluster_type: Option<String>,
    pub id: Option<String>,
    pub instance_role_arn: Option<String>,
    pub name: Option<String>,
    pub network_settings: Option<ClusterNetworkSettings>,
    pub state: Option<String>,
    /// The member the snapshot does not declare; see [`CreateClusterOutput`].
    pub tags: Option<std::collections::HashMap<String, String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.medialive#UpdateClusterResponse")]
#[derive(Debug, Clone, Default)]
pub struct UpdateClusterOutput {
    pub arn: Option<String>,
    pub channel_ids: Option<Vec<String>>,
    pub cluster_type: Option<String>,
    pub id: Option<String>,
    pub name: Option<String>,
    pub network_settings: Option<ClusterNetworkSettings>,
    pub state: Option<String>,
    /// The member the snapshot does not declare; see [`CreateClusterOutput`].
    pub tags: Option<std::collections::HashMap<String, String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.medialive#CreateChannelPlacementGroupResponse")]
#[derive(Debug, Clone, Default)]
pub struct CreateChannelPlacementGroupOutput {
    pub arn: Option<String>,
    pub channels: Option<Vec<String>>,
    pub cluster_id: Option<String>,
    pub id: Option<String>,
    pub name: Option<String>,
    pub nodes: Option<Vec<String>>,
    pub state: Option<String>,
    /// The member the snapshot does not declare: the tag set the placement group
    /// carries, always reported as a map — the empty map for one carrying none.
    pub tags: Option<std::collections::HashMap<String, String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.medialive#DescribeChannelPlacementGroupResponse")]
#[derive(Debug, Clone, Default)]
pub struct DescribeChannelPlacementGroupOutput {
    pub arn: Option<String>,
    pub channels: Option<Vec<String>>,
    pub cluster_id: Option<String>,
    pub id: Option<String>,
    pub name: Option<String>,
    pub nodes: Option<Vec<String>>,
    pub state: Option<String>,
    /// The member the snapshot does not declare; see
    /// [`CreateChannelPlacementGroupOutput`].
    pub tags: Option<std::collections::HashMap<String, String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.medialive#UpdateChannelPlacementGroupResponse")]
#[derive(Debug, Clone, Default)]
pub struct UpdateChannelPlacementGroupOutput {
    pub arn: Option<String>,
    pub channels: Option<Vec<String>>,
    pub cluster_id: Option<String>,
    pub id: Option<String>,
    pub name: Option<String>,
    pub nodes: Option<Vec<String>>,
    pub state: Option<String>,
    /// The member the snapshot does not declare; see
    /// [`CreateChannelPlacementGroupOutput`].
    pub tags: Option<std::collections::HashMap<String, String>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.medialive#DeleteChannelPlacementGroupResponse")]
#[derive(Debug, Clone, Default)]
pub struct DeleteChannelPlacementGroupOutput {
    pub arn: Option<String>,
    pub channels: Option<Vec<String>>,
    pub cluster_id: Option<String>,
    pub id: Option<String>,
    pub name: Option<String>,
    pub nodes: Option<Vec<String>>,
    pub state: Option<String>,
    /// The member the snapshot does not declare; see
    /// [`CreateChannelPlacementGroupOutput`].
    pub tags: Option<std::collections::HashMap<String, String>>,
}
