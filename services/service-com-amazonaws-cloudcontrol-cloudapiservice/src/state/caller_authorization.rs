// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets the principal that SIGNED a request make the call it asks for — the
//! decision every operation of this service takes before it reads or writes anything.
//!
//! Every operation of this API is signed with IAM credentials (`sigv4` is the only auth scheme
//! the model declares, `smithy_query(query="service_info")`), and a signed call is decided by
//! IAM ahead of the service: a caller whose identity-based policies do not allow the action is
//! told it is not authorized, and the answer says nothing about what the account holds. Without
//! that step a least-privilege policy over this API is inert, and any caller that may reach the
//! endpoint may provision any resource type the registry publishes.
//!
//! ## Which action one call performs
//!
//! Cloud Control API publishes NO action namespace of its own: its model carries no
//! `arnNamespace` (`smithy_query(query="service_info")`), and the actions a caller is granted for
//! it are CloudFormation's, named after the operation
//! ([`ACTION_NAMESPACE`]`:<OperationName>`) — which is the service whose registry holds the
//! resource types this API acts through. So a statement naming an action under any other
//! namespace — this service's endpoint prefix among them — grants no operation of this API, and a
//! grant of the handler's own downstream actions grants none either: those are what the ROLE the
//! request names needs ([`super::native::RolePermissions`]), which is a different question about a
//! different principal.
//!
//! ## Which resource it is taken on
//!
//! RECORDED behaviour: a call of this API is judged on every Cloud Control resource of the
//! account in the Region the request was signed for — `resource/*` under CloudFormation's own
//! ARN namespace ([`judged_resource`]) — whatever type the request names. So the refusal a
//! caller reads names that scope rather than one resource or one type, and a grant has to cover
//! it to serve any call of this API. It is built from the request's own credential scope alone,
//! so the decision cannot depend on whether the type or the resource exists — which is what keeps
//! a refused call from telling an unauthorized caller what the account holds.
//!
//! ## The role a request HANDS this service
//!
//! A request may also hand Cloud Control API a role to carry the operation out as — "the ARN of
//! the IAM role for Cloud Control API to use when performing this resource operation"
//! (`CreateResource$RoleArn`). "To pass a role (and its permissions) to an AWS service, a user
//! must have permissions to pass the role to the service" (IAM, "Granting a user permissions to
//! pass a role to an AWS service"), so such a request needs
//! [`PASS_ROLE`] on the role's OWN ARN beside the operation's own action, and is refused with the
//! same code and the same sentence when the documents in force do not allow it. Without that step
//! a caller allowed one operation of this API could make the service act as ANY role of the
//! account, which is the escalation `iam:PassRole` exists to prevent. The pass is decided on the
//! ARN the request carried, ahead of any lookup, so it does not depend on whether the account
//! holds that role.
//!
//! ## Who the caller is, and what it may do
//!
//! Both decisions are taken over ONE reading of the calling principal,
//! [`::service_com_amazonaws_cloudformation_cloudformation::state::calling_principal::Caller`] —
//! the same reading the service whose action namespace these actions belong to takes, so the two
//! cannot answer differently about one credential and one set of documents. It resolves the
//! principal an access key id speaks for, reads the identity-based documents and the permissions
//! boundary in force on it and asks [`::service_common::iam_authorization`] about an
//! `(action, resource)` pair; the callers it does not bound — the account's own published
//! credential, which every in-process call another emulated service makes presents, a principal
//! carrying a grant this emulator cannot read, and an engine holding no identity records — are
//! named there.
//!
//! Nothing is cached, so a policy just written decides the next call and one just deleted stops
//! deciding it. The decision is taken with NO store of this service locked and writes nothing to
//! either store it reads.

use ::service_com_amazonaws_cloudformation_cloudformation::state as cfn;

/// The namespace the IAM actions of this API are published under: CloudFormation's own
/// ([`cfn::ARN_NAMESPACE`]), read from that service rather than restated here (see the module
/// docs).
pub const ACTION_NAMESPACE: &str = cfn::ARN_NAMESPACE;

/// The IAM action handing this service a role asks for, read from the one place this workspace
/// spells it.
pub const PASS_ROLE: &str = cfn::pass_role::PASS_ROLE;

/// The label an ARN names EVERY resource of its type with: the wildcard the IAM policy language
/// reads inside an ARN wherever an id segment stands.
const EVERY: &str = "*";

/// The IAM action an `operation` call of this API performs:
/// `cloudformation:<OperationName>`.
#[must_use]
pub fn action_for(operation: &str) -> String {
    ::service_common::iam_authorization::iam_action(ACTION_NAMESPACE, operation)
}

/// The resource a call of this API is judged on: every Cloud Control resource of the account in
/// `region` (see the module docs).
#[must_use]
pub fn judged_resource(region: &str) -> String {
    ::emulator_server::emulator_arn(ACTION_NAMESPACE, region, &format!("resource/{EVERY}"))
}

/// `Some(sentence)` when the policies in force on the calling principal do not let it make this
/// request, and `None` when they do — including every caller the decision does not bound (see the
/// module docs).
///
/// TWO decisions over the ONE principal this resolves: the operation's own action on the resource
/// the call addresses, and — for a request that hands this service a role to carry the operation
/// out as — [`PASS_ROLE`] on that role. The operation's own action is decided FIRST, so a caller
/// that may not make the call at all learns that rather than learning something about the role it
/// named.
///
/// `operation` is the operation's own name ([`::smithy_server_runtime::Operation::NAME`]) and
/// `role_arn` the `RoleArn` the request carries, where it carries one. Call it at the head of the
/// handler, with no store of this service locked and before anything the request names is
/// resolved: a refused call must read and write nothing.
#[must_use]
pub fn request_denial<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    operation: &str,
    role_arn: Option<&str>,
) -> Option<String> {
    let resource = judged_resource(&super::request_region(ctx.parts()));
    // Resolved ONCE, before anything of this service is locked, and asked both questions: the two
    // decisions are about the same principal and the same documents.
    let caller = cfn::calling_principal::Caller::of(engine, ctx);
    let action = action_for(operation);
    if let Some(message) = caller.unauthorized_message(&action, &resource) {
        return Some(message);
    }
    // A request that names no role hands nothing over and has no pass to authorize: it is carried
    // out with the caller's own credentials, which this gate has already decided.
    role_arn
        .filter(|role_arn| !role_arn.is_empty())
        .and_then(|role_arn| caller.unauthorized_message(PASS_ROLE, role_arn))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the action a call of this API performs is CloudFormation's namespace and the
    /// operation's own name, so a statement naming one covers exactly that operation — and a
    /// statement written under this service's own endpoint prefix names no action of it.
    #[test]
    fn the_action_is_cloudformations_namespace_and_the_operations_name() {
        // The operations of this service (`smithy_query(query="digest")`), one of each kind: a
        // create, a read, a listing, a patch, a removal and a call about a request.
        for operation in [
            "CreateResource",
            "GetResource",
            "ListResources",
            "UpdateResource",
            "DeleteResource",
            "CancelResourceRequest",
            "GetResourceRequestStatus",
            "ListResourceRequests",
        ] {
            let action = action_for(operation);
            let expected = format!("cloudformation:{operation}");
            assert_eq!(
                action, expected,
                "case {operation:?}: expected {expected:?}, got {action:?}"
            );
            assert!(
                !action.starts_with("cloudcontrol"),
                "case {operation:?}: this API publishes no namespace of its own, got {action:?}"
            );
        }
    }

    /// RULE: the resource a call is judged on is every Cloud Control resource of the account in
    /// the Region the request was signed for, whatever type the call names.
    ///
    /// The rows differ along the Region, which is what a statement scoped to one is matched
    /// against.
    #[test]
    fn the_resource_is_every_cloud_control_resource_of_the_region() {
        let account = ::engine::emulator_account_id();
        // (case, the Region the request was signed for)
        for (case, region) in [
            ("the Region the recordings were taken in", "us-west-2"),
            ("another Region", "eu-west-1"),
        ] {
            let arn = judged_resource(region);
            let expected =
                format!("arn:aws:{ACTION_NAMESPACE}:{region}:{account}:resource/{EVERY}");
            assert_eq!(
                arn, expected,
                "case {case:?}: expected {expected:?}, got {arn:?}"
            );
        }
    }
}
