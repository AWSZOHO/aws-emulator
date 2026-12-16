// SPDX-License-Identifier: CC0-1.0

//! The account's subnets, a fact this service RESOLVES rather than holds.
//!
//! A subnet is not a resource of this service: it is Amazon EC2's. "The subnets and
//! security groups for the cluster must already exist before you use this API action"
//! (`CreateCluster`'s own documentation), and `NetworkingRequest$subnetIds` is "the list of
//! subnet IDs where PCS creates an Elastic Network Interface (ENI) to enable communication
//! between managed controllers and PCS resources" — so a create that places something in a
//! caller-named subnet resolves what it was given BEFORE it mints anything, and EC2 is the
//! one answer to "does this account hold that subnet".
//!
//! The hop is the service's one EC2 hop ([`super::ec2_client`]), so nothing leaves the
//! process and the Region a request was signed for is read as a Region LABEL before it can
//! reach an endpoint authority. Nothing is cached and nothing is stored here: a subnet
//! created a moment ago resolves at once, and one that was deleted stops resolving at once.
//!
//! Every refusal built here is grounded in what EC2 ANSWERED. A hop that could not be made
//! at all — an emulator with no EC2 mounted, an answer this emulator could not read — is
//! this service failing to ask rather than EC2 reporting a subnet the account does not have,
//! so it refuses nothing: this gate keeps nothing of the subnet it resolves, so a refusal
//! assumed from silence would cost a create that EC2 would have resolved.
//!
//! What the CALLER is told is PCS's own fixed sentence ([`SUBNETS_ABSENT_MESSAGE`],
//! [`SUBNETS_OUTSIDE_CLUSTER_VPC_MESSAGE`]): it names no subnet id of the request and
//! carries nothing of EC2's own answer — no VPC id either — because PCS answers for the
//! request it was given rather than reporting the call it made on the caller's behalf.
//!
//! EC2's answer carries more than whether an id resolves: it reports the VPC each subnet
//! belongs to, which is what decides a placement INSIDE a cluster
//! ([`placement_violation`]), and the address ranges the subnet assigns out of, which is
//! where the address a cluster publishes its scheduler endpoints on comes from
//! ([`control_plane_ipv4`]).

use std::collections::{HashMap, HashSet};
use std::net::{Ipv4Addr, Ipv6Addr};

use super::{service_validation, ValidationException};

/// What PCS answers a create whose subnets it could not resolve against the account's
/// network.
///
/// A CONSTANT of the service: the whole sentence is fixed text, naming neither the ids the
/// request carried nor how many of them failed to resolve — "1 or more" is the service's own
/// wording, not a count.
pub const SUBNETS_ABSENT_MESSAGE: &str =
    "AWS PCS couldn't find 1 or more of the subnets you provided.";

/// What PCS answers a request that would place compute nodes outside the VPC the cluster
/// they belong to is in.
///
/// The RULE is the member's own: "The subnets must be in the same VPC as the cluster"
/// (`UpdateComputeNodeGroupRequest$subnetIds`; `CreateComputeNodeGroupRequest$subnetIds`
/// states the same requirement), so the sentence states it as the model words it. A
/// CONSTANT of the service like [`SUBNETS_ABSENT_MESSAGE`]: the whole sentence is fixed
/// text, naming neither the subnets the request carried nor the VPC either side is in.
pub const SUBNETS_OUTSIDE_CLUSTER_VPC_MESSAGE: &str =
    "The subnets must be in the same VPC as the cluster.";

/// The prefix of every EC2 error code that says a value names no subnet of the account:
/// `InvalidSubnetID.NotFound` for an id no subnet carries, `InvalidSubnetID.Malformed` for a
/// value that is not a subnet id at all. Both say the same thing about a placement.
const SUBNET_ID_REFUSAL_PREFIX: &str = "InvalidSubnetID.";

/// What a create RESOLVED about the subnet it places a cluster's control-plane interface in,
/// as Amazon EC2 reports that subnet — the ranges an address of that interface comes out of
/// ([`control_plane_ipv4`], [`control_plane_ipv6`]).
///
/// Every member is the OWNER's value, and a range EC2 reported none for stays `None`:
/// nothing is invented here. A cluster whose create named no subnet, or one EC2 could not be
/// asked about at all, carries the default of this structure — which reports no range, not a
/// made-up one.
#[derive(Debug, Clone, Default)]
pub struct ControlPlaneSubnet {
    /// The subnet's IPv4 CIDR block.
    pub cidr_block: Option<String>,
    /// The subnet's IPv6 CIDR block, when it has one.
    pub ipv6_cidr_block: Option<String>,
}

/// How many addresses at the START of a subnet's CIDR block carry no interface of the
/// account, and how many at its end.
///
/// "AWS reserves five IP addresses in each subnet CIDR block" — the network address, the VPC
/// router, the Amazon DNS address, one reserved for future use, and the broadcast address
/// (Amazon VPC User Guide, "Subnet CIDR blocks") — which is the first four addresses and the
/// last one. So the first address an elastic network interface in the subnet can hold is the
/// fifth of the block.
const RESERVED_LEADING_ADDRESSES: u32 = 4;

/// The block an address is taken out of for a cluster whose control-plane subnet EC2 reported
/// no IPv4 range for — a request that named no subnet at all, or an emulator with no EC2 to
/// ask (see the module docs). From the RFC 1918 private space PCS's own documented example
/// address sits in (`Endpoint$privateIpAddress`: "Example: `10.1.2.3`"). Its own first four
/// addresses and its last are skipped like any subnet's, so the address reported is one an
/// interface could hold; clusters past the block's assignable addresses wrap onto them again.
const UNRESOLVED_CONTROL_PLANE_BLOCK: &str = "10.0.0.0/24";

/// The IPv6 counterpart of [`UNRESOLVED_CONTROL_PLANE_BLOCK`], from the `fc00::/7`
/// unique-local space.
const UNRESOLVED_CONTROL_PLANE_IPV6_BLOCK: &str = "fd00::/64";

/// The subnet a request's `subnet_ids` place a cluster's CONTROL PLANE in, or the modelled
/// `ValidationException` (HTTP 400) that placement is refused with.
///
/// Existence is the whole question for a placement no cluster's own VPC bounds — the cluster's
/// control plane itself; a resource placed INSIDE a cluster goes through
/// [`placement_violation`]. `Err` only where EC2 ANSWERED that an id names no subnet of this
/// account in this Region: it reports `InvalidSubnetID.*` for such an id, and an id it reported
/// no subnet for says the same thing.
///
/// `Ok` for an empty list — there is nothing to resolve — and for every answer that is not such
/// a report, which is this emulator failing to ask (see the module docs); both carry the default
/// [`ControlPlaneSubnet`], which reports no range. Otherwise the subnet reported for the FIRST
/// id the request named is the one carried back: "PCS currently supports only 1 subnet in this
/// list" (`NetworkingRequest$subnetIds`), so that is the subnet the control-plane interface is
/// created in.
///
/// The caller must have bounded `subnet_ids` already: it is cloned into the call below, so an
/// unbounded list would size this work from the request. Every handler that reaches here has
/// bounded it first, because it is a list the create would also PERSIST — through
/// [`super::stored_list_violation`], or through the tighter maximum the member's own
/// documentation states where it has one ([`super::control_plane_subnet_violation`]) — and
/// either ceiling is well inside the largest page EC2 answers a `DescribeSubnets` that names
/// its ids with, so the reported set below is never a partial page.
pub async fn control_plane_placement(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    subnet_ids: &[String],
) -> Result<ControlPlaneSubnet, ValidationException> {
    match describe(ctx, region, subnet_ids).await {
        Reported::Subnets(reported) => {
            if let Some(refusal) = absent_violation(subnet_ids, &reported) {
                return Err(refusal);
            }
            Ok(subnet_ids
                .iter()
                .find_map(|id| reported.get(id))
                .map(|subnet| ControlPlaneSubnet {
                    cidr_block: subnet.cidr_block.clone(),
                    ipv6_cidr_block: subnet.ipv6_cidr_block.clone(),
                })
                .unwrap_or_default())
        }
        Reported::NoSuchSubnet => Err(service_validation(SUBNETS_ABSENT_MESSAGE.to_string())),
        Reported::Unanswered => Ok(ControlPlaneSubnet::default()),
    }
}

/// The private IPv4 address the cluster created `ordinal`th publishes its scheduler endpoints
/// on: an address the subnet its control-plane interface was placed in can assign.
///
/// "For clusters that use IPv4, this is the endpoint's private IP address"
/// (`Endpoint$privateIpAddress`) — the address of the interface PCS created in the caller's
/// subnet, so it comes out of that subnet's own range, skipping the addresses the subnet
/// reserves at its ends ([`RESERVED_LEADING_ADDRESSES`]). `ordinal` is the cluster's creation
/// sequence, so two clusters placed in one subnet report two addresses.
///
/// A cluster whose subnet EC2 reported no IPv4 range for is addressed out of
/// [`UNRESOLVED_CONTROL_PLANE_BLOCK`] instead: the member is `@required`, so the endpoint
/// carries an address of the private space either way rather than one no interface could hold.
#[must_use]
pub fn control_plane_ipv4(subnet: &ControlPlaneSubnet, ordinal: u64) -> String {
    subnet
        .cidr_block
        .as_deref()
        .and_then(|block| assignable_ipv4(block, ordinal))
        .or_else(|| assignable_ipv4(UNRESOLVED_CONTROL_PLANE_BLOCK, ordinal))
        .unwrap_or_default()
}

/// The IPv6 counterpart of [`control_plane_ipv4`], for a cluster whose `networkType` is IPv6:
/// "The endpoint's IPv6 address" (`Endpoint$ipv6Address`), out of the subnet's own IPv6 range.
#[must_use]
pub fn control_plane_ipv6(subnet: &ControlPlaneSubnet, ordinal: u64) -> String {
    subnet
        .ipv6_cidr_block
        .as_deref()
        .and_then(|block| assignable_ipv6(block, ordinal))
        .or_else(|| assignable_ipv6(UNRESOLVED_CONTROL_PLANE_IPV6_BLOCK, ordinal))
        .unwrap_or_default()
}

/// The `ordinal`-th address a subnet addressing out of `cidr_block` can assign, counting from
/// its first assignable one ([`RESERVED_LEADING_ADDRESSES`]) and wrapping once the block's
/// assignable addresses run out.
///
/// `None` when `cidr_block` is no IPv4 CIDR block, or when the block has no assignable address
/// at all — one too small to hold an interface beside the addresses it reserves.
fn assignable_ipv4(cidr_block: &str, ordinal: u64) -> Option<String> {
    let block: ::ipnet::Ipv4Net = cidr_block.parse().ok()?;
    let network = u32::from(block.network());
    // The last address of the block is reserved too, so the assignable ones run from the
    // fifth up to the one before the broadcast address.
    let assignable = u32::from(block.broadcast())
        .checked_sub(network)?
        .checked_sub(RESERVED_LEADING_ADDRESSES)?;
    if assignable == 0 {
        return None;
    }
    let offset = u32::try_from(ordinal % u64::from(assignable)).ok()?;
    Some(Ipv4Addr::from(network + RESERVED_LEADING_ADDRESSES + offset).to_string())
}

/// The IPv6 counterpart of [`assignable_ipv4`], over a subnet's IPv6 block, which reserves the
/// same addresses at its start and is a `/64` or larger.
fn assignable_ipv6(cidr_block: &str, ordinal: u64) -> Option<String> {
    let block: ::ipnet::Ipv6Net = cidr_block.parse().ok()?;
    let candidate = Ipv6Addr::from(
        u128::from(block.network())
            .checked_add(u128::from(RESERVED_LEADING_ADDRESSES))?
            .checked_add(u128::from(ordinal))?,
    );
    block.contains(&candidate).then(|| candidate.to_string())
}

/// The modelled `ValidationException` (HTTP 400) a request placing a resource of a CLUSTER
/// in `subnet_ids` is refused with, or `None` when the placement resolves and lies in the
/// cluster's own VPC.
///
/// THE RULE: a subnet a request places compute nodes in must belong to the same VPC as the
/// cluster those nodes join ("The subnets must be in the same VPC as the cluster",
/// `UpdateComputeNodeGroupRequest$subnetIds`), because an instance in another VPC could
/// never reach the controller the cluster's own subnets hold. `cluster_subnet_ids` is that
/// cluster's stored control-plane placement (`Networking$subnetIds`), so the VPC a request
/// is judged against is the one the cluster was created over rather than anything the
/// request itself asserts.
///
/// Both questions are EC2's and both answers come from EC2: whether every id the request
/// named resolves at all ([`SUBNETS_ABSENT_MESSAGE`], decided exactly as [`violation`]
/// decides it, and reported FIRST — an id that names no subnet has no VPC to compare), and
/// which VPC each resolved subnet is in ([`SUBNETS_OUTSIDE_CLUSTER_VPC_MESSAGE`]). A VPC
/// comparison EC2 did not ground refuses nothing: an emulator with no EC2 to ask, an answer
/// this emulator could not read, or a cluster whose own subnets EC2 reports no VPC for
/// leaves the placement served, exactly as the module docs say of silence.
///
/// Both lists are bounded before they reach here — the request's by
/// [`super::stored_list_violation`], the cluster's by the maximum its own member's
/// documentation states when it was stored ([`super::control_plane_subnet_violation`]) — so
/// neither hop below is sized by a caller.
pub async fn placement_violation(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    subnet_ids: &[String],
    cluster_subnet_ids: &[String],
) -> Option<ValidationException> {
    let placed = match describe(ctx, region, subnet_ids).await {
        Reported::Subnets(reported) => {
            if let Some(refusal) = absent_violation(subnet_ids, &reported) {
                return Some(refusal);
            }
            reported
        }
        Reported::NoSuchSubnet => {
            return Some(service_validation(SUBNETS_ABSENT_MESSAGE.to_string()))
        }
        Reported::Unanswered => return None,
    };
    // The cluster's own subnets are asked about separately, so what EC2 answers about THEM
    // can only decide the VPC comparison: a control-plane subnet that has stopped resolving
    // says nothing about the subnets this request named.
    let Reported::Subnets(control_plane) = describe(ctx, region, cluster_subnet_ids).await else {
        return None;
    };
    let cluster_vpcs: HashSet<&str> = control_plane
        .values()
        .filter_map(|subnet| subnet.vpc_id.as_deref())
        .collect();
    if cluster_vpcs.is_empty() {
        return None;
    }
    let outside = placed
        .values()
        .filter_map(|subnet| subnet.vpc_id.as_deref())
        .any(|vpc| !cluster_vpcs.contains(vpc));
    outside.then(|| service_validation(SUBNETS_OUTSIDE_CLUSTER_VPC_MESSAGE.to_string()))
}

/// The refusal for a request naming an id EC2 ANSWERED with no subnet for, or `None` when
/// every id it named is in that answer.
///
/// EC2 reports one subnet per id it resolved, so an id it reported nothing for names no
/// subnet of the account — the same thing [`SUBNETS_ABSENT_MESSAGE`] says.
fn absent_violation(
    subnet_ids: &[String],
    reported: &HashMap<String, ReportedSubnet>,
) -> Option<ValidationException> {
    let unresolved = subnet_ids.iter().any(|id| !reported.contains_key(id));
    unresolved.then(|| service_validation(SUBNETS_ABSENT_MESSAGE.to_string()))
}

/// One subnet of the account, as Amazon EC2 reports it: everything this service reads off
/// EC2's answer, and nothing it invents. A member EC2 reported nothing for stays `None`.
#[derive(Debug, Clone, Default)]
struct ReportedSubnet {
    /// The VPC the subnet belongs to, which decides a placement inside a cluster.
    vpc_id: Option<String>,
    /// The subnet's IPv4 CIDR block, the range an interface's IPv4 address comes out of.
    cidr_block: Option<String>,
    /// The subnet's IPv6 CIDR block, the range an interface's IPv6 address comes out of.
    ipv6_cidr_block: Option<String>,
}

/// What EC2 answered about the subnet ids it was asked for.
enum Reported {
    /// EC2 answered: every id it resolved a subnet for, keyed by that subnet id. An id it
    /// reported no subnet for is absent from the map.
    Subnets(HashMap<String, ReportedSubnet>),
    /// EC2 reported that a value names no subnet of this account
    /// ([`SUBNET_ID_REFUSAL_PREFIX`]).
    NoSuchSubnet,
    /// Nothing was answered: there was nothing to ask, no Region label to ask in, or the hop
    /// could not be made or read (see the module docs). Grounds no refusal.
    Unanswered,
}

/// Ask EC2 about `subnet_ids` once, over the in-process callback, and report what it
/// answered.
///
/// `subnet_ids` is cloned into the call, so the caller must have bounded it; an EMPTY list is
/// [`Reported::Unanswered`] without a hop, because a `DescribeSubnets` that names no id
/// answers about EVERY subnet of the account, which is a question no request put.
async fn describe(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    subnet_ids: &[String],
) -> Reported {
    use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;

    if subnet_ids.is_empty() {
        return Reported::Unanswered;
    }
    // No Region label, so no endpoint to ask EC2 at: the same answer an unreachable EC2
    // gives, which grounds no refusal.
    let Some(client) = super::ec2_client::ec2_client(ctx, region) else {
        return Reported::Unanswered;
    };
    let answer = client
        .describe_subnets()
        .set_subnet_ids(Some(subnet_ids.to_vec()))
        .send()
        .await;
    let error = match answer {
        Ok(output) => {
            return Reported::Subnets(
                output
                    .subnets()
                    .iter()
                    .filter_map(|subnet| {
                        Some((
                            subnet.subnet_id()?.to_string(),
                            ReportedSubnet {
                                vpc_id: subnet.vpc_id().map(str::to_string),
                                cidr_block: subnet.cidr_block().map(str::to_string),
                                ipv6_cidr_block: subnet
                                    .ipv6_cidr_block_association_set()
                                    .iter()
                                    .find_map(|association| {
                                        association.ipv6_cidr_block().map(str::to_string)
                                    }),
                            },
                        ))
                    })
                    .collect(),
            )
        }
        Err(error) => error,
    };
    let code = error
        .as_service_error()
        .and_then(ProvideErrorMetadata::code)
        .unwrap_or_default();
    if !code.starts_with(SUBNET_ID_REFUSAL_PREFIX) {
        // At `warn`: a deployment where this hop fails is one where this gate does not run
        // at all, which is worth seeing, and it IS why a placement was not resolved.
        ::tracing::warn!(
            %region,
            error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            "the subnets a PCS create named could not be resolved against EC2"
        );
        return Reported::Unanswered;
    }
    Reported::NoSuchSubnet
}
