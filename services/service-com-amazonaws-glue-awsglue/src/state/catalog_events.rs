// SPDX-License-Identifier: CC0-1.0

//! The EventBridge events this service publishes when the DATA CATALOG changes.
//!
//! # The rule this module implements
//!
//! The Data Catalog is an event SOURCE, not only a store a client reads: every call that
//! CHANGES it publishes one state-change event onto the default event bus
//! ([`DEFAULT_EVENT_BUS`]) of the Region the call was served in, under the `source` this
//! service owns ([`EVENT_SOURCE`]), so a rule on that bus delivers the change to its targets
//! and a pipeline that reacts to the catalog — a re-crawl, a cache invalidation, a job
//! started when a partition appears — fires without the client calling Glue again.
//!
//! WHICH event a change publishes follows WHAT it changed:
//!
//! * a change to the DATABASE itself, or to WHICH TABLES it holds, is a
//!   [`DATABASE_STATE_CHANGE_DETAIL_TYPE`] event, whose `detail` names the Data Catalog and
//!   the database (`catalogId`, `databaseName`), the call that made the change
//!   (`typeOfChange`) and the tables it changed (`changedTables`, empty where the change was
//!   to the database itself);
//! * a change WITHIN one table — its own definition, or its partitions — is a
//!   [`TABLE_STATE_CHANGE_DETAIL_TYPE`] event, whose `detail` names the Data Catalog, the
//!   database and the table (`catalogId`, `databaseName`, `tableName`), the call that made
//!   the change (`typeOfChange`) and the partitions it changed, each as the bracketed list of
//!   the values that address it (`changedPartitions`, see [`partition_values_text`], empty
//!   where the change was to the table's own definition).
//!
//! `typeOfChange` is the name of the operation that performed the change, which is what tells
//! a rule a create from a delete; the envelope's `resources` names the catalog entities the
//! change was made on, by the ARNs this service addresses them under ([`database_arn`],
//! [`table_arn`]).
//!
//! # How a change becomes an event
//!
//! Nothing here decides WHAT changed: the operation that wrote the catalog does, and what it
//! really wrote is what the event reports — the tables a batch delete actually removed, the
//! partitions a batch create actually stored, and nothing an item of the same call failed at.
//! A refused call changes nothing and so publishes nothing. One call publishes at most one
//! event, naming every member it changed, so a batch is one event rather than one per item.
//!
//! Publication is made with NO store guard held: EventBridge is reached the way every
//! emulated service reaches another, through the framework's in-process callback
//! ([`service_common::eventbridge_client`]), so this crate names no other service's crate, no
//! socket is opened and nothing outside this process is reachable from it. It is best effort
//! — an emulator with no EventBridge mounted has nowhere to publish — so a failure is logged
//! and the operation's own answer stands.

use ::std::time::{SystemTime, UNIX_EPOCH};

use super::*;

/// The `detail-type` of the event published when a DATABASE changes, or when the set of
/// tables it holds does.
pub const DATABASE_STATE_CHANGE_DETAIL_TYPE: &str = "Glue Data Catalog Database State Change";

/// The `detail-type` of the event published when something WITHIN one table changes — its own
/// definition, or its partitions.
pub const TABLE_STATE_CHANGE_DETAIL_TYPE: &str = "Glue Data Catalog Table State Change";

/// How many changed members (tables, partitions) one event names.
///
/// THIS CEILING IS THE EMULATOR'S, NOT AWS'S: each published event fans out to the targets of
/// every rule that matches it and one entry is bounded in size by the service it is published
/// to, so the list one event carries is bounded here. It is the largest batch the model admits
/// for a call of this class (`BatchCreatePartition$PartitionInputList` and
/// `BatchUpdatePartition$Entries` are both `@length(max: 100)`), so no call this service serves
/// loses a member to it.
pub const MAX_CHANGED_MEMBERS: usize = 100;

/// One catalog change, rendered as the event it publishes.
///
/// Built by the operation that made the change, from what it really wrote, and published once
/// that operation has released the store's guard.
#[derive(Debug, Clone)]
pub struct CatalogStateChange {
    /// [`DATABASE_STATE_CHANGE_DETAIL_TYPE`] or [`TABLE_STATE_CHANGE_DETAIL_TYPE`].
    detail_type: &'static str,
    /// The catalog entities the change was made on, by their ARNs.
    resources: Vec<String>,
    /// The rendered `detail`.
    detail: ::serde_json::Value,
    /// WHEN the change was made — the instant the operation recorded, not the instant the
    /// event happened to be published.
    at: SystemTime,
}

impl CatalogStateChange {
    /// The event a change to the DATABASE `database`, or to `changed_tables` inside it,
    /// publishes.
    ///
    /// `type_of_change` is the name of the operation that made the change. An empty
    /// `changed_tables` is a change to the database itself, which changed no table: the event
    /// then states an EMPTY `changedTables` — the positive statement that no table of the
    /// database changed — and names the database as the resource the change was made on.
    #[must_use]
    pub fn database(
        region: &str,
        catalog_id: &str,
        database: &str,
        type_of_change: &str,
        changed_tables: &[String],
        at: SystemTime,
    ) -> Self {
        let named = &changed_tables[..changed_tables.len().min(MAX_CHANGED_MEMBERS)];
        warn_if_clipped(changed_tables.len(), named.len(), "tables");
        let mut detail = ::serde_json::Map::new();
        detail.insert(
            "catalogId".to_string(),
            ::serde_json::Value::String(catalog_id.to_string()),
        );
        detail.insert(
            "databaseName".to_string(),
            ::serde_json::Value::String(database.to_string()),
        );
        detail.insert(
            "typeOfChange".to_string(),
            ::serde_json::Value::String(type_of_change.to_string()),
        );
        detail.insert(
            "changedTables".to_string(),
            ::serde_json::Value::Array(
                named
                    .iter()
                    .map(|table| ::serde_json::Value::String(table.clone()))
                    .collect(),
            ),
        );
        let resources = if named.is_empty() {
            vec![database_arn(region, catalog_id, database)]
        } else {
            named
                .iter()
                .map(|table| table_arn(region, catalog_id, database, table))
                .collect()
        };
        Self {
            detail_type: DATABASE_STATE_CHANGE_DETAIL_TYPE,
            resources,
            detail: ::serde_json::Value::Object(detail),
            at,
        }
    }

    /// The event a change WITHIN the table `table` publishes: its own definition, or the
    /// partitions `changed_partitions`.
    ///
    /// `type_of_change` is the name of the operation that made the change, and each changed
    /// partition is named by the values that address it ([`partition_values_text`]). An empty
    /// `changed_partitions` is a change to the table's own definition, which changed no
    /// partition.
    #[must_use]
    pub fn table(
        region: &str,
        catalog_id: &str,
        database: &str,
        table: &str,
        type_of_change: &str,
        changed_partitions: &[Vec<String>],
        at: SystemTime,
    ) -> Self {
        let named = &changed_partitions[..changed_partitions.len().min(MAX_CHANGED_MEMBERS)];
        warn_if_clipped(changed_partitions.len(), named.len(), "partitions");
        let mut detail = ::serde_json::Map::new();
        detail.insert(
            "catalogId".to_string(),
            ::serde_json::Value::String(catalog_id.to_string()),
        );
        detail.insert(
            "databaseName".to_string(),
            ::serde_json::Value::String(database.to_string()),
        );
        detail.insert(
            "tableName".to_string(),
            ::serde_json::Value::String(table.to_string()),
        );
        detail.insert(
            "typeOfChange".to_string(),
            ::serde_json::Value::String(type_of_change.to_string()),
        );
        detail.insert(
            "changedPartitions".to_string(),
            ::serde_json::Value::Array(
                named
                    .iter()
                    .map(|values| ::serde_json::Value::String(partition_values_text(values)))
                    .collect(),
            ),
        );
        Self {
            detail_type: TABLE_STATE_CHANGE_DETAIL_TYPE,
            resources: vec![table_arn(region, catalog_id, database, table)],
            detail: ::serde_json::Value::Object(detail),
            at,
        }
    }

    /// The `detail-type` this change is published under.
    #[must_use]
    pub fn detail_type(&self) -> &'static str {
        self.detail_type
    }

    /// The event `detail` this change is reported in.
    ///
    /// Public because it IS the contract: the members a rule's `EventPattern` filters on, which
    /// is what a suite of this crate holds the published event to.
    #[must_use]
    pub fn detail(&self) -> &::serde_json::Value {
        &self.detail
    }

    /// The catalog entities the change was made on, by their ARNs — the event's `resources`.
    #[must_use]
    pub fn resources(&self) -> &[String] {
        &self.resources
    }
}

/// How one changed partition is named in an event: the values that address it, in the order
/// the table's partition keys declare them, as a bracketed comma-separated list.
///
/// A partition has no name of its own — it is addressed by its values (`PartitionInput$Values`,
/// "ordered in the same order as the partition keys") — so that list is what names it to a rule.
#[must_use]
pub fn partition_values_text(values: &[String]) -> String {
    format!("[{}]", values.join(", "))
}

/// Say so when a change named more members than one event carries, so a reader of the log can
/// tell a clipped list from a short one.
fn warn_if_clipped(changed: usize, named: usize, members: &str) {
    if named < changed {
        ::tracing::warn!(
            changed,
            named,
            members,
            "a Data Catalog change named more members than one EventBridge event carries; the \
             rest are not named in it"
        );
    }
}

/// Publish `change` onto the default EventBridge bus of `region`.
///
/// Called with NO store guard held, after the operation has recorded what it changed: a
/// publication reaches EventBridge's own handler, which matches the event against the account's
/// rules and delivers it to their targets — and a target may call back into this service, so
/// holding the catalog's guard across it would deadlock the very call the event set off.
pub async fn publish(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    change: &CatalogStateChange,
) {
    let client = ::service_common::eventbridge_client::eventbridge_client(callback, region);
    let entry = ::aws_sdk_eventbridge::types::PutEventsRequestEntry::builder()
        .event_bus_name(DEFAULT_EVENT_BUS)
        .source(EVENT_SOURCE)
        .detail_type(change.detail_type)
        // The event's `time` is WHEN the change was made, not when it was published:
        // `PutEventsRequestEntry$Time` is "the time stamp of the event, per RFC3339. If no
        // time stamp is provided, the time stamp of the PutEvents call is used."
        .time(::aws_sdk_eventbridge::primitives::DateTime::from_millis(
            epoch_millis(change.at),
        ))
        .set_resources(Some(change.resources.clone()))
        .detail(change.detail.to_string())
        .build();
    if let Err(error) = client.put_events().entries(entry).send().await {
        ::tracing::warn!(
            error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            detail_type = change.detail_type,
            "a Glue Data Catalog change could not be published to EventBridge"
        );
    }
}

/// `at` as the epoch milliseconds the event's `time` carries.
fn epoch_millis(at: SystemTime) -> i64 {
    i64::try_from(
        at.duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis(),
    )
    .unwrap_or_default()
}
