// SPDX-License-Identifier: CC0-1.0

//! `LoggingStatus`: a cluster's AUDIT-LOG DELIVERY, as the three operations that
//! report one answer with — `EnableLogging`, `DisableLogging` and
//! `DescribeLoggingStatus`, which all bind this one modelled shape.
//!
//! The three output types are declared here rather than beside their own
//! operations' shapes because Amazon Redshift answers with a member the published
//! model snapshot does not declare, and that snapshot is kept as shipped (see
//! `smithy-model/LOCAL-ADDITIONS.md`):
//!
//! * `DeprecatedBucketPolicy` — whether the bucket policy admitting the audit-log
//!   delivery is the DEPRECATED form, reported beside the members the snapshot
//!   does declare, so a client reading a logging status can tell a bucket whose
//!   policy it must migrate from one it need not.
//!
//! So the types are generated, like every other modelled shape, from a model file
//! — the small overlay `smithy-model/local-additions.json`, which restates the
//! members the snapshot declares, with their own targets so every scalar's type
//! and the list's item element name are captured exactly as the snapshot spells
//! them, and adds the one. Nothing about the wire is hand-written: the member
//! names, the shape id and the traits all come from that file.
//!
//! The value is derived from the cluster's own stored logging record by
//! [`crate::state::ClusterLogging`], the one record every path that reports a
//! logging status builds its answer from.
//!
//! WHERE THIS MODULE IS DECLARED: `src/ops/types_local/mod.rs`, reached as
//! [`crate::service::types_local`], for the reason stated there — `types/mod.rs`
//! carries `@generated` and a model update rewrites it with only the modules the
//! generator rendered.
#![allow(unused_imports)]

// The shape the `S3Tables` member targets — `S3TablePublishStatus` — is the
// MODELLED one, rendered from the snapshot beside the other generated types, so
// this shape's members read and write exactly the types every other shape of this
// crate does.
use crate::ops::types::*;

smithy_macros::smithy_model!("smithy-model/local-additions.json");

/// The `LoggingStatus` `EnableLogging` answers with.
///
/// One Rust type per operation, as the generated rendering declares them: the
/// three are the same shape, and the values of all three are built from one
/// record ([`crate::state::ClusterLogging`]), so the operations cannot report a
/// cluster's logging differently.
#[smithy_macros::smithy(shape = "com.amazonaws.redshift#LoggingStatus")]
#[derive(Debug, Clone, Default)]
pub struct EnableLoggingOutput {
    pub logging_enabled: Option<bool>,
    pub bucket_name: Option<String>,
    pub s3_key_prefix: Option<String>,
    pub last_successful_delivery_time: Option<::aws_smithy_types::DateTime>,
    pub last_failure_time: Option<::aws_smithy_types::DateTime>,
    pub last_failure_message: Option<String>,
    pub log_destination_type: Option<String>,
    pub log_exports: Option<Vec<String>>,
    pub s3_tables: Option<S3TablePublishStatus>,
    pub deprecated_bucket_policy: Option<bool>,
}

/// The `LoggingStatus` `DisableLogging` answers with. See [`EnableLoggingOutput`].
#[smithy_macros::smithy(shape = "com.amazonaws.redshift#LoggingStatus")]
#[derive(Debug, Clone, Default)]
pub struct DisableLoggingOutput {
    pub logging_enabled: Option<bool>,
    pub bucket_name: Option<String>,
    pub s3_key_prefix: Option<String>,
    pub last_successful_delivery_time: Option<::aws_smithy_types::DateTime>,
    pub last_failure_time: Option<::aws_smithy_types::DateTime>,
    pub last_failure_message: Option<String>,
    pub log_destination_type: Option<String>,
    pub log_exports: Option<Vec<String>>,
    pub s3_tables: Option<S3TablePublishStatus>,
    pub deprecated_bucket_policy: Option<bool>,
}

/// The `LoggingStatus` `DescribeLoggingStatus` answers with. See
/// [`EnableLoggingOutput`].
#[smithy_macros::smithy(shape = "com.amazonaws.redshift#LoggingStatus")]
#[derive(Debug, Clone, Default)]
pub struct DescribeLoggingStatusOutput {
    pub logging_enabled: Option<bool>,
    pub bucket_name: Option<String>,
    pub s3_key_prefix: Option<String>,
    pub last_successful_delivery_time: Option<::aws_smithy_types::DateTime>,
    pub last_failure_time: Option<::aws_smithy_types::DateTime>,
    pub last_failure_message: Option<String>,
    pub log_destination_type: Option<String>,
    pub log_exports: Option<Vec<String>>,
    pub s3_tables: Option<S3TablePublishStatus>,
    pub deprecated_bucket_policy: Option<bool>,
}
