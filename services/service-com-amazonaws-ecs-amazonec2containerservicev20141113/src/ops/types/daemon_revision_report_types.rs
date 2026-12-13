// SPDX-License-Identifier: CC0-1.0

//! `DaemonRevision`: the shape every read of a DAEMON REVISION answers with.
//!
//! This is the ONE `DaemonRevision` type of this crate — the snapshot of a daemon's
//! configuration `DescribeDaemonRevisions` reports — so what it declares is what that read
//! answers with.
//!
//! It is declared here rather than beside the other `describe_daemon_revisions` shapes
//! because Amazon ECS answers with one member the published model snapshot does not
//! declare, and that snapshot is kept as shipped (see `smithy-model/LOCAL-ADDITIONS.md`):
//! `DaemonRevision$fargateTaskSizeStrategy`, the strategy the revision's Fargate task size
//! is settled by.
//!
//! So the type is generated, like every other modelled shape, from a model file — the small
//! overlay `smithy-model/local-additions.json`, which restates the members the snapshot
//! declares, with their own targets, and adds that one. Nothing about the wire is
//! hand-written: the member names, the shape ids and the traits all come from that file.
//!
//! The value comes from the snapshot the rollout captured
//! (`crate::state::DaemonRevisionRecord`), so a revision cannot be reported two ways.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/local-additions.json");

#[smithy_macros::smithy(shape = "com.amazonaws.ecs#DaemonRevision")]
#[derive(Debug, Clone, Default)]
pub struct DaemonRevision {
    pub daemon_revision_arn: Option<String>,
    pub cluster_arn: Option<String>,
    pub daemon_arn: Option<String>,
    pub daemon_task_definition_arn: Option<String>,
    pub created_at: Option<::aws_smithy_types::DateTime>,
    pub container_images: Option<Vec<DaemonContainerImage>>,
    pub propagate_tags: Option<String>,
    pub enable_ecs_managed_tags: Option<bool>,
    pub enable_execute_command: Option<bool>,
    pub critical: Option<bool>,
    /// How the revision's Fargate task size is settled
    /// (`crate::state::DaemonRevisionRecord::fargate_task_size_strategy`).
    pub fargate_task_size_strategy: Option<String>,
}
