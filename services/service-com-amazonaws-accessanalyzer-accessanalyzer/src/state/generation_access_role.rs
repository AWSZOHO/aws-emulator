// SPDX-License-Identifier: CC0-1.0

//! Whether the ROLE a policy generation would read its trails under may read them.
//!
//! RULE: `cloudTrailDetails.accessRole` is "the ARN of the service role that IAM Access
//! Analyzer uses to access your CloudTrail trail and service last accessed information"
//! (`smithy_query(query="shape",shape="CloudTrailDetails")`), so a start does not merely
//! record that role — it ACTS UNDER it: it opens a session on the role and reads every trail
//! the request names. A call made under a role is authorized against THAT role's
//! identity-based policies rather than against the caller's own, so a role whose policies do
//! not allow the read cannot make it and neither may this service: the start is refused with
//! the modelled `ValidationException` (HTTP 400) and records nothing, rather than being
//! answered with a `jobId` for a generation that could never read the trail.
//!
//! The read itself is CloudTrail's own `GetTrail` ([`GET_TRAIL_ACTION`]), the operation that
//! "returns settings information for a specified trail", performed per trail ARN — so the
//! question is asked once per distinct trail the request names, on the ARN that trail is
//! authorized on.
//!
//! WHO ANSWERS IT. The permissions in force on a role are IAM's records, not this service's,
//! so the question is put to IAM over the in-process hop every service of this tree asks it
//! through ([`::service_common::iam_role::role_action_decision_through`], the simulation of a
//! principal's policies). That keeps ONE evaluation of an IAM document in the tree, and it is
//! why nothing here reads a policy document itself.
//!
//! WHAT GROUNDS A REFUSAL. Only what IAM ANSWERED. A value naming no role of this account, a
//! role this account's IAM holds nothing under, an answer this emulator could not read and an
//! emulator with no IAM to ask all establish NOTHING about the role's permissions, so they
//! refuse nothing and the start is served exactly as it was before this reading existed — the
//! same deliberate non-refusal the shared reading takes of an unanswerable question. A policy
//! set that DENIES the read and one that says nothing about it are both answers about the
//! role, and each is refused with the clause IAM's own decision rests on.

use ::service_common::iam_authorization::Decision;

use crate::ops::types::ValidationException;

/// The IAM action the read of ONE trail performs: CloudTrail's own `GetTrail`, qualified with
/// that service's action namespace, which is its SigV4 signing name
/// ([`::service_common::iam_authorization::iam_action`] states that one qualification).
pub const GET_TRAIL_ACTION: &str = "cloudtrail:GetTrail";

/// The member a refusal about the access role blames: the role the request supplied.
const ACCESS_ROLE_MEMBER: &str = "cloudTrailDetails.accessRole";

/// Why the read of `cloud_trail_arn` under the role `access_role` refuses a start — and
/// `None` when nothing about that read refuses it, which is every start that is accepted.
///
/// Call it with NO state guard held: it awaits.
pub async fn access_role_trail_read_refusal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    access_role: &str,
    cloud_trail_arn: &str,
) -> Option<ValidationException> {
    // The one caller-supplied value that would otherwise reach the AUTHORITY of the endpoint
    // the in-process hop is addressed to, narrowed before it gets there — the same narrowing
    // the trail resolution beside this one applies ([`super::resolve_trail`]).
    let region = ::service_common::arn::region_label(region).unwrap_or(super::DEFAULT_REGION);
    let decision = ::service_common::iam_role::role_action_decision_through(
        ctx.callback(),
        region,
        access_role,
        GET_TRAIL_ACTION,
        cloud_trail_arn,
        // The read carries no condition value of its own: `GetTrail` takes a trail and
        // nothing else, so there is no request key a statement could be scoped to here.
        &[],
    )
    .await?;
    let reason = withheld_read_reason(decision)?;
    Some(super::field_validation_exception(
        ACCESS_ROLE_MEMBER,
        get_trail_refusal_message(access_role, cloud_trail_arn, &reason),
    ))
}

/// Which of IAM's rules withheld the read, for the decision IAM answered — and `None` when
/// the decision withholds nothing.
///
/// The clauses are the shared ones every refusal of this tree closes with
/// ([`::service_common::iam_authorization`]), so a role that is DENIED the read and one no
/// document allows it are told apart the way IAM itself tells them apart.
fn withheld_read_reason(decision: Decision) -> Option<String> {
    match decision {
        Decision::Allowed => None,
        Decision::Denied => {
            Some(::service_common::iam_authorization::IDENTITY_POLICY_EXPLICIT_DENY.to_string())
        }
        Decision::NotStated => Some(
            ::service_common::iam_authorization::no_identity_policy_allows(GET_TRAIL_ACTION),
        ),
    }
}

/// How AWS words a start whose access role may not read a trail: the call the service made
/// under that role, and then the authorization refusal of that call.
///
/// Its fixed text is the whole sentence but for four values, and none of them is this
/// emulator's: the ACTION is the read that was refused, the PRINCIPAL is the session the
/// service acts as ([`read_session_arn`]), the RESOURCE is the trail ARN the request carried,
/// and the clause is which of IAM's rules withheld it ([`withheld_read_reason`]). The refusal
/// of the call itself is the shared sentence every such refusal in this tree is worded with
/// ([`::service_common::iam_authorization::not_authorized_by_identity_policy`]), so two
/// services that reach this decision word it the same way.
fn get_trail_refusal_message(access_role: &str, cloud_trail_arn: &str, reason: &str) -> String {
    format!(
        "Validation error occurred while calling {GET_TRAIL_ACTION}: {}",
        ::service_common::iam_authorization::not_authorized_by_identity_policy(
            &read_session_arn(access_role),
            GET_TRAIL_ACTION,
            cloud_trail_arn,
            reason,
        )
    )
}

/// The principal a read made under `access_role` is made BY: the session this service opens on
/// that role, shaped by the tree's one shaping of such an ARN
/// ([`::service_common::iam_role::assumed_role_session_arn`]).
///
/// A role is never acted as directly — a service that takes one on makes its calls as a
/// session of it — and the session is named by a freshly minted UUID
/// ([`super::new_uuid_v4`]), which is what the service names each session it opens: the
/// session is per call, so its name is neither derived from the request nor stable across two
/// of them.
fn read_session_arn(access_role: &str) -> String {
    ::service_common::iam_role::assumed_role_session_arn(access_role, &super::new_uuid_v4())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the sentence a withheld read is refused with is fixed text around four values —
    /// the action, the session the service acts as, the trail it asked for, and the clause
    /// naming which of IAM's rules withheld it.
    ///
    /// The rows span what the sentence generalises over: the decision IAM answered, which
    /// decides the clause, and what the role ARN carries (a role at the account root, one
    /// under a path, another partition's).
    #[test]
    fn a_withheld_trail_read_is_refused_in_the_sentence_aws_words_it_with() {
        let rows: &[(&str, &str, Decision, &str)] = &[
            (
                "no document allows the read",
                "arn:aws:iam::000000000000:role/reader",
                Decision::NotStated,
                "because no identity-based policy allows the cloudtrail:GetTrail action",
            ),
            (
                "a statement denies the read",
                "arn:aws:iam::000000000000:role/reader",
                Decision::Denied,
                "with an explicit deny in an identity-based policy",
            ),
            (
                "a role held under a path",
                "arn:aws:iam::000000000000:role/service-role/reader",
                Decision::NotStated,
                "because no identity-based policy allows the cloudtrail:GetTrail action",
            ),
            (
                "a role of another partition",
                "arn:aws-us-gov:iam::000000000000:role/reader",
                Decision::NotStated,
                "because no identity-based policy allows the cloudtrail:GetTrail action",
            ),
        ];
        let trail = "arn:aws:cloudtrail:us-east-1:000000000000:trail/audit";
        for (case, role_arn, decision, clause) in rows {
            let reason = withheld_read_reason(*decision).unwrap_or_else(|| {
                panic!("case {case:?}: expected {decision:?} to withhold the read")
            });
            assert_eq!(
                reason.as_str(),
                *clause,
                "case {case:?}: expected the clause {clause:?}, got {reason:?}"
            );
            let message = get_trail_refusal_message(role_arn, trail, &reason);
            let session = ::service_common::iam_role::assumed_role_session_arn(role_arn, "");
            let opening = format!(
                "Validation error occurred while calling cloudtrail:GetTrail: User: {session}"
            );
            assert!(
                message.starts_with(&opening),
                "case {case:?}: expected the sentence to open with {opening:?}, got {message:?}"
            );
            let closing = format!(
                " is not authorized to perform: cloudtrail:GetTrail on resource: {trail} {clause}"
            );
            assert!(
                message.ends_with(&closing),
                "case {case:?}: expected the sentence to close with {closing:?}, got {message:?}"
            );
            // The session the service opens is named per call, so two refusals of the same
            // request name two sessions.
            let again = get_trail_refusal_message(role_arn, trail, &reason);
            assert_ne!(
                message, again,
                "case {case:?}: expected each refusal to name a session of its own, got \
                 {message:?} twice"
            );
        }
    }

    /// RULE's other side: a decision that ALLOWS the read withholds nothing, so nothing is
    /// refused for it.
    #[test]
    fn an_allowed_trail_read_withholds_nothing() {
        let reason = withheld_read_reason(Decision::Allowed);
        assert!(
            reason.is_none(),
            "case \"the permissions allow the read\": expected no refusal, got {reason:?}"
        );
    }

    /// The session a read is made as is a session of the role the request named, in the form
    /// `sts:AssumeRole` reports one — the UUID it is named by is minted per call, so only its
    /// shape is asserted.
    #[test]
    fn a_read_is_made_as_a_session_of_the_access_role() {
        let rows: &[(&str, &str, &str)] = &[
            (
                "a role at the account root",
                "arn:aws:iam::000000000000:role/reader",
                "arn:aws:sts::000000000000:assumed-role/reader/",
            ),
            (
                "a role held under a path",
                "arn:aws:iam::000000000000:role/service-role/reader",
                "arn:aws:sts::000000000000:assumed-role/reader/",
            ),
            (
                "a role of another partition",
                "arn:aws-us-gov:iam::000000000000:role/reader",
                "arn:aws-us-gov:sts::000000000000:assumed-role/reader/",
            ),
        ];
        for (case, role_arn, prefix) in rows {
            let session = read_session_arn(role_arn);
            assert!(
                session.starts_with(prefix),
                "case {case:?}: expected a session ARN opening with {prefix:?}, got {session:?}"
            );
            let name = &session[prefix.len()..];
            // The 8-4-4-4-12 form every identifier this service mints takes.
            assert!(
                name.len() == 36 && name.split('-').map(str::len).eq([8, 4, 4, 4, 12]),
                "case {case:?}: expected the session to be named by a UUID, got {name:?}"
            );
        }
    }
}
