// SPDX-License-Identifier: CC0-1.0

//! The endpoint types this service runs: which database engine DMS can read from, which it
//! can write to, whether it can capture ongoing changes there, and the replication engine
//! version each engine's support was released in.
//!
//! This is a fact about the SERVICE, not about an account: it is the same catalog for every
//! account and every Region, which is why nothing here is stored per request. It is the one
//! catalog `DescribeEndpointTypes` reports, and the engine names in it are the ones
//! `CreateEndpoint$EngineName` publishes, so every engine a caller can create an endpoint
//! for is one the report lists ([`endpoint_type_catalog`]), with the expanded name
//! [`super::engine_display_name`] already gives every other DMS report that carries an
//! engine.
//!
//! An engine is listed once per DIRECTION DMS runs it in — `SupportedEndpointType` carries
//! one `EndpointType` — so an engine DMS both migrates from and migrates to is two entries,
//! and an engine it only writes to is one.

use crate::ops::types::{Filter, SupportedEndpointType};

use super::engine_display_name;

/// The endpoint type of an engine DMS migrates data OUT of, as
/// `ReplicationEndpointTypeValue` models it.
pub const ENDPOINT_TYPE_SOURCE: &str = "source";

/// The endpoint type of an engine DMS migrates data INTO, as `ReplicationEndpointTypeValue`
/// models it.
pub const ENDPOINT_TYPE_TARGET: &str = "target";

/// The filter names `DescribeEndpointTypes$Filters` publishes: "Valid filter names:
/// engine-name | endpoint-type".
pub const ENDPOINT_TYPE_FILTERS: &[&str] = &["engine-name", "endpoint-type"];

/// One direction DMS runs an engine in: the endpoint type, and whether change data capture
/// is supported for it.
///
/// A direction DMS does not run an engine in is ABSENT rather than carried with a false
/// flag: `SupportsCDC` says whether ongoing replication works for a pair the service
/// supports, and the report lists no entry at all for a pair it does not.
pub type EngineDirection = (&'static str, bool);

/// One engine of the endpoint catalog.
#[derive(Debug, Clone)]
pub struct EndpointEngine {
    /// The engine name, as `CreateEndpoint$EngineName` publishes it.
    pub engine_name: &'static str,
    /// Every direction DMS runs this engine in, source before target.
    pub directions: &'static [EngineDirection],
    /// The DMS replication engine version this engine's support was released in, or `None`
    /// for an engine DMS has carried since before the version the member starts reporting
    /// from: "the earliest DMS engine version that supports this endpoint engine. Note that
    /// endpoint engines released with DMS versions earlier than 3.1.1 do not return a value
    /// for this parameter" (`SupportedEndpointType$ReplicationInstanceEngineMinimumVersion`).
    pub minimum_engine_version: Option<&'static str>,
}

/// Change data capture works for this direction of the engine: DMS can keep migrating the
/// changes made after the full load.
const WITH_CDC: bool = true;

/// Change data capture does NOT work for this direction of the engine: DMS migrates the data
/// that is there when the task runs and nothing after it.
const FULL_LOAD_ONLY: bool = false;

/// An engine DMS both reads changes from and applies changes to.
const SOURCE_AND_TARGET_CDC: &[EngineDirection] = &[
    (ENDPOINT_TYPE_SOURCE, WITH_CDC),
    (ENDPOINT_TYPE_TARGET, WITH_CDC),
];

/// An engine DMS reads changes from.
const SOURCE_CDC: &[EngineDirection] = &[(ENDPOINT_TYPE_SOURCE, WITH_CDC)];

/// An engine DMS reads, but cannot capture changes from.
const SOURCE_FULL_LOAD: &[EngineDirection] = &[(ENDPOINT_TYPE_SOURCE, FULL_LOAD_ONLY)];

/// An engine DMS applies changes to.
const TARGET_CDC: &[EngineDirection] = &[(ENDPOINT_TYPE_TARGET, WITH_CDC)];

/// Every engine DMS runs an endpoint for, in engine-name order.
///
/// The engine names are the ones `CreateEndpoint$EngineName` and
/// `SupportedEndpointType$EngineName` publish — both spellings DMS publishes for one data
/// store (`docdb` and `documentdb`, `elasticsearch` and `opensearch`) get an entry, so a
/// report narrowed by `engine-name` matches whichever of the two an endpoint was created
/// with. The directions and the change-data-capture flag are the DMS user guide's source and
/// target engine tables: an engine listed there as a source DMS can keep replicating from
/// carries [`WITH_CDC`] for its source entry, and one the guide supports for a full load only
/// carries [`FULL_LOAD_ONLY`]. The versions are the DMS release each engine's support was
/// added in, left `None` for the engines DMS has run since before it reported the member at
/// all.
pub const ENDPOINT_ENGINES: &[EndpointEngine] = &[
    engine("aurora", SOURCE_AND_TARGET_CDC, None),
    engine("aurora-postgresql", SOURCE_AND_TARGET_CDC, None),
    engine("aurora-postgresql-serverless", TARGET_CDC, None),
    engine("aurora-serverless", TARGET_CDC, None),
    engine("azure-sql-managed-instance", SOURCE_CDC, Some("3.4.7")),
    // "AWS DMS supports a full load migration only" for Azure SQL Database as a source:
    // the guide publishes no ongoing replication for it.
    engine("azuredb", SOURCE_FULL_LOAD, None),
    engine("babelfish", TARGET_CDC, Some("3.4.6")),
    engine("db2", SOURCE_CDC, None),
    engine("db2-zos", SOURCE_CDC, Some("3.4.7")),
    // The DMS transfer endpoint moves files DMS has been pointed at; there is no change
    // stream behind it to keep replicating.
    engine("dms-transfer", SOURCE_FULL_LOAD, None),
    engine("docdb", SOURCE_AND_TARGET_CDC, Some("3.1.3")),
    engine("documentdb", SOURCE_AND_TARGET_CDC, Some("3.1.3")),
    engine("dynamodb", TARGET_CDC, None),
    engine("elasticsearch", TARGET_CDC, Some("3.1.3")),
    engine("gcp-mysql", SOURCE_CDC, Some("3.4.6")),
    engine("kafka", TARGET_CDC, Some("3.3.0")),
    engine("kinesis", TARGET_CDC, Some("3.1.3")),
    engine("mariadb", SOURCE_AND_TARGET_CDC, None),
    engine("mongodb", SOURCE_CDC, None),
    engine("mysql", SOURCE_AND_TARGET_CDC, None),
    engine("neptune", TARGET_CDC, Some("3.3.2")),
    engine("opensearch", TARGET_CDC, Some("3.1.3")),
    engine("oracle", SOURCE_AND_TARGET_CDC, None),
    engine("postgres", SOURCE_AND_TARGET_CDC, None),
    engine("redis", TARGET_CDC, Some("3.4.6")),
    engine("redshift", TARGET_CDC, None),
    engine("redshift-serverless", TARGET_CDC, Some("3.4.7")),
    engine("s3", SOURCE_AND_TARGET_CDC, None),
    engine("sqlserver", SOURCE_AND_TARGET_CDC, None),
    engine("sybase", SOURCE_AND_TARGET_CDC, None),
    engine("timestream", TARGET_CDC, Some("3.5.2")),
];

/// One row of [`ENDPOINT_ENGINES`], written as a function so the table reads as a table.
const fn engine(
    engine_name: &'static str,
    directions: &'static [EngineDirection],
    minimum_engine_version: Option<&'static str>,
) -> EndpointEngine {
    EndpointEngine {
        engine_name,
        directions,
        minimum_engine_version,
    }
}

/// One entry of the catalog: a (engine, endpoint type) pair DMS runs, which is one
/// `SupportedEndpointType` of the report.
#[derive(Debug, Clone)]
pub struct SupportedEndpointTypeRecord {
    /// What a `Marker` resumes this entry at: the pair itself, which is unique in the
    /// catalog and the same on every call, so a marker one page minted resumes the next page
    /// at the entry it was minted for.
    pub key: String,
    /// The engine name this entry is for.
    pub engine_name: &'static str,
    /// `source` or `target`, as `ReplicationEndpointTypeValue` models them.
    pub endpoint_type: &'static str,
    /// Whether change data capture works for this engine in this direction.
    pub supports_cdc: bool,
    /// The earliest DMS engine version supporting this endpoint engine, when the engine was
    /// released late enough for DMS to report one.
    pub minimum_engine_version: Option<&'static str>,
}

impl SupportedEndpointTypeRecord {
    /// This entry as the modelled `SupportedEndpointType` shape — the ONE projection the
    /// catalog is reported through, so every reader of it sees the same member set.
    pub fn to_shape(&self) -> SupportedEndpointType {
        SupportedEndpointType {
            engine_name: Some(self.engine_name.to_string()),
            supports_cdc: self.supports_cdc,
            // The report carries the endpoint type as `ReplicationEndpointTypeValue` models
            // it, lowercase; the uppercase form is what a stored ENDPOINT is reported with.
            endpoint_type: Some(self.endpoint_type.to_string()),
            replication_instance_engine_minimum_version: self
                .minimum_engine_version
                .map(str::to_string),
            engine_display_name: Some(engine_display_name(self.engine_name)),
        }
    }
}

/// Every endpoint type DMS supports, one per (engine, endpoint type) pair, in the catalog's
/// own order: engine name, then source before target.
///
/// The order is fixed, which is what lets the report be paged: a `Marker` minted for one page
/// resumes the next at the same entry however many times the catalog is read.
pub fn endpoint_type_catalog() -> Vec<SupportedEndpointTypeRecord> {
    ENDPOINT_ENGINES
        .iter()
        .flat_map(|engine| {
            engine
                .directions
                .iter()
                .map(move |(endpoint_type, supports_cdc)| SupportedEndpointTypeRecord {
                    key: format!("{}/{endpoint_type}", engine.engine_name),
                    engine_name: engine.engine_name,
                    endpoint_type,
                    supports_cdc: *supports_cdc,
                    minimum_engine_version: engine.minimum_engine_version,
                })
        })
        .collect()
}

/// Whether `record` satisfies every filter the request carries: each filter narrows the
/// report to the entries whose matching attribute is one of that filter's values.
///
/// A filter value that matches no entry narrows the report to nothing, which is an empty
/// answer — this report models no error, so there is no "not found" for a catalog the caller
/// asked a question about.
pub fn matches_endpoint_type_filters(
    record: &SupportedEndpointTypeRecord,
    filters: &[Filter],
) -> bool {
    filters.iter().all(|filter| match filter.name.as_str() {
        "engine-name" => filter
            .values
            .iter()
            .any(|value| value.as_str() == record.engine_name),
        "endpoint-type" => filter
            .values
            .iter()
            .any(|value| value.as_str() == record.endpoint_type),
        // `super::check_filter_names` has already refused every other name.
        _ => true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_engine_the_service_publishes_is_in_the_catalog() {
        let catalog = endpoint_type_catalog();
        for (engine_name, display_name) in super::super::ENGINE_DISPLAY_NAMES {
            let entries: Vec<&SupportedEndpointTypeRecord> = catalog
                .iter()
                .filter(|record| record.engine_name == *engine_name)
                .collect();
            assert!(
                !entries.is_empty(),
                "case {engine_name:?}: expected the engine an endpoint can be created for to \
                 be listed, got {catalog:?}"
            );
            for entry in entries {
                let shape = entry.to_shape();
                assert_eq!(
                    shape.engine_display_name.as_deref(),
                    Some(*display_name),
                    "case {engine_name:?}: expected the entry to carry the engine's expanded \
                     name, got {shape:?}"
                );
            }
        }
    }

    #[test]
    fn each_entry_names_one_direction_and_each_pair_is_listed_once() {
        let catalog = endpoint_type_catalog();
        let mut keys: Vec<&str> = Vec::new();
        for record in &catalog {
            assert!(
                [ENDPOINT_TYPE_SOURCE, ENDPOINT_TYPE_TARGET].contains(&record.endpoint_type),
                "case {:?}: expected a modelled endpoint type, got {:?}",
                record.key,
                record.endpoint_type
            );
            assert!(
                !keys.contains(&record.key.as_str()),
                "case {:?}: expected each engine and endpoint type pair once, got {catalog:?}",
                record.key
            );
            keys.push(record.key.as_str());
        }
    }
}
