// SPDX-License-Identifier: CC0-1.0

//! The replication instances a caller can ORDER in a Region, which is what
//! `DescribeOrderableReplicationInstances` reports: one entry per replication engine
//! version and replication instance class this service offers, carrying the storage that
//! class is offered with.
//!
//! An entry describes something that can be ORDERED, so the catalog is built from the two
//! lists this service already resolves a `CreateReplicationInstance` against — the engine
//! versions it offers ([`ENGINE_VERSIONS`], whose newest is the version a create that names
//! none runs) and the instance classes it offers
//! ([`super::replication_instance_classes`], which is the same catalog
//! [`super::is_known_replication_instance_class`] refuses a create against) — rather than
//! from a second list beside them: a pair the report publishes is therefore a pair a create
//! accepts, and a class the report omits is one a create refuses.
//!
//! The AVAILABILITY ZONES an entry offers are not part of this catalog: the zones of a
//! Region are a fact of the account's network, read from the service that owns them
//! ([`super::region_availability_zones`]) and passed to [`OrderableInstanceRecord::to_shape`]
//! by the handler.

use crate::ops::types::OrderableReplicationInstance;

/// The replication engine versions this service offers, oldest first.
///
/// `ReplicationInstanceClass` has a published catalog but `EngineVersion` is a plain
/// string in the model with no catalog at all, so these are the versions THIS emulator
/// offers, taken from the versions AWS DMS publishes release notes for. The NEWEST is
/// last, which is what a create that names no version runs
/// ([`super::DEFAULT_ENGINE_VERSION`]: "if an engine version number is not specified when a
/// replication instance is created, the default is the latest engine version available").
pub const ENGINE_VERSIONS: &[&str] = &["3.4.7", "3.5.1", "3.5.2", "3.5.3", "3.5.4"];

/// The storage a replication instance's data is held on, which is what
/// `OrderableReplicationInstance$StorageType` reports: General Purpose SSD, as the DMS
/// user guide's replication-instance storage section publishes it.
pub const ORDERABLE_STORAGE_TYPE: &str = "gp2";

/// The least storage a replication instance can be ordered with, in gigabytes
/// (`MinAllocatedStorage`), from the storage range the DMS user guide publishes for a
/// replication instance.
pub const MIN_ORDERABLE_STORAGE: i32 = 5;

/// The most storage a replication instance can be ordered with, in gigabytes
/// (`MaxAllocatedStorage`) — the top of that same published range, 6 TiB.
pub const MAX_ORDERABLE_STORAGE: i32 = 6144;

/// The storage included with a replication instance of a BURSTABLE class, in gigabytes
/// (`IncludedAllocatedStorage`), as the DMS pricing page publishes it for the T2 and T3
/// classes.
pub const INCLUDED_STORAGE_BURSTABLE: i32 = 50;

/// The storage included with a replication instance of a compute- or memory-optimized
/// class, in gigabytes — the larger allowance the same page publishes for every class
/// outside [`BURSTABLE_CLASS_FAMILIES`].
pub const INCLUDED_STORAGE_OPTIMIZED: i32 = 100;

/// The instance-class families that are BURSTABLE, which is what the included storage
/// above differs by. The names are the family field of a `dms.<family>.<size>` class, as
/// [`super::replication_instance_class_family`] reads it.
pub const BURSTABLE_CLASS_FAMILIES: &[&str] = &["t2", "t3"];

/// The release status of an engine version that is generally available. One of the two
/// values `ReleaseStatusValues` publishes (`beta | prod`); the other, `beta`, is what an
/// entry would carry for a version "in Beta or test mode"
/// (`OrderableReplicationInstance$ReleaseStatus`), and every version this service offers is
/// released.
pub const RELEASE_STATUS_PROD: &str = "prod";

/// One replication instance a caller can order: an engine version on an instance class,
/// with the storage that class is offered with.
#[derive(Debug, Clone)]
pub struct OrderableInstanceRecord {
    /// This entry's place in the catalog, which is what a `Marker` resumes a paged report
    /// at. It is the entry's own identity — its engine version, class and storage type —
    /// so a marker one page hands out resumes at the same entry on the next call.
    pub key: String,
    /// The replication engine version the entry offers.
    pub engine_version: String,
    /// The replication instance class the entry offers that version on.
    pub replication_instance_class: String,
    /// The storage type an instance ordered from this entry holds its data on.
    pub storage_type: String,
    /// The least storage an instance ordered from this entry can be given, in gigabytes.
    pub min_allocated_storage: i32,
    /// The most storage it can be given, in gigabytes.
    pub max_allocated_storage: i32,
    /// The storage an order that names none is given, in gigabytes.
    pub default_allocated_storage: i32,
    /// The storage included with an instance of this class, in gigabytes.
    pub included_allocated_storage: i32,
    /// The release status of this entry's engine version.
    pub release_status: String,
}

impl OrderableInstanceRecord {
    /// The entry as the report answers with it, offered in `availability_zones` — the
    /// zones of the Region the request was signed for, as the service that owns them
    /// reports them.
    pub fn to_shape(&self, availability_zones: &[String]) -> OrderableReplicationInstance {
        OrderableReplicationInstance {
            engine_version: Some(self.engine_version.clone()),
            replication_instance_class: Some(self.replication_instance_class.clone()),
            storage_type: Some(self.storage_type.clone()),
            min_allocated_storage: self.min_allocated_storage,
            max_allocated_storage: self.max_allocated_storage,
            default_allocated_storage: self.default_allocated_storage,
            included_allocated_storage: self.included_allocated_storage,
            availability_zones: Some(availability_zones.to_vec()),
            release_status: Some(self.release_status.clone()),
        }
    }
}

/// The storage included with an instance of `class`: the burstable allowance for a class
/// of a [`BURSTABLE_CLASS_FAMILIES`] family, the optimized one for every other class.
pub fn included_storage_for(class: &str) -> i32 {
    match super::replication_instance_class_family(class) {
        Some(family) if BURSTABLE_CLASS_FAMILIES.contains(&family) => INCLUDED_STORAGE_BURSTABLE,
        _ => INCLUDED_STORAGE_OPTIMIZED,
    }
}

/// The whole orderable catalog, in the one order every page of it is served in: engine
/// version as [`ENGINE_VERSIONS`] publishes them, and within a version, instance class as
/// the class catalog publishes them.
///
/// Reference data, computed from the two lists a create is resolved against, so two calls
/// answer the same thing and reporting it writes nothing.
pub fn orderable_replication_instances() -> Vec<OrderableInstanceRecord> {
    let mut catalog = Vec::new();
    for engine_version in ENGINE_VERSIONS {
        for class in super::replication_instance_classes() {
            catalog.push(OrderableInstanceRecord {
                key: format!("{engine_version}|{class}|{ORDERABLE_STORAGE_TYPE}"),
                engine_version: (*engine_version).to_string(),
                storage_type: ORDERABLE_STORAGE_TYPE.to_string(),
                min_allocated_storage: MIN_ORDERABLE_STORAGE,
                max_allocated_storage: MAX_ORDERABLE_STORAGE,
                // The one value a create that names no `AllocatedStorage` allocates, so
                // the catalog and the create cannot disagree about what ordering an
                // instance without asking for storage gives.
                default_allocated_storage: super::DEFAULT_ALLOCATED_STORAGE,
                included_allocated_storage: included_storage_for(&class),
                release_status: RELEASE_STATUS_PROD.to_string(),
                replication_instance_class: class,
            });
        }
    }
    catalog
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The newest version the catalog offers is the one a create that names none runs:
    /// the report cannot offer a version the service would not give a caller by default.
    #[test]
    fn the_newest_offered_engine_version_is_the_one_a_create_defaults_to() {
        let newest = ENGINE_VERSIONS
            .last()
            .expect("the service offers at least one engine version");
        assert_eq!(
            *newest,
            crate::state::DEFAULT_ENGINE_VERSION,
            "case \"newest offered version\": expected the catalog's last entry to be the \
             version a create defaults to, got {newest:?}"
        );
    }

    /// Every entry offers a class a create accepts, and storage bounds that hold together.
    #[test]
    fn every_entry_is_orderable_and_its_storage_bounds_hold() {
        let catalog = orderable_replication_instances();
        assert_eq!(
            catalog.len(),
            ENGINE_VERSIONS.len() * crate::state::replication_instance_classes().len(),
            "case \"catalog size\": expected one entry per version and class, got {}",
            catalog.len()
        );
        for entry in &catalog {
            assert!(
                crate::state::is_known_replication_instance_class(
                    &entry.replication_instance_class
                ),
                "case {:?}: expected an offered class to be one a create accepts",
                entry.key
            );
            assert!(
                entry.min_allocated_storage <= entry.default_allocated_storage
                    && entry.default_allocated_storage <= entry.max_allocated_storage,
                "case {:?}: expected min <= default <= max, got {} {} {}",
                entry.key,
                entry.min_allocated_storage,
                entry.default_allocated_storage,
                entry.max_allocated_storage
            );
            assert!(
                entry.included_allocated_storage <= entry.max_allocated_storage,
                "case {:?}: expected the included storage inside the offered range, got {}",
                entry.key,
                entry.included_allocated_storage
            );
        }
    }

    /// The included storage follows the class FAMILY, over a row per family the catalog
    /// publishes — a burstable one and an optimized one from each shape of family name.
    #[test]
    fn the_included_storage_follows_the_class_family() {
        for (class, expected) in [
            ("dms.t2.micro", INCLUDED_STORAGE_BURSTABLE),
            ("dms.t3.large", INCLUDED_STORAGE_BURSTABLE),
            ("dms.c4.xlarge", INCLUDED_STORAGE_OPTIMIZED),
            ("dms.c6i.32xlarge", INCLUDED_STORAGE_OPTIMIZED),
            ("dms.r5.8xlarge", INCLUDED_STORAGE_OPTIMIZED),
        ] {
            let included = included_storage_for(class);
            assert_eq!(
                included, expected,
                "case {class:?}: expected {expected} GB included, got {included}"
            );
        }
    }

    /// A key names one entry: no two entries of the catalog share one, so a `Marker`
    /// resumes at exactly one place.
    #[test]
    fn every_catalog_key_names_one_entry() {
        let catalog = orderable_replication_instances();
        let distinct: ::std::collections::BTreeSet<&str> =
            catalog.iter().map(|entry| entry.key.as_str()).collect();
        assert_eq!(
            distinct.len(),
            catalog.len(),
            "case \"distinct keys\": expected one key per entry, got {} for {} entries",
            distinct.len(),
            catalog.len()
        );
    }
}
