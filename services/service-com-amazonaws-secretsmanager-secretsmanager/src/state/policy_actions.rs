// SPDX-License-Identifier: CC0-1.0

//! Which ACTIONS a resource policy attached to a secret may name.
//!
//! A resource-based policy governs one resource of ONE service, so the permissions its
//! statements grant or deny are that service's own: an action of another service names
//! something this document could never decide, and the wildcard stands for every action
//! wherever an action is named. A document naming anything else is refused — with
//! `MalformedPolicyDocumentException`, "The resource policy has syntax errors." (this
//! service's Smithy model) — rather than attached, since what it describes could never take
//! effect.
//!
//! The actions themselves are read by the shared policy grammar
//! ([`::service_common::iam_policy::statement_actions`]), across BOTH elements a statement
//! names actions under, so this service cannot come to differ from another about what an
//! action element names; what is stated here is only which of those values a secret's
//! resource policy admits.

use ::serde_json::Value;

/// What a document naming an action outside this service is refused with: entirely fixed
/// text, naming the element at fault and the two things it may carry, and nothing the
/// request submitted.
///
/// The namespace in the sentence is this service's own IAM action prefix
/// ([`super::authorization::ACTION_PREFIX`]), which is its `arnNamespace`.
pub const ACTION_OUTSIDE_SERVICE_MESSAGE: &str =
    "The Action element can contain only * or secretsmanager actions.";

/// Whether a statement of `policy` names an action no resource policy of this service may
/// carry ([`names_an_admitted_action`]).
///
/// Read across every statement and both action elements, so a cross-service action is
/// refused wherever the document states it — under `Action` or its complement, alone or
/// among actions this service does publish.
#[must_use]
pub fn names_an_action_outside_this_service(policy: &Value) -> bool {
    ::service_common::iam_policy::statement_actions(policy)
        .into_iter()
        .flat_map(|(_, actions)| actions)
        .any(|action| !names_an_admitted_action(&action))
}

/// Whether one value of an action element is one a secret's resource policy may name: the
/// wildcard that stands for every action, or an action prefaced by this service's own
/// namespace.
///
/// The namespace is compared without case, as IAM reads an action name
/// ([`::service_common::iam_policy::readable_action`]); what follows the colon is this
/// service's own catalogue of operations, which a policy may name with the wildcards the
/// language admits inside it (`secretsmanager:Get*`), so it is read only for being named at
/// all.
fn names_an_admitted_action(action: &str) -> bool {
    if action == ::service_common::iam_policy::ANY_ACTION {
        return true;
    }
    action.split_once(':').is_some_and(|(namespace, named)| {
        !named.is_empty() && namespace.eq_ignore_ascii_case(super::authorization::ACTION_PREFIX)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One policy document naming `action` in the element `element`.
    fn document(element: &str, action: Value) -> Value {
        ::serde_json::json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": {"AWS": "*"},
                element: action,
                "Resource": "*",
            }],
        })
    }

    /// The rule spans WHICH namespace an action names, which ELEMENT states it, and how many
    /// actions the element carries. The admitted namespace is this service's own, so its case
    /// and the wildcards an action name may carry are spanned too.
    #[test]
    fn only_the_wildcard_and_this_services_actions_are_admitted() {
        // (case, element, action, named outside this service)
        let rows: [(&str, &str, Value, bool); 13] = [
            ("the wildcard", "Action", ::serde_json::json!("*"), false),
            (
                "one action of this service",
                "Action",
                ::serde_json::json!("secretsmanager:GetSecretValue"),
                false,
            ),
            (
                "every action of this service",
                "Action",
                ::serde_json::json!("secretsmanager:*"),
                false,
            ),
            (
                "an action name carrying a wildcard",
                "Action",
                ::serde_json::json!("secretsmanager:Get*"),
                false,
            ),
            (
                "this service's namespace in another case",
                "Action",
                ::serde_json::json!("SecretsManager:GetSecretValue"),
                false,
            ),
            (
                "two actions of this service",
                "Action",
                ::serde_json::json!([
                    "secretsmanager:GetSecretValue",
                    "secretsmanager:DescribeSecret"
                ]),
                false,
            ),
            (
                "this service's actions under the complement element",
                "NotAction",
                ::serde_json::json!("secretsmanager:DeleteSecret"),
                false,
            ),
            ("no action at all", "Action", ::serde_json::json!([]), false),
            (
                "an action of another service",
                "Action",
                ::serde_json::json!("s3:GetObject"),
                true,
            ),
            (
                "every action of another service",
                "Action",
                ::serde_json::json!("kms:*"),
                true,
            ),
            (
                "another service's action beside one of this service's",
                "Action",
                ::serde_json::json!(["secretsmanager:GetSecretValue", "iam:PassRole"]),
                true,
            ),
            (
                "another service's action under the complement element",
                "NotAction",
                ::serde_json::json!("s3:PutObject"),
                true,
            ),
            (
                "an action prefaced by no service at all",
                "Action",
                ::serde_json::json!("GetSecretValue"),
                true,
            ),
        ];

        for (case, element, action, outside) in rows {
            let policy = document(element, action);
            let read = names_an_action_outside_this_service(&policy);
            assert_eq!(
                read, outside,
                "case {case:?}: expected an action outside this service to read as {outside}, \
                 got {read} for {policy}"
            );
        }
    }
}
