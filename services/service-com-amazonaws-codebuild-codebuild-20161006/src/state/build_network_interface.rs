// SPDX-License-Identifier: CC0-1.0

//! The elastic network interface a build of a VPC-configured project RUNS ON, as Amazon VPC
//! holds it.
//!
//! # The rule this module implements
//!
//! `Project$vpcConfig` "enables CodeBuild to access resources in an Amazon VPC", and a build
//! that runs with one reports `Build$networkInterface` — "Describes a network interface", with
//! `subnetId` "the ID of the subnet" and `networkInterfaceId` "the ID of the network
//! interface". A build reaches the resources of that VPC only from INSIDE it, which takes an
//! interface in one of the subnets the configuration names, so:
//!
//! * a build of a project that carries a `vpcConfig` is given an interface in one of
//!   `vpcConfig.subnets`, carrying the groups `vpcConfig.securityGroupIds` names, when it is
//!   admitted onto a machine — the instant its environment is provisioned, before any command
//!   of it runs;
//! * from then on the build REPORTS that interface: the subnet it sits in and its id, which
//!   stay on the build's record for as long as the record exists, so a client auditing where a
//!   build ran reads them off a build that has long finished;
//! * the interface is torn down once the build has FINISHED, because nothing of that build
//!   runs in the VPC any more — which is what frees the address it held, and with it the
//!   subnet and the security groups a client tears down after its builds.
//!
//! A build whose project carries no `vpcConfig`, or one whose configuration names no subnet,
//! runs on no interface of a VPC and reports none: there is nothing to create it in.
//!
//! # Why the interface is Amazon VPC's record and not a copy here
//!
//! The interface is an Amazon VPC resource, so it is created in the Amazon EC2 store of the
//! SAME shared engine, through that store's own one writer seam
//! (`ComAmazonawsEc2Amazonec2State::insert_network_interface`) rather than assembled here: the
//! id a build reports is then one that service's own `DescribeNetworkInterfaces` resolves, in
//! that subnet, the private address it holds leaves that subnet's pool while the build runs,
//! and the security groups it carries are groups a delete refuses to take away under it. The
//! id, the MAC address, the private DNS name and the `in-use` status are that service's own to
//! derive, which is why none of them is written here.
//!
//! An emulator with no Amazon EC2 mounted, or a configuration naming a subnet that service
//! holds no record of, leaves the build reporting NO interface rather than naming one that does
//! not exist.
//!
//! LOCK ORDER: the pass below takes this store's lock, releases it, takes the Amazon EC2
//! store's, releases that, and then takes this one's again to record what Amazon VPC created —
//! so no two store locks are ever held at once, the same contract every other cross-service
//! step of this crate keeps ([`super::build_metrics`]).

use ::service_com_amazonaws_ec2_amazonec2::ops::types::{
    GroupIdentifier, NetworkInterfaceAttachment,
};
use ::service_com_amazonaws_ec2_amazonec2::state as ec2;
use ::service_com_amazonaws_ec2_amazonec2::ComAmazonawsEc2Amazonec2State;

use super::ComAmazonawsCodebuildCodebuild20161006State;
use crate::ops::types::NetworkInterface;

/// `NetworkInterface$RequesterId` of an interface AWS CodeBuild created to run a build of the
/// account in its VPC: the service's own alias, which is also what makes the interface one
/// "being managed by Amazon Web Services" (`NetworkInterface$RequesterManaged`) and therefore
/// one no caller may delete while the build still holds it — the teardown order AWS documents
/// for a VPC-connected project.
pub const INTERFACE_REQUESTER: &str = "amazon-codebuild";

/// The device index a build's interface is attached at. Index 0 is the primary interface of a
/// host; the interface the build's own container is given is the one beside it.
const INTERFACE_DEVICE_INDEX: i32 = 1;

/// What ONE build needs created in Amazon VPC: the build it is for and the configuration its
/// project runs with.
///
/// Collected under this store's lock
/// ([`ComAmazonawsCodebuildCodebuild20161006State::build_interfaces_awaiting_allocation`]) and
/// answered against the Amazon EC2 store under that store's own, so no two locks are held at
/// once.
#[derive(Debug, Clone)]
pub struct PendingBuildInterface {
    /// The id this store keys the build by, which is the id the build reports.
    pub build_id: String,
    /// The subnets `vpcConfig` names, in the order it names them: the interface goes in one of
    /// them.
    pub subnets: Vec<String>,
    /// The security groups `vpcConfig` names, which govern that interface.
    pub security_group_ids: Vec<String>,
}

/// Create in Amazon VPC the interface every admitted build of a VPC-configured project is owed,
/// and delete the ones whose builds have finished.
///
/// Called with NO guard of this service's store held, from the pass every operation that reads
/// or decides on a build takes ([`super::build_run::settle_due_builds`]) — straight after the
/// builds a machine is free for have been admitted, because CodeBuild provisions the build's
/// environment, and with it the interface it reaches its VPC through, before any command of the
/// build runs; and again once that pass has recorded what the runs it performed answered, so a
/// build this very call finished has given its interface back before the call reports it
/// complete.
///
/// `region` is the Region the build is in, which the interface's DNS names are built for.
pub fn settle_build_network_interfaces<Eng: Send + Sync + 'static>(
    engine: &Eng,
    state: &::engine::ServiceState<ComAmazonawsCodebuildCodebuild20161006State>,
    region: &str,
) {
    let (pending, released) = {
        // ONE critical section: the builds this pass will create an interface for are CLAIMED
        // here, under the same guard the pending list is read under
        // ([`ComAmazonawsCodebuildCodebuild20161006State::claim_build_interface_allocations`]) —
        // the way a build's RUN is claimed before it is performed
        // ([`super::ComAmazonawsCodebuildCodebuild20161006State::due_builds`]). Without it two
        // calls arriving together would both find the same build pending and create TWO
        // interfaces for it, of which only the second could ever be given back: the first would
        // hold one of the subnet's addresses, and keep the project's security groups
        // undeletable, for as long as the emulator ran.
        let mut store = state.lock();
        let released = store.build_interfaces_awaiting_release();
        let pending = store.claim_build_interface_allocations();
        (pending, released)
    };
    if pending.is_empty() && released.is_empty() {
        return;
    }
    let Some(ec2_state) = ec2::service_state(engine) else {
        // Nothing can be created or deleted in a deployment with no Amazon VPC to hold an
        // interface, so every claim this pass took is given back rather than left standing: the
        // builds are owed their interface again the moment such a store is there.
        let mut store = state.lock();
        for wanted in &pending {
            store.give_back_build_interface_claim(&wanted.build_id);
        }
        return;
    };
    // What each claim came to, resolved in the SAME pass it was taken in: this function makes no
    // await, so nothing can drop it between the claim and its resolution below.
    let allocated: Vec<(String, Option<NetworkInterface>)> = {
        let mut ec2_store = ec2_state.lock();
        // The interfaces of builds that have finished go first, so the addresses they held are
        // back in their subnets before this pass takes one for a build that is starting.
        for (_, network_interface_id) in &released {
            ec2_store.remove_network_interface(network_interface_id);
        }
        pending
            .iter()
            .map(|wanted| {
                (
                    wanted.build_id.clone(),
                    allocate_interface(&mut ec2_store, wanted, region),
                )
            })
            .collect()
    };
    let mut store = state.lock();
    for (build_id, interface) in allocated {
        match interface {
            Some(interface) => store.record_build_interface(&build_id, interface),
            // Amazon VPC created nothing for this build, so its claim is given back and the
            // next pass asks again — a subnet that is full now may not be later.
            None => store.give_back_build_interface_claim(&build_id),
        }
    }
    for (build_id, _) in &released {
        store.record_released_build_interface(build_id);
    }
}

/// Create ONE build's interface in Amazon VPC and answer what the build reports for it —
/// `None` when it could not be created at all: no subnet of the configuration is one that
/// store holds, none of them has a free address, or its interface store is full.
///
/// Everything about the interface comes off the configuration and the subnet it names: the
/// subnet's VPC, zone and CIDR block, and the groups the configuration names (or, for a
/// configuration naming none, the VPC's own default group, which is the group such a build runs
/// under). The subnets are tried in the order the configuration names them, so a configuration
/// whose first subnet is full still gets the build onto one of its subnets — which is what "one
/// of the subnets in your VPC" means.
fn allocate_interface(
    ec2_store: &mut ComAmazonawsEc2Amazonec2State,
    wanted: &PendingBuildInterface,
    region: &str,
) -> Option<NetworkInterface> {
    for subnet_id in &wanted.subnets {
        if !ec2_store.has_network_interface_capacity() {
            return None;
        }
        // What the SUBNET decides about the interface, read off that record before anything is
        // taken: a subnet this store holds none of names nowhere to put the interface, so the
        // next subnet of the configuration is tried instead.
        let Some(subnet) = ec2_store.subnets.get(subnet_id) else {
            continue;
        };
        let vpc_id = subnet.vpc_id.clone().unwrap_or_default();
        let availability_zone = subnet.availability_zone.clone().unwrap_or_default();
        let availability_zone_id = subnet
            .availability_zone_id
            .clone()
            .or_else(|| ec2::zone_id_for_zone_name(&availability_zone))
            .unwrap_or_default();
        let Some(cidr_block) = subnet.cidr_block.clone() else {
            continue;
        };
        // The address the interface holds comes out of its SUBNET, taken from the one pool
        // every address of that store is drawn from, so nothing else in the account can be
        // handed the address this build's traffic comes from.
        let Some(private_ipv4_address) = ec2_store.mint_private_ip_in_cidr(&vpc_id, &cidr_block)
        else {
            continue;
        };
        let groups: Vec<GroupIdentifier> = if wanted.security_group_ids.is_empty() {
            ec2_store
                .default_security_group_of_vpc(&vpc_id)
                .into_iter()
                .collect()
        } else {
            wanted
                .security_group_ids
                .iter()
                .map(|group| {
                    ec2_store.group_identifier_of(Some(vpc_id.as_str()), Some(group.as_str()), None)
                })
                .collect()
        };
        let attachment = NetworkInterfaceAttachment {
            attach_time: Some(ec2::system_time_to_date_time(::std::time::SystemTime::now())),
            // The attachment id is of the SERVICE-MANAGED kind: no instance of the account
            // holds this interface, the build's own container does, so the id's own form tells
            // a caller reading the inventory that the attachment is not one it may take down.
            attachment_id: Some(
                ec2_store.next_id(ec2::SERVICE_NETWORK_INTERFACE_ATTACHMENT_ID_PREFIX),
            ),
            // The interface CodeBuild creates for a build is torn down with that build.
            delete_on_termination: Some(true),
            device_index: Some(INTERFACE_DEVICE_INDEX),
            network_card_index: Some(0),
            // No instance holds it: the build container it serves does, and AWS CodeBuild is
            // the owner of that attachment.
            instance_id: None,
            instance_owner_id: Some(INTERFACE_REQUESTER.to_string()),
            status: Some(ec2::ATTACHMENT_STATUS_ATTACHED.to_string()),
            // ENA Express is a setting of an attachment something asked for; this asks for
            // none.
            ena_srd_specification: None,
            ena_queue_count: None,
        };
        let stored = ec2_store.insert_network_interface(ec2::NetworkInterfaceSpec {
            subnet_id: subnet_id.clone(),
            vpc_id: vpc_id.clone(),
            availability_zone,
            availability_zone_id,
            region: region.to_string(),
            // AWS reports an empty description for an interface nothing described.
            description: String::new(),
            interface_type: ec2::NETWORK_INTERFACE_TYPE_INTERFACE.to_string(),
            private_ip_addresses: vec![private_ipv4_address.clone()],
            groups,
            attachment: Some(attachment),
            // CodeBuild created it to run a build of the account, so CodeBuild manages it.
            requester: Some(INTERFACE_REQUESTER.to_string()),
            // Nothing here asks for IPv6 space or tags the interface.
            ..Default::default()
        });
        let Some(network_interface_id) = stored else {
            // Nothing was stored, so the address this attempt took goes back to the subnet it
            // came out of rather than staying held by an interface that does not exist.
            ec2_store.release_private_ips(&vpc_id, &[private_ipv4_address]);
            return None;
        };
        return Some(NetworkInterface {
            subnet_id: Some(subnet_id.clone()),
            network_interface_id: Some(network_interface_id),
        });
    }
    None
}

impl ComAmazonawsCodebuildCodebuild20161006State {
    /// CLAIM every build that is owed an interface in Amazon VPC, and answer what each one needs
    /// created: a build that has been ADMITTED onto a machine, has not finished, runs with a
    /// `vpcConfig` naming at least one subnet, and has no interface claimed or held for it yet.
    ///
    /// The claim is the entry this store keeps for that build
    /// ([`Self::build_network_interfaces`], carrying no id until there is one), so a build
    /// claimed here is not offered to the next caller: two calls that arrive together create ONE
    /// interface for one build. The caller MUST resolve every claim it takes, with
    /// [`Self::record_build_interface`] for an interface Amazon VPC created and
    /// [`Self::give_back_build_interface_claim`] for one it did not — the same contract the
    /// claim on a build's RUN has ([`Self::release_claimed_run`]).
    ///
    /// A pass over the build map, which is bounded by the store's own build ceiling, so what
    /// one call costs follows what the store HOLDS rather than anything in a request.
    pub fn claim_build_interface_allocations(&mut self) -> Vec<PendingBuildInterface> {
        let claimed: Vec<PendingBuildInterface> = self
            .builds
            .iter()
            .filter(|(id, stored)| {
                stored.run_claimed
                    && !stored.build.build_complete
                    && stored.build.network_interface.is_none()
                    && !self.build_network_interfaces.contains_key(id.as_str())
            })
            .filter_map(|(id, stored)| {
                let configuration = stored.build.vpc_config.as_ref()?;
                let subnets: Vec<String> = configuration
                    .subnets
                    .clone()
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|subnet| !subnet.is_empty())
                    .collect();
                if subnets.is_empty() {
                    return None;
                }
                Some(PendingBuildInterface {
                    build_id: id.clone(),
                    subnets,
                    security_group_ids: configuration
                        .security_group_ids
                        .clone()
                        .unwrap_or_default()
                        .into_iter()
                        .filter(|group| !group.is_empty())
                        .collect(),
                })
            })
            .collect();
        for wanted in &claimed {
            self.build_network_interfaces
                .insert(wanted.build_id.clone(), None);
        }
        claimed
    }

    /// Give the claim on the build `build_id`'s interface BACK, because Amazon VPC created none:
    /// the build is owed one again, which the next pass asks for.
    pub fn give_back_build_interface_claim(&mut self, build_id: &str) {
        if self
            .build_network_interfaces
            .get(build_id)
            .is_some_and(Option::is_none)
        {
            self.build_network_interfaces.remove(build_id);
        }
    }

    /// Every interface Amazon VPC still holds for a build of this store that has no further
    /// use for it, as the build it was created for and the interface's id.
    ///
    /// A build that has FINISHED runs nothing in the VPC any more, so the interface it ran on is
    /// owed its delete from the instant the build's record reports it complete — a client that
    /// polls the build until it is done and then takes its network down finds the interface
    /// gone, which is the teardown order AWS documents for a VPC-connected project. An interface
    /// held for a build this store no longer holds — one a `BatchDeleteBuilds` took away — is
    /// owed the delete on the id alone: there is no record left to read anything off, and an
    /// interface left behind would hold its subnet's address and keep its security groups
    /// undeletable for as long as the emulator runs.
    ///
    /// An entry carrying no id yet is a claim another pass is still resolving
    /// ([`Self::claim_build_interface_allocations`]), which names no interface to delete.
    pub fn build_interfaces_awaiting_release(&self) -> Vec<(String, String)> {
        self.build_network_interfaces
            .iter()
            .filter(|(build_id, _)| match self.builds.get(build_id.as_str()) {
                Some(stored) => stored.build.build_complete,
                None => true,
            })
            .filter_map(|(build_id, network_interface_id)| {
                Some((build_id.clone(), network_interface_id.clone()?))
            })
            .collect()
    }

    /// Record the interface Amazon VPC created for the build `build_id`, which is what that
    /// build reports from now on.
    ///
    /// Written onto the record every reader sees AND onto the record the build's own run is
    /// waiting to become ([`super::ExecutingRun`]): a build that is executing reaches that
    /// record when its commands' time is up, so an interface recorded while it runs is still
    /// the one the finished build reports.
    ///
    /// The interface is recorded as HELD before the build's own record is touched, so an
    /// interface created for a build that has meanwhile gone — one a `BatchDeleteBuilds` took
    /// away while its run was in flight — is still one a later pass tears down rather than one
    /// nothing in this store knows about.
    pub fn record_build_interface(&mut self, build_id: &str, interface: NetworkInterface) {
        if let Some(network_interface_id) = interface.network_interface_id.clone() {
            self.build_network_interfaces
                .insert(build_id.to_string(), Some(network_interface_id));
        }
        let Some(stored) = self.builds.get_mut(build_id) else {
            return;
        };
        if let Some(executing) = stored.executing.as_mut() {
            executing.finished.network_interface = Some(interface.clone());
        }
        stored.build.network_interface = Some(interface);
    }

    /// Record that the interface held for the build `build_id` has been deleted in Amazon VPC,
    /// so no later pass asks for it to be deleted again.
    ///
    /// The build goes on REPORTING the interface it ran on: `Build$networkInterface` is where
    /// that build ran, which stays true of a finished build, and is what a client correlating a
    /// build with the traffic it produced reads off the record afterwards.
    pub fn record_released_build_interface(&mut self, build_id: &str) {
        self.build_network_interfaces.remove(build_id);
    }
}
