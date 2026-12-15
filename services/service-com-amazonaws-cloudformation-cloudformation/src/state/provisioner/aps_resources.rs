// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of Amazon Managed Service for Prometheus' own control plane:
//! the workspace an `AWS::APS::Workspace` declares, the anomaly detector, the resource policy
//! and the rule groups namespace that live on one. One file of [`super`]'s per-type arms,
//! dispatched to by its `Provisioner`.
//!
//! ## Why the resources are really created
//!
//! A workspace is where that service stores and serves metrics: `CreateWorkspace` takes the
//! alias the workspace is called by, the customer managed key its data is encrypted with and
//! its tags — no identifier at all — and answers the `ws-`-prefixed `workspaceId` it minted
//! with the ARN built around it. That ARN is what this type's `Ref` returns and the handle every
//! later call about the workspace takes (its `{workspaceId}` label, its tag plane, and the
//! `Workspace` property of every resource that lives on one), so it becomes the resource's
//! physical id, replacing the stand-in the naming rules computed. A stack reporting the
//! workspace created while nothing created it would publish an endpoint serving nothing: no
//! metrics ingested, no query answered, no rule evaluated and no policy in force.
//!
//! The three resources that live on a workspace are created by that service's own calls too —
//! `CreateAnomalyDetector`, `PutResourcePolicy` and `CreateRuleGroupsNamespace` — each
//! addressed by the workspace the declaration names, so each is really there for a client that
//! reads the stack's outputs and calls that service with them.
//!
//! ## The creation is held open
//!
//! `CreateWorkspace` answers the workspace `CREATING` ("Workspace is being created. Deletion is
//! disallowed until status is ACTIVE"), and that service refuses a child of a workspace that is
//! not yet `ACTIVE` — so the workspace's creation is held open until it reports it `ACTIVE`
//! ([`aps_workspace_readiness`]), which is also when the declared alert manager definition, the
//! two logging configurations and the workspace configuration are applied: each is written by a
//! call of its own that the workspace has to be `ACTIVE` for. Each of the three children is held
//! open the same way, on its own status.
//!
//! ## What the resources publish
//!
//! The ARN that service answered and the identifier inside it, plus — for a workspace — the
//! Prometheus endpoint it serves the workspace at, which is read off its own report of the
//! workspace rather than composed here ([`aps_workspace_ready_attributes`]).
//!
//! ## What a declaration that service refuses does
//!
//! Nothing here checks a declared value: every constraint is that service's own — a rule groups
//! namespace in a workspace this account does not hold is refused BY it with the 404 its
//! `{workspaceId}` label answers for an unresolved parent, as is an anomaly detector whose
//! Random Cut Forest query no supported PromQL aggregation operator wraps, a policy document it
//! will not take and a tag key in the reserved namespace. Each of those refusals is what fails
//! the resource and rolls the stack back, which is what a client calling that service directly
//! would see.

use super::*;

/// That service's signing name, from its model (`sigv4Name: aps`, which is also its
/// `awsService.arnNamespace`), and it speaks `restJson1` — so its calls ride on
/// [`call_rest_json_named`], each on the URI its own operation's `@http` binding declares,
/// naming the operation so a refusal is reported the way that service's own SDK raises it.
pub(crate) const APS_SIGNING_NAME: &str = "aps";

/// The collection `CreateWorkspace` is bound to (`POST /workspaces`), and the collection every
/// per-workspace URI hangs off (`/workspaces/{workspaceId}`).
const WORKSPACES_URI: &str = "/workspaces";

/// The sub-resources of one workspace, as that service's own `@http` bindings nest them under
/// it.
const ALERT_MANAGER_DEFINITION_SEGMENT: &str = "alertmanager/definition";
const LOGGING_SEGMENT: &str = "logging";
const QUERY_LOGGING_SEGMENT: &str = "logging/query";
const CONFIGURATION_SEGMENT: &str = "configuration";
const POLICY_SEGMENT: &str = "policy";
const ALIAS_SEGMENT: &str = "alias";
const ANOMALY_DETECTORS_SEGMENT: &str = "anomalydetectors";
const RULE_GROUPS_NAMESPACES_SEGMENT: &str = "rulegroupsnamespaces";

/// The operations this module calls, as that service's own model names them.
const CREATE_WORKSPACE: &str = "CreateWorkspace";
const DESCRIBE_WORKSPACE: &str = "DescribeWorkspace";
const DELETE_WORKSPACE: &str = "DeleteWorkspace";
const UPDATE_WORKSPACE_ALIAS: &str = "UpdateWorkspaceAlias";
const UPDATE_WORKSPACE_CONFIGURATION: &str = "UpdateWorkspaceConfiguration";
const PUT_ALERT_MANAGER_DEFINITION: &str = "PutAlertManagerDefinition";
const DESCRIBE_ALERT_MANAGER_DEFINITION: &str = "DescribeAlertManagerDefinition";
const DELETE_ALERT_MANAGER_DEFINITION: &str = "DeleteAlertManagerDefinition";
const CREATE_LOGGING_CONFIGURATION: &str = "CreateLoggingConfiguration";
const UPDATE_LOGGING_CONFIGURATION: &str = "UpdateLoggingConfiguration";
const DESCRIBE_LOGGING_CONFIGURATION: &str = "DescribeLoggingConfiguration";
const DELETE_LOGGING_CONFIGURATION: &str = "DeleteLoggingConfiguration";
const CREATE_QUERY_LOGGING_CONFIGURATION: &str = "CreateQueryLoggingConfiguration";
const UPDATE_QUERY_LOGGING_CONFIGURATION: &str = "UpdateQueryLoggingConfiguration";
const DESCRIBE_QUERY_LOGGING_CONFIGURATION: &str = "DescribeQueryLoggingConfiguration";
const DELETE_QUERY_LOGGING_CONFIGURATION: &str = "DeleteQueryLoggingConfiguration";
const CREATE_ANOMALY_DETECTOR: &str = "CreateAnomalyDetector";
const PUT_ANOMALY_DETECTOR: &str = "PutAnomalyDetector";
const DESCRIBE_ANOMALY_DETECTOR: &str = "DescribeAnomalyDetector";
const DELETE_ANOMALY_DETECTOR: &str = "DeleteAnomalyDetector";
const PUT_RESOURCE_POLICY: &str = "PutResourcePolicy";
const DESCRIBE_RESOURCE_POLICY: &str = "DescribeResourcePolicy";
const DELETE_RESOURCE_POLICY: &str = "DeleteResourcePolicy";
const CREATE_RULE_GROUPS_NAMESPACE: &str = "CreateRuleGroupsNamespace";
const PUT_RULE_GROUPS_NAMESPACE: &str = "PutRuleGroupsNamespace";
const DESCRIBE_RULE_GROUPS_NAMESPACE: &str = "DescribeRuleGroupsNamespace";
const DELETE_RULE_GROUPS_NAMESPACE: &str = "DeleteRuleGroupsNamespace";
const TAG_RESOURCE: &str = "TagResource";

/// The error code that service answers for a resource it does not hold
/// (`ResourceNotFoundException`, the modelled 404 of every read, update and delete of this
/// family), judged on the CODE and never on a message that carries the request's own values.
const APS_RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The status codes of that service this module BRANCHES on, as its own
/// `WorkspaceStatusCode`/`RuleGroupsNamespaceStatusCode`/`AnomalyDetectorStatusCode` and
/// `WorkspacePolicyStatusCode` enumerations spell them: the one a resource is SERVED in, and the
/// two it settles in when it could not be brought up.
const APS_ACTIVE: &str = "ACTIVE";
const APS_CREATION_FAILED: &str = "CREATION_FAILED";
const APS_UPDATE_FAILED: &str = "UPDATE_FAILED";

/// The members a status structure of that service reports.
const STATUS_MEMBER: &str = "status";
const STATUS_CODE_MEMBER: &str = "statusCode";
const STATUS_REASON_MEMBER: &str = "statusReason";

/// The members that service's answers carry the identities of this family in.
const WORKSPACE_MEMBER: &str = "workspace";
const WORKSPACE_ID_MEMBER: &str = "workspaceId";
const ARN_MEMBER: &str = "arn";
const ALIAS_MEMBER: &str = "alias";
const PROMETHEUS_ENDPOINT_MEMBER: &str = "prometheusEndpoint";
const KMS_KEY_ARN_MEMBER: &str = "kmsKeyArn";
const ANOMALY_DETECTOR_MEMBER: &str = "anomalyDetector";
const ANOMALY_DETECTOR_ID_MEMBER: &str = "anomalyDetectorId";
const RULE_GROUPS_NAMESPACE_MEMBER: &str = "ruleGroupsNamespace";
const POLICY_DOCUMENT_MEMBER: &str = "policyDocument";
const POLICY_STATUS_MEMBER: &str = "policyStatus";
const REVISION_ID_MEMBER: &str = "revisionId";
const DATA_MEMBER: &str = "data";
const NAME_MEMBER: &str = "name";
const TAGS_MEMBER: &str = "tags";

/// The `@idempotencyToken` every create and put of this family carries, and how many characters
/// the token this provisioner sends carries.
///
/// Derived from the resource's own computed physical id — itself a function of the stack and the
/// resource's logical id — so a create repeated for one declaration (a rollback that is resumed)
/// asks for the same resource rather than a second one. DERIVED rather than sent as that id: the
/// member is `@length 1..64` over `^[!-~]+$`, which an ARN is longer than.
const CLIENT_TOKEN_MEMBER: &str = "clientToken";
const CLIENT_TOKEN_CHARS: usize = 32;

/// The property each child type names the WORKSPACE it lives on by: the ARN of that workspace,
/// which is what the sibling resource's `Ref` returns.
///
/// Two spellings are read, because the family publishes both: a rule groups namespace and an
/// anomaly detector state a `Workspace`, and a resource policy a `WorkspaceArn`. Either names
/// the same thing — the workspace's own ARN — so a declaration using either reaches the same
/// call rather than being refused for the spelling.
pub(crate) const APS_WORKSPACE_PROPERTY: &str = "Workspace";
pub(crate) const APS_WORKSPACE_ARN_PROPERTY: &str = "WorkspaceArn";

/// The property a workspace and an anomaly detector state the name they are CALLED by in, which
/// is not an identity: two workspaces may share an alias.
pub(crate) const APS_ALIAS_PROPERTY: &str = "Alias";

/// The properties of an `AWS::APS::Workspace` whose value goes through unchanged under the
/// member named beside it, as (property, member) pairs: every property that `CreateWorkspace`
/// itself takes is the member of the same name with a lower-cased initial.
const WORKSPACE_MEMBERS: &[(&str, &str)] =
    &[(APS_ALIAS_PROPERTY, ALIAS_MEMBER), ("KmsKeyArn", KMS_KEY_ARN_MEMBER)];

/// The properties of that type this module applies through a CALL OF THEIR OWN, once the
/// workspace is `ACTIVE` ([`reconcile_workspace_children`]): the alert manager definition, the
/// rules-and-alerting logging configuration, the query logging configuration and the workspace
/// configuration are each a sub-resource of the workspace with its own create, update and
/// delete, so none of them is a member of `CreateWorkspace`.
const ALERT_MANAGER_DEFINITION_PROPERTY: &str = "AlertManagerDefinition";
const LOGGING_CONFIGURATION_PROPERTY: &str = "LoggingConfiguration";
const QUERY_LOGGING_CONFIGURATION_PROPERTY: &str = "QueryLoggingConfiguration";
const WORKSPACE_CONFIGURATION_PROPERTY: &str = "WorkspaceConfiguration";

/// Every property of an `AWS::APS::Workspace` this module applies, so one it does not is
/// REFUSED rather than dropped ([`refuse_unmapped_properties`]): a workspace reported created
/// without the key, the rules or the limits its declaration asked for is the shallow success
/// these arms exist to avoid.
const WORKSPACE_PROPERTIES: &[&str] = &[
    ALERT_MANAGER_DEFINITION_PROPERTY,
    APS_ALIAS_PROPERTY,
    "KmsKeyArn",
    LOGGING_CONFIGURATION_PROPERTY,
    QUERY_LOGGING_CONFIGURATION_PROPERTY,
    "Tags",
    WORKSPACE_CONFIGURATION_PROPERTY,
];

/// The members `UpdateWorkspaceConfiguration` takes the declared workspace configuration as:
/// the retention period and the three windows it takes as plain numbers, with the per-label-set
/// limits mapped one structure at a time ([`limits_per_label_set`]) because a label set is a MAP
/// whose keys are label names rather than member names.
const WORKSPACE_CONFIGURATION_MEMBERS: &[(&str, &str)] = &[
    ("OutOfOrderTimeWindowInSeconds", "outOfOrderTimeWindowInSeconds"),
    ("RetentionPeriodInDays", "retentionPeriodInDays"),
    ("RuleQueryOffsetInSeconds", "ruleQueryOffsetInSeconds"),
];
const LIMITS_PER_LABEL_SET_PROPERTY: &str = "LimitsPerLabelSet";
const LIMITS_PER_LABEL_SET_MEMBER: &str = "limitsPerLabelSet";
const LABEL_SET_PROPERTY: &str = "LabelSet";
const LABEL_SET_MEMBER: &str = "labelSet";
const LIMITS_PROPERTY: &str = "Limits";
const LIMITS_MEMBER: &str = "limits";
const MAX_SERIES_PROPERTY: &str = "MaxSeries";
const MAX_SERIES_MEMBER: &str = "maxSeries";

/// The member `CreateLoggingConfiguration` and `UpdateLoggingConfiguration` take the log group
/// the rules-and-alerting logs are vended to as, which is the one member that type's
/// `LoggingConfiguration` property declares.
const LOG_GROUP_ARN_PROPERTY: &str = "LogGroupArn";
const LOG_GROUP_ARN_MEMBER: &str = "logGroupArn";

/// The members the query logging configuration's own call takes: the list of destinations, each
/// a CloudWatch Logs log group with the Query-Samples-Processed threshold queries are logged
/// above.
const DESTINATIONS_PROPERTY: &str = "Destinations";
const DESTINATIONS_MEMBER: &str = "destinations";
const CLOUDWATCH_LOGS_PROPERTY: &str = "CloudWatchLogs";
const CLOUDWATCH_LOGS_MEMBER: &str = "cloudWatchLogs";
const FILTERS_PROPERTY: &str = "Filters";
const FILTERS_MEMBER: &str = "filters";
const QSP_THRESHOLD_PROPERTY: &str = "QspThreshold";
const QSP_THRESHOLD_MEMBER: &str = "qspThreshold";

/// The properties of an `AWS::APS::AnomalyDetector` whose value goes through unchanged under the
/// member named beside it: each is that member with a lower-cased initial.
const ANOMALY_DETECTOR_MEMBERS: &[(&str, &str)] = &[
    (APS_ALIAS_PROPERTY, ALIAS_MEMBER),
    ("EvaluationIntervalInSeconds", "evaluationIntervalInSeconds"),
];

/// The members `PutAnomalyDetector` shares with the create, which is what a CHANGED declaration
/// of one reaches the detector through: that call takes the interval, the missing-data action,
/// the configuration and the labels, addressed by the workspace and the detector's own id.
const ANOMALY_DETECTOR_UPDATE_MEMBERS: &[(&str, &str)] =
    &[("EvaluationIntervalInSeconds", "evaluationIntervalInSeconds")];

/// The property a detector states its Prometheus metric labels in, and the member the create and
/// the put take them as: a MAP keyed by label name, which is why the declaration is MAPPED onto
/// it ([`insert_labels`]) rather than copied across as the declaration wrote it.
const LABELS_PROPERTY: &str = "Labels";
const LABELS_MEMBER: &str = "labels";

/// The two properties of that type whose value is a UNION or a nested structure and so is mapped
/// one member at a time, and the members the API takes them as.
const CONFIGURATION_PROPERTY: &str = "Configuration";
const CONFIGURATION_MEMBER: &str = "configuration";
const RANDOM_CUT_FOREST_PROPERTY: &str = "RandomCutForest";
const RANDOM_CUT_FOREST_MEMBER: &str = "randomCutForest";
const MISSING_DATA_ACTION_PROPERTY: &str = "MissingDataAction";
const MISSING_DATA_ACTION_MEMBER: &str = "missingDataAction";

/// The members of the `RandomCutForest` configuration, and of the two thresholds inside it: each
/// is the property with a lower-cased initial.
const RANDOM_CUT_FOREST_MEMBERS: &[(&str, &str)] = &[
    ("Query", "query"),
    ("SampleSize", "sampleSize"),
    ("ShingleSize", "shingleSize"),
];
const IGNORE_NEAR_EXPECTED_PROPERTIES: &[(&str, &str)] = &[
    ("IgnoreNearExpectedFromAbove", "ignoreNearExpectedFromAbove"),
    ("IgnoreNearExpectedFromBelow", "ignoreNearExpectedFromBelow"),
];
const IGNORE_NEAR_EXPECTED_MEMBERS: &[(&str, &str)] = &[("Amount", "amount"), ("Ratio", "ratio")];

/// The members of the missing-data action union, which is one of two flags.
const MISSING_DATA_ACTION_MEMBERS: &[(&str, &str)] =
    &[("MarkAsAnomaly", "markAsAnomaly"), ("Skip", "skip")];

/// Every property of an `AWS::APS::AnomalyDetector` this module applies.
const ANOMALY_DETECTOR_PROPERTIES: &[&str] = &[
    APS_ALIAS_PROPERTY,
    CONFIGURATION_PROPERTY,
    "EvaluationIntervalInSeconds",
    LABELS_PROPERTY,
    MISSING_DATA_ACTION_PROPERTY,
    "Tags",
    APS_WORKSPACE_PROPERTY,
    APS_WORKSPACE_ARN_PROPERTY,
];

/// Every property of an `AWS::APS::ResourcePolicy` this module applies: the document the policy
/// grants with, and the workspace it is attached to.
const POLICY_DOCUMENT_PROPERTY: &str = "PolicyDocument";
const RESOURCE_POLICY_PROPERTIES: &[&str] = &[
    POLICY_DOCUMENT_PROPERTY,
    APS_WORKSPACE_PROPERTY,
    APS_WORKSPACE_ARN_PROPERTY,
];

/// Every property of an `AWS::APS::RuleGroupsNamespace` this module applies: the rules document
/// the namespace holds, the name it is addressed by inside its workspace, that workspace, and
/// its tags.
const DATA_PROPERTY: &str = "Data";
const RULE_GROUPS_NAMESPACE_PROPERTIES: &[&str] = &[
    DATA_PROPERTY,
    "Name",
    "Tags",
    APS_WORKSPACE_PROPERTY,
    APS_WORKSPACE_ARN_PROPERTY,
];

// ---------------------------------------------------------------------------
// AWS::APS::Workspace
// ---------------------------------------------------------------------------

/// Create the workspace an `AWS::APS::Workspace` declares, so a client that read the ARN out of
/// the stack's outputs finds the workspace in that service's own `DescribeWorkspace` and can
/// ingest and query metrics at the endpoint it reports.
///
/// The identity is that service's: the ARN it minted becomes this resource's physical id — what
/// this type's `Ref` returns and what every resource that lives on the workspace names it by —
/// and it is reported back beside the `workspaceId` inside it.
///
/// The sub-resources the declaration asks for are NOT applied here: each of their calls requires
/// the workspace to be `ACTIVE`, which it is not when the create answers, so they are applied
/// where the creation's wait is released ([`aps_workspace_readiness`]).
pub(super) async fn create_aps_workspace(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, WORKSPACE_PROPERTIES)?;
    let properties = declared_properties(resource);
    let mut request = Map::new();
    request.insert(
        CLIENT_TOKEN_MEMBER.to_string(),
        Value::String(client_token(resource)),
    );
    copy_members(&properties, WORKSPACE_MEMBERS, &mut request);
    insert_tags(&mut request, resource, propagated);
    let answered = call_aps(
        ctx,
        region,
        CREATE_WORKSPACE,
        "POST",
        WORKSPACES_URI,
        Some(&Value::Object(request)),
    )
    .await?;
    let arn = reported_text(&answered, ARN_MEMBER).unwrap_or_default();
    let workspace_id = reported_text(&answered, WORKSPACE_ID_MEMBER).unwrap_or_default();
    if arn.is_empty() || workspace_id.is_empty() {
        // There would be no handle a client could call that service with, and nothing for the
        // stack to publish, so this is a failed create rather than a created resource.
        return Err(answered_without_identity(CREATE_WORKSPACE));
    }
    let mut attributes = BTreeMap::new();
    attributes.insert(template::APS_ARN_ATTRIBUTE.to_string(), arn.clone());
    attributes.insert(
        template::APS_WORKSPACE_ID_ATTRIBUTE.to_string(),
        workspace_id,
    );
    Ok(Created {
        physical_resource_id: Some(arn),
        attributes,
    })
}

/// Whether the workspace this stack created has come up, and — once it has — the sub-resources
/// its declaration asks for, applied through the calls that write them.
///
/// "Workspace is being created. Deletion is disallowed until status is ACTIVE"
/// (`WorkspaceStatusCode$CREATING`), and that service refuses a rule groups namespace, a policy,
/// an alert manager definition, a logging configuration or a workspace configuration while the
/// workspace is not `ACTIVE` — so the resource's creation is finished once it reports it there,
/// and that is the one moment the declared sub-resources can be written.
///
/// A workspace that service reports `CREATION_FAILED` is not going to come up, so the
/// resource's creation fails with that report rather than waiting the window out; a refusal of
/// one of the sub-resource calls fails it the same way a refused create does.
pub(super) async fn aps_workspace_readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
    declared: Option<&Value>,
) -> Result<Readiness, Refusal> {
    let workspace_id = addressed_workspace(physical_resource_id)?;
    let Some(workspace) = read_workspace(ctx, region, &workspace_id).await? else {
        return Err(no_longer_held(physical_resource_id));
    };
    let status = status_code_of(&workspace);
    if status == APS_CREATION_FAILED {
        return Ok(Readiness::Failed(
            super::lifecycle_progress::unstabilised_reason(
                template::APS_WORKSPACE,
                physical_resource_id,
                status_reason_of(&workspace).as_deref(),
            ),
        ));
    }
    if status != APS_ACTIVE {
        return Ok(Readiness::Pending(status));
    }
    match reconcile_workspace_children(ctx, region, &workspace_id, declared).await {
        Ok(()) => Ok(Readiness::Ready),
        Err(refusal) => Ok(Readiness::Refused(refusal)),
    }
}

/// The attributes the workspace publishes now that service reports it up: the ARN and the id it
/// holds the workspace under, and the Prometheus endpoint it serves the workspace at — "the
/// Prometheus endpoint available for this workspace", an address only that service can state,
/// which its create does not answer at all.
pub(super) async fn aps_workspace_ready_attributes(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<BTreeMap<String, String>, Refusal> {
    let workspace_id = addressed_workspace(physical_resource_id)?;
    let Some(workspace) = read_workspace(ctx, region, &workspace_id).await? else {
        return Ok(BTreeMap::new());
    };
    let mut attributes = reported_attributes(
        &workspace,
        &[
            (template::APS_ARN_ATTRIBUTE, ARN_MEMBER),
            (template::APS_WORKSPACE_ID_ATTRIBUTE, WORKSPACE_ID_MEMBER),
        ],
    );
    if let Some(endpoint) = reported_text(&workspace, PROMETHEUS_ENDPOINT_MEMBER) {
        attributes.insert(
            template::APS_PROMETHEUS_ENDPOINT_ATTRIBUTE.to_string(),
            reachable_endpoint(ctx, &endpoint),
        );
    }
    Ok(attributes)
}

/// The endpoint that service reports for the workspace, as an address the CLIENT that reads it
/// off the stack can reach: the path that service announced, under THIS emulator's own endpoint.
///
/// The attribute is a URL a client follows later — a remote-write target, a Grafana datasource,
/// an SDK caller's base URL — so it has to lead back to the emulator. That service composes the
/// endpoint from the host the REQUEST reached it on, and the request that created the workspace
/// is this provisioner's in-process one, whose host is the service's signing name rather than an
/// address anything listens on; the PATH is that service's own and is kept exactly as it
/// announced it.
fn reachable_endpoint(ctx: &smithy_server_runtime::OperationContext<'_>, reported: &str) -> String {
    let path = reported
        .find("://")
        .map(|scheme| &reported[scheme + "://".len()..])
        .and_then(|authority| authority.find('/').map(|slash| &authority[slash..]))
        .unwrap_or(reported);
    format!(
        "{}{path}",
        ctx.endpoint().as_str().trim_end_matches('/')
    )
}

/// Apply a changed declaration to the workspace the stack created.
///
/// The sub-resources are reconciled FIRST and the ALIAS last: `UpdateWorkspaceAlias` leaves the
/// workspace `UPDATING` ("Updates are allowed only when status is ACTIVE"), which is a status
/// every sub-resource call refuses, so writing the children after the alias would refuse the
/// very change the declaration asks for. The declared tags are applied through that service's
/// own `TagResource` on the workspace's ARN, the one call that changes the tags of a resource
/// that exists.
///
/// `KmsKeyArn` never reaches here: no call of that service re-keys a workspace, so a declaration
/// naming another key replaces the resource ([`template::replacement_properties`]).
pub(super) async fn update_aps_workspace(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    let workspace_id = addressed_workspace(&resource.physical_resource_id)?;
    reconcile_workspace_children(ctx, region, &workspace_id, Some(declared)).await?;
    apply_declared_tags(ctx, region, &resource.physical_resource_id, declared).await?;
    let mut request = Map::new();
    if let Some(alias) = declared.get(APS_ALIAS_PROPERTY) {
        request.insert(ALIAS_MEMBER.to_string(), alias.clone());
    }
    request.insert(
        CLIENT_TOKEN_MEMBER.to_string(),
        Value::String(change_token(resource, declared)),
    );
    call_aps(
        ctx,
        region,
        UPDATE_WORKSPACE_ALIAS,
        "POST",
        &workspace_sub_uri(&workspace_id, ALIAS_SEGMENT),
        Some(&Value::Object(request)),
    )
    .await?;
    // The alias the workspace now carries is that service's to report, and it reports the one in
    // force rather than the one this call asked for, so the resource's attributes are left as
    // they stand: the ARN and the id are unchanged by a rename.
    Ok(Created::default())
}

/// Delete the workspace a stack created, by the id inside the ARN it was created under — this
/// resource's physical id. One that service no longer holds (`ResourceNotFoundException`) is
/// already in the state the delete asks for.
pub(super) async fn delete_aps_workspace(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let workspace_id = addressed_workspace(physical_resource_id)?;
    absent_is_deleted(
        call_aps(
            ctx,
            region,
            DELETE_WORKSPACE,
            "DELETE",
            &workspace_uri(&workspace_id),
            None,
        )
        .await,
    )
}

/// Whether that service has finished removing the workspace.
///
/// `DeleteWorkspace` leaves the workspace `DELETING` ("Workspace is being deleted. Deletions are
/// allowed only when status is ACTIVE"), so it is still there when the delete answers and the
/// deletion is finished once that service no longer holds it.
pub(super) async fn aps_workspace_removal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Removal, Refusal> {
    let workspace_id = addressed_workspace(physical_resource_id)?;
    Ok(match read_workspace(ctx, region, &workspace_id).await? {
        Some(workspace) => Removal::Pending(status_code_of(&workspace)),
        None => Removal::Gone,
    })
}

/// The workspace's configuration as that service reports it, for drift detection: the members it
/// reports under the names this type declares. A workspace it no longer holds was deleted, which
/// is what `None` reports.
pub(super) async fn describe_aps_workspace(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let workspace_id = addressed_workspace(physical_resource_id)?;
    Ok(read_workspace(ctx, region, &workspace_id)
        .await?
        .map(|workspace| {
            reported_as_properties(
                &workspace,
                &[
                    (APS_ALIAS_PROPERTY, ALIAS_MEMBER),
                    ("KmsKeyArn", KMS_KEY_ARN_MEMBER),
                ],
            )
        }))
}

/// Write the sub-resources of a workspace its declaration states, through the call that writes
/// each: the alert manager definition, the rules-and-alerting logging configuration, the query
/// logging configuration and the workspace configuration.
///
/// Each is reconciled rather than created: a definition is written by the PUT documented
/// "Updates an existing alert manager definition in a workspace. If the workspace does not
/// already have one, it creates it", and each logging configuration is created where the
/// workspace has none and updated where it has one — so one declaration applied twice (a create
/// whose wait is released, then an update) leaves one sub-resource rather than a conflict. A
/// declaration that no longer states one takes it away.
async fn reconcile_workspace_children(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    workspace_id: &str,
    declared: Option<&Value>,
) -> Result<(), Refusal> {
    let Some(declared) = declared else {
        // The caller holds no declaration, so nothing is known to apply; the workspace itself is
        // untouched.
        return Ok(());
    };
    let declared = &aps_declaration(declared);
    // Each is BOXED for the reason [`call_aps`] is: the four nested together would make this
    // future, and the readiness answer that holds it, the largest the walk carries.
    Box::pin(reconcile_alert_manager_definition(
        ctx, region, workspace_id, declared,
    ))
    .await?;
    Box::pin(reconcile_logging_configuration(
        ctx, region, workspace_id, declared,
    ))
    .await?;
    Box::pin(reconcile_query_logging_configuration(
        ctx, region, workspace_id, declared,
    ))
    .await?;
    Box::pin(reconcile_workspace_configuration(
        ctx, region, workspace_id, declared,
    ))
    .await
}

/// The alert manager definition the declaration states, put on the workspace; one it no longer
/// states is deleted where the workspace has one.
async fn reconcile_alert_manager_definition(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    workspace_id: &str,
    declared: &Value,
) -> Result<(), Refusal> {
    let uri = workspace_sub_uri(workspace_id, ALERT_MANAGER_DEFINITION_SEGMENT);
    let Some(definition) = declared
        .get(ALERT_MANAGER_DEFINITION_PROPERTY)
        .and_then(document_text)
    else {
        if read_optional(ctx, region, DESCRIBE_ALERT_MANAGER_DEFINITION, &uri)
            .await?
            .is_some()
        {
            absent_is_deleted(
                call_aps(
                    ctx,
                    region,
                    DELETE_ALERT_MANAGER_DEFINITION,
                    "DELETE",
                    &uri,
                    None,
                )
                .await,
            )?;
        }
        return Ok(());
    };
    // `AlertManagerDefinitionData` is a BLOB, which the restJson1 wire carries base64-encoded
    // while the declaration states the document's own text.
    let mut request = Map::new();
    request.insert(
        DATA_MEMBER.to_string(),
        Value::String(::aws_smithy_types::base64::encode(definition.as_bytes())),
    );
    call_aps(
        ctx,
        region,
        PUT_ALERT_MANAGER_DEFINITION,
        "PUT",
        &uri,
        Some(&Value::Object(request)),
    )
    .await?;
    Ok(())
}

/// The rules-and-alerting logging configuration the declaration states, created where the
/// workspace has none and updated where it has one; one it no longer states is deleted.
async fn reconcile_logging_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    workspace_id: &str,
    declared: &Value,
) -> Result<(), Refusal> {
    let uri = workspace_sub_uri(workspace_id, LOGGING_SEGMENT);
    let held = read_optional(ctx, region, DESCRIBE_LOGGING_CONFIGURATION, &uri)
        .await?
        .is_some();
    let Some(configuration) = declared.get(LOGGING_CONFIGURATION_PROPERTY) else {
        if held {
            absent_is_deleted(
                call_aps(ctx, region, DELETE_LOGGING_CONFIGURATION, "DELETE", &uri, None)
                    .await,
            )?;
        }
        return Ok(());
    };
    let mut request = Map::new();
    if let Some(log_group) = configuration.get(LOG_GROUP_ARN_PROPERTY) {
        request.insert(LOG_GROUP_ARN_MEMBER.to_string(), log_group.clone());
    }
    let (operation, method) = match held {
        true => (UPDATE_LOGGING_CONFIGURATION, "PUT"),
        false => (CREATE_LOGGING_CONFIGURATION, "POST"),
    };
    call_aps(
        ctx,
        region,
        operation,
        method,
        &uri,
        Some(&Value::Object(request)),
    )
    .await?;
    Ok(())
}

/// The query logging configuration the declaration states, in exactly the position the one
/// above is in: created where the workspace has none, updated where it has one, deleted where
/// the declaration no longer states it.
async fn reconcile_query_logging_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    workspace_id: &str,
    declared: &Value,
) -> Result<(), Refusal> {
    let uri = workspace_sub_uri(workspace_id, QUERY_LOGGING_SEGMENT);
    let held = read_optional(ctx, region, DESCRIBE_QUERY_LOGGING_CONFIGURATION, &uri)
        .await?
        .is_some();
    let Some(configuration) = declared.get(QUERY_LOGGING_CONFIGURATION_PROPERTY) else {
        if held {
            absent_is_deleted(
                call_aps(
                    ctx,
                    region,
                    DELETE_QUERY_LOGGING_CONFIGURATION,
                    "DELETE",
                    &uri,
                    None,
                )
                .await,
            )?;
        }
        return Ok(());
    };
    let mut request = Map::new();
    if let Some(Value::Array(destinations)) = configuration.get(DESTINATIONS_PROPERTY) {
        request.insert(
            DESTINATIONS_MEMBER.to_string(),
            Value::Array(destinations.iter().map(logging_destination).collect()),
        );
    }
    let (operation, method) = match held {
        true => (UPDATE_QUERY_LOGGING_CONFIGURATION, "PUT"),
        false => (CREATE_QUERY_LOGGING_CONFIGURATION, "POST"),
    };
    call_aps(
        ctx,
        region,
        operation,
        method,
        &uri,
        Some(&Value::Object(request)),
    )
    .await?;
    Ok(())
}

/// One declared query-logging destination as the member that call takes it as: the CloudWatch
/// Logs log group it vends to and the Query-Samples-Processed threshold it logs above.
fn logging_destination(declared: &Value) -> Value {
    let mut destination = Map::new();
    if let Some(logs) = declared.get(CLOUDWATCH_LOGS_PROPERTY) {
        destination.insert(
            CLOUDWATCH_LOGS_MEMBER.to_string(),
            mapped_members(logs, &[(LOG_GROUP_ARN_PROPERTY, LOG_GROUP_ARN_MEMBER)]),
        );
    }
    if let Some(filters) = declared.get(FILTERS_PROPERTY) {
        destination.insert(
            FILTERS_MEMBER.to_string(),
            mapped_members(filters, &[(QSP_THRESHOLD_PROPERTY, QSP_THRESHOLD_MEMBER)]),
        );
    }
    Value::Object(destination)
}

/// The workspace configuration the declaration states, applied through the one call that writes
/// it — `UpdateWorkspaceConfiguration`, documented "create or update the label sets, label set
/// limits, and retention period of a workspace", so it is the create and the update alike. A
/// declaration stating none leaves the workspace's own defaults in force rather than resetting
/// them.
async fn reconcile_workspace_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    workspace_id: &str,
    declared: &Value,
) -> Result<(), Refusal> {
    let Some(configuration) = declared.get(WORKSPACE_CONFIGURATION_PROPERTY) else {
        return Ok(());
    };
    let mut request = Map::new();
    if let Some(members) = configuration.as_object() {
        copy_members(members, WORKSPACE_CONFIGURATION_MEMBERS, &mut request);
    }
    if let Some(Value::Array(limits)) = configuration.get(LIMITS_PER_LABEL_SET_PROPERTY) {
        request.insert(
            LIMITS_PER_LABEL_SET_MEMBER.to_string(),
            Value::Array(limits.iter().map(limits_per_label_set).collect()),
        );
    }
    if request.is_empty() {
        return Ok(());
    }
    call_aps(
        ctx,
        region,
        UPDATE_WORKSPACE_CONFIGURATION,
        "PATCH",
        &workspace_sub_uri(workspace_id, CONFIGURATION_SEGMENT),
        Some(&Value::Object(request)),
    )
    .await?;
    Ok(())
}

/// One declared per-label-set limit as the member that call takes it as.
///
/// The LABEL SET is a map from label NAME to label value, whose keys are the caller's own data
/// rather than modelled member names — so its names are never re-cased, and the declaration is
/// mapped onto that map from either spelling CloudFormation publishes such a property in
/// ([`declared_key_value_pairs`]), exactly as a detector's labels are ([`insert_labels`]).
fn limits_per_label_set(declared: &Value) -> Value {
    let mut entry = Map::new();
    if let Some(label_set) = declared.get(LABEL_SET_PROPERTY) {
        entry.insert(
            LABEL_SET_MEMBER.to_string(),
            Value::Object(key_value_map(&declared_key_value_pairs(Some(label_set)))),
        );
    }
    if let Some(limits) = declared.get(LIMITS_PROPERTY) {
        entry.insert(
            LIMITS_MEMBER.to_string(),
            mapped_members(limits, &[(MAX_SERIES_PROPERTY, MAX_SERIES_MEMBER)]),
        );
    }
    Value::Object(entry)
}

// ---------------------------------------------------------------------------
// AWS::APS::AnomalyDetector
// ---------------------------------------------------------------------------

/// Create the anomaly detector an `AWS::APS::AnomalyDetector` declares, so the query the
/// template states really is evaluated in the workspace it names and a client that read the ARN
/// out of the stack's outputs finds the detector in that service's own
/// `DescribeAnomalyDetector`.
///
/// The identity is that service's: `CreateAnomalyDetector` takes no identifier — the workspace
/// addresses the create and the declaration states the alias, the interval and the algorithm
/// configuration — and answers the `ad-`-prefixed id it minted with the ARN built around it,
/// which becomes this resource's physical id.
pub(super) async fn create_aps_anomaly_detector(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, ANOMALY_DETECTOR_PROPERTIES)?;
    let properties = declared_properties(resource);
    let workspace_id = declared_workspace(resource, &resource.properties)?;
    let mut request = Map::new();
    request.insert(
        CLIENT_TOKEN_MEMBER.to_string(),
        Value::String(client_token(resource)),
    );
    copy_members(&properties, ANOMALY_DETECTOR_MEMBERS, &mut request);
    insert_labels(&properties, &mut request);
    // The ALIAS is `@required` on the create: a declaration that states none still describes a
    // detector, so the create is made under the name CloudFormation decided for the resource —
    // the same value the sibling types are named by ([`declared_name`]).
    request
        .entry(ALIAS_MEMBER.to_string())
        .or_insert_with(|| Value::String(declared_name(resource)));
    insert_detector_configuration(&properties, &mut request);
    insert_tags(&mut request, resource, propagated);
    let answered = call_aps(
        ctx,
        region,
        CREATE_ANOMALY_DETECTOR,
        "POST",
        &workspace_sub_uri(&workspace_id, ANOMALY_DETECTORS_SEGMENT),
        Some(&Value::Object(request)),
    )
    .await?;
    let arn = reported_text(&answered, ARN_MEMBER).unwrap_or_default();
    let detector_id = reported_text(&answered, ANOMALY_DETECTOR_ID_MEMBER).unwrap_or_default();
    if arn.is_empty() || detector_id.is_empty() {
        return Err(answered_without_identity(CREATE_ANOMALY_DETECTOR));
    }
    let mut attributes = BTreeMap::new();
    attributes.insert(template::APS_ARN_ATTRIBUTE.to_string(), arn.clone());
    attributes.insert(
        template::APS_ANOMALY_DETECTOR_ID_ATTRIBUTE.to_string(),
        detector_id,
    );
    Ok(Created {
        physical_resource_id: Some(arn),
        attributes,
    })
}

/// Whether the anomaly detector this stack created has come up: `CreateAnomalyDetector` answers
/// it `CREATING`, and a detector in that status evaluates nothing yet, so the resource's
/// creation is finished once that service reports it `ACTIVE`. One it reports
/// `CREATION_FAILED` is not going to come up.
pub(super) async fn aps_anomaly_detector_readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Readiness, Refusal> {
    let reported = read_anomaly_detector(ctx, region, physical_resource_id)
        .await?
        .ok_or_else(|| no_longer_held(physical_resource_id))?;
    Ok(settled(
        template::APS_ANOMALY_DETECTOR,
        physical_resource_id,
        &reported,
    ))
}

/// Apply a changed declaration to the detector the stack created, through `PutAnomalyDetector` —
/// the call that "updates the existing anomaly detector" addressed by the workspace and the
/// detector's own id. Its `@idempotencyToken` is derived from the CHANGE, so one detector's
/// successive changes are successive tokens.
pub(super) async fn update_aps_anomaly_detector(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    let (workspace_id, detector_id) = addressed_detector(&resource.physical_resource_id)?;
    let properties = aps_declaration(declared)
        .as_object()
        .cloned()
        .unwrap_or_else(Map::new);
    let mut request = Map::new();
    copy_members(&properties, ANOMALY_DETECTOR_UPDATE_MEMBERS, &mut request);
    insert_labels(&properties, &mut request);
    insert_detector_configuration(&properties, &mut request);
    request.insert(
        CLIENT_TOKEN_MEMBER.to_string(),
        Value::String(change_token(resource, declared)),
    );
    call_aps(
        ctx,
        region,
        PUT_ANOMALY_DETECTOR,
        "PUT",
        &detector_uri(&workspace_id, &detector_id),
        Some(&Value::Object(request)),
    )
    .await?;
    // No tag change travels with a detector's update: "the only resources that can be tagged are
    // workspaces, scrapers, and rule groups namespaces" (`UntagResource$tagKeys`), so a detector
    // carries the tags its create was given.
    Ok(Created::default())
}

/// Delete the anomaly detector a stack created, by the workspace and the id inside the ARN it
/// was created under. One that service no longer holds is already in the state the delete asks
/// for.
pub(super) async fn delete_aps_anomaly_detector(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let (workspace_id, detector_id) = addressed_detector(physical_resource_id)?;
    absent_is_deleted(
        call_aps(
            ctx,
            region,
            DELETE_ANOMALY_DETECTOR,
            "DELETE",
            &detector_uri(&workspace_id, &detector_id),
            None,
        )
        .await,
    )
}

/// Whether that service has finished removing the detector: `DeleteAnomalyDetector` leaves it
/// `DELETING`, so it is still there when the delete answers.
pub(super) async fn aps_anomaly_detector_removal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Removal, Refusal> {
    Ok(
        match read_anomaly_detector(ctx, region, physical_resource_id).await? {
            Some(detector) => Removal::Pending(status_code_of(&detector)),
            None => Removal::Gone,
        },
    )
}

/// The detector's configuration as that service reports it, for drift detection: the scalar
/// members it reports under the names this type declares.
pub(super) async fn describe_aps_anomaly_detector(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    Ok(read_anomaly_detector(ctx, region, physical_resource_id)
        .await?
        .map(|detector| {
            reported_as_properties(
                &detector,
                &[
                    (APS_ALIAS_PROPERTY, ALIAS_MEMBER),
                    (
                        "EvaluationIntervalInSeconds",
                        "evaluationIntervalInSeconds",
                    ),
                ],
            )
        }))
}

/// The Prometheus metric labels a detector's declaration states, as the `labels` MAP the create
/// and the put take them as.
///
/// The member is a map from label NAME to label value — keys of the REQUESTER's own rather than
/// modelled member names — so the declaration is mapped onto it from either spelling
/// CloudFormation publishes such a property in ([`declared_key_value_pairs`]): a declaration
/// stating the `[{Key, Value}]` list reaches the same map as one stating the map itself, instead
/// of travelling as a list that service has no member for. A declaration that states the
/// property states the labels the detector is to carry, so an empty one asks for none; one that
/// states no label property at all asks for no label.
fn insert_labels(properties: &Map<String, Value>, request: &mut Map<String, Value>) {
    let Some(declared) = properties.get(LABELS_PROPERTY) else {
        return;
    };
    request.insert(
        LABELS_MEMBER.to_string(),
        Value::Object(key_value_map(&declared_key_value_pairs(Some(declared)))),
    );
}

/// The detector's algorithm configuration and its missing-data action as the members the create
/// and the put take them as.
///
/// Both are UNIONS whose member names are the declaration's property names with a lower-cased
/// initial, and the Random Cut Forest structure inside the first is mapped one member at a time
/// rather than re-cased wholesale: the two thresholds it carries are unions of their own, and a
/// re-casing walk would have to know that much anyway.
fn insert_detector_configuration(properties: &Map<String, Value>, request: &mut Map<String, Value>) {
    if let Some(configuration) = properties.get(CONFIGURATION_PROPERTY) {
        let mut mapped = Map::new();
        if let Some(forest) = configuration.get(RANDOM_CUT_FOREST_PROPERTY) {
            mapped.insert(
                RANDOM_CUT_FOREST_MEMBER.to_string(),
                random_cut_forest(forest),
            );
        }
        request.insert(CONFIGURATION_MEMBER.to_string(), Value::Object(mapped));
    }
    if let Some(action) = properties.get(MISSING_DATA_ACTION_PROPERTY) {
        request.insert(
            MISSING_DATA_ACTION_MEMBER.to_string(),
            missing_data_action(action),
        );
    }
}

/// One declared missing-data action as the member the create and the put take it as.
///
/// The union's two members are FLAGS — "marks missing data points as anomalies" and "skips
/// evaluation when data is missing" — so the member a declaration STATES is the action it
/// selects, and what it states it with is the flag: `false` turns that action off, and a member
/// stated as anything else at all selects it, which is what a declaration that spells the choice
/// as the member's presence states ([`selected_action`]).
fn missing_data_action(declared: &Value) -> Value {
    let mut action = Map::new();
    for (property, member) in MISSING_DATA_ACTION_MEMBERS {
        if let Some(stated) = declared.get(*property) {
            action.insert((*member).to_string(), selected_action(stated));
        }
    }
    Value::Object(action)
}

/// The flag one stated missing-data action carries: the boolean the declaration states, and
/// otherwise the choice its presence makes.
fn selected_action(stated: &Value) -> Value {
    Value::Bool(stated.as_bool().unwrap_or(true))
}

/// One declared Random Cut Forest configuration as that union's member: the query and the two
/// window sizes, with each of the two "ignore near expected" thresholds mapped as the union it
/// is.
fn random_cut_forest(declared: &Value) -> Value {
    let mut forest = Map::new();
    if let Some(members) = declared.as_object() {
        copy_members(members, RANDOM_CUT_FOREST_MEMBERS, &mut forest);
    }
    for (property, member) in IGNORE_NEAR_EXPECTED_PROPERTIES {
        if let Some(threshold) = declared.get(*property) {
            forest.insert(
                (*member).to_string(),
                mapped_members(threshold, IGNORE_NEAR_EXPECTED_MEMBERS),
            );
        }
    }
    Value::Object(forest)
}

// ---------------------------------------------------------------------------
// AWS::APS::ResourcePolicy
// ---------------------------------------------------------------------------

/// Put the resource-based policy an `AWS::APS::ResourcePolicy` declares onto the workspace it
/// names, so the principals the document grants really can query that workspace and the ones it
/// does not are really denied.
///
/// `PutResourcePolicy` is documented "Creates or updates a resource-based policy", so the call
/// that created the resource is the call that applies a changed declaration to it
/// ([`update_aps_resource_policy`]). The resource IS the attachment, so its physical id is the
/// ARN of the workspace the policy is on — the declaration's own value, which the deployment has
/// by then re-pointed at the ARN that service minted for a workspace of the same stack.
pub(super) async fn put_aps_resource_policy(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, RESOURCE_POLICY_PROPERTIES)?;
    let workspace_arn = declared_workspace_arn(resource, declared)?;
    let workspace_id = addressed_workspace(&workspace_arn)?;
    let document = declared
        .get(POLICY_DOCUMENT_PROPERTY)
        .and_then(document_text)
        .filter(|text| !text.is_empty())
        .ok_or_else(|| Refusal {
            code: MISSING_PROPERTY_CODE.to_string(),
            message: format!(
                "{} declares no {POLICY_DOCUMENT_PROPERTY}",
                resource.resource_type
            ),
        })?;
    let uri = workspace_sub_uri(&workspace_id, POLICY_SEGMENT);
    let mut request = Map::new();
    request.insert(POLICY_DOCUMENT_MEMBER.to_string(), Value::String(document));
    request.insert(
        CLIENT_TOKEN_MEMBER.to_string(),
        Value::String(change_token(resource, declared)),
    );
    // A put over a policy that exists carries the revision it is replacing, which is that
    // service's own optimistic-concurrency member: the policy in force is what the stack is
    // changing, so the revision it reports is the one the put states.
    if let Some(held) = read_optional(ctx, region, DESCRIBE_RESOURCE_POLICY, &uri).await? {
        if let Some(revision) = reported_text(&held, REVISION_ID_MEMBER) {
            request.insert(REVISION_ID_MEMBER.to_string(), Value::String(revision));
        }
    }
    call_aps(
        ctx,
        region,
        PUT_RESOURCE_POLICY,
        "PUT",
        &uri,
        Some(&Value::Object(request)),
    )
    .await?;
    Ok(Created {
        physical_resource_id: Some(workspace_arn),
        attributes: BTreeMap::new(),
    })
}

/// Whether the policy this stack put is in force: `PutResourcePolicy` answers it `CREATING`
/// ("Resource-based Policy is being created. Update/Deletion is disallowed until Resource-based
/// Policy is ACTIVE and Workspace is ACTIVE"), so the resource's creation is finished once that
/// service reports the policy `ACTIVE`.
pub(super) async fn aps_resource_policy_readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Readiness, Refusal> {
    let reported = read_resource_policy(ctx, region, physical_resource_id)
        .await?
        .ok_or_else(|| no_longer_held(physical_resource_id))?;
    let status = reported_text(&reported, POLICY_STATUS_MEMBER).unwrap_or_default();
    Ok(match status == APS_ACTIVE {
        true => Readiness::Ready,
        false => Readiness::Pending(status),
    })
}

/// Apply a changed declaration to the policy in force, which is the same put that created it.
pub(super) async fn update_aps_resource_policy(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    put_aps_resource_policy(ctx, region, resource, declared).await
}

/// Take the policy off the workspace it is on, by the workspace in this resource's physical id.
/// One that service no longer holds is already in the state the delete asks for.
pub(super) async fn delete_aps_resource_policy(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let workspace_id = addressed_workspace(physical_resource_id)?;
    absent_is_deleted(
        call_aps(
            ctx,
            region,
            DELETE_RESOURCE_POLICY,
            "DELETE",
            &workspace_sub_uri(&workspace_id, POLICY_SEGMENT),
            None,
        )
        .await,
    )
}

/// Whether that service has finished taking the policy off: `DeleteResourcePolicy` leaves it
/// `DELETING`, so it is still attached when the delete answers.
pub(super) async fn aps_resource_policy_removal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Removal, Refusal> {
    Ok(
        match read_resource_policy(ctx, region, physical_resource_id).await? {
            Some(policy) => Removal::Pending(
                reported_text(&policy, POLICY_STATUS_MEMBER).unwrap_or_default(),
            ),
            None => Removal::Gone,
        },
    )
}

/// The policy as that service reports it, for drift detection: the document in force, under the
/// name this type declares it.
pub(super) async fn describe_aps_resource_policy(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    Ok(read_resource_policy(ctx, region, physical_resource_id)
        .await?
        .map(|policy| {
            reported_as_properties(
                &policy,
                &[(POLICY_DOCUMENT_PROPERTY, POLICY_DOCUMENT_MEMBER)],
            )
        }))
}

// ---------------------------------------------------------------------------
// AWS::APS::RuleGroupsNamespace
// ---------------------------------------------------------------------------

/// Create the rule groups namespace an `AWS::APS::RuleGroupsNamespace` declares, so the
/// recording and alerting rules the template states are really evaluated in the workspace it
/// names.
///
/// The namespace's own NAME is what the declaration states — it is the handle every call of that
/// service on one takes, beside the workspace — while the ARN it is held under carries the
/// workspace id that service minted, so that ARN is this resource's physical id.
pub(super) async fn create_aps_rule_groups_namespace(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, RULE_GROUPS_NAMESPACE_PROPERTIES)?;
    let workspace_id = declared_workspace(resource, &resource.properties)?;
    let mut request = Map::new();
    request.insert(
        CLIENT_TOKEN_MEMBER.to_string(),
        Value::String(client_token(resource)),
    );
    request.insert(
        NAME_MEMBER.to_string(),
        Value::String(declared_name(resource)),
    );
    request.insert(
        DATA_MEMBER.to_string(),
        Value::String(namespace_data(resource, &resource.properties)?),
    );
    insert_tags(&mut request, resource, propagated);
    let answered = call_aps(
        ctx,
        region,
        CREATE_RULE_GROUPS_NAMESPACE,
        "POST",
        &workspace_sub_uri(&workspace_id, RULE_GROUPS_NAMESPACES_SEGMENT),
        Some(&Value::Object(request)),
    )
    .await?;
    let arn = reported_text(&answered, ARN_MEMBER).unwrap_or_default();
    if arn.is_empty() {
        return Err(answered_without_identity(CREATE_RULE_GROUPS_NAMESPACE));
    }
    let mut attributes = BTreeMap::new();
    attributes.insert(template::APS_ARN_ATTRIBUTE.to_string(), arn.clone());
    Ok(Created {
        physical_resource_id: Some(arn),
        attributes,
    })
}

/// Whether the namespace this stack created has come up: its create answers it `CREATING`
/// ("Namespace is being created. Update/Deletion is disallowed until namespace is ACTIVE and
/// workspace status is ACTIVE"), so the resource's creation is finished once that service
/// reports it `ACTIVE`, and a namespace it reports `CREATION_FAILED` or `UPDATE_FAILED` is not
/// going to come up.
pub(super) async fn aps_rule_groups_namespace_readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Readiness, Refusal> {
    let reported = read_rule_groups_namespace(ctx, region, physical_resource_id)
        .await?
        .ok_or_else(|| no_longer_held(physical_resource_id))?;
    Ok(settled(
        template::APS_RULE_GROUPS_NAMESPACE,
        physical_resource_id,
        &reported,
    ))
}

/// Apply a changed declaration to the namespace the stack created, through
/// `PutRuleGroupsNamespace` — the call that "updates an existing rule groups namespace",
/// addressed by the workspace and the namespace's own name.
pub(super) async fn update_aps_rule_groups_namespace(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    let (workspace_id, name) = addressed_namespace(&resource.physical_resource_id)?;
    let mut request = Map::new();
    request.insert(
        DATA_MEMBER.to_string(),
        Value::String(namespace_data(resource, declared)?),
    );
    request.insert(
        CLIENT_TOKEN_MEMBER.to_string(),
        Value::String(change_token(resource, declared)),
    );
    call_aps(
        ctx,
        region,
        PUT_RULE_GROUPS_NAMESPACE,
        "PUT",
        &namespace_uri(&workspace_id, &name),
        Some(&Value::Object(request)),
    )
    .await?;
    apply_declared_tags(ctx, region, &resource.physical_resource_id, declared).await?;
    Ok(Created::default())
}

/// Delete the namespace a stack created, by the workspace and the name inside the ARN it was
/// created under. One that service no longer holds is already in the state the delete asks for.
pub(super) async fn delete_aps_rule_groups_namespace(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let (workspace_id, name) = addressed_namespace(physical_resource_id)?;
    absent_is_deleted(
        call_aps(
            ctx,
            region,
            DELETE_RULE_GROUPS_NAMESPACE,
            "DELETE",
            &namespace_uri(&workspace_id, &name),
            None,
        )
        .await,
    )
}

/// Whether that service has finished removing the namespace: its delete leaves it `DELETING`, so
/// it is still there when the delete answers.
pub(super) async fn aps_rule_groups_namespace_removal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Removal, Refusal> {
    Ok(
        match read_rule_groups_namespace(ctx, region, physical_resource_id).await? {
            Some(namespace) => Removal::Pending(status_code_of(&namespace)),
            None => Removal::Gone,
        },
    )
}

/// The namespace as that service reports it, for drift detection: its name and the rules
/// document it holds, which that service reports as the base64 of the blob it stored — decoded
/// back to the text the declaration states.
pub(super) async fn describe_aps_rule_groups_namespace(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    Ok(read_rule_groups_namespace(ctx, region, physical_resource_id)
        .await?
        .map(|namespace| {
            let mut reported = Map::new();
            if let Some(name) = reported_text(&namespace, NAME_MEMBER) {
                reported.insert("Name".to_string(), Value::String(name));
            }
            if let Some(data) = reported_text(&namespace, DATA_MEMBER)
                .and_then(|encoded| ::aws_smithy_types::base64::decode(&encoded).ok())
                .and_then(|bytes| String::from_utf8(bytes).ok())
            {
                reported.insert(DATA_PROPERTY.to_string(), Value::String(data));
            }
            Value::Object(reported)
        }))
}

/// The rules document the declaration states, as the blob the create and the put take.
///
/// `RuleGroupsNamespaceData` is a BLOB, which the restJson1 wire carries base64-encoded while
/// the declaration states the document's own text. A declaration carrying none describes no
/// namespace that could be created — the property is REQUIRED — so it is refused here rather
/// than sent as a request that service would have to reject.
fn namespace_data(resource: &StoredResource, declared: &Value) -> Result<String, Refusal> {
    let text = declared
        .get(DATA_PROPERTY)
        .and_then(document_text)
        .filter(|text| !text.is_empty())
        .ok_or_else(|| Refusal {
            code: MISSING_PROPERTY_CODE.to_string(),
            message: format!("{} declares no {DATA_PROPERTY}", resource.resource_type),
        })?;
    Ok(::aws_smithy_types::base64::encode(text.as_bytes()))
}

// ---------------------------------------------------------------------------
// The reads, the addressing and the shared members
// ---------------------------------------------------------------------------

/// Call one operation of that service on the URI its own `@http` binding declares.
///
/// The call is BOXED, so this module's own futures stay small whatever they nest: a stack's
/// provisioning walk shares one stack with every arm it runs, and a call that reaches another
/// service through this emulator's own transport is the largest future here.
///
/// A refusal is passed on with the owning service's own EXCEPTION NAME opening its message, with
/// `: ` after it: the providers of this family report the exception their SDK raised as that SDK
/// renders one, so a refusal reaches the failed resource's reason as
/// `<ExceptionName>: <the service's sentence>` — the wording a client of that service reads for
/// the same refusal. The CODE is untouched, so the `HandlerErrorCode` class the failure is filed
/// under is still the one that code falls in, and the branches that read a not-found answer
/// still read it.
async fn call_aps(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    method: &'static str,
    uri: &str,
    body: Option<&Value>,
) -> Result<Value, Refusal> {
    Box::pin(call_rest_json_named(
        ctx,
        APS_SIGNING_NAME,
        region,
        operation,
        method,
        uri,
        body,
    ))
    .await
    .map_err(|refusal| Refusal {
        message: format!("{}: {}", refusal.code, refusal.message),
        code: refusal.code,
    })
}

/// One READ of that service whose answer is `None` where it holds no such resource
/// (`ResourceNotFoundException`, judged on the CODE and never on a message that carries the
/// request's own values).
async fn read_optional(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    uri: &str,
) -> Result<Option<Value>, Refusal> {
    match call_aps(ctx, region, operation, "GET", uri, None).await {
        Ok(answered) => Ok(Some(answered)),
        Err(refusal) if refusal.code == APS_RESOURCE_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The workspace that service reports for `workspace_id`, as its own `WorkspaceDescription`, or
/// `None` where it no longer holds one.
async fn read_workspace(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    workspace_id: &str,
) -> Result<Option<Value>, Refusal> {
    Ok(read_optional(
        ctx,
        region,
        DESCRIBE_WORKSPACE,
        &workspace_uri(workspace_id),
    )
    .await?
    .and_then(|answered| answered.get(WORKSPACE_MEMBER).cloned()))
}

/// The detector that service reports for the ARN that is this resource's physical id, as its own
/// `AnomalyDetectorDescription`, or `None` where it no longer holds one.
async fn read_anomaly_detector(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let (workspace_id, detector_id) = addressed_detector(physical_resource_id)?;
    Ok(read_optional(
        ctx,
        region,
        DESCRIBE_ANOMALY_DETECTOR,
        &detector_uri(&workspace_id, &detector_id),
    )
    .await?
    .and_then(|answered| answered.get(ANOMALY_DETECTOR_MEMBER).cloned()))
}

/// The policy that service reports for the workspace in this resource's physical id, or `None`
/// where the workspace holds none.
async fn read_resource_policy(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let workspace_id = addressed_workspace(physical_resource_id)?;
    read_optional(
        ctx,
        region,
        DESCRIBE_RESOURCE_POLICY,
        &workspace_sub_uri(&workspace_id, POLICY_SEGMENT),
    )
    .await
}

/// The namespace that service reports for the ARN that is this resource's physical id, as its
/// own `RuleGroupsNamespaceDescription`, or `None` where it no longer holds one.
async fn read_rule_groups_namespace(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let (workspace_id, name) = addressed_namespace(physical_resource_id)?;
    Ok(read_optional(
        ctx,
        region,
        DESCRIBE_RULE_GROUPS_NAMESPACE,
        &namespace_uri(&workspace_id, &name),
    )
    .await?
    .and_then(|answered| answered.get(RULE_GROUPS_NAMESPACE_MEMBER).cloned()))
}

/// What one reported resource of this family says about its own progress: `ACTIVE` is the status
/// it is served in, either FAILED status is one nothing is going to bring it out of, and anything
/// else is a status it is still moving through.
fn settled(resource_type: &str, physical_resource_id: &str, reported: &Value) -> Readiness {
    let status = status_code_of(reported);
    if status == APS_ACTIVE {
        return Readiness::Ready;
    }
    if status == APS_CREATION_FAILED || status == APS_UPDATE_FAILED {
        return Readiness::Failed(super::lifecycle_progress::unstabilised_reason(
            resource_type,
            physical_resource_id,
            status_reason_of(reported).as_deref(),
        ));
    }
    Readiness::Pending(status)
}

/// The status code one reported resource of this family carries, out of the `status` structure
/// every description of that service reports it in.
fn status_code_of(reported: &Value) -> String {
    reported
        .get(STATUS_MEMBER)
        .and_then(|status| reported_text(status, STATUS_CODE_MEMBER))
        .unwrap_or_default()
}

/// The sentence that service states beside such a status, where its own status structure carries
/// one at all — a workspace's does not, so a workspace that settled elsewhere leaves the report
/// nothing to state and is given no invented reason.
fn status_reason_of(reported: &Value) -> Option<String> {
    reported
        .get(STATUS_MEMBER)
        .and_then(|status| reported_text(status, STATUS_REASON_MEMBER))
}

/// The URI that addresses ONE workspace: the collection with the `workspaceId` `@httpLabel`
/// percent-encoded as a non-greedy label is sent, so an identifier carrying `/` or `%` addresses
/// a workspace under this collection rather than some other path of that service.
fn workspace_uri(workspace_id: &str) -> String {
    format!("{WORKSPACES_URI}/{}", percent_encoded(workspace_id))
}

/// The URI one of a workspace's sub-resources is addressed at, under the segments that service's
/// own bindings nest them in.
fn workspace_sub_uri(workspace_id: &str, segment: &str) -> String {
    format!("{}/{segment}", workspace_uri(workspace_id))
}

/// The URI that addresses ONE anomaly detector inside its workspace.
fn detector_uri(workspace_id: &str, detector_id: &str) -> String {
    format!(
        "{}/{}",
        workspace_sub_uri(workspace_id, ANOMALY_DETECTORS_SEGMENT),
        percent_encoded(detector_id)
    )
}

/// The URI that addresses ONE rule groups namespace inside its workspace.
fn namespace_uri(workspace_id: &str, name: &str) -> String {
    format!(
        "{}/{}",
        workspace_sub_uri(workspace_id, RULE_GROUPS_NAMESPACES_SEGMENT),
        percent_encoded(name)
    )
}

/// The workspace id an identifier of that service carries: the segment after `workspace/` of a
/// workspace ARN (`arn:<partition>:aps:<region>:<account>:workspace/<workspaceId>`), or the
/// identifier itself where it is already the bare id a template may state.
///
/// `None` for a value that is neither — text naming no workspace at all — which is what lets the
/// create refuse such a declaration rather than address some other path of that service.
pub(crate) fn workspace_id_of(declared: &str) -> Option<String> {
    let id = declared
        .split_once(&format!(":{}/", template::APS_WORKSPACE_PATH))
        .map_or(declared, |(_, id)| id);
    let names_one_workspace =
        !id.is_empty() && !id.contains('/') && !id.contains(':') && !id.contains(' ');
    names_one_workspace.then(|| id.to_string())
}

/// The workspace in an identifier this resource is addressed by, or the refusal for a physical id
/// that names no workspace.
fn addressed_workspace(identifier: &str) -> Result<String, Refusal> {
    workspace_id_of(identifier).ok_or_else(|| Refusal {
        code: MISSING_PROPERTY_CODE.to_string(),
        message: format!("{identifier} names no Amazon Managed Service for Prometheus workspace"),
    })
}

/// The workspace and the detector an anomaly detector's ARN carries:
/// `…:anomalydetector/<workspaceId>/<anomalyDetectorId>`.
fn addressed_detector(arn: &str) -> Result<(String, String), Refusal> {
    nested_identity(arn, template::APS_ANOMALY_DETECTOR_PATH)
}

/// The workspace and the name a rule groups namespace's ARN carries:
/// `…:rulegroupsnamespace/<workspaceId>/<name>`.
fn addressed_namespace(arn: &str) -> Result<(String, String), Refusal> {
    nested_identity(arn, template::APS_RULE_GROUPS_NAMESPACE_PATH)
}

/// The PAIR an ARN of that service carries under `path`: the workspace the resource lives in and
/// the resource's own identifier beneath it.
fn nested_identity(arn: &str, path: &str) -> Result<(String, String), Refusal> {
    arn.split_once(&format!(":{path}/"))
        .and_then(|(_, resource)| resource.split_once('/'))
        .filter(|(workspace, own)| !workspace.is_empty() && !own.is_empty())
        .map(|(workspace, own)| (workspace.to_string(), own.to_string()))
        .ok_or_else(|| Refusal {
            code: MISSING_PROPERTY_CODE.to_string(),
            message: format!("{arn} names no {path} of Amazon Managed Service for Prometheus"),
        })
}

/// The workspace a child's declaration names, as the id that service holds it under.
///
/// A declaration naming none, or naming something that is no workspace, describes no resource
/// that could be created — the property is REQUIRED on both child types — so it is refused here
/// rather than sent as a request that service would have to reject.
fn declared_workspace(resource: &StoredResource, declared: &Value) -> Result<String, Refusal> {
    let named = [APS_WORKSPACE_PROPERTY, APS_WORKSPACE_ARN_PROPERTY]
        .iter()
        .find_map(|property| declared.get(*property).and_then(scalar_text))
        .filter(|named| !named.is_empty())
        .ok_or_else(|| Refusal {
            code: MISSING_PROPERTY_CODE.to_string(),
            message: format!(
                "{} declares no {APS_WORKSPACE_PROPERTY}",
                resource.resource_type
            ),
        })?;
    addressed_workspace(&named)
}

/// The ARN of the workspace a resource policy's declaration names — the value that IS this
/// resource's identity.
fn declared_workspace_arn(
    resource: &StoredResource,
    declared: &Value,
) -> Result<String, Refusal> {
    [APS_WORKSPACE_ARN_PROPERTY, APS_WORKSPACE_PROPERTY]
        .iter()
        .find_map(|property| declared.get(*property).and_then(scalar_text))
        .filter(|named| !named.is_empty())
        .or_else(|| {
            // The naming rules read the resource's identity out of that same property, so a
            // declaration this call was handed without it still addresses the workspace the
            // resource was created under.
            Some(resource.physical_resource_id.clone())
                .filter(|identity| workspace_id_of(identity).is_some())
        })
        .ok_or_else(|| Refusal {
            code: MISSING_PROPERTY_CODE.to_string(),
            message: format!(
                "{} declares no {APS_WORKSPACE_ARN_PROPERTY}",
                resource.resource_type
            ),
        })
}

/// The resource's declared properties as a document, or the empty one for a declaration that
/// states none — read as the TYPES the owning model declares its members as
/// ([`aps_declaration`]).
fn declared_properties(resource: &StoredResource) -> Map<String, Value> {
    aps_declaration(&resource.properties)
        .as_object()
        .cloned()
        .unwrap_or_else(Map::new)
}

/// One declared document read as the types the owning API models its members as: "all property
/// values in a template are strings", while that service's own model types a detector's
/// evaluation interval, a forest's window sizes, a limit's series ceiling, a logging filter's
/// threshold and a missing-data action's two flags as numbers and booleans — so a template that
/// quoted one, or fed it through a `Ref` to a `String` parameter, still reaches the member as the
/// value that member takes ([`modelled_declaration`] walks it at every depth).
///
/// The three collections whose keys are the REQUESTER's own — a detector's metric labels, a
/// label set, and a tag set — are classified as the subtrees they are, so a label value that
/// merely looks like a number stays the text it is.
fn aps_declaration(declared: &Value) -> Value {
    modelled_declaration("", declared, &aps_modelled)
}

/// What that service's own model types one member of these types as, where that is not text.
fn aps_modelled(property: &str) -> ModelledScalar {
    match property {
        "EvaluationIntervalInSeconds"
        | "OutOfOrderTimeWindowInSeconds"
        | "RetentionPeriodInDays"
        | "RuleQueryOffsetInSeconds"
        | "SampleSize"
        | "ShingleSize"
        | "Amount"
        | "Ratio"
        | MAX_SERIES_PROPERTY
        | QSP_THRESHOLD_PROPERTY => ModelledScalar::Number,
        "MarkAsAnomaly" | "Skip" => ModelledScalar::Boolean,
        LABELS_PROPERTY | LABEL_SET_PROPERTY | "Tags" => ModelledScalar::TextThroughout,
        _ => ModelledScalar::AsWritten,
    }
}

/// The tags the resource carries — the ones its own declaration asks for beside the ones
/// CloudFormation propagates to it — as the `tags` MAP every create of this family takes. A
/// resource with no tag at all sends no member.
fn insert_tags(
    request: &mut Map<String, Value>,
    resource: &StoredResource,
    propagated: &[(String, String)],
) {
    let tags = tags_as_map(&tags_of(&resource.properties, propagated));
    if !tags.is_empty() {
        request.insert(TAGS_MEMBER.to_string(), Value::Object(tags));
    }
}

/// Apply the tags a CHANGED declaration states, through that service's own `TagResource` on the
/// resource's ARN — the one call that changes the tags of a resource that exists. A declaration
/// stating none asks for no tag change.
async fn apply_declared_tags(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_arn: &str,
    declared: &Value,
) -> Result<(), Refusal> {
    let tags = tags_as_map(&declared_tags(declared));
    if tags.is_empty() {
        return Ok(());
    }
    let mut request = Map::new();
    request.insert(TAGS_MEMBER.to_string(), Value::Object(tags));
    call_aps(
        ctx,
        region,
        TAG_RESOURCE,
        "POST",
        &format!("/tags/{}", percent_encoded(resource_arn)),
        Some(&Value::Object(request)),
    )
    .await?;
    Ok(())
}

/// The `@idempotencyToken` a CREATE of one of these resources carries: [`CLIENT_TOKEN_CHARS`]
/// characters derived from the resource's own computed physical id.
fn client_token(resource: &StoredResource) -> String {
    crate::state::stable_identifier_digits(&resource.physical_resource_id, CLIENT_TOKEN_CHARS)
}

/// The `@idempotencyToken` one CHANGE to such a resource carries: the same derivation over the
/// resource AND the members the change asks for, so two changes to one resource are two tokens
/// while a repeat of the same change is one.
fn change_token(resource: &StoredResource, change: &Value) -> String {
    crate::state::stable_identifier_digits(
        &format!("{}/{change}", resource.physical_resource_id),
        CLIENT_TOKEN_CHARS,
    )
}

/// The refusal for a create of that service that answered a success identifying no resource:
/// there would be no handle a client could call it with, so it is reported as a failure rather
/// than recorded as a created resource.
fn answered_without_identity(operation: &str) -> Refusal {
    Refusal {
        code: "InternalFailure".to_string(),
        message: format!(
            "the Amazon Managed Service for Prometheus control plane answered {operation} \
             without an identifier"
        ),
    }
}

/// A DELETE of that service as this provisioner reads it: a resource it no longer holds
/// (`ResourceNotFoundException`, judged on the CODE) is already in the state the delete asks
/// for, so the delete has nothing left to do.
fn absent_is_deleted(answered: Result<Value, Refusal>) -> Result<(), Refusal> {
    match answered {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == APS_RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The refusal for a resource that service no longer holds while this stack is still bringing it
/// up: the wait cannot be released on a resource that is not there.
fn no_longer_held(physical_resource_id: &str) -> Refusal {
    Refusal {
        code: APS_RESOURCE_NOT_FOUND.to_string(),
        message: format!(
            "Amazon Managed Service for Prometheus no longer holds {physical_resource_id}, the \
             resource this stack created"
        ),
    }
}
