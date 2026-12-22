// SPDX-License-Identifier: CC0-1.0

//! Whether an Auto Scaling group of this service is a MANAGED RESOURCE of Amazon Application
//! Recovery Controller, as the service that REPORTS managed resources has to see it.
//!
//! # The rule this module implements
//!
//! Turning zonal shift on for an Auto Scaling group is a call to THIS service —
//! `AvailabilityZoneImpairmentPolicy$ZonalShiftEnabled`, "If `true`, enable zonal shift for
//! your Auto Scaling group"
//! (`smithy_query(query="doc",shape="AvailabilityZoneImpairmentPolicy",member="ZonalShiftEnabled")`)
//! — and what it makes true is a fact about ARC: the group becomes one of the resources ARC
//! manages, so ARC reports it, reports the Availability Zones it is deployed in as the key set
//! of its applied weights, and lets a caller start a zonal shift for it. ARC models no
//! operation that registers a resource and cannot see this store, so the fact has to be
//! written where it can read it — the ONE shared registry
//! ([`::service_common::arc_managed_resources::ManagedResourceRegistry`]), which the engine
//! keys by TYPE, so a copy of its own in this service's state would be invisible to the
//! reader.
//!
//! The registration is DERIVED from the store rather than accumulated
//! ([`AutoScalingState::zonal_shift_registration`]): the policy turned off, the zone set
//! changed by an update, and the group deleted each record what the store holds NOW, so no
//! stale registration can survive a call.
//!
//! A ZONE HAS TWO IDENTIFIERS. ARC names a zone the way its own API does — "The Availability
//! Zone (for example, `use1-az1`)" (`StartZonalShiftRequest$awayFrom`) — which is the
//! account-independent zone ID, while a group's record holds the zone NAME it launches into.
//! Amazon EC2 owns the pairing, so the id is read from EC2's own catalog
//! ([`super::availability_zone_ids`]) and the zone NAME is what is recorded for a zone that
//! catalog holds no id for.
//!
//! ONLY THIS SERVICE'S OWN ARNS. The registry is shared with every other service in the
//! process, so what is published is only ever a group THIS store holds: a registration is read
//! off the record, and a name the store holds no group for is
//! [`ZonalShiftRegistration::Untracked`] — recorded as nothing at all — so no identifier a
//! request carried can reach the registry and name an entry that is not this service's.
//!
//! LOCK ORDER: the registry is taken on its own, after this service's store has been read and
//! released, so nothing holds the registry while taking another store.

use super::{AutoScalingState, StoredGroup};
use crate::ops::types::AvailabilityZoneImpairmentPolicy;

/// The `AvailabilityZoneImpairmentPolicy` a group HOLDS, for the one a request stated.
///
/// Amazon EC2 Auto Scaling holds such a policy for a group only while zonal shift is ENABLED
/// for it: the policy says how the group behaves "for the impaired Availability Zone in an
/// active zonal shift"
/// (`smithy_query(query="doc",shape="AvailabilityZoneImpairmentPolicy",member="ImpairedZoneHealthCheckBehavior")`),
/// which a group with zonal shift off never has. So a request that states a policy enabling
/// nothing — one stating `ZonalShiftEnabled` false, or leaving the member out — leaves the
/// group holding no policy at all, and every read of it reports none, exactly as for a group
/// that never stated one.
///
/// THE ONE reading of that rule, taken by the create and the update, which write the same
/// group.
#[must_use]
pub fn held_impairment_policy(
    requested: Option<AvailabilityZoneImpairmentPolicy>,
) -> Option<AvailabilityZoneImpairmentPolicy> {
    requested.filter(|policy| policy.zonal_shift_enabled == Some(true))
}

/// The SHARED managed-resource registry in the shared engine: call it with a handler's
/// `&*self.engine`.
///
/// Answer `None` by leaving the registry unwritten: the record is an aid to the service that
/// reports the managed resource, never part of this operation's own answer, so an engine
/// carrying no registry still serves the call.
pub fn managed_resource_registry<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<::service_common::arc_managed_resources::ManagedResourceRegistry>>
{
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(
            ::engine::InMemoryEngine::state::<
                ::service_common::arc_managed_resources::ManagedResourceRegistry,
            >,
        )
}

/// What an Auto Scaling group is to ARC right now, read off this service's store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ZonalShiftRegistration {
    /// A group with zonal shift enabled: a managed resource of ARC, deployed in these zones.
    Managed {
        arn: String,
        name: String,
        availability_zones: Vec<String>,
    },
    /// A group THIS STORE HOLDS that is no managed resource: its policy states nothing, states
    /// `false`, or the group is being taken down.
    Withdrawn { arn: String },
    /// This store holds no group under the name at all, so the name is a value out of the
    /// request and nothing about it is this service's to publish.
    Untracked,
}

impl ZonalShiftRegistration {
    /// What this registration becomes once the group it describes is REMOVED: a group that is
    /// gone is a managed resource of nothing.
    ///
    /// A name this store never held stays [`Untracked`], which is what keeps a delete that
    /// names no group of the account from touching an entry of the shared registry it has
    /// nothing to do with.
    ///
    /// [`Untracked`]: ZonalShiftRegistration::Untracked
    #[must_use]
    pub fn withdrawn(self) -> Self {
        match self {
            Self::Managed { arn, .. } | Self::Withdrawn { arn } => Self::Withdrawn { arn },
            Self::Untracked => Self::Untracked,
        }
    }
}

impl StoredGroup {
    /// Whether zonal shift is enabled for this group: what its
    /// `AvailabilityZoneImpairmentPolicy` states, which is enabled only where that policy
    /// states `ZonalShiftEnabled` true — a group that states no policy at all, or a policy
    /// that leaves the member out, has it off.
    #[must_use]
    pub fn zonal_shift_enabled(&self) -> bool {
        self.availability_zone_impairment_policy
            .as_ref()
            .and_then(|policy| policy.zonal_shift_enabled)
            .unwrap_or(false)
    }

    /// How ARC names each Availability Zone this group is deployed in: the zone ID Amazon
    /// EC2's own catalog pairs with the zone name this store holds, and that name itself for a
    /// zone the catalog holds no id for — EC2 owns the pairing, so nothing is derived here.
    #[must_use]
    fn arc_availability_zones(&self) -> Vec<String> {
        self.availability_zones
            .iter()
            .map(|zone_name| {
                super::availability_zone_ids::zone_id_of(zone_name)
                    .unwrap_or_else(|| zone_name.clone())
            })
            .collect()
    }
}

impl AutoScalingState {
    /// Whether the group `group_name` is a managed resource of ARC, and the zones it is
    /// deployed in, as this store holds it NOW.
    ///
    /// Derived, never accumulated, so the policy turned off and the zone set changed are the
    /// same answer. A group whose delete is in progress ([`StoredGroup::is_deleting`]) is on
    /// its way out of the account and is no managed resource while it goes. A name this store
    /// holds NO group for is [`ZonalShiftRegistration::Untracked`] rather than a withdrawal of
    /// it: the only ARNs this service publishes to the shared registry are the ones it minted
    /// itself and still holds, never a string a request carried.
    #[must_use]
    pub fn zonal_shift_registration(&self, group_name: &str) -> ZonalShiftRegistration {
        let Some(group) = self.groups.get(group_name) else {
            return ZonalShiftRegistration::Untracked;
        };
        if !group.zonal_shift_enabled() || group.is_deleting() {
            return ZonalShiftRegistration::Withdrawn {
                arn: group.arn.clone(),
            };
        }
        ZonalShiftRegistration::Managed {
            arn: group.arn.clone(),
            name: group.name.clone(),
            availability_zones: group.arc_availability_zones(),
        }
    }
}

/// Record in the shared registry exactly what the group `registration` describes is to ARC.
///
/// Called by every operation that can change it — the create and the update that write the
/// policy and the zones the group spans, and the delete that removes the group — with the
/// registration already read off this service's store and that store's lock RELEASED. The
/// entry is REPLACED, so a zone the store no longer puts the group in cannot survive the call,
/// and a group that is not a managed resource has no entry at all.
///
/// A registration of [`ZonalShiftRegistration::Untracked`] writes NOTHING: the registry is
/// shared with every other service of the process, and the only identifiers this service may
/// name in it are the group ARNs it minted and holds itself — never one a request supplied,
/// which could otherwise name another resource's entry.
pub fn record_zonal_shift_registration<Eng: Send + Sync + 'static>(
    engine: &Eng,
    registration: &ZonalShiftRegistration,
) {
    let Some(registry) = managed_resource_registry(engine) else {
        return;
    };
    match registration {
        ZonalShiftRegistration::Untracked => {}
        ZonalShiftRegistration::Withdrawn { arn } => registry.lock().deregister(arn),
        ZonalShiftRegistration::Managed {
            arn,
            name,
            availability_zones,
        } => registry.lock().register(arn, name, availability_zones),
    }
}
