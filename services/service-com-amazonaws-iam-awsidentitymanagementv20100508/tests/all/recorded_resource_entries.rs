// SPDX-License-Identifier: CC0-1.0

//! The AFFECTED RESOURCES of a recorded call: the pairs an event carries in `Resources`,
//! which a client finds "what happened to this role" by, and which audit tooling groups
//! events by.
//!
//! RULE: the record of a call this service served names, in the event's `Resources`, each
//! IAM resource the request identified — the resource's own AWS resource type
//! (`AWS::IAM::<kind>`) with that resource's friendly name, whether the request named it by
//! name or by its ARN. A call that identifies no resource of this service names none, and a
//! call refused AFTER it was dispatched still names the resource it was refused for.
//!
//! The table below spans what the rule generalises over rather than the one call the
//! reproduction made: the kind of resource (role, user, group, instance profile, managed
//! policy), the form the request identified it in (friendly name, ARN), how many resources
//! one request identifies (none, one, two), and the outcome (served, refused).
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the production router
//! uses, as a real awsQuery form POST; the records are read back out of the SHARED
//! management-event log in the engine the service was built from — the one store CloudTrail's
//! `LookupEvents` reports, and whose `resources` are exactly the `Resources` it answers an
//! event with.

use service_common::management_events::{AuditedResource, ManagementEventLog};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use crate::user_lifecycle::{call_signed_by, router_with_engine};

/// The access key id every call below is signed with: a long-term key, which is what makes
/// the recorded caller this emulator's own IAM user.
const ACCESS_KEY_ID: &str = "AKIDRESOURCEENTRIES";

/// A trust policy a role create is accepted with.
const TRUST_POLICY: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"ec2.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;

/// A trust policy a role create is REFUSED for: a document that is no policy at all, which
/// is the refusal the reproduction drove.
const MALFORMED_TRUST_POLICY: &str = "not a policy";

/// A permission policy a managed-policy create is accepted with.
const PERMISSION_POLICY: &str =
    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"s3:GetObject","Resource":"*"}]}"#;

/// The emulator one case drives: the router the calls go through, and the engine whose
/// shared management-event log they are recorded in.
struct Audited {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Audited {
    /// A router carrying only this service over one shared engine.
    fn new() -> Self {
        let (router, engine) = router_with_engine();
        Self { router, engine }
    }

    /// One awsQuery call signed with [`ACCESS_KEY_ID`], as the HTTP status and the XML body
    /// it answered.
    async fn call(&self, action: &str, params: &[(&str, &str)]) -> (u16, String) {
        call_signed_by(&self.router, Some(ACCESS_KEY_ID), action, params).await
    }

    /// The resources the most recent record of a call to `event_name` names, as
    /// `(ResourceType, ResourceName)` pairs in the order the record carries them.
    fn resources_of(&self, case: &str, event_name: &str) -> Vec<(String, String)> {
        let log = self.engine.state::<ManagementEventLog>();
        let held = log.lock();
        let recorded: Vec<Vec<AuditedResource>> = held
            .iter()
            .filter(|event| event.call.event_name == event_name)
            .map(|event| event.call.resources.clone())
            .collect();
        let named = recorded
            .last()
            .unwrap_or_else(|| panic!("case {case:?}: expected a {event_name} record, got none"));
        named
            .iter()
            .map(|resource| {
                (
                    resource.resource_type.clone(),
                    resource.resource_name.clone(),
                )
            })
            .collect()
    }
}

/// One row: the case, the call, the HTTP status it must answer, and the resources its record
/// must name.
struct Row {
    case: &'static str,
    action: &'static str,
    params: Vec<(&'static str, &'static str)>,
    status: u16,
    named: Vec<(&'static str, &'static str)>,
}

/// RULE: a record names each IAM resource the request identified, by that resource's AWS
/// resource type and its friendly name.
#[tokio::test]
async fn every_recorded_call_names_the_resources_it_addressed() {
    let audited = Audited::new();
    // The resources the table's rows address, each created through this service's own API so
    // the records below are of calls on resources the account really holds.
    for (action, params) in [
        (
            "CreateRole",
            vec![
                ("RoleName", "audited-role"),
                ("AssumeRolePolicyDocument", TRUST_POLICY),
            ],
        ),
        ("CreateUser", vec![("UserName", "audited-user")]),
        ("CreateGroup", vec![("GroupName", "audited-group")]),
        (
            "CreatePolicy",
            vec![
                ("PolicyName", "audited-policy"),
                ("PolicyDocument", PERMISSION_POLICY),
            ],
        ),
    ] {
        let (status, body) = audited.call(action, &params).await;
        assert_eq!(
            status, 200,
            "setup: {action} must be served, got {status} with {body}"
        );
    }
    let policy_arn = format!(
        "arn:aws:iam::{}:policy/audited-policy",
        engine::emulator_account_id()
    );

    let rows: Vec<Row> = vec![
        Row {
            case: "a role created by name",
            action: "CreateRole",
            params: vec![
                ("RoleName", "audited-second-role"),
                ("AssumeRolePolicyDocument", TRUST_POLICY),
            ],
            status: 200,
            named: vec![("AWS::IAM::Role", "audited-second-role")],
        },
        Row {
            case: "the same role read back",
            action: "GetRole",
            params: vec![("RoleName", "audited-role")],
            status: 200,
            named: vec![("AWS::IAM::Role", "audited-role")],
        },
        Row {
            case: "a role create REFUSED for its trust policy",
            action: "CreateRole",
            params: vec![
                ("RoleName", "audited-refused-role"),
                ("AssumeRolePolicyDocument", MALFORMED_TRUST_POLICY),
            ],
            status: 400,
            named: vec![("AWS::IAM::Role", "audited-refused-role")],
        },
        Row {
            case: "a user",
            action: "GetUser",
            params: vec![("UserName", "audited-user")],
            status: 200,
            named: vec![("AWS::IAM::User", "audited-user")],
        },
        Row {
            case: "a user and the group it joins, both named",
            action: "AddUserToGroup",
            params: vec![
                ("UserName", "audited-user"),
                ("GroupName", "audited-group"),
            ],
            status: 200,
            named: vec![
                ("AWS::IAM::User", "audited-user"),
                ("AWS::IAM::Group", "audited-group"),
            ],
        },
        Row {
            case: "an instance profile",
            action: "CreateInstanceProfile",
            params: vec![("InstanceProfileName", "audited-profile")],
            status: 200,
            named: vec![("AWS::IAM::InstanceProfile", "audited-profile")],
        },
        Row {
            case: "a managed policy created by name",
            action: "CreatePolicy",
            params: vec![
                ("PolicyName", "audited-other-policy"),
                ("PolicyDocument", PERMISSION_POLICY),
            ],
            status: 200,
            named: vec![("AWS::IAM::ManagedPolicy", "audited-other-policy")],
        },
        Row {
            case: "a listing, which identifies no resource at all",
            action: "ListUsers",
            params: Vec::new(),
            status: 200,
            named: Vec::new(),
        },
    ];

    for row in rows {
        let (status, body) = audited.call(row.action, &row.params).await;
        assert_eq!(
            status, row.status,
            "case {:?}: expected HTTP {}, got {status} with {body}",
            row.case, row.status
        );
        let named = audited.resources_of(row.case, row.action);
        let expected: Vec<(String, String)> = row
            .named
            .iter()
            .map(|(resource_type, name)| (resource_type.to_string(), name.to_string()))
            .collect();
        assert_eq!(
            named, expected,
            "case {:?}: expected {expected:?}, got {named:?}",
            row.case
        );
    }

    // The one row whose resource is identified by ARN rather than by name: the policy the
    // attachment addresses, recorded as the policy's friendly name beside the role's.
    let (status, body) = audited
        .call(
            "AttachRolePolicy",
            &[("RoleName", "audited-role"), ("PolicyArn", &policy_arn)],
        )
        .await;
    assert_eq!(
        status, 200,
        "case the attachment: expected HTTP 200, got {status} with {body}"
    );
    let named = audited.resources_of("the attachment", "AttachRolePolicy");
    let expected = vec![
        ("AWS::IAM::Role".to_string(), "audited-role".to_string()),
        (
            "AWS::IAM::ManagedPolicy".to_string(),
            "audited-policy".to_string(),
        ),
    ];
    assert_eq!(
        named, expected,
        "case the attachment: expected {expected:?}, got {named:?}"
    );
}
