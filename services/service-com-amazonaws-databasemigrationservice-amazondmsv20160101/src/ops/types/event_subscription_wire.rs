// SPDX-License-Identifier: CC0-1.0

//! The `EventSubscription` object every answer that carries an event notification
//! subscription reports, as AWS carries it on the wire.
//!
//! Each of those answers carries the subscription's OWN Amazon Resource Name beside it
//! (`EventSubscriptionArn`): a client that tags the subscription, references it by ARN or
//! hands that ARN to another service reads it from the answer rather than composing one
//! itself. The published model snapshot in this crate's `smithy-model/` declares the shape
//! without that member, so the shape is declared HERE rather than beside the other shapes
//! several operations reach — generated, like every modelled shape in this crate, from the
//! small overlay model `smithy-model/local-additions.json`, which restates the shape with the
//! member AWS answers with and with every other member against the snapshot's own targets
//! (see `smithy-model/LOCAL-ADDITIONS.md`). Nothing about the wire is hand-written: the
//! member names, the shape ids and the targets all come from that file.
//!
//! What the member CARRIES is not decided here: it is the `es` ARN built from the
//! subscription's own record ([`crate::state::EventSubscriptionRecord::arn`]) and reported by
//! the one serializer every reading of a subscription goes through
//! ([`crate::state::EventSubscriptionRecord::to_shape`]), so the create, the modify, the
//! delete and a describe all carry the same value.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/local-additions.json");

/// One event notification subscription as DMS reports it: its own handle, the account and
/// topic it belongs to, what it subscribes to, and whether it is activated.
#[smithy_macros::smithy(shape = "com.amazonaws.databasemigrationservice#EventSubscription")]
#[derive(Debug, Clone, Default)]
pub struct EventSubscription {
    pub customer_aws_id: Option<String>,
    pub cust_subscription_id: Option<String>,
    pub sns_topic_arn: Option<String>,
    pub status: Option<String>,
    pub subscription_creation_time: Option<String>,
    pub source_type: Option<String>,
    pub source_ids_list: Option<Vec<String>>,
    pub event_categories_list: Option<Vec<String>>,
    pub enabled: bool,
    pub event_subscription_arn: Option<String>,
}
