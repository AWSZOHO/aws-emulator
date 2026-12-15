// SPDX-License-Identifier: CC0-1.0

//! Whether a request was made BY the managed node it names — the question the operations
//! Systems Manager serves to a node's own agent ask, and nobody else can answer for them.
//!
//! # Why an operation asks
//!
//! A few of this service's calls are not made by a client at all: they are made by the agent
//! inside a managed node, with that node's own credentials, about that node. The patch
//! snapshot read says so outright — "This API is primarily used by the AWS-RunPatchBaseline
//! Systems Manager document … If you run the command locally, such as with the Command Line
//! Interface (CLI), the system attempts to use your local Amazon Web Services credentials and
//! the operation fails" (`GetDeployablePatchSnapshotForInstance`) — so a caller presenting any
//! other identity is refused rather than served another node's snapshot.
//!
//! # How a node's own identity is recognised
//!
//! A node acts as the IAM role it registered with, in a session NAMED FOR THE NODE: the
//! credentials published to an Amazon EC2 instance's guest are a session of its instance
//! profile's role whose name is the instance id
//! (`service_com_amazonaws_ec2_amazonec2::state::instance_role_credentials`), and a hybrid
//! machine registers under the role its activation names
//! (`CreateActivationRequest$IamRole`) with the `mi-` id it was given.
//!
//! Speaking for that role is NOT enough, though, because a role can be assumed from anywhere:
//! a client that can call `sts:AssumeRole` on the node's own role can name its session after
//! the node and would then be indistinguishable from it. What a node's agent holds that
//! nobody else does is THE CREDENTIAL ITSELF — the session published inside that machine — so
//! where this emulator publishes one, the request has to be signed with it
//! (`instance_role_credentials::published_access_key_id`, read by access key id, which is
//! where every service reads WHO made a call). A node this emulator publishes no credential
//! inside — a hybrid machine, whose agent credentials come from its activation and which this
//! endpoint mints none for — is identified by what the node store does hold: the role it
//! reports registering as (`InstanceInformation$IamRole`) and a session named for its id.
//! Either way the facts are the stored node's and the caller's, never the request body's, so
//! naming a node in the body proves nothing.
//!
//! This decision is NOT the IAM one: whether the caller's policies allow the action is
//! [`super::identity_authorization`], asked first and about every caller. What is asked here
//! is who the caller IS, which no policy can grant. The two are therefore refused in different
//! words: an identity-based refusal carries IAM's "is not authorized to perform" sentence,
//! while this one carries Systems Manager's own ([`not_the_node_message`]), so a caller can
//! tell a policy that denies the call from credentials that are not the node's — the first is
//! resolved by widening a policy and the second never is.

use ::std::time::SystemTime;

use ::service_com_amazonaws_ec2_amazonec2::state as ec2_store;
use ::service_common::iam_role;

use super::ManagedNodeRecord;

/// Whether the request this `caller_arn` speaks for, signed with the credential
/// `access_key_id` names, was made by the node `node` — as the module docs read that.
///
/// Where this emulator publishes a credential INSIDE the node — an Amazon EC2 instance
/// running as an instance profile, whose guest is served a session of that profile's role
/// ([`ec2_store::instance_role_credentials`]) — the request is the node's only when it
/// presents that very credential: the access key id a request signs with is the credential it
/// holds, and no principal off the node holds the one published in it. A session assumed
/// elsewhere is therefore not that node however it is named, and neither is the account's own
/// credential. An instance whose guest has been served none yet is no caller at all.
///
/// Where this emulator publishes NONE — a hybrid machine registered by an activation, and any
/// node whose instance this endpoint holds no record of — the session the caller speaks for
/// is every fact about the node's identity the store has: the request is the node's when the
/// principal is an assumed-role session of the role the node reports registering as
/// (`InstanceInformation$IamRole`), named for that node, compared against the session ARN THIS
/// account would publish for it ([`::service_common::iam_role::assumed_role_session_arn`] of
/// that role of this account, [`super::activation_role::role_arn`]) — so a principal of
/// another partition or another account is not that node whatever it is named, and neither is
/// one that is no assumed-role session at all. A node that reports no `IamRole` at all — one
/// registered before this endpoint could read which role it runs as — is identified by the
/// session NAME alone, that being every fact the store holds about its identity.
#[must_use]
pub fn request_is_from_node<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    caller_arn: &str,
    access_key_id: &str,
    node: &ManagedNodeRecord,
    now: SystemTime,
) -> bool {
    let Some(node_id) = node.node_id() else {
        return false;
    };
    // The machine this emulator publishes a credential inside: that credential, and nothing
    // else, is the node.
    if ec2_store::instance_profile_role(engine, node_id).is_some() {
        return ec2_store::published_access_key_id(engine, node_id, now)
            .is_some_and(|published| published == access_key_id);
    }
    request_speaks_for_the_node(caller_arn, node, node_id)
}

/// Whether the principal `caller_arn` is the session this account publishes for the node
/// `node_id`: a session of the role the node reports registering as, named for the node.
fn request_speaks_for_the_node(
    caller_arn: &str,
    node: &ManagedNodeRecord,
    node_id: &str,
) -> bool {
    // The role the caller's own session is of, which is also the role the session ARN this
    // account publishes for it is built from.
    let Some(session_role) = iam_role::assumed_role_session_role_name(caller_arn) else {
        return false;
    };
    let published =
        iam_role::assumed_role_session_arn(&super::activation_role::role_arn(session_role), node_id);
    if caller_arn != published {
        return false;
    }
    match node.properties.iam_role.as_deref() {
        Some(role) if !role.is_empty() => entity_name(role) == session_role,
        _ => true,
    }
}

/// The NAME of the role a value names, with any path dropped: a role reported as
/// `service-role/AmazonSSMRoleForInstances` and a session of `AmazonSSMRoleForInstances` are
/// the same role, because the ARN of an assumed-role session carries the role's name without
/// its path.
fn entity_name(role: &str) -> &str {
    role.rsplit('/').next().unwrap_or(role)
}

/// How a caller that is not the node it named is refused: Systems Manager's OWN sentence for
/// that refusal, which names the node the request asked about and nothing else.
///
/// It is not IAM's "is not authorized to perform" sentence, and deliberately so. Whether any
/// grant covers the call is a DIFFERENT decision, taken first and about every caller
/// ([`super::identity_authorization`]), and it had already allowed this one; what refused this
/// request is that the credentials it was signed with are not the named node's, which no policy
/// can grant and no policy withheld. So the sentence blames neither a principal nor an action:
/// the only fact it carries is the node id the request asked about, echoed from the request,
/// because that is the one thing the caller may be told — a caller that is not the node learns
/// nothing from it about which nodes the account holds.
#[must_use]
pub fn not_the_node_message(instance_id: &str) -> String {
    format!("Instance Id {instance_id} doesn't match the credentials")
}
