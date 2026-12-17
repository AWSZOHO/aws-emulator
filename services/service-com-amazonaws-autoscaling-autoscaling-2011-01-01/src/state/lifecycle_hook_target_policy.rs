// SPDX-License-Identifier: CC0-1.0

//! The resource-based policy a lifecycle hook's notification TARGET carries, and whether it
//! withholds the test publish from the role the hook would stand with.
//!
//! # The rule this module implements
//!
//! A target this service publishes to is published to UNDER THE HOOK'S ROLE — "the ARN of the
//! IAM role that allows the Auto Scaling group to publish to the specified notification target.
//! Valid only if the notification target is an Amazon SNS topic or an Amazon SQS queue"
//! (`smithy_query(query="doc",shape="PutLifecycleHookType",member="RoleARN")`) — and such a
//! publish is authorized the ordinary IAM way: by the documents in force on the ROLE
//! ([`super::lifecycle_hook_test_notification`] asks IAM for those) AND by the policy the TARGET
//! resource itself carries. AWS weighs both, and an explicit `Deny` in either refuses the call
//! whatever the other allows — which is the whole point of a least-trust document on a
//! destination: a role whose own permissions grant the publish still cannot reach a queue or a
//! topic whose own policy denies it that action.
//!
//! The test message is published as part of the call that puts the hook — "when you specify a
//! notification target, Amazon EC2 Auto Scaling sends it a test message"
//! (`PutLifecycleHookType$NotificationTargetARN`) — so a target whose own policy denies the role
//! that publish fails the whole call, with `ValidationError` and the publish-failure sentence
//! that names the target and the role
//! ([`super::lifecycle_hook_test_notification::unable_to_publish_message`], the one sentence
//! every failure of that publish is refused with), and NO hook is stored. Taking the denying
//! statement off the target makes the identical call succeed, which is what tells a
//! mis-permissioned hook from a working one at configuration time.
//!
//! The document is read from the service that OWNS the target, which is the service that
//! publishes a read of it: an Amazon SQS queue's `Policy` (`GetQueueAttributes`, written by
//! `SetQueueAttributes`) and an Amazon SNS topic's `Policy` (`GetTopicAttributes`, written by
//! `SetTopicAttributes` and `AddPermission`). A target this service notifies by INVOKING it
//! carries no role for a document to be judged for, and is decided by its own resource policy
//! instead ([`super::lifecycle_hook_invoked_target`]) — the same question, asked of the
//! configuration that governs that kind of target.
//!
//! # Only an explicit DENY withholds anything
//!
//! The decision is the ordinary IAM question — may this principal perform this action on this
//! resource? — put to the tree's single evaluation of policy documents
//! ([`::service_common::iam_authorization`]), so this crate grows no second reading of a
//! resource policy.
//!
//! Only [`::service_common::iam_authorization::Decision::Denied`] refuses the publish here. An
//! `Allow`, and a document that says nothing about the publish, withhold nothing: within one
//! account a grant from EITHER the role's own documents or the target's policy authorizes the
//! call, and the role's half is asked of IAM separately
//! ([`super::lifecycle_hook_test_notification`]). Nothing is withheld either for anything that is
//! not such an answer — a target of a kind this service publishes no notification to, a target
//! whose own service did not answer the read, a target carrying no policy at all, and a value
//! whose ARN names no Region to address that service in — exactly as the publish gate beside this
//! one reads its own non-answers, because a refusal has to be grounded in what the holder of the
//! document said.
//!
//! LOCK ORDER: nothing here takes a lock of this service's store, and every hop is made with none
//! held — callers decide between their own critical sections, so nothing awaits while this
//! service's state is locked.
//!
//! Every hop is the AWS SDK over the emulator's own IN-PROCESS callback, exactly as the publish
//! itself is ([`super::lifecycle_hook_notifications`]): nothing here opens a socket or leaves the
//! host, and the only thing read out of a caller's ARN is which Region of this emulator the read is
//! addressed in, under the workspace's one Region-label grammar.

/// The attribute Amazon SNS reports a topic's access policy under: `GetTopicAttributes`'s
/// `Policy`, "the JSON serialization of the topic's access control policy". Amazon SQS reports a
/// queue's under the same name, which that service's own SDK carries as a modelled attribute
/// name.
const POLICY_ATTRIBUTE: &str = "Policy";

/// The name of the SESSION this service publishes a hook's test message under: a role is never
/// acted as directly — a service that takes one on makes its calls as a session of it
/// ([`::service_common::iam_role::assumed_role_session_arn`]) — so a document on the target may
/// name either the role itself or that session, and both spellings are decided.
const PUBLISH_SESSION_NAME: &str = "AutoScalingNotificationTargetPublish";

/// The condition key naming the principal a signed call is made by, which for a call made as a
/// session of a role is that ROLE's own ARN — so a statement scoped by it is decided against the
/// role the hook stands with.
const PRINCIPAL_ARN_CONDITION_KEY: &str = "aws:PrincipalArn";

/// The condition key naming the ACCOUNT that principal belongs to, read off the role's own ARN.
const PRINCIPAL_ACCOUNT_CONDITION_KEY: &str = "aws:PrincipalAccount";

/// The refusal a request whose notification target's OWN policy denies the hook's role the
/// publish is answered with, or `None` when that policy withholds nothing — and for everything
/// that is not such an answer.
///
/// The sentence is the one every failure of this publish is refused with
/// ([`super::lifecycle_hook_test_notification::unable_to_publish_message`]), because what the
/// caller has to repair is the same configuration: the target, or the role it is published to
/// under.
pub async fn unpublishable_by_target_policy_error<E>(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    target_arn: &str,
    role_arn: &str,
) -> Option<crate::scaffolded::Scaffolded<E>> {
    target_policy_denies_publish(callback, target_arn, role_arn)
        .await
        .then(|| {
            crate::scaffolded::Scaffolded::validation_error(
                super::lifecycle_hook_test_notification::unable_to_publish_message(
                    target_arn, role_arn,
                ),
            )
        })
}

/// Whether the policy the target `target_arn` names carries DENIES the role `role_arn` the
/// publish of one notification to it.
///
/// `false` — withhold nothing — for every case that shows nothing of the kind: see this module's
/// own documentation.
pub async fn target_policy_denies_publish(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    target_arn: &str,
    role_arn: &str,
) -> bool {
    // A value naming no target this service publishes to has no publish to authorize, so there
    // is nothing to ask about — the same reading the gate that asks IAM about the role makes
    // ([`super::lifecycle_hook_notifications::publish_action`]).
    let Some(action) = super::lifecycle_hook_notifications::publish_action(target_arn) else {
        return false;
    };
    let Some(vendor) = ::service_common::arn::vendor(target_arn) else {
        return false;
    };
    // The Region ends up in the authority of the endpoint this hop is addressed on, so it is read
    // under the Region grammar of the ARN's own field, exactly as the delivery of the message
    // reads it ([`super::lifecycle_hook_notifications::deliver_one`]).
    let Some(region) = ::service_common::arn::region_of(target_arn, vendor) else {
        return false;
    };
    let Some(document) = target_policy(callback, region, target_arn).await else {
        return false;
    };
    document_denies_publish(&document, action, target_arn, role_arn)
}

/// Whether the resource-based `document` DENIES the role `role_arn` the publish of `action` on
/// `target_arn`.
///
/// The decision itself, apart from the hop that reads the document, so the rule is the same
/// whichever service owns the target. Only an explicit `Deny` withholds the publish; see this
/// module's own documentation for why an allow and a silence withhold nothing.
#[must_use]
pub fn document_denies_publish(
    document: &str,
    action: &str,
    target_arn: &str,
    role_arn: &str,
) -> bool {
    if document.trim().is_empty() {
        // A target carrying no document states nothing about the publish, and the role's own
        // permissions are what grant it.
        return false;
    }
    // Every spelling of the publisher such a document may name: the role the publish stands
    // under, the session this service makes that publish as, and the spellings a statement over
    // the WHOLE account is written with — the last only because the decision read here is a DENY,
    // which refuses each principal of an account it names, while a grant to an account delegates
    // to that account's own documents instead
    // ([`::service_common::iam_authorization::account_principals`]).
    let mut principals = vec![
        role_arn.to_string(),
        ::service_common::iam_role::assumed_role_session_arn(role_arn, PUBLISH_SESSION_NAME),
    ];
    principals.extend(::service_common::iam_authorization::account_principals(
        role_arn,
    ));
    // The keys this publish ANSWERS for: who it is made by, and which account that principal
    // belongs to. A statement scoped by one of them is decided against the role the hook stands
    // with rather than left undecided; a statement scoped by any other key says nothing this call
    // can answer, so it withholds nothing.
    let account = ::service_common::arn::parse(role_arn)
        .map(|arn| arn.account.to_string())
        .unwrap_or_default();
    let context = [
        (
            PRINCIPAL_ARN_CONDITION_KEY.to_string(),
            role_arn.to_string(),
        ),
        (PRINCIPAL_ACCOUNT_CONDITION_KEY.to_string(), account),
    ];
    let request =
        ::service_common::iam_authorization::Request::new(action, target_arn, &principals)
            .with_context(&context)
            .with_published_keys(&[
                PRINCIPAL_ARN_CONDITION_KEY,
                PRINCIPAL_ACCOUNT_CONDITION_KEY,
            ]);
    ::service_common::iam_authorization::resource_decision(document, &request)
        == ::service_common::iam_authorization::Decision::Denied
}

/// The resource-based policy the target `target_arn` names carries, as the service that OWNS
/// that target reports it — and `None` for a target of a kind this service publishes nothing to,
/// and for a target its own service did not answer about.
///
/// THE ONE read of a target's attributes ([`super::lifecycle_hook_target_attributes`]), which the
/// gate that judges the target's own encryption key asks over too, so two gates cannot address one
/// target differently.
async fn target_policy(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    target_arn: &str,
) -> Option<String> {
    super::lifecycle_hook_target_attributes::target_attribute(
        callback,
        region,
        target_arn,
        POLICY_ATTRIBUTE,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A queue ARN of this emulator's own account, as Amazon SQS mints one.
    fn queue_arn(name: &str) -> String {
        format!(
            "arn:aws:sqs:us-west-2:{}:{name}",
            ::engine::emulator_account_id()
        )
    }

    /// One statement of a queue policy, for `effect` on `principal`.
    fn queue_document(effect: &str, principal: &str, resource: &str) -> String {
        format!(
            "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Sid\":\"one\",\"Effect\":\
             \"{effect}\",\"Principal\":{{\"AWS\":\"{principal}\"}},\"Action\":\
             \"sqs:SendMessage\",\"Resource\":\"{resource}\"}}]}}"
        )
    }

    /// RULE: a target's own policy withholds the test publish only where a statement of it
    /// explicitly DENIES the role that publish; an allow, a statement about another principal or
    /// another action, and a document that says nothing withhold nothing.
    ///
    /// The rows differ along what the document states: the effect, which principal it names
    /// (the role itself, the session this service publishes as, every principal, the account the
    /// role belongs to, another role), which action it covers, which resource it names, and
    /// whether it scopes the statement by a condition on the principal.
    #[test]
    fn only_an_explicit_deny_of_this_publish_withholds_it() {
        let account = ::engine::emulator_account_id();
        let target = queue_arn("hook-q");
        let role = format!("arn:aws:iam::{account}:role/hook-role");
        let session =
            ::service_common::iam_role::assumed_role_session_arn(&role, PUBLISH_SESSION_NAME);
        let other_role = format!("arn:aws:iam::{account}:role/another-role");
        let rows: &[(&str, String, bool)] = &[
            (
                "a deny naming the role itself",
                queue_document("Deny", &role, &target),
                true,
            ),
            (
                "a deny naming the session the publish is made as",
                queue_document("Deny", &session, &target),
                true,
            ),
            (
                "a deny naming every principal",
                queue_document("Deny", "*", &target),
                true,
            ),
            (
                "a deny naming the account the role belongs to",
                queue_document("Deny", &format!("arn:aws:iam::{account}:root"), &target),
                true,
            ),
            (
                "a deny scoped by a condition on the calling principal",
                format!(
                    "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Deny\",\
                     \"Principal\":{{\"AWS\":\"*\"}},\"Action\":\"sqs:SendMessage\",\
                     \"Resource\":\"{target}\",\"Condition\":{{\"ArnEquals\":\
                     {{\"aws:PrincipalArn\":\"{role}\"}}}}}}]}}"
                ),
                true,
            ),
            (
                "the same condition naming another role",
                format!(
                    "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Deny\",\
                     \"Principal\":{{\"AWS\":\"*\"}},\"Action\":\"sqs:SendMessage\",\
                     \"Resource\":\"{target}\",\"Condition\":{{\"ArnEquals\":\
                     {{\"aws:PrincipalArn\":\"{other_role}\"}}}}}}]}}"
                ),
                false,
            ),
            (
                "an allow of the same publish",
                queue_document("Allow", &role, &target),
                false,
            ),
            (
                "a deny naming another role",
                queue_document("Deny", &other_role, &target),
                false,
            ),
            (
                "a deny of another action",
                format!(
                    "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Deny\",\
                     \"Principal\":{{\"AWS\":\"{role}\"}},\"Action\":\"sqs:DeleteMessage\",\
                     \"Resource\":\"{target}\"}}]}}"
                ),
                false,
            ),
            (
                "a deny of this publish on another queue",
                queue_document("Deny", &role, &queue_arn("other-q")),
                false,
            ),
            ("no document at all", String::new(), false),
        ];
        for (case, document, expected) in rows {
            let actual = document_denies_publish(
                document,
                super::super::lifecycle_hook_notifications::SQS_PUBLISH.1,
                &target,
                &role,
            );
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected the publish to be withheld={expected} by {document:?}, \
                 got {actual}"
            );
        }
    }
}
