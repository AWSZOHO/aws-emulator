// SPDX-License-Identifier: CC0-1.0

//! Which of the account's Amazon EC2 instances are REGISTERED with Systems Manager as
//! managed nodes, and the node record that registration writes.
//!
//! A managed node is not created by any call of this service: "SSM Agent is preinstalled …
//! on Amazon Linux 2023" and an instance whose INSTANCE PROFILE lets the agent call
//! Systems Manager registers itself shortly after it boots — which is what makes it a
//! managed node, what `DescribeInstanceInformation` then reports `Online`, and what the
//! `AWS:InstanceInformation` inventory item of [`super::inventory`] is the projection of.
//! So the registration is derived here from the three components that OWN its evidence,
//! each read through its own state accessors rather than through a second copy of them:
//!
//! 1. **the instance** — Amazon EC2's own store
//!    (`ComAmazonawsEc2Amazonec2State::instances`): an instance exists, its guest's operating
//!    machine is up or coming up ([`is_up`]) and it carries the address, the host name, the
//!    type and the Availability Zone a node reports. An instance EC2 does not hold is no node here, and an instance it reports
//!    `stopped` or `terminated` is one "this operation does not return information for"
//!    (`DescribeInstanceInformation`), so the node it registered goes with it.
//! 2. **where the agent's credentials come from** — the association EC2 holds between the
//!    instance and an IAM instance profile (`iam_instance_profile_of_instance`), and failing
//!    that the role the Region's DEFAULT HOST MANAGEMENT CONFIGURATION names
//!    ([`super::default_host_management`], the setting `GetServiceSetting` reports): a
//!    configuration that names a role is what lets the agent on an instance carrying no
//!    instance profile register at all, and an instance that DOES carry one registers with
//!    that profile's role, whose credentials the machine itself holds. An instance with
//!    neither has no credential to register with.
//! 3. **what that role may do** — IAM's own records for the role the agent registers as: the
//!    role has to be one the service that acts as it can act as (its trust policy — Amazon
//!    EC2 for an instance profile's role, Systems Manager for the one a default host
//!    management configuration names,
//!    [`super::activation_role::HYBRID_REGISTRATION_PRINCIPAL`]), and its
//!    identity-based policies have to let the agent perform the call it registers with
//!    ([`REGISTRATION_ACTION`], which the AWS-managed `AmazonSSMManagedInstanceCore` policy
//!    grants). The documents come from IAM's own collection
//!    (`principal_policies`) and the decision from the tree's one evaluation of an IAM
//!    document ([`::service_common::iam_authorization`]), so this service and IAM's own
//!    authorizer cannot disagree about what a role allows. That role is also WHAT THE NODE
//!    REPORTS as its `IamRole`: "the role assigned to an Amazon EC2 instance configured with
//!    a Systems Manager Quick Setup host management configuration or the role assigned to an
//!    on-premises managed node … This call doesn't return the IAM role for *unmanaged*
//!    Amazon EC2 instances" (`InstanceInformation$IamRole`) — an instance that registered is
//!    a managed one, so the role whose credentials its agent registered with is reported,
//!    under the name IAM holds it by, which is the form a hybrid activation's node reports
//!    too (`CreateActivationRequest$IamRole` is a role NAME).
//! 4. **whether the agent can REACH the service** — the agent registers by CALLING Systems
//!    Manager over HTTPS, so the instance's security groups have to let that call out: "make
//!    sure that the security group … allows HTTPS (port 443) outbound traffic to the Systems
//!    Manager endpoints" (AWS Systems Manager User Guide, the agent's connectivity
//!    requirements). The decision is Amazon EC2's own reading of its rules
//!    ([`ComAmazonawsEc2Amazonec2State::security_groups_admit_outbound`]), so this service
//!    holds no second notion of what a group allows. An instance whose groups admit no such
//!    call never registers, and a node that HAS registered whose groups stop admitting it
//!    reports [`super::PING_STATUS_CONNECTION_LOST`] — it stays a managed node, which is what
//!    `DescribeInstanceInformation` reports for a node whose agent has stopped reporting,
//!    rather than vanishing.
//!
//! An instance whose role's policies this emulator cannot READ — an attachment of AWS's own
//! catalog whose document IAM holds nothing for — registers: refusing on evidence this
//! emulator does not have would withhold a node AWS manages, the same reading
//! [`super::identity_authorization`] takes of such an attachment for the caller's own
//! grants. A role whose documents ARE readable and allow nothing registers no node.
//!
//! What the node then reports about the AGENT in its guest — the build it is running and
//! whether that is the current release — is the build the AMI it was launched from bundles,
//! which is [`super::agent_releases`]'s own reading of the image's publication instants, and
//! what it reports about the OPERATING SYSTEM in that guest is the one that AMI holds, which
//! is [`super::node_platform`]'s reading of the image Amazon EC2 published.
//!
//! The node it registers IS that instance, so the row a describe serves names the same
//! machine Amazon EC2 does: its address, host name and id are the instance's
//! `PrivateIpAddress`, `PrivateDnsName` and instance id, and the resource it reports as its
//! SOURCE is that instance ([`SOURCE_TYPE_EC2_INSTANCE`]) — which is what lets a client join
//! Systems Manager's view of a machine to Amazon EC2's.
//!
//! ## What is written, and why a report may write it
//!
//! The agent is part of the MACHINE the launch starts — preinstalled in the image and started
//! by its guest — so the node it registers is there from the launch instant
//! ([`registered_at`]), whether or not anybody called in between: a client that launches an
//! instance and asks straight away is answered the node its agent registered, and the
//! `RegistrationDate` it reports is that launch's own instant. What the node's guest can be
//! made to DO still waits for that guest to come up: a command sent to a node whose operating
//! system has not come up is one its agent has not picked up, so its invocation stays
//! `Pending` until it has ([`super::commands::CommandInvocationRecord`]).
//! [`settle_registrations`] is what materialises the registrations the clock has already
//! made due: that write was owed at the same instant whether or not anybody called, which
//! is why a REPORTING operation of this service takes it before it reads the node store.
//! Nothing else about a node is rewritten afterwards — a registration happens once, and
//! what the agent reported then is what the record keeps — except the TAGS the node
//! reports, which are the instance's own tag set rather than a copy frozen at registration,
//! and the `PingStatus` it reports, which is whether the agent is reaching the service NOW.
//! A registration happening once is also what the machine ceasing to carry an instance
//! profile does NOT undo, nor the Region's default host management configuration being taken
//! away: a credential is what let the agent register, and what makes a node
//! unreachable is its instance's own lifecycle state (`SendCommand`'s `InvalidInstanceId`
//! names those states, and carrying no credential is none of them) — so an instance whose
//! profile is taken away while it runs is still the node it registered as, and what changes
//! is only what its guest's metadata service serves a program inside it. A role that
//! REFUSES the registration call is the other case, and withdraws the node: there the service
//! would refuse this agent's pings.
//! What the node store can hold this way is bounded by the instance store it is derived from
//! (Amazon EC2's own `MAX_STORED_INSTANCES`): at most one node per instance of that store,
//! per Region.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Instant, SystemTime};

use ::service_com_amazonaws_ec2_amazonec2::state as ec2;
use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;
use ::service_common::iam_authorization::{self as authorization, Decision};

use super::{ManagedNodeRecord, PING_STATUS_CONNECTION_LOST, PING_STATUS_ONLINE, RESOURCE_TYPE_EC2_INSTANCE};

/// The IAM action an agent registers its node with, and so the one a profile's role has to
/// allow for the instance to become a managed node: `ssm:UpdateInstanceInformation`
/// ("Actions defined by AWS Systems Manager", IAM Service Authorization Reference) — the
/// call the agent makes to report itself, and the permission the AWS-managed
/// `AmazonSSMManagedInstanceCore` policy exists to grant.
pub const REGISTRATION_ACTION: &str = "ssm:UpdateInstanceInformation";

/// The current agent build, named where this module's callers reach for it
/// (`InstanceInformation$AgentVersion`, pattern `^[0-9]{1,6}(\.[0-9]{1,6}){2,3}$`): the build a
/// node whose guest is up to date runs, and the one every node's build is compared against to
/// answer `InstanceInformation$IsLatestVersion`.
///
/// Which build a node actually reports is a fact of its GUEST — the release the image it was
/// launched from bundles ([`super::agent_releases`]) — so this is the newest of that series
/// rather than the version every node reports.
pub const SSM_AGENT_VERSION: &str = super::agent_releases::LATEST_AGENT_VERSION;

/// The service principal an instance profile's role has to trust for Amazon EC2 to act as
/// it on an instance's behalf, so that the agent on the instance has credentials at all.
pub const EC2_SERVICE_PRINCIPAL: &str = "ec2.amazonaws.com";

/// The protocol the agent reaches Systems Manager over, as a security group rule names one.
pub const AGENT_PROTOCOL: &str = "tcp";

/// The port it reaches it on: "allows HTTPS (port 443) outbound traffic to the Systems
/// Manager endpoints" (AWS Systems Manager User Guide) — the agent's calls are HTTPS, so
/// what the instance's groups have to let out is HTTPS.
pub const AGENT_ENDPOINT_PORT: u16 = 443;

/// The node status a registered node whose instance is running reports
/// (`InstanceProperty$InstanceState`, the `InstanceStatus` attribute of the
/// `AWS:InstanceInformation` inventory type): the agent is responding, which is the status
/// Systems Manager reports beside the `Stopped` and `Terminated` ones `GetInventory`
/// documents — states whose instances are not reported at all here, because
/// `DescribeInstanceInformation` "does not return information for nodes that are either
/// Stopped or Terminated".
pub const NODE_STATUS_ACTIVE: &str = "Active";

/// The `PlatformType` of a node running Windows (from the modelled enum,
/// `crate::ops::types::PLATFORM_TYPE_VALUES`), which is the platform of an instance whose
/// AMI declares `Image$Platform`.
pub const PLATFORM_TYPE_WINDOWS: &str = "Windows";

/// The `PlatformType` of a node running Linux (same enum): the platform of an instance
/// whose AMI declares no `Image$Platform` at all, which is how Amazon EC2 reports every
/// non-Windows image ("The value is `windows` for Windows AMIs; otherwise blank").
pub const PLATFORM_TYPE_LINUX: &str = "Linux";

/// The `SourceType` of a node whose source resource is an Amazon EC2 instance (from the
/// modelled enum, `crate::ops::types::SOURCE_TYPE_VALUES`): "the type of the source
/// resource" (`InstanceInformation$SourceType`) of a node registered by the agent on an
/// instance of this account, whose `SourceId` is that instance.
pub const SOURCE_TYPE_EC2_INSTANCE: &str = "AWS::EC2::Instance";

/// Materialise every managed-node registration of `region` the clock already owes, so a
/// read of the node store reports what was due whether or not anybody called.
///
/// Call it with NO guard of this service's store held: it reads Amazon EC2's and IAM's
/// stores and then writes this service's.
///
/// The two writes are the ones the clock owes: a node whose instance's guest has come up
/// ([`registered_at`]), whose profile lets the agent register and whose security groups
/// let the agent's own call reach the service is added, and a node
/// THIS projection registered whose instance no longer qualifies — gone, stopped or
/// terminated ([`is_up`]), or running as a profile whose role does not let the agent register
/// ([`Registration::Withdrawn`]) — is dropped, because `DescribeInstanceInformation` reports
/// no node for it. A node registered any other way (a
/// hybrid activation's) is left alone: its registration is not this instance's to withdraw.
///
/// What a registration is NOT withdrawn by is the machine ceasing to carry an instance
/// profile at all ([`Registration::Keeps`]): a profile is what let the agent register, and a
/// REGISTRATION HAPPENS ONCE — the documented states that make a node unreachable are its
/// instance's lifecycle states ("the managed node isn't in a valid state. Valid states are:
/// Running, Pending, Stopped, and Stopping", `SendCommand`'s `InvalidInstanceId`), and
/// carrying no credential is none of them. That is also the state a client takes a machine
/// to in order to WITHDRAW its credentials, and Run Command is how such a machine is looked
/// at and repaired — so the node stays, and what changes is what its guest's metadata
/// service serves a program inside it.
///
/// A node this projection already registered also has the TAGS it reports brought in line
/// with the instance's own, because they are the instance's tags rather than something the
/// registration froze: that is what a `tag:` target selects a node by and what Patch Manager
/// reads a node's patch group from — and the `PingStatus` it reports brought in line with
/// whether the agent can still reach the service ([`agent_reaches_service`]), because that
/// status IS whether the agent is reporting.
pub fn settle_registrations<Eng: Send + Sync + 'static>(engine: &Eng, region: &str) {
    let now = SystemTime::now();
    // The role this Region's Default Host Management Configuration names, which is what gives
    // the agent on an instance carrying no instance profile a credential to register with.
    // Read — and this service's guard given back again — before any other store is locked, so
    // no two of the three stores this settling reads are ever held at once.
    let default_host_role = registered_default_host_role(engine, region);
    let due = due_nodes(engine, region, now, default_host_role.as_deref());
    // What Amazon EC2 holds for the instances of this Region whose machine is NOT up, as the
    // `InstanceStatus` the inventory of a node they registered reports from now on
    // ([`left_the_fleet`]). Read before this service's store is locked, like every other read
    // of another service's.
    let left = left_the_fleet(engine, region);
    let Some(state) = super::service_state(engine) else {
        return;
    };
    let ids: BTreeSet<&str> = due
        .iter()
        .filter(|due| due.registration != Registration::Withdrawn)
        .filter_map(|due| due.node.node_id())
        .collect();
    let mut store = state.lock();
    // The nodes this walk withdraws whose instance is STOPPED or TERMINATED rather than gone
    // from Amazon EC2 or refused by its role: their inventory item survives the node, carrying
    // the state the instance reached ([`super::node_inventory_history`]).
    let mut retired: Vec<(String, &'static str)> = Vec::new();
    store.managed_nodes.retain(|(held_region, id), node| {
        let keeps = held_region != region
            || !node.registered_from_instance
            || ids.contains(id.as_str());
        if !keeps {
            if let Some(status) = left.get(id.as_str()) {
                retired.push((id.clone(), *status));
            }
        }
        keeps
    });
    for (id, status) in retired {
        store.retire_node_inventory(region, &id, status, now);
    }
    // And a machine that is back reports as the live node it registered again, so the item it
    // left behind is dropped.
    for id in ids.iter().copied() {
        store.resume_node_inventory(region, id);
    }
    for DueNode { node, registration } in due {
        let Some(id) = node.node_id().map(str::to_string) else {
            continue;
        };
        let ping_status = node.properties.ping_status.clone();
        let registered_before = store
            .registered_nodes_ever
            .contains(&(region.to_string(), id.clone()));
        match store.managed_node_mut(region, &id) {
            None => {
                // Registering is a CALL the agent makes with the credentials its instance
                // profile carries, so a node is created for an instance that could make it and
                // for no other: an instance whose agent has never reached the service has never
                // registered, and is reported as no node at all.
                //
                // An instance whose agent registered BEFORE is the other case, and the one a
                // restart produces: the node left the registry with its machine ("this
                // operation does not return information for nodes that are either Stopped or
                // Terminated") and the machine is up again, so the same managed node is
                // reported again — with its connection lost where the agent cannot reach the
                // service from there, exactly as a node that was never restarted reports it.
                // A node does not stop being a managed node because the machine it is on was
                // restarted while its network was closed.
                if registration == Registration::Registers
                    && (ping_status.as_deref() == Some(super::PING_STATUS_ONLINE)
                        || registered_before)
                {
                    store
                        .registered_nodes_ever
                        .insert((region.to_string(), id.clone()));
                    store.insert_managed_node(region, node);
                }
            }
            Some(held) if held.registered_from_instance => {
                // A registration happens once, so nothing else about the node is rewritten
                // — except the TAGS it reports, which are the instance's own: an instance
                // tagged after its agent registered carries that tag, and a tag only
                // Systems Manager holds for the node (`AddTagsToResource`) is left alone.
                //
                // A tag REMOVED from the instance is not reconciled: the two sources are
                // held in one map, so dropping what the instance no longer carries would
                // drop the tags Systems Manager holds of its own with it. Telling them
                // apart needs a per-tag source on the record, which is left to the change
                // that gives the node store one.
                for (key, value) in node.tags {
                    held.tags.insert(key, value);
                }
                // …and the PING STATUS, which is not a fact the registration froze either:
                // it is whether the agent is reaching the service now, so an instance whose
                // groups stopped letting its HTTPS call out reports `ConnectionLost`, and one
                // whose groups let it out again reports `Online` on its next ping. The
                // instant of that ping is left where it was: the ping that instant records is
                // one the agent made.
                held.properties.ping_status = ping_status;
            }
            Some(_) => {}
        }
    }
}

/// Where one instance stands with its registration at the instant the store is settled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Registration {
    /// The role its agent registers with lets it register the node: the instance has a
    /// credential — its instance profile, or the role the Region's default host management
    /// configuration names — and that role's policies allow [`REGISTRATION_ACTION`]
    /// ([`registration_role`], [`default_host_registration_role`]). Such an instance
    /// registers a node if it has none yet, and keeps the one it has.
    Registers,
    /// It has NO credential at all — no instance profile, and no role named for the Region's
    /// instances — so its agent has nothing to register with: nothing registers a node for
    /// it, and a node it ALREADY registered is kept. A
    /// machine does not stop being the managed node it registered as by ceasing to carry a
    /// credential — that is the state a client takes a machine to in order to withdraw its
    /// credentials, and Run Command is how such a machine is looked at and repaired.
    Keeps,
    /// Its agent's role does NOT let it register — a role whose policies refuse the call, one
    /// the service acting as it may not act as, or a profile carrying no role at all —
    /// so Systems Manager refuses this agent's pings: no node is registered for it, and a node
    /// this projection registered for it is withdrawn.
    Withdrawn,
}

impl Registration {
    /// Where an instance stands, given whether its agent has a CREDENTIAL at all and `role` as
    /// the role that credential lets it register with ([`registration_role`],
    /// [`default_host_registration_role`]).
    fn of(has_credential: bool, role: Option<&String>) -> Self {
        match (has_credential, role) {
            (false, _) => Self::Keeps,
            (true, Some(_)) => Self::Registers,
            (true, None) => Self::Withdrawn,
        }
    }
}

/// The instances of `region` whose MACHINE IS NOT UP, each with the `InstanceStatus` the
/// inventory of a node it registered reports from now on: [`NODE_STATUS_STOPPED`] for an
/// instance Amazon EC2 holds `stopped` or on its way there, and [`NODE_STATUS_TERMINATED`] for
/// one it holds `terminated` or on its way there.
///
/// The complement of the rows [`due_nodes`] answers, read off the same store by the same
/// reading of a state the clock already owes ([`is_up`]): between them they cover every
/// instance Amazon EC2 holds in this Region, so a node that leaves the registry leaves it with
/// the state its own instance reached.
///
/// A read of one other service's store and nothing else; the guard is released before it
/// answers.
fn left_the_fleet<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
) -> BTreeMap<String, &'static str> {
    let Some(ec2_state) = ec2::service_state(engine) else {
        return BTreeMap::new();
    };
    let store = ec2_state.lock();
    let settled = Instant::now();
    store
        .instances
        .values()
        .filter(|instance| ec2::region_of_zone_name(&instance.placement_az) == region)
        .filter(|instance| !is_up(instance, settled))
        .map(|instance| {
            let status = if settled_state(instance, settled).is_terminating() {
                super::node_inventory_history::NODE_STATUS_TERMINATED
            } else {
                super::node_inventory_history::NODE_STATUS_STOPPED
            };
            (instance.instance_id.clone(), status)
        })
        .collect()
}

/// One instance this endpoint has a node to decide about at `now`, with the node record its
/// agent registered — or would register.
struct DueNode {
    /// The node the instance's agent registered, or would register.
    node: ManagedNodeRecord,
    /// Where that instance stands with its registration ([`Registration`]).
    registration: Registration,
}

/// The instances `region` reports a node for at `now` ([`DueNode`]): one row per EC2
/// instance of that Region whose guest is up or coming up and whose registration has fallen
/// due.
///
/// `default_host_role` is the role the Region's Default Host Management Configuration names,
/// and `None` when it names none ([`registered_default_host_role`]): that role is what gives
/// the agent on an instance carrying NO instance profile a credential to register with.
///
/// A read of two other services' stores and nothing else; each guard is released before the
/// next is taken.
fn due_nodes<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    now: SystemTime,
    default_host_role: Option<&str>,
) -> Vec<DueNode> {
    let Some(ec2_state) = ec2::service_state(engine) else {
        // No Amazon EC2 store on this engine is no instance to register, so this endpoint
        // reports the nodes it holds and invents none.
        return Vec::new();
    };
    let candidates = {
        let store = ec2_state.lock();
        let settled = Instant::now();
        store
            .instances
            .values()
            .filter(|instance| ec2::region_of_zone_name(&instance.placement_az) == region)
            .filter(|instance| is_up(instance, settled))
            .filter(|instance| registered_at(instance) <= now)
            .map(|instance| ManagedInstance::of(&store, instance))
            .collect::<Vec<ManagedInstance>>()
    };
    if candidates.is_empty() {
        return Vec::new();
    }
    let Some(iam_state) = iam::service_state(engine) else {
        // No IAM store on this engine is no record of what a role may do, and a
        // grant this emulator cannot read is not evidence against the registration (see
        // the module docs), so every instance whose agent has a credential at all registers —
        // a profile-bearing one reporting no role, because which role the profile carries is
        // a fact only IAM holds, and one managed by the Region's configuration reporting the
        // role NAME that configuration itself holds.
        return candidates
            .into_iter()
            .map(|candidate| {
                match candidate.profile_arn {
                    // A profile-bearing instance registers, reporting no role: which role the
                    // profile carries is a fact only IAM holds, so the registration cannot be
                    // judged by a role at all here and is not withheld for want of one.
                    Some(_) => DueNode {
                        registration: Registration::Registers,
                        node: candidate.node(None),
                    },
                    // One carrying no profile stands or falls by the Region's configuration,
                    // which this service holds itself: the role NAME it names is the one such
                    // a node reports, and a Region naming none leaves the agent with no
                    // credential at all.
                    None => {
                        let role = default_host_role.map(str::to_string);
                        DueNode {
                            registration: Registration::of(role.is_some(), role.as_ref()),
                            node: candidate.node(role),
                        }
                    }
                }
            })
            .collect();
    };
    let iam_store = iam_state.lock();
    candidates
        .into_iter()
        .map(|candidate| {
            // WHICH credential the agent on this instance registers with: the instance
            // profile the machine itself carries, and failing that the role the Region's
            // Default Host Management Configuration names. A machine carrying a profile is
            // decided by THAT profile's role alone — those are the credentials its agent
            // holds, so a configuration naming a role neither adds to them nor stands in for
            // them.
            let (has_credential, role) = match candidate.profile_arn.as_deref() {
                Some(profile_arn) => (true, registration_role(&iam_store, profile_arn)),
                None => match default_host_role {
                    Some(role_name) => {
                        (true, default_host_registration_role(&iam_store, role_name))
                    }
                    None => (false, None),
                },
            };
            DueNode {
                registration: Registration::of(has_credential, role.as_ref()),
                node: candidate.node(role),
            }
        })
        .collect()
}

/// The role the Default Host Management Configuration of `region` names, or `None` when that
/// Region's configuration names none.
///
/// The setting IS the configuration: a register writes the role's name into
/// `/ssm/managed-instance/default-ec2-instance-management-role` and a deregister restores the
/// sentinel an unconfigured one holds, so what is read here is exactly what
/// `GetServiceSetting` reports and what those two operations wrote
/// ([`super::default_host_management`]).
///
/// A read of THIS service's own store; the guard is released before it answers, so the caller
/// holds nothing while it goes on to read another service's.
fn registered_default_host_role<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
) -> Option<String> {
    let state = super::service_state(engine)?;
    let setting =
        super::service_settings::definition(super::default_host_management::ROLE_SETTING_ID)?;
    let held = state.lock().service_setting(region, setting).value;
    super::default_host_management::is_registered(&held).then_some(held)
}

/// What one candidate instance carries into the node record it registers: the facts a
/// managed node reports about itself, read off Amazon EC2's own record of the instance.
#[derive(Debug, Clone)]
struct ManagedInstance {
    /// The instance id, which is the managed node's id.
    id: String,
    /// The ARN of the IAM instance profile the instance runs as, and `None` for an instance
    /// that runs as none — which is an instance whose agent has no credentials to register
    /// with, and the one way of ceasing to carry one that does not withdraw a node already
    /// registered ([`Registration::Keeps`]).
    profile_arn: Option<String>,
    /// When the registration fell due, which is when the node registered.
    registered_at: SystemTime,
    /// `InstanceInformation$PlatformType`, from the AMI the instance was launched from.
    platform_type: &'static str,
    /// `InstanceInformation$PlatformName` and `$PlatformVersion`: the operating system in the
    /// instance's guest, which is the one the image it was launched from holds
    /// ([`super::node_platform`]). `None` for an image whose name names no operating system
    /// this emulator can read.
    platform: Option<super::node_platform::GuestPlatform>,
    /// `InstanceInformation$AgentVersion`: the SSM Agent build this instance's guest holds,
    /// which is the release the AMI it was launched from bundles
    /// ([`super::agent_releases`]).
    agent_version: &'static str,
    /// `InstanceInformation$IPAddress`: the instance's private address.
    ip_address: String,
    /// `InstanceInformation$ComputerName`: "the fully qualified host name of the managed
    /// node", which is the instance's private DNS name.
    computer_name: String,
    /// `InstanceProperty$InstanceType`.
    instance_type: String,
    /// `InstanceProperty$KeyName`, for an instance launched with a key pair.
    key_name: Option<String>,
    /// `InstanceProperty$Architecture`.
    architecture: String,
    /// `InstanceProperty$LaunchTime`.
    launch_time: SystemTime,
    /// `InstanceProperty$AvailabilityZone`.
    availability_zone: String,
    /// The instance's own tags, which are the tags the managed node it registers carries:
    /// the node IS that instance, so a `tag:` target and a node's patch group are read off
    /// the tags the instance holds (`Target`: "you could specify `tag:ServerRole` … to run
    /// a command on instances that include EC2 tags of `ServerRole,WebServer`").
    tags: BTreeMap<String, String>,
    /// Whether the instance's security groups let the agent's own HTTPS call to the Systems
    /// Manager endpoints OUT ([`AGENT_ENDPOINT_PORT`]): an agent that cannot reach the
    /// service cannot register, and one that could and no longer can has stopped reporting.
    reaches_service: bool,
}

impl ManagedInstance {
    /// The candidate `instance` is.
    fn of(store: &ec2::ComAmazonawsEc2Amazonec2State, instance: &ec2::InstanceRecord) -> Self {
        let profile_arn = store
            .iam_instance_profile_of_instance(&instance.instance_id)
            .and_then(|profile| profile.arn);
        let platform_type = platform_type(store, instance);
        // The agent registered the node when the machine it is part of was launched.
        let registered_at = registered_at(instance);
        Self {
            id: instance.instance_id.clone(),
            profile_arn,
            registered_at,
            platform_type,
            platform: super::node_platform::guest_platform(
                platform_type,
                image_name(store, instance),
            ),
            agent_version: bundled_agent_version(store, instance, registered_at),
            ip_address: instance.private_ip.clone(),
            computer_name: instance.private_dns_name.clone(),
            instance_type: instance.instance_type.clone(),
            key_name: instance.key_name.clone(),
            architecture: instance.architecture.clone(),
            launch_time: instance.launch_time,
            availability_zone: instance.placement_az.clone(),
            tags: instance.tags.clone(),
            reaches_service: agent_reaches_service(store, instance),
        }
    }

    /// The node record this instance registered with.
    ///
    /// Every member is a fact of the instance or of the agent this emulator runs on it. The
    /// node's SOURCE is the instance itself — "the ID of the source resource"
    /// (`InstanceInformation$SourceId`) is the instance id and its type
    /// [`SOURCE_TYPE_EC2_INSTANCE`] — and the operating system it reports
    /// (`PlatformName`, `PlatformVersion`) is the one in the image it was launched from
    /// ([`super::node_platform`]). The members Systems Manager fills in for a node of another
    /// kind are left unset rather than invented: the `ActivationId` and `Name` of a hybrid
    /// activation's node, and the `SourceLocation` of one in a third-party cloud.
    ///
    /// `iam_role` is the name of the role the instance's instance profile carries, which is
    /// the role the node registered as and so what it reports as its own `IamRole`
    /// ([`registration_role`]); `None` only where which role that is cannot be read at all.
    ///
    /// The `PingStatus` is whether the agent is REPORTING: it registers, and goes on
    /// reporting itself, by calling the service, so a node whose instance lets that call out
    /// is `Online` and one whose instance does not has lost its connection
    /// ([`agent_reaches_service`]).
    fn node(self, iam_role: Option<String>) -> ManagedNodeRecord {
        // The id the node registers under is also the id of the resource it reports as its
        // source, so it is taken before the record is opened with it.
        let source_id = self.id.clone();
        // "The value of the EC2 `Name` tag associated with the node. If a `Name` tag hasn't
        // been applied to the node, this value is blank" (`InstanceProperty$Name`): read off
        // the instance's own tags — which ARE this node's tags — before they are moved onto
        // the record, so the name a client joins Systems Manager's view of a machine to
        // Amazon EC2's own by is the tag `DescribeInstances` reports.
        let name_tag = self.tags.get(EC2_NAME_TAG).cloned();
        let mut node =
            ManagedNodeRecord::registering(self.id, RESOURCE_TYPE_EC2_INSTANCE, self.registered_at);
        node.registered_from_instance = true;
        // "Indicates whether the latest version of SSM Agent is running on your Linux managed
        // node": the comparison of the build this node's guest holds with the newest release
        // this emulator publishes, so a node launched from an image that bundles an earlier
        // build reports that it is not running the latest one.
        node.is_latest_version = Some(super::agent_releases::is_latest(self.agent_version));
        // The tags of the node are the INSTANCE's own tags: it is the same resource, which
        // is why a tag target selects it and why Patch Manager reads a node's patch group
        // off them ([`super::patch_runs::PATCH_GROUP_TAG_KEYS`]).
        node.tags = self.tags;
        let reported = &mut node.properties;
        reported.agent_version = Some(self.agent_version.to_string());
        reported.iam_role = iam_role;
        reported.platform_type = Some(self.platform_type.to_string());
        if let Some(platform) = self.platform {
            reported.platform_name = Some(platform.name);
            reported.platform_version = platform.version;
        }
        // The node IS that instance, so the resource it reports as its source is the
        // instance: a client joining Systems Manager's view of a machine to Amazon EC2's own
        // reads the same id here that `DescribeInstances` reports.
        reported.source_id = Some(source_id);
        reported.source_type = Some(SOURCE_TYPE_EC2_INSTANCE.to_string());
        reported.ip_address = Some(self.ip_address);
        reported.computer_name = Some(self.computer_name);
        reported.instance_state = Some(NODE_STATUS_ACTIVE.to_string());
        reported.instance_type = Some(self.instance_type);
        reported.name = name_tag;
        // "The instance profile attached to the node. If an instance profile isn't attached to
        // the node, this value is blank" (`InstanceProperty$InstanceRole`): the profile
        // itself, named the way Amazon EC2 reports it on the instance
        // (`IamInstanceProfile$Arn`) — the ROLE that profile carries is the member beside it
        // (`$IamRole`), so the two name different resources rather than two spellings of one.
        reported.instance_role = self.profile_arn;
        reported.key_name = self.key_name;
        reported.architecture = Some(self.architecture);
        reported.launch_time = Some(crate::state::wire_instant(self.launch_time));
        reported.availability_zone = Some(self.availability_zone);
        reported.ping_status = Some(
            if self.reaches_service {
                PING_STATUS_ONLINE
            } else {
                PING_STATUS_CONNECTION_LOST
            }
            .to_string(),
        );
        node
    }
}

/// Whether the agent inside `instance`'s guest can REACH Systems Manager: the instance's
/// security groups let an HTTPS call out ([`AGENT_PROTOCOL`], [`AGENT_ENDPOINT_PORT`]).
///
/// The groups are the ones the instance's own interface carries
/// (`ComAmazonawsEc2Amazonec2State::instance_security_groups`) and the decision over their
/// rules is that service's own
/// ([`ec2::ComAmazonawsEc2Amazonec2State::security_groups_admit_outbound`]), so what a group
/// allows is read in ONE place for the whole emulator.
///
/// An instance Amazon EC2 reports in NO security group is one whose filter this emulator
/// holds nothing for, which is not evidence that the agent's call is blocked — the same
/// reading the module docs take of a grant that cannot be read — so its agent reaches the
/// service.
fn agent_reaches_service(
    store: &ec2::ComAmazonawsEc2Amazonec2State,
    instance: &ec2::InstanceRecord,
) -> bool {
    let group_ids: Vec<String> = store
        .instance_security_groups(instance)
        .into_iter()
        .filter_map(|group| group.group_id)
        .collect();
    group_ids.is_empty()
        || store.security_groups_admit_outbound(&group_ids, AGENT_PROTOCOL, AGENT_ENDPOINT_PORT)
}

/// The tag key whose value an instance's NAME is: "the value of the EC2 `Name` tag associated
/// with the node" (`InstanceProperty$Name`) is the value of the tag every console and client
/// names a resource by.
const EC2_NAME_TAG: &str = "Name";

/// The NAME Amazon EC2 published the image `instance` was launched from under, or `None` for
/// an instance launched from no image, from one this store no longer holds, or from one
/// published under no name — the same reading [`platform_type`] takes of an absent image.
fn image_name<'a>(
    store: &'a ec2::ComAmazonawsEc2Amazonec2State,
    instance: &ec2::InstanceRecord,
) -> Option<&'a str> {
    instance
        .image_id
        .as_deref()
        .and_then(|image_id| store.images.get(image_id))
        .and_then(|image| image.name.as_deref())
}

/// When the AGENT on `instance` registered its node: the instant the instance was launched.
///
/// The agent is part of the machine the launch starts — it is preinstalled in the image and
/// started by the guest — so nothing of this emulator's own stands between the launch and the
/// registration: AWS's own latency for it is however long the agent takes to come up and
/// reach the service (tens of seconds, which this emulator does not model), and a client
/// that launches an instance and asks straight away is answered the node its agent
/// registered rather than an empty list.
///
/// Derived from the stored launch instant rather than from the clock, so it is the same
/// instant on every read — which is what lets the node record report one `RegistrationDate`
/// however often it is materialised, and keeps that date where it was when the guest
/// restarts (a registration happens once).
///
/// What the node's guest can be made to DO still waits for that guest: a command sent to a
/// node whose operating system has not come up yet is one its agent has not picked up, so the
/// invocation of it stays `Pending` until it has ([`super::commands`]).
fn registered_at(instance: &ec2::InstanceRecord) -> SystemTime {
    instance.launch_time
}

/// Whether Amazon EC2 holds `instance` in a state whose machine is up or coming up.
///
/// "This operation does not return information for nodes that are either Stopped or
/// Terminated" (`DescribeInstanceInformation`), and an instance on its way to one of those
/// (`stopping`, `shutting-down`) is one whose operating system is going down with it. What is
/// left is an instance that is `running` and one that is `pending` — "the instance is
/// preparing to enter the running state", which is the machine coming up with the agent in
/// it — so a node is reported for those and for no other.
///
/// The state is the one that service owes the instance at `settled`: an instance whose move
/// to `running` has already fallen due IS running, whether or not anybody has called Amazon
/// EC2 since — materialising it is that service's own write, not this one's, so the state
/// is derived here rather than written.
fn is_up(instance: &ec2::InstanceRecord, settled: Instant) -> bool {
    matches!(
        settled_state(instance, settled),
        ec2::InstanceStateName::Running | ec2::InstanceStateName::Pending
    )
}

/// The state Amazon EC2 OWES `instance` at `settled`: the state a move whose due instant has
/// passed takes it to, and the state it is held in otherwise.
///
/// Materialising that move is Amazon EC2's own write, not this service's, so the state is
/// derived here rather than written — which is what lets both readings of an instance's
/// lifecycle in this module ([`is_up`] and [`left_the_fleet`]) answer from one derivation.
fn settled_state(instance: &ec2::InstanceRecord, settled: Instant) -> ec2::InstanceStateName {
    match instance.pending_transition.as_ref() {
        Some(pending) if pending.due_at <= settled => pending.to,
        _ => instance.state,
    }
}

/// The SSM Agent build the guest of `instance` holds, for a node registering at
/// `registered_at`: the release bundled in the AMI it was launched from, which is the build
/// that was current when Amazon last published that image
/// ([`super::agent_releases::last_published_at`]).
///
/// An instance whose image this emulator no longer holds reports the CURRENT build: the image
/// record is the only place the publication instants live, and an image can be deregistered
/// after an instance was launched from it, so nothing is left to say the guest is behind — the
/// same reading [`platform_type`] takes of an absent image.
fn bundled_agent_version(
    store: &ec2::ComAmazonawsEc2Amazonec2State,
    instance: &ec2::InstanceRecord,
    registered_at: SystemTime,
) -> &'static str {
    let Some(image) = instance
        .image_id
        .as_deref()
        .and_then(|image_id| store.images.get(image_id))
    else {
        return super::agent_releases::LATEST_AGENT_VERSION;
    };
    let published_at = super::agent_releases::last_published_at(
        image.creation_date.as_deref(),
        image.deprecation_time.as_deref(),
        registered_at,
    );
    super::agent_releases::version_current_at(published_at, registered_at)
}

/// The `PlatformType` of the node `instance` registers: the platform of the AMI it was
/// launched from, which Amazon EC2 records as `Image$Platform` — "the value is `windows`
/// for Windows AMIs; otherwise blank".
///
/// An instance whose image this emulator no longer holds reports the non-Windows platform
/// its absent image would have: the image record is the only place that fact lives, and an
/// image can be deregistered after an instance was launched from it.
fn platform_type(
    store: &ec2::ComAmazonawsEc2Amazonec2State,
    instance: &ec2::InstanceRecord,
) -> &'static str {
    let windows = instance
        .image_id
        .as_deref()
        .and_then(|image_id| store.images.get(image_id))
        .and_then(|image| image.platform.as_deref())
        .is_some_and(|platform| platform.eq_ignore_ascii_case(ec2::IMAGE_PLATFORM_WINDOWS));
    if windows {
        PLATFORM_TYPE_WINDOWS
    } else {
        PLATFORM_TYPE_LINUX
    }
}

/// The NAME of the role an agent on an instance running as the instance profile
/// `profile_arn` names registers its node as — IAM holds the profile, it carries a role
/// Amazon EC2 may act as, and that role's identity-based policies allow
/// [`REGISTRATION_ACTION`] — or `None` when that profile lets the agent register no node at
/// all.
///
/// The name is the one IAM holds the role by rather than its ARN or its path: that is what a
/// managed node reports in `IamRole`, and what a filter on that key is matched against.
///
/// The collection of a role's documents is IAM's own
/// (`principal_policies`) and the decision over them is the tree's one evaluation of an IAM
/// document, so what a role allows here is what IAM's own authorizer would say. IAM's order:
/// an explicit `Deny` in a document that CAN be read withholds the registration whatever
/// else the role carries; otherwise a grant is needed, which a role carrying an attachment
/// this emulator holds no document for has by definition (see the module docs).
fn registration_role(
    store: &iam::ComAmazonawsIamAwsidentitymanagementv20100508State,
    profile_arn: &str,
) -> Option<String> {
    let name = ::service_common::iam_role::instance_profile_name(profile_arn)?;
    // A profile IAM holds no record of carries no role, so nothing says the agent may
    // register — the same position an instance with no profile at all is in.
    let profile = store.instance_profiles.get(&iam::name_key(name))?;
    // "An instance profile can contain only one role" (`AddRoleToInstanceProfile`), so the
    // first role key is the one the instance runs as, and Amazon EC2 is the service that acts
    // as it on the instance's behalf.
    let role_key = profile.role_keys.first()?;
    held_role_registration_name(store, role_key, EC2_SERVICE_PRINCIPAL)
}

/// The NAME of the role an agent on an instance carrying NO instance profile registers its
/// node as, for a Region whose Default Host Management Configuration names `role_name` — or
/// `None` when IAM's record of that role lets the agent register no node at all.
///
/// The configuration is what stands in for an instance profile: "the role assigned to an
/// Amazon EC2 instance configured with a Systems Manager Quick Setup host management
/// configuration" is what such a node reports as its `IamRole`
/// (`InstanceInformation$IamRole`), so the name answered here is the one IAM holds that role
/// by, exactly as it is for a profile's role.
///
/// Systems Manager is the service that acts as this role
/// ([`super::activation_role::HYBRID_REGISTRATION_PRINCIPAL`], the principal every role this
/// service acts under has to admit), so that is the trust the role is held to; what its
/// policies have to allow is the same [`REGISTRATION_ACTION`] a profile's role does.
///
/// A role IAM holds NO record of — the one Systems Manager keeps in the reserved path for a
/// service-managed registration is one such — is a grant this emulator cannot read rather
/// than evidence against the registration (see the module docs), so the agent registers under
/// the name the configuration itself holds — but only where that value IS a role name: the
/// setting takes "the name of an IAM role"
/// (`UpdateServiceSettingRequest$SettingValue`), and a value carrying a path or an ARN segment
/// names no role of this account this service could act as, so no node registers under it.
fn default_host_registration_role(
    store: &iam::ComAmazonawsIamAwsidentitymanagementv20100508State,
    role_name: &str,
) -> Option<String> {
    let role_key = iam::name_key(role_name);
    if !store.roles.contains_key(&role_key) {
        return (!role_name.contains([':', '/'])).then(|| role_name.to_string());
    }
    held_role_registration_name(
        store,
        &role_key,
        super::activation_role::HYBRID_REGISTRATION_PRINCIPAL,
    )
}

/// The NAME an agent registers its node as for the role IAM holds under `role_key`, or `None`
/// when that role lets it register none: the role has to admit `trusted_principal` the assume
/// (so the service acting as it can hand the agent credentials at all) and its
/// identity-based policies have to allow [`REGISTRATION_ACTION`].
///
/// The ONE reading of what a role lets an agent do, so the role an instance profile carries
/// and the one a Region's default host management configuration names are judged alike.
fn held_role_registration_name(
    store: &iam::ComAmazonawsIamAwsidentitymanagementv20100508State,
    role_key: &str,
    trusted_principal: &str,
) -> Option<String> {
    let role = store.roles.get(role_key)?;
    let admits_the_service = role
        .assume_role_policy_document
        .as_deref()
        .and_then(|document| {
            ::service_common::iam_trust_policy::admits_service_principal(
                document,
                trusted_principal,
            )
        })
        // A trust document this emulator cannot read is no evidence that the service may not
        // act as the role, the same reading the grants below take of an unreadable one.
        .is_none_or(|admits| admits);
    if !admits_the_service {
        return None;
    }
    let policies = store.principal_policies(&role.arn)?;
    let request = authorization::Request::new(
        REGISTRATION_ACTION,
        super::identity_authorization::ANY_RESOURCE,
        &[],
    );
    let registers = match authorization::identity_decision(&policies.documents, &request) {
        Decision::Allowed => true,
        Decision::Denied => false,
        // An attachment the collection resolved no document for is an entry of AWS's own
        // catalog this emulator does not carry: a grant it cannot read.
        Decision::NotStated => !policies.uncarried.is_empty(),
    };
    registers.then(|| role.role_name.clone())
}
