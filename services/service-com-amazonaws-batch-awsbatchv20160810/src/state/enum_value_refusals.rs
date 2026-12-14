// SPDX-License-Identifier: CC0-1.0

//! How AWS Batch words the refusal of a value outside the closed set an enum member
//! declares, for every member whose own sentence is known.
//!
//! Every operation of this model declares exactly two errors — `ClientException` (HTTP 400)
//! and `ServerException` (500) — so the MESSAGE is the only machine-readable detail a client
//! has to tell one client mistake from another. AWS Batch checks these members itself and
//! words each refusal in the sentence of the VALIDATOR that reached the value: it names the
//! member as the API spells it (a compute resource type, a job queue state, an
//! `inSharePreemption` state), and in most of them it ECHOES the value it rejected — for a
//! device permission, the device the permission belongs to as well. One sentence per member,
//! not one per service: the same member is worded the same way wherever its value arrives,
//! while two members of one shape, and the same member name on two different resources, are
//! worded differently.
//!
//! So the wording is keyed by the member the validating walk named — its own name plus the
//! member it arrived under, which is what identifies the enum behind it — and, where two
//! resources spell the same member differently, by the operation the request was routed to
//! ([`crate::service::served_request`] carries both to the refusal seam, which the framework
//! hands only the violation). A member this module has no recorded sentence for keeps the
//! one [`super::enum_membership_detail`] builds, which is the sentence recorded for the
//! member AWS states that way.
//!
//! None of these sentences is in the model: each is recorded behaviour, so every rule below
//! says what it was observed on, and only the model's own value set
//! ([`crate::ops::types::shared_types`], through the schema the validating walk carries)
//! ever fills the valid-value list. A value from one call fills the template and is never
//! part of it.

use ::serde_json::Value;

use super::*;

/// The segment the validating walk spells a step from a collection into one of its elements
/// with (`aws_smithy_schema_server::constraints::path`): the step itself, and the segment
/// before it, name a POSITION inside that collection rather than a member of a shape.
const COLLECTION_PATH_STEP: &str = "member";

/// `ComputeResource$type` / `ComputeResourceUpdate$type`, and the member the compute
/// resources of a create or an update arrive on.
const TYPE_MEMBER: &str = "type";
/// The member a compute-environment create or update carries its compute resources on
/// (`CreateComputeEnvironment$computeResources`, `UpdateComputeEnvironment$computeResources`).
const COMPUTE_RESOURCES_MEMBER: &str = "computeResources";
/// The member a container's resource requirements arrive on, wherever a container shape is
/// carried (`ContainerProperties`, `ContainerOverrides`, `TaskContainerProperties`, …).
const RESOURCE_REQUIREMENTS_MEMBER: &str = "resourceRequirements";
/// `LinuxParameters$devices`, the list whose elements are the devices a container exposes.
const DEVICES_MEMBER: &str = "devices";
/// `Device$permissions`, the member a device's cgroup permissions arrive on.
const PERMISSIONS_MEMBER: &str = "permissions";
/// `Device$hostPath` (`@required`), which is how AWS names the device a permission refusal
/// is about.
const HOST_PATH_MEMBER: &str = "hostPath";
/// `RetryStrategy$evaluateOnExit` / `ServiceJobRetryStrategy$evaluateOnExit`, the list of
/// conditions a retry strategy carries.
const EVALUATE_ON_EXIT_MEMBER: &str = "evaluateOnExit";
/// `EvaluateOnExit$action` / `ServiceJobEvaluateOnExit$action`.
const ACTION_MEMBER: &str = "action";
/// `QuotaShareResourceSharingConfiguration$strategy`.
const STRATEGY_MEMBER: &str = "strategy";
/// The member a quota share carries its resource-sharing configuration on
/// (`CreateQuotaShare$resourceSharingConfiguration`, and the same member of the update).
const RESOURCE_SHARING_CONFIGURATION_MEMBER: &str = "resourceSharingConfiguration";
/// `QuotaSharePreemptionConfiguration$inSharePreemption`.
const IN_SHARE_PREEMPTION_MEMBER: &str = "inSharePreemption";
/// `CreateServiceEnvironment$serviceEnvironmentType`.
const SERVICE_ENVIRONMENT_TYPE_MEMBER: &str = "serviceEnvironmentType";
/// The member a listing's job-status selector arrives on (`ListJobs$jobStatus`,
/// `ListServiceJobs$jobStatus`).
const JOB_STATUS_MEMBER: &str = "jobStatus";
/// The member a resource's desired state arrives on, on every operation that takes one.
const STATE_MEMBER: &str = "state";

/// The operations whose `state` member targets `JQState`
/// (`smithy_query(query="operation", operation="CreateJobQueue,UpdateJobQueue")`), which is
/// the member AWS refuses as a JOB QUEUE state.
const JOB_QUEUE_STATE_OPERATIONS: [&str; 2] = ["CreateJobQueue", "UpdateJobQueue"];

/// The operations whose `state` member targets `QuotaShareState` or
/// `ServiceEnvironmentState` (`smithy_query(query="operation",
/// operation="CreateQuotaShare,UpdateQuotaShare,CreateServiceEnvironment,UpdateServiceEnvironment")`),
/// which AWS refuses as a BARE state — the same member, worded without the resource's name.
const BARE_STATE_OPERATIONS: [&str; 4] = [
    "CreateQuotaShare",
    "UpdateQuotaShare",
    "CreateServiceEnvironment",
    "UpdateServiceEnvironment",
];

/// What a refusal of an enum member is worded from: the call that carried the value, the
/// request document it arrived in, the member the validating walk named, the value it
/// refused, and the set the model declares for that member.
///
/// `operation` and `body` are absent for a refusal raised outside a served request, where
/// the only wording that can be stated is the one that needs neither.
#[derive(Debug, Clone, Copy)]
pub struct RefusedEnumValue<'a> {
    /// The operation the request was routed to, as this service's routing table names it.
    pub operation: Option<&'a str>,
    /// The request's body exactly as it arrived, which is where a sentence that names a
    /// SIBLING member of the refused one reads that member.
    pub body: &'a [u8],
    /// The dotted member path the validating walk refused the value at.
    pub path: &'a str,
    /// The value that was refused, as the walk echoes it; `None` for a `@sensitive` member,
    /// whose value never reaches a response.
    pub value: Option<&'a str>,
    /// The value set the member's enum declares, in the order the model declares it.
    pub allowed: &'a [String],
}

impl<'a> RefusedEnumValue<'a> {
    /// A refusal of `value` at `path`, against the set `allowed`, carrying nothing about the
    /// call it arrived on.
    #[must_use]
    pub fn new(path: &'a str, value: Option<&'a str>, allowed: &'a [String]) -> Self {
        Self {
            operation: None,
            body: &[],
            path,
            value,
            allowed,
        }
    }

    /// The same refusal, with the request it arrived on in hand: the operation it was routed
    /// to and the document it carried.
    #[must_use]
    pub fn in_request(self, operation: &'a str, body: &'a [u8]) -> Self {
        Self {
            operation: Some(operation),
            body,
            ..self
        }
    }
}

/// The detail AWS Batch states for a value outside the closed set its member's enum
/// declares: the sentence that member's own validator words it with, and
/// [`super::enum_membership_detail`] for a member no sentence is recorded for.
#[must_use]
pub fn enum_value_detail(refused: &RefusedEnumValue<'_>) -> String {
    recorded_detail(refused)
        .unwrap_or_else(|| enum_membership_detail(refused.path, refused.allowed))
}

/// The sentence recorded for the member `refused` names, or `None` for a member this service
/// has none for — and for one whose sentence cannot be completed, because the value it
/// echoes was withheld or the sibling member it names is not in the document.
fn recorded_detail(refused: &RefusedEnumValue<'_>) -> Option<String> {
    // Every sentence below either echoes the refused value or is about a member whose own
    // name identifies it; a value the walk withheld leaves nothing to echo, so such a
    // refusal keeps the sentence that states no value at all.
    let value = refused.value?;
    let segments: Vec<&str> = refused.path.split('.').collect();
    let members = member_segments(&segments);
    let (position, member) = *members.last()?;
    let under = members
        .len()
        .checked_sub(2)
        .and_then(|outer| members.get(outer))
        .map(|(_, name)| *name);

    match (member, under) {
        // `ComputeResource$type` (`CRType`). Recorded for `CreateComputeEnvironment`: the
        // rejected type, and no valid-value list.
        (TYPE_MEMBER, Some(COMPUTE_RESOURCES_MEMBER)) => {
            Some(format!("Invalid compute resource type {value}."))
        }
        // `ResourceRequirement$type` (`ResourceType`). Recorded for
        // `RegisterJobDefinition`'s `containerProperties.resourceRequirements` and for its
        // `nodeProperties.nodeRangeProperties[].container.resourceRequirements` in the same
        // words, so one sentence serves the member wherever a container carries it — the
        // rejected value LEADS it.
        (TYPE_MEMBER, Some(RESOURCE_REQUIREMENTS_MEMBER)) => {
            Some(format!("{value} is not a supported type for resourceRequirement."))
        }
        // `Device$permissions` (`DeviceCgroupPermission`). Recorded for
        // `RegisterJobDefinition`'s `containerProperties.linuxParameters.devices`: a
        // definition can expose many devices, each with several permissions, so the sentence
        // names the rejected permission AND the `hostPath` of the device that carried it,
        // and closes with no period.
        (PERMISSIONS_MEMBER, Some(DEVICES_MEMBER)) => {
            let device = device_host_path(refused.body, &segments[..position])?;
            Some(format!("Invalid permission: {value} for device {device}"))
        }
        // `ServiceJobEvaluateOnExit$action` (`ServiceJobRetryAction`). Recorded for
        // `SubmitServiceJob`: AWS names the STRUCTURE, says "must be from", and lists the
        // declared values lower-cased and in alphabetical order — which is how the member
        // whose own doc says "the values aren't case sensitive" (`EvaluateOnExit$action`,
        // the job plane's spelling of the same structure) states the set it admits.
        (ACTION_MEMBER, Some(EVALUATE_ON_EXIT_MEMBER)) => Some(format!(
            "EvaluateOnExit action must be from [{}].",
            lowercased_alphabetical(refused.allowed).join(", ")
        )),
        // `QuotaShareResourceSharingConfiguration$strategy`
        // (`QuotaShareResourceSharingStrategy`). Recorded for `CreateQuotaShare`.
        (STRATEGY_MEMBER, Some(RESOURCE_SHARING_CONFIGURATION_MEMBER)) => Some(
            invalid_value_detail("strategy", "strategies", value, &bare_set(refused.allowed)),
        ),
        // `QuotaSharePreemptionConfiguration$inSharePreemption`
        // (`QuotaShareInSharePreemptionState`). Recorded for `CreateQuotaShare`: AWS names
        // the member in camelCase, verbatim from the model, in both clauses.
        (IN_SHARE_PREEMPTION_MEMBER, _) => Some(invalid_value_detail(
            "inSharePreemption state",
            "inSharePreemption states",
            value,
            &bare_set(refused.allowed),
        )),
        // `CreateServiceEnvironment$serviceEnvironmentType` (`ServiceEnvironmentType`).
        // Recorded with the accepted values rendered as DOUBLE-QUOTED strings, unlike every
        // other list in this module.
        (SERVICE_ENVIRONMENT_TYPE_MEMBER, _) => Some(invalid_value_detail(
            "service environment type",
            "service environment types",
            value,
            &quoted_set(refused.allowed),
        )),
        // The `jobStatus` member of a LISTING (`ListJobs`, `ListServiceJobs`): AWS echoes the
        // status it rejected and lists the statuses the member's own enum declares. Recorded
        // for `ListJobs` with a value that is no `JobStatus` in any case; the service-job
        // listing selects on the same kind of member and is worded from the set ITS member
        // declares, which the walk hands over.
        (JOB_STATUS_MEMBER, None) => Some(invalid_value_detail(
            "job status",
            "statuses",
            value,
            &bare_set(refused.allowed),
        )),
        // The `state` member: the same name on four resources, and AWS words the job
        // queue's with the resource's name and the quota share's and the service
        // environment's without it, so the operation is what tells them apart. The
        // compute-environment state (`CEState`) is worded by neither sentence here: no
        // refusal of it is recorded, so it keeps the one the fallback builds.
        (STATE_MEMBER, None) => {
            let operation = refused.operation?;
            let noun = if JOB_QUEUE_STATE_OPERATIONS.contains(&operation) {
                "job queue state"
            } else if BARE_STATE_OPERATIONS.contains(&operation) {
                "state"
            } else {
                return None;
            };
            Some(invalid_value_detail(
                noun,
                "states",
                value,
                &bare_set(refused.allowed),
            ))
        }
        _ => None,
    }
}

/// The form most of these refusals take: what was invalid, the value that was refused, and
/// the set the member admits.
///
/// `noun` is what AWS calls the member in the first clause and `plural` what it calls it in
/// the second, which is not always the plural of the first — a job queue's state is refused
/// as "Invalid job queue state …. Valid states are …" — so each call site states both.
fn invalid_value_detail(noun: &str, plural: &str, value: &str, values: &str) -> String {
    format!("Invalid {noun} {value}. Valid {plural} are [{values}].")
}

/// The declared value set as most of these sentences list it: the values in the order the
/// model declares them, comma-separated.
fn bare_set(allowed: &[String]) -> String {
    allowed.join(", ")
}

/// The declared value set as the service-environment-type refusal lists it: each value a
/// double-quoted string.
fn quoted_set(allowed: &[String]) -> String {
    allowed
        .iter()
        .map(|value| format!("\"{value}\""))
        .collect::<Vec<String>>()
        .join(", ")
}

/// The declared value set as the `evaluateOnExit` action refusal lists it: lower-cased, in
/// alphabetical order.
fn lowercased_alphabetical(allowed: &[String]) -> Vec<String> {
    let mut values: Vec<String> = allowed.iter().map(|value| value.to_lowercase()).collect();
    values.sort_unstable();
    values
}

/// The segments of a dotted violation path that name a MEMBER of a shape, each with its own
/// position in that path.
///
/// A value inside a list or a map is reported at `<member>.<position>.member`, whose last two
/// segments name a POSITION inside the collection — an element's index, or a key the caller
/// chose — rather than a member, so both are dropped. The positions are kept because the
/// sentence that names a SIBLING of the refused member has to address that member's own
/// element of the document.
fn member_segments<'p>(segments: &[&'p str]) -> Vec<(usize, &'p str)> {
    segments
        .iter()
        .enumerate()
        .filter(|(position, segment)| {
            !segment.is_empty()
                && **segment != COLLECTION_PATH_STEP
                && segments.get(position + 1) != Some(&COLLECTION_PATH_STEP)
        })
        .map(|(position, segment)| (position, *segment))
        .collect()
}

/// The `hostPath` of the device the refused permission belongs to: the `Device` the path
/// `device` addresses in the request document, and the `@required` member that names it,
/// stated up to [`MAX_ECHOED_LEN`].
///
/// `None` when the document cannot be read that way at all — nothing is guessed at, and the
/// refusal falls back to the sentence that names no device.
fn device_host_path(body: &[u8], device: &[&str]) -> Option<String> {
    let document: Value = ::serde_json::from_slice(body).ok()?;
    let host_path = addressed(&document, device)?
        .get(HOST_PATH_MEMBER)?
        .as_str()?;
    Some(echoed(host_path).to_string())
}

/// The longest a member this service reads out of the REQUEST is stated at in a refusal.
///
/// A refusal that quotes a member the caller controls has to bound what it quotes, or a
/// small request becomes an arbitrarily long response. The validating walk already elides
/// the value it refused to this same ceiling before handing it over
/// (`aws_smithy_schema_server::constraints`), so a member read beside that value is held to
/// the same one: the model gives `Device$hostPath` no `@length`, so nothing else bounds it.
const MAX_ECHOED_LEN: usize = 256;

/// `value` as a refusal states it: itself when it is within [`MAX_ECHOED_LEN`] bytes, and
/// its first [`MAX_ECHOED_LEN`] bytes cut back to a character boundary when it is longer.
fn echoed(value: &str) -> &str {
    if value.len() <= MAX_ECHOED_LEN {
        return value;
    }
    let mut end = MAX_ECHOED_LEN;
    while end > 0 && !value.is_char_boundary(end) {
        end -= 1;
    }
    value.get(..end).unwrap_or_default()
}

/// The value a dotted violation path's segments address in `document`.
///
/// The walk that spelled the path descended the request the same way: a member of a
/// structure or an entry of a map is addressed by name, an element of a list by its 1-BASED
/// position, and the collection step itself addresses nothing.
fn addressed<'d>(document: &'d Value, segments: &[&str]) -> Option<&'d Value> {
    let mut current = document;
    for segment in segments {
        if *segment == COLLECTION_PATH_STEP {
            continue;
        }
        current = match current {
            Value::Object(members) => members.get(*segment)?,
            Value::Array(elements) => {
                let position: usize = segment.parse().ok()?;
                elements.get(position.checked_sub(1)?)?
            }
            _ => return None,
        };
    }
    Some(current)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The value sets under test, in the order the MODEL declares them. Source:
    /// `smithy_query(query="shape", shape="CRType,JQState,QuotaShareState,
    /// QuotaShareResourceSharingStrategy,QuotaShareInSharePreemptionState,
    /// ServiceEnvironmentState,ServiceEnvironmentType,DeviceCgroupPermission,ResourceType,
    /// ServiceJobRetryAction",
    /// model_path="services/service-com-amazonaws-batch-awsbatchv20160810/smithy-model/com-amazonaws-batch-awsbatchv20160810.json")`.
    /// The MEMBERSHIP of each is checked against the generated `shared_types::*_VALUES` by
    /// the wire suite (`tests/all/enum_value_refusal_wording.rs`), so only the ORDER is
    /// written here.
    fn declared(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_string()).collect()
    }

    /// The detail for a refusal that carries an operation and a request document.
    fn detail(operation: &str, body: &str, path: &str, value: &str, allowed: &[&str]) -> String {
        let allowed = declared(allowed);
        enum_value_detail(
            &RefusedEnumValue::new(path, Some(value), &allowed)
                .in_request(operation, body.as_bytes()),
        )
    }

    /// One member worded by this module: where its value arrived, what was refused, and the
    /// sentence AWS states for it.
    struct Worded {
        /// What this case varies; named in the assertion.
        label: &'static str,
        /// The operation the request was routed to.
        operation: &'static str,
        /// The dotted path the validating walk refused the value at.
        path: &'static str,
        /// The value that was refused.
        value: &'static str,
        /// The set the model declares, in the order it declares it.
        allowed: &'static [&'static str],
        /// The sentence that member's own validator words the refusal with.
        expected: &'static str,
    }

    /// RULE: each member AWS words itself is worded in ITS sentence, wherever in the request
    /// the value arrives and whatever the value is.
    #[test]
    fn each_member_is_worded_in_its_own_sentence() {
        let cases = vec![
            Worded {
                label: "CreateComputeEnvironment computeResources.type",
                operation: "CreateComputeEnvironment",
                path: "computeResources.type",
                value: "FARGATE_ARM",
                allowed: &["EC2", "SPOT", "FARGATE", "FARGATE_SPOT", "ECS_MANAGED_INSTANCES"],
                expected: "Invalid compute resource type FARGATE_ARM.",
            },
            Worded {
                label: "UpdateComputeEnvironment computeResources.type",
                operation: "UpdateComputeEnvironment",
                path: "computeResources.type",
                value: "EC2_SPOT",
                allowed: &["EC2", "SPOT", "FARGATE", "FARGATE_SPOT", "ECS_MANAGED_INSTANCES"],
                expected: "Invalid compute resource type EC2_SPOT.",
            },
            Worded {
                label: "CreateJobQueue state",
                operation: "CreateJobQueue",
                path: "state",
                value: "PAUSED",
                allowed: &["ENABLED", "DISABLED"],
                expected: "Invalid job queue state PAUSED. Valid states are [ENABLED, \
                           DISABLED].",
            },
            Worded {
                label: "UpdateJobQueue state",
                operation: "UpdateJobQueue",
                path: "state",
                value: "enabled",
                allowed: &["ENABLED", "DISABLED"],
                expected: "Invalid job queue state enabled. Valid states are [ENABLED, \
                           DISABLED].",
            },
            Worded {
                label: "CreateQuotaShare state",
                operation: "CreateQuotaShare",
                path: "state",
                value: "PAUSED",
                allowed: &["ENABLED", "DISABLED"],
                expected: "Invalid state PAUSED. Valid states are [ENABLED, DISABLED].",
            },
            Worded {
                label: "UpdateServiceEnvironment state",
                operation: "UpdateServiceEnvironment",
                path: "state",
                value: "DRAINING",
                allowed: &["ENABLED", "DISABLED"],
                expected: "Invalid state DRAINING. Valid states are [ENABLED, DISABLED].",
            },
            Worded {
                label: "CreateQuotaShare resourceSharingConfiguration.strategy",
                operation: "CreateQuotaShare",
                path: "resourceSharingConfiguration.strategy",
                value: "BORROW",
                allowed: &["RESERVE", "LEND", "LEND_AND_BORROW"],
                expected: "Invalid strategy BORROW. Valid strategies are [RESERVE, LEND, \
                           LEND_AND_BORROW].",
            },
            Worded {
                label: "CreateQuotaShare preemptionConfiguration.inSharePreemption",
                operation: "CreateQuotaShare",
                path: "preemptionConfiguration.inSharePreemption",
                value: "ALWAYS",
                allowed: &["ENABLED", "DISABLED"],
                expected: "Invalid inSharePreemption state ALWAYS. Valid inSharePreemption \
                           states are [ENABLED, DISABLED].",
            },
            Worded {
                label: "CreateServiceEnvironment serviceEnvironmentType",
                operation: "CreateServiceEnvironment",
                path: "serviceEnvironmentType",
                value: "SAGEMAKER_INFERENCE",
                allowed: &["SAGEMAKER_TRAINING"],
                expected: "Invalid service environment type SAGEMAKER_INFERENCE. Valid service \
                           environment types are [\"SAGEMAKER_TRAINING\"].",
            },
            Worded {
                label: "RegisterJobDefinition containerProperties.resourceRequirements",
                operation: "RegisterJobDefinition",
                path: "containerProperties.resourceRequirements.1.member.type",
                value: "DISK",
                allowed: &["GPU", "VCPU", "MEMORY"],
                expected: "DISK is not a supported type for resourceRequirement.",
            },
            Worded {
                label: "RegisterJobDefinition a node range's container resourceRequirements",
                operation: "RegisterJobDefinition",
                path: "nodeProperties.nodeRangeProperties.1.member.container.\
                       resourceRequirements.2.member.type",
                value: "STORAGE",
                allowed: &["GPU", "VCPU", "MEMORY"],
                expected: "STORAGE is not a supported type for resourceRequirement.",
            },
            Worded {
                label: "SubmitServiceJob retryStrategy.evaluateOnExit.action",
                operation: "SubmitServiceJob",
                path: "retryStrategy.evaluateOnExit.1.member.action",
                value: "IGNORE",
                allowed: &["RETRY", "EXIT"],
                expected: "EvaluateOnExit action must be from [exit, retry].",
            },
        ];

        for case in cases {
            let built = detail(case.operation, "{}", case.path, case.value, case.allowed);
            assert_eq!(
                built, case.expected,
                "case {}: expected the sentence AWS words this member with, got {built:?}",
                case.label
            );
        }
    }

    /// RULE (the sibling the device-permission sentence names): the refusal names the
    /// `hostPath` of the device whose own entry carried the rejected permission, whichever
    /// element of the list and whichever position in its permissions that is.
    #[test]
    fn a_device_permission_names_the_device_that_carried_it() {
        let body = ::serde_json::json!({
            "jobDefinitionName": "jd",
            "type": "container",
            "containerProperties": {
                "linuxParameters": {
                    "devices": [
                        {"hostPath": "/dev/null", "permissions": ["READ"]},
                        {"hostPath": "/dev/fuse", "permissions": ["READ", "EXECUTE"]},
                    ],
                },
            },
        })
        .to_string();
        let permissions = declared(&["READ", "WRITE", "MKNOD"]);

        for (case, path, value, expected) in [
            (
                "the second device's second permission",
                "containerProperties.linuxParameters.devices.2.member.permissions.2.member",
                "EXECUTE",
                "Invalid permission: EXECUTE for device /dev/fuse",
            ),
            (
                "the first device's only permission",
                "containerProperties.linuxParameters.devices.1.member.permissions.1.member",
                "APPEND",
                "Invalid permission: APPEND for device /dev/null",
            ),
        ] {
            let built = enum_value_detail(
                &RefusedEnumValue::new(path, Some(value), &permissions)
                    .in_request("RegisterJobDefinition", body.as_bytes()),
            );
            assert_eq!(
                built, expected,
                "case {case}: expected the permission and its device named, got {built:?}"
            );
        }
    }

    /// RULE (a member with no sentence of its own, and a refusal with nothing to word one
    /// from): the generic sentence is what is stated — for an enum member this service
    /// publishes no wording for, for a `state` refusal raised outside a served request, and
    /// for a device permission whose device the document does not hold.
    #[test]
    fn a_member_without_its_own_sentence_keeps_the_generic_one() {
        let states = declared(&["ENABLED", "DISABLED"]);
        let permissions = declared(&["READ", "WRITE", "MKNOD"]);
        let capabilities = declared(&["EC2", "FARGATE", "MANAGED_INSTANCES"]);

        for (case, built, expected) in [
            (
                "the compute-environment state, which no refusal of is recorded",
                detail(
                    "CreateComputeEnvironment",
                    "{}",
                    "state",
                    "PAUSED",
                    &["ENABLED", "DISABLED"],
                ),
                "State must be one of [ENABLED, DISABLED].",
            ),
            (
                "platformCapabilities, an enum inside a list",
                detail(
                    "RegisterJobDefinition",
                    "{}",
                    "platformCapabilities.1.member",
                    "EKS",
                    &["EC2", "FARGATE", "MANAGED_INSTANCES"],
                ),
                "Platform capabilities must be one of [EC2, FARGATE, MANAGED_INSTANCES].",
            ),
            (
                "a state refused outside a served request",
                enum_value_detail(&RefusedEnumValue::new("state", Some("PAUSED"), &states)),
                "State must be one of [ENABLED, DISABLED].",
            ),
            (
                "a value the walk withheld",
                enum_value_detail(
                    &RefusedEnumValue::new("state", None, &states)
                        .in_request("CreateJobQueue", b"{}"),
                ),
                "State must be one of [ENABLED, DISABLED].",
            ),
            (
                "a device the request document does not hold",
                enum_value_detail(
                    &RefusedEnumValue::new(
                        "containerProperties.linuxParameters.devices.1.member.permissions.1.member",
                        Some("EXECUTE"),
                        &permissions,
                    )
                    .in_request("RegisterJobDefinition", b"{}"),
                ),
                "Permissions must be one of [READ, WRITE, MKNOD].",
            ),
            (
                "a capability refused with no request document at all",
                enum_value_detail(&RefusedEnumValue::new(
                    "platformCapabilities.3.member",
                    Some("EKS"),
                    &capabilities,
                )),
                "Platform capabilities must be one of [EC2, FARGATE, MANAGED_INSTANCES].",
            ),
        ] {
            assert_eq!(
                built, expected,
                "case {case}: expected the generic sentence, got {built:?}"
            );
        }
    }

    /// RULE (what a refusal quotes is bounded): the device a permission refusal names is
    /// stated up to [`MAX_ECHOED_LEN`] bytes and cut at a character boundary, so no request
    /// turns a refusal into an arbitrarily long response.
    #[test]
    fn the_device_a_refusal_names_is_bounded() {
        let permissions = declared(&["READ", "WRITE", "MKNOD"]);
        let path = "containerProperties.linuxParameters.devices.1.member.permissions.1.member";

        for (case, host_path) in [
            ("a host path far longer than the ceiling", "/dev/".to_string() + &"d".repeat(4096)),
            (
                "a host path whose character spans the ceiling",
                "/dev/".to_string() + &"é".repeat(4096),
            ),
        ] {
            let body = ::serde_json::json!({
                "containerProperties": {
                    "linuxParameters": {
                        "devices": [{"hostPath": host_path, "permissions": ["EXECUTE"]}],
                    },
                },
            })
            .to_string();
            let built = enum_value_detail(
                &RefusedEnumValue::new(path, Some("EXECUTE"), &permissions)
                    .in_request("RegisterJobDefinition", body.as_bytes()),
            );
            let stated = built
                .strip_prefix("Invalid permission: EXECUTE for device ")
                .unwrap_or_else(|| panic!("case {case}: expected the device sentence, got {built:?}"));
            assert!(
                stated.len() <= MAX_ECHOED_LEN,
                "case {case}: expected at most {MAX_ECHOED_LEN} bytes of the device, got {} \
                 ({stated:?})",
                stated.len()
            );
            assert!(
                host_path.starts_with(stated),
                "case {case}: expected a prefix of the device the request carried, got {stated:?}"
            );
        }
    }

    /// RULE (the path parse): a dotted path names the member it fired on and the member that
    /// member arrived under, whatever collection steps lie between them.
    #[test]
    fn a_path_names_its_member_and_the_member_it_arrived_under() {
        for (case, path, expected) in [
            ("a top-level member", "state", vec!["state"]),
            (
                "a member of a nested structure",
                "computeResources.type",
                vec!["computeResources", "type"],
            ),
            (
                "an element of a list",
                "platformCapabilities.7.member",
                vec!["platformCapabilities"],
            ),
            (
                "an entry of a map, whose key the caller chose",
                "tags.a-key-the-caller-chose.member",
                vec!["tags"],
            ),
            (
                "a member of an element of a list",
                "containerProperties.resourceRequirements.1.member.type",
                vec!["containerProperties", "resourceRequirements", "type"],
            ),
            (
                "an element of a list inside an element of a list",
                "containerProperties.linuxParameters.devices.2.member.permissions.3.member",
                vec![
                    "containerProperties",
                    "linuxParameters",
                    "devices",
                    "permissions",
                ],
            ),
        ] {
            let segments: Vec<&str> = path.split('.').collect();
            let members: Vec<&str> = member_segments(&segments)
                .into_iter()
                .map(|(_, member)| member)
                .collect();
            assert_eq!(
                members, expected,
                "case {case}: expected the member chain of {path:?}, got {members:?}"
            );
        }
    }

    /// RULE (the document walk): the segments of a path address the value the validating
    /// walk reached, through structures, 1-based list positions and map entries alike.
    #[test]
    fn a_paths_segments_address_the_value_the_walk_reached() {
        let document = ::serde_json::json!({
            "containerProperties": {
                "linuxParameters": {
                    "devices": [
                        {"hostPath": "/dev/null"},
                        {"hostPath": "/dev/fuse"},
                    ],
                },
            },
            "tags": {"team": "batch"},
        });

        for (case, path, expected) in [
            (
                "the first element of a list",
                "containerProperties.linuxParameters.devices.1.member",
                ::serde_json::json!({"hostPath": "/dev/null"}),
            ),
            (
                "the second element of a list",
                "containerProperties.linuxParameters.devices.2.member",
                ::serde_json::json!({"hostPath": "/dev/fuse"}),
            ),
            (
                "a map entry the caller keyed",
                "tags.team.member",
                ::serde_json::json!("batch"),
            ),
        ] {
            let segments: Vec<&str> = path.split('.').collect();
            let found = addressed(&document, &segments);
            assert_eq!(
                found,
                Some(&expected),
                "case {case}: expected the addressed value of {path:?}, got {found:?}"
            );
        }

        for (case, path) in [
            ("a position past the end of the list", "containerProperties.linuxParameters.devices.3.member"),
            ("position zero, which the walk never spells", "containerProperties.linuxParameters.devices.0.member"),
            ("a member no object holds", "containerProperties.ecsProperties.containers.1.member"),
        ] {
            let segments: Vec<&str> = path.split('.').collect();
            assert_eq!(
                addressed(&document, &segments),
                None,
                "case {case}: expected {path:?} to address nothing"
            );
        }
    }
}
