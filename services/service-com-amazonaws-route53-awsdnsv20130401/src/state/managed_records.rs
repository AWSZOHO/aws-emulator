// SPDX-License-Identifier: CC0-1.0

//! The record sets a MANAGING service keeps in the hosted zone it created.
//!
//! A zone another emulated service created for a resource of its own is that service's to
//! manage ([`super::managed_zone`]): Route 53 refuses a caller's direct change to it, so the
//! managing service keeps its records in step HERE, against the one store this service's
//! operations read and its name servers answer from ([`super::authoritative_dns`]) — the way
//! that service recorded itself on the zone in the first place. There is therefore one copy
//! of each record: `ListResourceRecordSets` reports it and a query carried to the zone's own
//! name servers is answered out of it, because both read what this wrote.
//!
//! What a record carries is the MANAGING service's: it names a resource of that service and
//! the value that service answers for it, so nothing here invents a name, a type or a value.
//! What this module decides is only what belongs to the DNS: that a record set lies inside
//! the zone it is written to, that a zone cannot be grown past the record sets one zone may
//! hold ([`MAX_RECORD_SETS_PER_ZONE`]), and that only the service that MANAGES a zone writes
//! to it this way.
//!
//! The reconciliation is stated as the record sets the zone SHOULD hold rather than as the
//! changes to make, because what a managing service publishes is recomputed from its own
//! state: the record sets of its resource that the zone holds and this reconciliation does
//! not ask for are the ones that resource no longer has. Which of the zone's record sets
//! belong to the resource is the managing service's own rule, so it is passed in as
//! `owns`.
//!
//! LOCK ORDER: only this store's lock is taken, and only for the one write, so the managing
//! service holds no lock of its own while it runs.

use std::collections::BTreeMap;

use crate::ops::types::{ResourceRecord, ResourceRecordSet};
use crate::state::{
    canonical_dns_name, name_is_in_zone, normalize_zone_id, RecordKey, MAX_RECORD_SETS_PER_ZONE,
};

/// One record set a managing service asks its zone to hold, with the members such a record
/// set carries: it answers a query with its own record data, so it names no alias target and
/// no traffic policy instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagedRecord {
    /// The record set's `Name`.
    pub name: String,
    /// The record set's `RRType`.
    pub rr_type: String,
    /// The `TTL` the record data is cached for.
    pub ttl: i64,
    /// The `SetIdentifier` that tells one member of a routing group from its siblings, or
    /// `None` for the single record set at its name and type.
    pub set_identifier: Option<String>,
    /// The one `Value` this record set answers with.
    pub value: String,
    /// `MultiValueAnswer`, for a member of a multivalue-answer group.
    pub multi_value_answer: bool,
    /// `Weight`, for a member of a weighted group.
    pub weight: Option<i64>,
    /// The `HealthCheckId` the answer is conditional on, for a record set the managing
    /// service created a health check for.
    pub health_check_id: Option<String>,
}

/// Make the hosted zone `zone_id` hold exactly the record sets `desired` asks for among the
/// ones `owns` claims for the managing service: write the ones it is missing or holds
/// differently, and remove the ones it should no longer hold.
///
/// For the MANAGING service alone — the one [`super::managed_zone::link_zone_to_service`]
/// recorded on the zone: `false` when nothing was reconciled, which is an engine carrying no
/// store of this service, a zone this store does not hold, and a zone another service (or no
/// service at all) manages. A zone a client created for itself is changed only through
/// `ChangeResourceRecordSets`.
pub fn reconcile_managed_records<Eng: Send + Sync + 'static>(
    engine: &Eng,
    zone_id: &str,
    service_principal: &str,
    owns: &dyn Fn(&str) -> bool,
    desired: &[ManagedRecord],
) -> bool {
    let Some(state) = crate::state::service_state(engine) else {
        return false;
    };
    let mut store = state.lock();
    let Some(zone) = store.zones.get_mut(normalize_zone_id(zone_id)) else {
        return false;
    };
    let managed_by_caller = zone
        .linked_service
        .as_ref()
        .and_then(|linked| linked.service_principal.as_deref())
        .is_some_and(|principal| principal == service_principal);
    if !managed_by_caller {
        return false;
    }

    // What the zone should hold, keyed as this store keys a record set, so two entries
    // naming one record set collapse onto the one they name.
    let wanted: BTreeMap<RecordKey, ResourceRecordSet> = desired
        .iter()
        // A record set answers for a name the zone is authoritative for; one outside it
        // would be a record no query of this zone could reach.
        .filter(|record| name_is_in_zone(&record.name, &zone.name))
        .map(|record| {
            let built = record_set(record);
            (RecordKey::of_record(&built), built)
        })
        .collect();

    // The record sets of the managing service's resource the zone should no longer hold.
    let stale: Vec<RecordKey> = zone
        .records
        .iter()
        .filter(|(key, record)| !wanted.contains_key(*key) && owns(&record.name))
        .map(|(key, _)| key.clone())
        .collect();
    for key in stale {
        zone.records.remove(&key);
    }
    for (key, record) in wanted {
        // The per-zone bound every other writer of a record set holds to: a zone the
        // account has filled takes no further record set, whoever publishes it. Replacing
        // one the zone already holds adds none.
        if !zone.records.contains_key(&key) && zone.records.len() >= MAX_RECORD_SETS_PER_ZONE {
            continue;
        }
        zone.records.insert(key, record);
    }
    true
}

/// The stored record set one [`ManagedRecord`] is, in the canonical form this store holds
/// every record set in — so the name a managing service publishes is the name its own
/// operations and this service's name servers read back, however that service spelled it.
fn record_set(record: &ManagedRecord) -> ResourceRecordSet {
    ResourceRecordSet {
        name: canonical_dns_name(&record.name),
        r#type: record.rr_type.clone(),
        set_identifier: record.set_identifier.clone(),
        weight: record.weight,
        multi_value_answer: record.multi_value_answer.then_some(true),
        ttl: Some(record.ttl),
        resource_records: Some(vec![ResourceRecord {
            value: record.value.clone(),
        }]),
        health_check_id: record.health_check_id.clone(),
        ..ResourceRecordSet::default()
    }
}
