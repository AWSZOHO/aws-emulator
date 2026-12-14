// SPDX-License-Identifier: CC0-1.0

//! A Resolver endpoint and the IP addresses it answers DNS queries on, as
//! stored, and the ONE projection of each onto the modelled shapes every
//! endpoint operation answers with.
//!
//! The lifecycle each record reports lives here too, so no handler grows its own
//! copy: which members the endpoint's direction resolves, the sentence its
//! status states, and which of its addresses still count towards
//! `IpAddressCount` while a detach the clock owes is in flight.

use super::*;

/// One IP address of a Resolver endpoint, as stored.
#[derive(Debug, Clone)]
pub struct IpAddressRecord {
    /// The emulator-minted `IpId` (`rni-<hex>`).
    pub ip_id: String,
    pub subnet_id: String,
    pub ip: Option<String>,
    pub ipv6: Option<String>,
    /// The elastic network interface of the account's Amazon EC2 inventory that
    /// holds [`Self::ip`] ([`place_endpoint_address`]), so the interface can be
    /// given back when the endpoint gives the address up
    /// ([`release_endpoint_addresses`]). `None` for an address no interface
    /// could be created for.
    pub network_interface_id: Option<String>,
    /// The transient `IpAddressStatus` this IP reports until [`Self::attached_at`]
    /// falls due.
    pub status: String,
    pub creation_time: String,
    pub modification_time: String,
    /// The instant at which the move to `ATTACHED` is owed.
    pub attached_at: Instant,
    /// The instant at which the DETACH that takes this address off the endpoint
    /// is owed, and `None` for an address nothing has asked to remove.
    ///
    /// Removing an address is asynchronous: the endpoint goes on counting it
    /// (`IpAddressCount` is "the number of IP addresses that the Resolver
    /// endpoint can use for DNS queries") until the network interface that held
    /// it is detached, which is the instant held here. Until then the address
    /// reports [`IP_STATUS_DELETING`]; from it on the endpoint no longer holds
    /// the address at all ([`Self::is_held_at`]).
    pub detaching_at: Option<Instant>,
}

impl IpAddressRecord {
    /// This IP's `IpAddressStatus` as of `now`: the transient status until the
    /// attach the clock owes falls due, `ATTACHED` after it, and the detaching
    /// status once something has asked for the address to be removed.
    pub fn status_at(&self, now: Instant) -> &str {
        if self.detaching_at.is_some() {
            IP_STATUS_DELETING
        } else if now < self.attached_at {
            &self.status
        } else {
            IP_STATUS_ATTACHED
        }
    }

    /// Whether the endpoint still holds this address as of `now`: every address
    /// but one whose detach the clock already owed ([`Self::detaching_at`]).
    ///
    /// It is what every projection of the endpoint and of its addresses counts
    /// and reports, so the count, the listing and the bounds on the address set
    /// all see one address set.
    pub fn is_held_at(&self, now: Instant) -> bool {
        self.detaching_at.is_none_or(|detached_at| now < detached_at)
    }

    /// Whether a detach of this address is in flight, whether or not the clock
    /// owes it yet: such an address is on its way off the endpoint, so it is not
    /// one of the addresses the endpoint keeps towards its documented minimum.
    pub fn is_detaching(&self) -> bool {
        self.detaching_at.is_some()
    }

    /// Whether this is the address an `IpAddressUpdate` NAMES, as
    /// `DisassociateResolverEndpointIpAddress` reads one: its `IpId` identifies
    /// an address on its own, and otherwise the address literal does, narrowed
    /// by `SubnetId` when the request carries one. A request that carries only a
    /// subnet names the address stored in that subnet.
    pub fn is_named_by(&self, requested: &IpAddressUpdate) -> bool {
        if let Some(ip_id) = &requested.ip_id {
            return &self.ip_id == ip_id;
        }
        let subnet_matches = requested
            .subnet_id
            .as_ref()
            .is_none_or(|subnet_id| &self.subnet_id == subnet_id);
        if let Some(ip) = &requested.ip {
            return subnet_matches && self.ip.as_ref() == Some(ip);
        }
        if let Some(ipv6) = &requested.ipv6 {
            return subnet_matches && self.ipv6.as_ref() == Some(ipv6);
        }
        requested.subnet_id.is_some() && subnet_matches
    }

    /// WHICH address an `IpAddressUpdate` carries that this stored address
    /// already holds, which is what `AssociateResolverEndpointIpAddress`
    /// consults before adding one: an IP address is unique within the VPC the
    /// endpoint is in, so one the endpoint already holds cannot be added again,
    /// and the refusal names the address that is in use. `None` when this
    /// address is not the one the request carries. Unlike [`Self::is_named_by`]
    /// the subnet alone decides nothing — an endpoint may hold several addresses
    /// in one subnet.
    pub fn address_already_held(&self, requested: &IpAddressUpdate) -> Option<String> {
        if requested.ip.is_some() && self.ip == requested.ip {
            return self.ip.clone();
        }
        if requested.ipv6.is_some() && self.ipv6 == requested.ipv6 {
            return self.ipv6.clone();
        }
        None
    }

    /// Project the record onto the modelled `IpAddressResponse`.
    pub fn to_response(&self, now: Instant) -> IpAddressResponse {
        IpAddressResponse {
            ip_id: Some(self.ip_id.clone()),
            subnet_id: Some(self.subnet_id.clone()),
            ip: self.ip.clone(),
            ipv6: self.ipv6.clone(),
            status: Some(self.status_at(now).to_string()),
            // DERIVED from the status this very projection reports
            // ([`endpoint_ip_address_status_message`]), so the step and its
            // sentence cannot disagree.
            status_message: endpoint_ip_address_status_message(self.status_at(now)),
            creation_time: Some(self.creation_time.clone()),
            modification_time: Some(self.modification_time.clone()),
        }
    }
}

/// A Resolver endpoint, as stored. `IpAddressCount` is DERIVED from
/// [`Self::ip_addresses`] and never held separately, so the count and the
/// addresses cannot disagree.
#[derive(Debug, Clone)]
pub struct ResolverEndpointRecord {
    /// Position in the store's creation order, from
    /// [`ComAmazonawsRoute53resolverRoute53resolverState::id_seq`]. It
    /// is the list order and the source of the minted ids.
    pub seq: u64,
    pub id: String,
    pub arn: String,
    pub name: Option<String>,
    pub creator_request_id: String,
    pub security_group_ids: Vec<String>,
    pub direction: String,
    pub host_vpc_id: Option<String>,
    /// The transient `ResolverEndpointStatus` reported until [`Self::ready_at`]
    /// falls due (`CREATING` after a create, `UPDATING` after an update).
    pub status: String,
    /// The trace id of the request that started the PROVISIONING the endpoint
    /// stands in, which the sentence such a step states is opened by
    /// ([`endpoint_status_message`]): the create's own trace, and the delete's on
    /// the endpoint it answers with. Carried on the record so every projection of
    /// an endpoint still being created states its step the same way, rather than
    /// quoting the trace of whichever request happened to read it.
    pub trace_root: String,
    /// The endpoint's `ResolverEndpointType` as the service RESOLVED it: the one
    /// the request asked for, or [`DEFAULT_ENDPOINT_TYPE`] when it asked for
    /// none. Never empty, so every projection of the endpoint reports the type
    /// it answers on.
    pub endpoint_type: String,
    pub protocols: Vec<String>,
    pub outpost_arn: Option<String>,
    pub preferred_instance_type: Option<String>,
    pub rni_enhanced_metrics_enabled: Option<bool>,
    pub target_name_server_metrics_enabled: Option<bool>,
    pub dns64_enabled: Option<bool>,
    pub ipv6_internet_access_enabled: Option<bool>,
    pub ip_addresses: Vec<IpAddressRecord>,
    pub tags: Vec<Tag>,
    pub creation_time: String,
    pub modification_time: String,
    /// The instant at which the move to `OPERATIONAL` is owed.
    pub ready_at: Instant,
}

impl ResolverEndpointRecord {
    /// This endpoint's `ResolverEndpointStatus` as of `now`: the transient
    /// status until the transition the clock owes falls due, `OPERATIONAL`
    /// after it.
    pub fn status_at(&self, now: Instant) -> &str {
        if now < self.ready_at {
            &self.status
        } else {
            ENDPOINT_STATUS_OPERATIONAL
        }
    }

    /// The addresses the endpoint holds as of `now`, which is every address it
    /// is stored with bar those whose detach the clock already owed
    /// ([`IpAddressRecord::is_held_at`]).
    pub fn held_ip_addresses(&self, now: Instant) -> impl Iterator<Item = &IpAddressRecord> {
        self.ip_addresses
            .iter()
            .filter(move |held| held.is_held_at(now))
    }

    /// `IpAddressCount` as of `now`: "the number of IP addresses that the
    /// Resolver endpoint can use for DNS queries", which counts an address being
    /// detached until the detach is owed — the endpoint answers on it until its
    /// network interface is gone.
    pub fn ip_address_count(&self, now: Instant) -> i32 {
        i32::try_from(self.held_ip_addresses(now).count()).unwrap_or(i32::MAX)
    }

    /// How many addresses the endpoint is KEEPING: those no detach is in flight
    /// for. The documented bounds on an endpoint's address set are about these —
    /// an address on its way off the endpoint is not one the endpoint keeps
    /// towards its minimum, and it leaves room for another.
    pub fn kept_ip_address_count(&self) -> usize {
        self.ip_addresses
            .iter()
            .filter(|held| !held.is_detaching())
            .count()
    }

    /// Forget every address whose detach the clock already owed.
    ///
    /// A detach is work the clock settles, so this materialises nothing a read
    /// could not already see: a swept address is one [`Self::held_ip_addresses`]
    /// stopped reporting at the instant its detach fell due. The network
    /// interface that held it was given back when the detach was asked for, so
    /// nothing of the account's is left to release here.
    pub fn sweep_detached_addresses(&mut self, now: Instant) {
        self.ip_addresses.retain(|held| held.is_held_at(now));
    }

    /// Project the record onto the modelled `ResolverEndpoint`, as the endpoint
    /// stands in the status it reports as of `now`.
    ///
    /// This is the ONE serializer of the shape: the create, the read, the
    /// listing, the update, the address add and remove and the delete all answer
    /// through it, so no operation can report an endpoint with fewer members
    /// than another.
    pub fn to_endpoint(&self, now: Instant) -> ResolverEndpoint {
        self.to_endpoint_in_status(now, self.status_at(now))
    }

    /// The same projection, reporting `status` instead of the stored lifecycle
    /// step — for the operation that answers with the endpoint it has just taken
    /// out of the store, which stands in a step the record can no longer hold.
    pub fn to_endpoint_in_status(&self, now: Instant, status: &str) -> ResolverEndpoint {
        ResolverEndpoint {
            id: Some(self.id.clone()),
            creator_request_id: Some(self.creator_request_id.clone()),
            arn: Some(self.arn.clone()),
            name: self.name.clone(),
            security_group_ids: Some(self.security_group_ids.clone()),
            direction: Some(self.direction.clone()),
            ip_address_count: Some(self.ip_address_count(now)),
            host_vpc_id: self.host_vpc_id.clone(),
            status: Some(status.to_string()),
            // DERIVED from the status this very projection reports
            // ([`endpoint_status_message`]), so the step and its sentence cannot
            // disagree.
            status_message: endpoint_status_message(status, &self.trace_root),
            creation_time: Some(self.creation_time.clone()),
            modification_time: Some(self.modification_time.clone()),
            outpost_arn: self.outpost_arn.clone(),
            preferred_instance_type: self.preferred_instance_type.clone(),
            resolver_endpoint_type: Some(self.endpoint_type.clone()),
            protocols: Some(self.protocols.clone()),
            // The feature flags: each is reported with its documented default
            // ("Default is false") for an endpoint of the direction the member
            // describes, so a caller reading one never has to tell an endpoint
            // with the feature off from an endpoint that reported nothing. A
            // member the endpoint's own direction has no feature for is left
            // unset — `TargetNameServerMetricsEnabled` "is not supported for
            // inbound Resolver endpoints", `Dns64Enabled` describes "the inbound
            // Resolver endpoint" and `Ipv6InternetAccessEnabled` "the outbound
            // Resolver endpoint" — unless a request wrote a value for it, which
            // the endpoint then reports as stored.
            rni_enhanced_metrics_enabled: Some(self.rni_enhanced_metrics_enabled.unwrap_or(false)),
            target_name_server_metrics_enabled: self
                .target_name_server_metrics_enabled
                .or_else(|| direction_is_outbound(&self.direction).then_some(false)),
            dns64_enabled: self
                .dns64_enabled
                .or_else(|| direction_is_inbound(&self.direction).then_some(false)),
            ipv6_internet_access_enabled: self
                .ipv6_internet_access_enabled
                .or_else(|| direction_is_outbound(&self.direction).then_some(false)),
        }
    }

    /// Whether this endpoint satisfies one `ListResolverEndpoints` filter: does
    /// any value it presents for `key` appear in `values`?
    ///
    /// A member that holds several values (`SecurityGroupIds`) matches when ANY
    /// of them is among the filter values. The test allocates nothing per record
    /// (bar the fixed-size decimal rendering of `IpAddressCount`) and is a set
    /// lookup rather than a scan of the filter values, so the cost of a filtered
    /// page is O(stored endpoints x filter keys) — not multiplied by how many
    /// values the request carried.
    pub fn matches_filter(&self, key: FilterKey, values: &HashSet<String>, now: Instant) -> bool {
        match key {
            FilterKey::CreatorRequestId => values.contains(self.creator_request_id.as_str()),
            FilterKey::Direction => values.contains(self.direction.as_str()),
            FilterKey::HostVpcId => self
                .host_vpc_id
                .as_deref()
                .is_some_and(|id| values.contains(id)),
            FilterKey::IpAddressCount => values.contains(&self.ip_address_count(now).to_string()),
            FilterKey::Name => self.name.as_deref().is_some_and(|name| values.contains(name)),
            FilterKey::SecurityGroupIds => self
                .security_group_ids
                .iter()
                .any(|group| values.contains(group.as_str())),
            FilterKey::Status => values.contains(self.status_at(now)),
        }
    }
}
