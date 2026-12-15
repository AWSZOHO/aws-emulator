// SPDX-License-Identifier: CC0-1.0

//! The `UserImportJobType` object every read of a user import job answers with,
//! as AWS carries it on the wire.
//!
//! A started job reports WHERE its per-row import results are vended
//! (`LogGroupName`): the job itself carries only the three counters and a
//! completion message, so the CloudWatch Logs group named here is the only place a
//! client can learn which row of its file earned which outcome — which is the
//! documented way to debug a CSV import. The published model snapshot in this
//! directory's `smithy-model/` declares the shape without that member, so it is
//! declared HERE rather than beside the other shapes several operations reach —
//! generated, like every modelled shape in this crate, from the small overlay
//! model `smithy-model/local-additions.json`, which restates `UserImportJobType`
//! with the member AWS answers with and with every other member against the
//! snapshot's own targets, so each length, pattern, range and default is captured
//! exactly as the snapshot spells it (see `smithy-model/LOCAL-ADDITIONS.md`).
//! Nothing about the wire is hand-written: the member names, the shape ids and
//! the constraints all come from that file. The member targets the snapshot's own
//! open string type, because nothing publishes a value set for it.
//!
//! What the member CARRIES is not decided here: it is the group the pool's import
//! results are delivered into ([`crate::state::user_import_log_group`]), recorded
//! on the job when its import is started, so the group a job reports and the group
//! its per-row reports are readable in are one.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/local-additions.json");

/// A user import job in a user pool, as every operation that renders one answers
/// it.
#[smithy_macros::smithy(shape = "com.amazonaws.cognitoidentityprovider#UserImportJobType")]
#[derive(Debug, Clone, Default)]
pub struct UserImportJobType {
    pub job_name: Option<String>,
    pub job_id: Option<String>,
    pub user_pool_id: Option<String>,
    pub pre_signed_url: Option<String>,
    pub creation_date: Option<::aws_smithy_types::DateTime>,
    pub start_date: Option<::aws_smithy_types::DateTime>,
    pub completion_date: Option<::aws_smithy_types::DateTime>,
    pub status: Option<String>,
    pub cloud_watch_logs_role_arn: Option<String>,
    pub imported_users: i64,
    pub skipped_users: i64,
    pub failed_users: i64,
    pub completion_message: Option<String>,
    pub password_hashing_algorithm: Option<String>,
    /// The member the snapshot does not declare: the CloudWatch Logs group this
    /// job's import results are vended under, reported by a job whose import has
    /// been started.
    pub log_group_name: Option<String>,
}
