// SPDX-License-Identifier: CC0-1.0

//! The five projections of a `DataShare`: the shapes every datashare read and
//! write of this service answers with.
//!
//! The three datashare reads (`DescribeDataShares`,
//! `DescribeDataSharesForProducer`, `DescribeDataSharesForConsumer`) list
//! [`AssociateDataShareConsumerOutput`], which is also the record this crate
//! stores ([`crate::state::StoredDataShare`]), and each of the five datashare
//! writes answers its own projection of that same modelled shape — one shape
//! projected once per operation, as the generated rendering projects it. So what
//! these declare is what every datashare answer of this service carries.
//!
//! They are declared here rather than beside the other shared shapes because
//! Amazon Redshift answers with three members the published model snapshot does
//! not declare, and that snapshot is kept as shipped (see
//! `smithy-model/LOCAL-ADDITIONS.md`):
//!
//! * `DataShareId` — the identifier the service assigned the datashare;
//! * `ProducerNamespaceArn` — the ARN of the namespace that produces it,
//!   reported beside the `ProducerArn` the snapshot does declare;
//! * `DataShareInternalType` — the internal kind of a datashare the SERVICE
//!   created itself rather than a database `CREATE DATASHARE`.
//!
//! So the types are generated, like every other modelled shape, from a model
//! file — the small overlay `smithy-model/local-additions.json`, which restates
//! the members the snapshot declares, with their own targets so every list's
//! item element name and every scalar's type are captured exactly as the
//! snapshot spells them, and adds the three. Nothing about the wire is
//! hand-written: the member names, the shape id and the traits all come from
//! that file.
//!
//! The values of the three are written onto the stored record by
//! [`crate::state::ComAmazonawsRedshiftRedshiftserviceversion20121201State::open_namespace_data_share`],
//! the one path of this control plane that creates a datashare, and projected
//! out of it by the one view per operation in `crate::state` — so no two
//! datashare answers can report them differently.
//!
//! WHERE THIS MODULE IS DECLARED: `src/ops/types_local/mod.rs`, reached as
//! [`crate::service::types_local`]. `types/mod.rs` carries `@generated`, so a
//! model update rewrites it from the model and lists only the modules the
//! generator rendered — which drops a hand-authored module's `mod` line and
//! stops the crate building. The declaration therefore lives in the module the
//! generator does not write, and the file stays here beside the shapes it is
//! rendered with.
#![allow(unused_imports)]

// The shapes these ones' members target are the MODELLED ones, rendered from the
// snapshot beside the other generated types: only the `DataShare` projections
// are declared here, so their members read and write exactly the types every
// other shape of this crate does. Reached by their absolute path rather than
// through `super`, because this module is declared from
// `crate::service::types_local` (the module a model update does not rewrite)
// rather than from the generated `types/mod.rs`.
use crate::ops::types::*;

smithy_macros::smithy_model!("smithy-model/local-additions.json");

/// The datashare as the ASSOCIATE path answers it — and, because the modelled
/// shape IS the whole record, the record this crate stores
/// ([`crate::state::StoredDataShare`]) and the entry the three datashare reads
/// list.
#[smithy_macros::smithy(shape = "com.amazonaws.redshift#DataShare")]
#[derive(Debug, Clone, Default)]
pub struct AssociateDataShareConsumerOutput {
    pub data_share_arn: Option<String>,
    pub producer_arn: Option<String>,
    pub allow_publicly_accessible_consumers: Option<bool>,
    pub data_share_associations: Option<Vec<DataShareAssociation>>,
    pub managed_by: Option<String>,
    pub data_share_type: Option<String>,
    /// A member the snapshot does not declare: the identifier the service
    /// assigned this datashare.
    pub data_share_id: Option<String>,
    /// A member the snapshot does not declare: the ARN of the namespace that
    /// produces this datashare.
    pub producer_namespace_arn: Option<String>,
    /// A member the snapshot does not declare: the internal kind of a datashare
    /// the service created itself.
    pub data_share_internal_type: Option<String>,
}

/// The datashare as the AUTHORIZE path answers it. The three locally declared
/// members are [`AssociateDataShareConsumerOutput`]'s.
#[smithy_macros::smithy(shape = "com.amazonaws.redshift#DataShare")]
#[derive(Debug, Clone, Default)]
pub struct AuthorizeDataShareOutput {
    pub data_share_arn: Option<String>,
    pub producer_arn: Option<String>,
    pub allow_publicly_accessible_consumers: Option<bool>,
    pub data_share_associations: Option<Vec<DataShareAssociation>>,
    pub managed_by: Option<String>,
    pub data_share_type: Option<String>,
    pub data_share_id: Option<String>,
    pub producer_namespace_arn: Option<String>,
    pub data_share_internal_type: Option<String>,
}

/// The datashare as the DEAUTHORIZE path answers it. See
/// [`AssociateDataShareConsumerOutput`].
#[smithy_macros::smithy(shape = "com.amazonaws.redshift#DataShare")]
#[derive(Debug, Clone, Default)]
pub struct DeauthorizeDataShareOutput {
    pub data_share_arn: Option<String>,
    pub producer_arn: Option<String>,
    pub allow_publicly_accessible_consumers: Option<bool>,
    pub data_share_associations: Option<Vec<DataShareAssociation>>,
    pub managed_by: Option<String>,
    pub data_share_type: Option<String>,
    pub data_share_id: Option<String>,
    pub producer_namespace_arn: Option<String>,
    pub data_share_internal_type: Option<String>,
}

/// The datashare as the DISASSOCIATE path answers it. See
/// [`AssociateDataShareConsumerOutput`].
#[smithy_macros::smithy(shape = "com.amazonaws.redshift#DataShare")]
#[derive(Debug, Clone, Default)]
pub struct DisassociateDataShareConsumerOutput {
    pub data_share_arn: Option<String>,
    pub producer_arn: Option<String>,
    pub allow_publicly_accessible_consumers: Option<bool>,
    pub data_share_associations: Option<Vec<DataShareAssociation>>,
    pub managed_by: Option<String>,
    pub data_share_type: Option<String>,
    pub data_share_id: Option<String>,
    pub producer_namespace_arn: Option<String>,
    pub data_share_internal_type: Option<String>,
}

/// The datashare as the REJECT path answers it. See
/// [`AssociateDataShareConsumerOutput`].
#[smithy_macros::smithy(shape = "com.amazonaws.redshift#DataShare")]
#[derive(Debug, Clone, Default)]
pub struct RejectDataShareOutput {
    pub data_share_arn: Option<String>,
    pub producer_arn: Option<String>,
    pub allow_publicly_accessible_consumers: Option<bool>,
    pub data_share_associations: Option<Vec<DataShareAssociation>>,
    pub managed_by: Option<String>,
    pub data_share_type: Option<String>,
    pub data_share_id: Option<String>,
    pub producer_namespace_arn: Option<String>,
    pub data_share_internal_type: Option<String>,
}
