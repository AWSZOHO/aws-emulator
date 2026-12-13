// SPDX-License-Identifier: CC0-1.0

//! The NETWORK slice: the network record, the IP pools and routes a request
//! describes, the refusals an update answers with and the network projections.
//!
//! One file for the whole slice, so the operations that read and write a
//! network cannot drift into several readings of one rule. Moved here unchanged
//! from the state root, which re-exports it (`pub use networks::*;`), so every
//! `crate::state::…` path a handler already uses still resolves.
//!
//! `AssociatedClusterIds` is reported EMPTY on every read, which rests on
//! recorded behaviour rather than on anything the model or the documentation
//! states: the recorded service leaves the member empty for a network a
//! cluster's `InterfaceMappings` hold and refuses that same network's delete as
//! in use one step later, so the two are different questions here. Nothing in
//! this emulator can report a cluster there; should a recording ever show one,
//! the relation [`ComAmazonawsMedialiveMedialiveState::clusters_using_network`]
//! derives for the delete is what the member would be filled from.

use super::*;

/// One created Network, as `CreateNetwork` stored it plus the lifecycle state of
/// that creation.
///
/// The members mirror the model's network response shapes (`CreateNetworkResponse`,
/// `DescribeNetworkResponse` and the `DescribeNetworkSummary` a listing reports,
/// which carry the same seven members), minus `AssociatedClusterIds`, which no
/// read answers from a stored field: the recorded service reports no cluster
/// there at all (see
/// [`ComAmazonawsMedialiveMedialiveState::network_description`]).
#[derive(Debug, Clone)]
pub struct NetworkRecord {
    pub id: String,
    pub arn: String,
    /// The request's `Name`. `Option`, because the model declares the member
    /// optional (`smithy_query(query="operation", operation="CreateNetwork")`: no
    /// `@required`), so a network created without one has none rather than an
    /// empty name.
    pub name: Option<String>,
    /// The CIDR blocks the request reserved, stored as the `IpPool` shape a
    /// response reports, because `IpPoolCreateRequest` and `IpPool` carry the
    /// same one member (`Cidr`).
    pub ip_pools: Vec<IpPool>,
    /// The routes the request named, stored as the `Route` shape a response
    /// reports, for the same reason as [`Self::ip_pools`].
    pub routes: Vec<Route>,
    /// The request's `Tags`. The map every response that reports this network
    /// echoes ([`ComAmazonawsMedialiveMedialiveState::network_tags`]), and the
    /// one `ListTagsForResource` reads through
    /// [`ComAmazonawsMedialiveMedialiveState::resource_tags`]: there is one
    /// copy, so the two cannot differ.
    pub tags: HashMap<String, String>,
    /// Whether this network's delete has been carried out, which is what puts it
    /// in the terminal `DELETED` state it then keeps.
    ///
    /// A network's delete is SYNCHRONOUS — nothing is provisioned for a network,
    /// so there is nothing to tear down and `DeleteNetwork` reports the terminal
    /// state as of the call that accepted it — so there is no pending instant
    /// here for a clock to come due at.
    pub(super) deleted: bool,
}

impl NetworkRecord {
    /// Whether this network has been deleted, which is what puts it in the
    /// terminal `DELETED` state.
    pub fn is_deleted(&self) -> bool {
        self.deleted
    }
}

/// Why [`ComAmazonawsMedialiveMedialiveState::apply_network_changes`] changed
/// nothing. Each variant is one refusal `UpdateNetwork` answers with, and each
/// leaves the stored network exactly as it was.
#[derive(Debug)]
pub enum NetworkUpdateRefusal {
    /// The `NetworkId` names no network this store has ever held.
    NoSuchNetwork,
    /// The store still holds the network — a delete keeps the record readable —
    /// but that delete has been accepted, so the id names nothing a caller may
    /// still change.
    AlreadyDeleted,
    /// Another live network of the account already carries the new `Name`.
    NameTaken,
}

/// What an `UpdateNetwork` request asks to change.
///
/// Each member is `Some` only when the request carried it — "Include this
/// parameter only if you want to change …" on all three — so an omitted member
/// leaves that setting exactly as it was, and a member carrying an empty list
/// clears it. The two CIDR lists arrive already validated into the shapes the
/// store keeps ([`network_ip_pools`], [`network_routes`]), so a refused list
/// never reaches the store at all. One struct rather than three positional
/// `Option`s on
/// [`ComAmazonawsMedialiveMedialiveState::apply_network_changes`], so a handler
/// cannot pass the pools where the routes belong.
#[derive(Debug, Clone, Default)]
pub struct NetworkChanges {
    pub name: Option<String>,
    pub ip_pools: Option<Vec<IpPool>>,
    pub routes: Option<Vec<Route>>,
}

/// The ARN of the network `id`, in `region`.
///
/// A network is named by its id alone — `Id` is "the resource-id portion of the
/// ARN" — so the resource part is `network:<network id>`, and the partition, the
/// region and the account are the caller's ([`::engine::emulator_arn`]).
///
/// The ONE place a network's ARN is built, for the reason
/// [`super::cluster_arn`] states: the ARN a network REPORTS and the ARN a refusal
/// about a network id NAMES are the same string for the same network, and the
/// refusal path composes it from the id the request carried.
pub fn network_arn(region: &str, id: &str) -> String {
    ::engine::emulator_arn("medialive", region, &format!("network:{id}"))
}

/// The message a refusal about a `NetworkId` that names no network carries: the
/// type word, the network's ARN ([`network_arn`]) and `not found`.
///
/// A MediaLive Anywhere refusal identifies the resource it is about by its ARN
/// rather than by the bare path label, exactly as
/// [`super::cluster_not_found_message`] and [`super::node_not_found_message`] do.
pub fn network_not_found_message(region: &str, network_id: &str) -> String {
    super::not_found_message("Network", &network_arn(region, network_id))
}

/// The message a refusal about a network whose delete has been accepted carries:
/// the type word, the network's ARN ([`network_arn`]) and `already deleted` — the
/// tombstone sibling of [`network_not_found_message`], carrying the same
/// identifier.
pub fn network_already_deleted_message(region: &str, network_id: &str) -> String {
    super::already_deleted_message(&format!("Network {}", network_arn(region, network_id)))
}

/// The message an `IpPools` entry whose `Cidr` is not a valid IPv4 CIDR block is
/// refused with: the fixed text of that rejection class around the OFFENDING
/// value, taken verbatim from the request.
///
/// The refusal is per ENTRY rather than per list, because the value is the only
/// thing that tells a caller which of several pools was rejected.
pub fn invalid_ip_pool_cidr_message(cidr: &str) -> String {
    format!("The IP Pool CIDR {cidr} needs to be a valid IPv4 CIDR.")
}

/// The message an `IpPools` entry that carries no `Cidr` at all is refused with.
///
/// `IpPoolCreateRequest$Cidr` and `IpPoolUpdateRequest$Cidr` are both optional in
/// the model, so an entry can arrive naming nothing — and then there is no value
/// to put in [`invalid_ip_pool_cidr_message`]'s template, so the refusal states
/// the rule the entry failed instead of interpolating an empty string.
pub const MISSING_IP_POOL_CIDR_MESSAGE: &str = "Every IP pool needs to have a valid IPv4 CIDR.";

/// The message a request whose `Routes` are not all valid is refused with: a
/// route's `Cidr` is "A CIDR block for one Route" and its optional `Gateway` is
/// "The IP address of the Gateway for this route", so a route missing the former
/// or carrying a gateway that is not an IP address fails this one rule.
pub const INVALID_ROUTE_MESSAGE: &str =
    "Every route needs to have a valid IPv4 CIDR and, if any, a valid IPv4 gateway address.";

/// The message a request naming more `IpPools` or `Routes` than the emulator
/// stores on one network is refused with.
pub fn too_many_network_entries_message(member: &str) -> String {
    format!("A network takes at most {MAX_NETWORK_CIDR_ENTRIES} {member} entries.")
}

/// The `IpPools` a request asks for, validated into the pools the store keeps,
/// or the message a list that is not all valid IPv4 CIDR blocks is refused with.
///
/// Takes the CIDRs rather than the request shape, so the one rule serves both
/// operations that write a network's pools (`CreateNetwork` and `UpdateNetwork`)
/// even though the model gives each of
/// them its own request shape (`IpPoolCreateRequest`, `IpPoolUpdateRequest`)
/// carrying the same single member. The whole list is checked before the caller
/// writes anything, so a refused request leaves the store untouched rather than
/// applying a prefix of its pools.
pub fn network_ip_pools(
    requested: impl IntoIterator<Item = Option<String>>,
) -> Result<Vec<IpPool>, String> {
    let mut pools: Vec<IpPool> = Vec::new();
    for cidr in requested {
        if pools.len() >= MAX_NETWORK_CIDR_ENTRIES {
            return Err(too_many_network_entries_message("ipPools"));
        }
        let Some(cidr) = cidr else {
            return Err(MISSING_IP_POOL_CIDR_MESSAGE.to_string());
        };
        if !is_ipv4_cidr(&cidr) {
            return Err(invalid_ip_pool_cidr_message(&cidr));
        }
        pools.push(IpPool { cidr: Some(cidr) });
    }
    Ok(pools)
}

/// The `Routes` a request asks for, validated into the routes the store keeps,
/// or the message a list carrying an invalid route is refused with. Takes the
/// `(Cidr, Gateway)` pairs for the same reason [`network_ip_pools`] takes the
/// CIDRs.
///
/// `Gateway` is documented "The IP address of the Gateway for this route, if
/// applicable", so a route may omit it; one that names it must name an IP
/// address.
pub fn network_routes(
    requested: impl IntoIterator<Item = (Option<String>, Option<String>)>,
) -> Result<Vec<Route>, String> {
    let mut routes: Vec<Route> = Vec::new();
    for (cidr, gateway) in requested {
        if routes.len() >= MAX_NETWORK_CIDR_ENTRIES {
            return Err(too_many_network_entries_message("routes"));
        }
        let cidr = cidr.filter(|cidr| is_ipv4_cidr(cidr));
        let gateway_is_address = gateway
            .as_deref()
            .is_none_or(|gateway| gateway.parse::<::std::net::Ipv4Addr>().is_ok());
        let Some(cidr) = cidr.filter(|_| gateway_is_address) else {
            return Err(INVALID_ROUTE_MESSAGE.to_string());
        };
        routes.push(Route {
            cidr: Some(cidr),
            gateway,
        });
    }
    Ok(routes)
}

/// Build a new network record from a `CreateNetwork` request's id and ARN.
///
/// A created network is SETTLED: nothing is provisioned for it until a cluster
/// maps one of its interfaces onto it, so the state every read reports for it is
/// derived from whether anything is attached
/// ([`ComAmazonawsMedialiveMedialiveState::network_description`]) and no
/// transition is owed. The caller then stores the request's `Name`, `IpPools`,
/// `Routes` and `Tags` on the record.
pub fn new_network(id: String, arn: String) -> NetworkRecord {
    NetworkRecord {
        id,
        arn,
        name: None,
        ip_pools: Vec::new(),
        routes: Vec::new(),
        tags: HashMap::new(),
        deleted: false,
    }
}

/// The message a `DeleteNetwork` on a network a cluster still references is
/// refused with.
///
/// Entirely fixed text: it names neither the network, nor the clusters holding
/// it, nor how many there are, so nothing in it comes from the request or from
/// the store. What is still attached is what the network's own
/// `AssociatedClusterIds` reports.
pub const NETWORK_IN_USE_MESSAGE: &str = "network cannot be deleted because it is still in use";

impl ComAmazonawsMedialiveMedialiveState {
    /// Whether the network store is full, so `CreateNetwork` must refuse rather
    /// than mint another network.
    pub fn networks_are_full(&self) -> bool {
        self.networks.len() >= MAX_NETWORKS
    }

    /// The next network id, as AWS shapes MediaLive resource ids: a numeric
    /// string, which `Id` documents as "the resource-id portion of the ARN".
    pub fn mint_network_id(&mut self) -> String {
        (FIRST_NETWORK_ID + self.mints.next(|mints| &mut mints.network)).to_string()
    }

    /// Record `token` as having created `network_id`.
    pub fn record_network_token(&mut self, token: String, network_id: &str) {
        self.network_tokens.record(token, network_id, MAX_NETWORKS);
    }

    /// The network a stored `RequestId` created, if that network still exists.
    pub fn network_for_token(&self, request_id: &str) -> Option<&str> {
        let id = self.network_tokens.created(request_id)?;
        self.networks.get(id).map(|network| network.id.as_str())
    }

    /// The id of the network whose `Name` is `name`, if the store holds one.
    ///
    /// `CreateNetwork`'s `Name` is documented "Specify a name that is unique in
    /// the AWS account… Names are case-sensitive", so the lookup is exact and
    /// account-wide (not per region), and it is what makes a second create under
    /// a name already taken the modelled `ConflictException` rather than a second
    /// network.
    ///
    /// A network this service has deleted is skipped: it is out of the account,
    /// so the name it was created under is free for the next create even though
    /// its record stays readable.
    pub fn network_named(&self, name: &str) -> Option<&str> {
        self.networks
            .values()
            .find(|network| network.name.as_deref() == Some(name) && !network.is_deleted())
            .map(|network| network.id.as_str())
    }

    /// The network `id` names while it is still LIVE: one this service has not
    /// deleted.
    ///
    /// The lookup a request REFERENCING a network resolves through — an
    /// `InterfaceMapping`'s `NetworkId`, "the ID of the network that you want to
    /// connect to the specified logicalInterfaceName" — because a deleted
    /// network is out of the account and is not one a new resource may take a
    /// dependency on, even though its record stays readable in that state.
    ///
    /// NOT the lookup a mutation OF the network goes through: those resolve the
    /// id across the whole [`Self::networks`] store and answer a tombstone with
    /// the already-deleted refusal of their own.
    pub fn live_network(&self, id: &str) -> Option<&NetworkRecord> {
        self.networks.get(id).filter(|network| !network.is_deleted())
    }

    /// Delete the network `id` names, answering whether the store held one.
    ///
    /// The delete is CARRIED OUT by this call rather than accepted for a clock
    /// to finish: nothing is provisioned for a MediaLive Anywhere network, so
    /// there is nothing to tear down and the recorded `DeleteNetwork` reports the
    /// terminal `DELETED` in the body of the call itself. The record stays in the
    /// account in that state, so the readers go on reporting the network there
    /// rather than losing it.
    ///
    /// Idempotent: a network already deleted stays exactly as it is.
    ///
    /// The idempotency token that created it is forgotten here, for the reason
    /// every other resource of this service forgets one when its delete reaches
    /// the terminal state: a token never outlives the resource it minted, so a
    /// retried create mints a new network rather than answering with a deleted
    /// one.
    pub fn delete_network(&mut self, id: &str) -> bool {
        let Some(network) = self.networks.get_mut(id) else {
            return false;
        };
        network.deleted = true;
        self.network_tokens.forget(id);
        true
    }

    /// Apply an `UpdateNetwork` request's changes to the network `id` names, or
    /// refuse.
    ///
    /// Every refusal is checked BEFORE the first write, so a refused update
    /// leaves the stored network exactly as it was. A member the request omitted
    /// is not changed ("Include this parameter only if you want to change …" on
    /// `Name`, `IpPools` and `Routes`), and neither is a member no update request
    /// carries at all: the id, the ARN, the tags and the derived
    /// `AssociatedClusterIds` are not something this operation can move.
    ///
    /// The id is resolved through the LIVE record, like every other mutation of
    /// this service: a delete keeps the record readable, but an id whose delete
    /// has been accepted names nothing a caller may still change. The documented
    /// account-wide name uniqueness is the create's own rule, resolved through
    /// the same lookup ([`Self::network_named`]) so a rename cannot store a name
    /// a create could not, while re-sending the network's own name is not a
    /// clash with itself.
    ///
    /// An accepted change is applied to the stored record AT ONCE and leaves the
    /// network settled: nothing is provisioned for a network, so there is no
    /// transition for the clock to owe it afterwards and the state every read
    /// reports goes on being derived from what is attached to it
    /// ([`Self::network_description`]).
    pub fn apply_network_changes(
        &mut self,
        id: &str,
        changes: NetworkChanges,
    ) -> Result<(), NetworkUpdateRefusal> {
        let Some(network) = self.networks.get(id) else {
            return Err(NetworkUpdateRefusal::NoSuchNetwork);
        };
        if network.is_deleted() {
            return Err(NetworkUpdateRefusal::AlreadyDeleted);
        }
        // Decided while the borrow is still shared, so the write below needs one
        // lookup rather than a second fallible one.
        if changes
            .name
            .as_deref()
            .and_then(|name| self.network_named(name))
            .is_some_and(|holder| holder != id)
        {
            return Err(NetworkUpdateRefusal::NameTaken);
        }

        let Some(network) = self.networks.get_mut(id) else {
            return Err(NetworkUpdateRefusal::NoSuchNetwork);
        };
        if let Some(name) = changes.name {
            network.name = Some(name);
        }
        if let Some(ip_pools) = changes.ip_pools {
            network.ip_pools = ip_pools;
        }
        if let Some(routes) = changes.routes {
            network.routes = routes;
        }
        Ok(())
    }

    /// The ids of the clusters whose own `NetworkSettings` still hold the
    /// network `network_id` — what `DeleteNetwork` refuses a delete on when it
    /// is not empty. Derived from the cluster store on every read, so it tracks
    /// every later cluster create rather than being recorded at create time.
    ///
    /// NOT what `AssociatedClusterIds` reports: the recorded service reports no
    /// cluster there for a network a cluster's mappings do hold, and refuses
    /// that same network's delete as in use — so the two are different questions
    /// and the projection answers the first with the empty list
    /// ([`Self::network_description`]).
    ///
    /// The holding the store knows is the one a cluster's own request carries: an `InterfaceMapping`'s `NetworkId`, "The ID of the network that
    /// you want to connect to the specified logicalInterfaceName"
    /// (`smithy_query(query="shape", shape="InterfaceMapping")`). A cluster that
    /// maps several of its interfaces onto the same network is attached to it
    /// once, and `DefaultRoute` names an interface rather than a network, so it
    /// attaches nothing.
    ///
    /// BOUNDED work, on both factors: the store holds at most [`MAX_CLUSTERS`]
    /// clusters (enforced in [`Self::insert_cluster`]) and each carries at most
    /// [`MAX_CLUSTER_INTERFACE_MAPPINGS`] mappings (`CreateCluster` refuses a
    /// longer list), so one call scans at most the product of the two and a
    /// listing — itself capped at `MAX_LIST_PAGE_SIZE` networks per page — calls
    /// it once per reported network.
    ///
    /// Reported in `BTreeMap` key order, which is the order the cluster ids were
    /// minted in because they are minted from a counter at a fixed seven-digit
    /// width (see `FIRST_CLUSTER_ID`), so the keys sort numerically.
    pub fn clusters_using_network(&self, network_id: &str) -> Vec<String> {
        self.clusters
            .values()
            // A cluster whose delete this service has ACCEPTED is no longer
            // *currently using* anything, so it leaves this derived association
            // exactly as a deleted channel leaves a cluster's own `ChannelIds`;
            // its record stays readable in its deletion states.
            .filter(|cluster| !cluster.is_delete_accepted())
            .filter(|cluster| {
                cluster
                    .network_settings
                    .as_ref()
                    .and_then(|settings| settings.interface_mappings.as_ref())
                    .is_some_and(|mappings| {
                        mappings
                            .iter()
                            .any(|mapping| mapping.network_id.as_deref() == Some(network_id))
                    })
            })
            .map(|cluster| cluster.id.clone())
            .collect()
    }

    /// The tag map the network `id` carries, as every response that reports the
    /// network echoes it.
    ///
    /// The map the create stored and the tag operations have changed since —
    /// there is one copy of it, on the record ([`NetworkRecord::tags`]), so what
    /// a network's own response reports and what `ListTagsForResource` reports
    /// cannot differ. A network this store does not hold carries none, which is
    /// the empty map rather than a missing one: the responses carry the member
    /// whatever is in it.
    pub fn network_tags(&self, id: &str) -> HashMap<String, String> {
        self.networks
            .get(id)
            .map(|network| network.tags.clone())
            .unwrap_or_default()
    }

    /// The `DescribeNetworkSummary` projection of one stored network, or `None`
    /// when no network has that id.
    ///
    /// The ONE projection every operation that reports a network
    /// (`CreateNetwork`, `DescribeNetwork`, `UpdateNetwork`, `DeleteNetwork`,
    /// `ListNetworks`)
    /// answers from, so none
    /// of them can drift from the others: the summary shape a listing reports
    /// carries exactly the members the flat describe output does
    /// (`smithy_query(query="shape", shape="DescribeNetworkSummary")`), and
    /// [`network_description_output`] projects it onto those outputs.
    ///
    /// `State` is DERIVED from the one fact that moves it, so no two readers of
    /// one network can disagree about it: whether the network has been deleted
    /// ([`network_state_of`]).
    ///
    /// `AssociatedClusterIds` reports NO cluster. The recorded service leaves
    /// the member empty even for a network a cluster's `InterfaceMappings` hold
    /// — the same fixture refuses that network's delete as in use one step later
    /// — so what holds a network is reported by that refusal
    /// ([`Self::clusters_using_network`], [`NETWORK_IN_USE_MESSAGE`]) rather
    /// than here. The member is on the wire holding no cluster, which is a list
    /// a client reads rather than a missing key.
    pub fn network_description(&self, id: &str) -> Option<DescribeNetworkSummary> {
        let network = self.networks.get(id)?;
        Some(DescribeNetworkSummary {
            arn: Some(network.arn.clone()),
            id: Some(network.id.clone()),
            ip_pools: Some(network.ip_pools.clone()),
            name: network.name.clone(),
            routes: Some(network.routes.clone()),
            state: Some(network_state_of(network).to_string()),
            associated_cluster_ids: Some(Vec::new()),
        })
    }
}

/// The `NetworkState` a network is in: the terminal `DELETED` once it has been
/// deleted, and the settled `IDLE` until then.
///
/// A MediaLive Anywhere network is not provisioned — nothing is built for it —
/// so a created or just-changed network is SETTLED the moment the call returns
/// and reads `IDLE`, the state a caller waits for before deleting one. It reads
/// `IDLE` whatever holds it: a network a cluster maps is reported there just the
/// same (recorded behaviour), and what holds it is reported by the delete's own
/// refusal, so `IN_USE` is a state nothing here claims. Its delete is carried
/// out by the call that asks for it ([`ComAmazonawsMedialiveMedialiveState::delete_network`]),
/// so the terminal `DELETED` is what that call reports and what the record keeps
/// — the transitional `DELETING` is a state nothing here claims either.
pub(super) fn network_state_of(network: &NetworkRecord) -> &'static str {
    if network.is_deleted() {
        network_state::DELETED
    } else {
        network_state::IDLE
    }
}
