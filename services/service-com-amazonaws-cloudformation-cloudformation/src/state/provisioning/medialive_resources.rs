// SPDX-License-Identifier: CC0-1.0

//! The `AWS::MediaLive::*` types a stack declares, created in AWS Elemental MediaLive itself:
//! the two monitoring template families (a CloudWatch alarm template and its group, an
//! EventBridge rule template and its group), the signal map those groups are deployed from,
//! the MediaLive Anywhere estate (a network, a cluster on it and a channel placement group in
//! that cluster), the SDI source an SDI input reads, and the INPUT and the CHANNEL a live-video
//! workflow is made of.
//!
//! This is the per-type half of provisioning for eleven resource types, the half
//! [`super::super::provisioner`] holds for every other type this emulator creates; it lives in
//! its own module beside [`super::mediaconvert_resources`] for the reason that module records —
//! the catalogue file is far past the length a change to this repository may touch — and is
//! reached through the same seam ([`super::Owner`]).
//!
//! ## Why the resources are really created
//!
//! Every one of them is addressed by an identifier MediaLive MINTS, and by nothing else: each
//! create takes the resource's `Name` and answers the `id` it assigned together with the ARN
//! built around it (`smithy_query(query="operation",operation="CreateNetwork,CreateCluster,\
//! CreateChannelPlacementGroup,CreateSdiSource,CreateInput,CreateSignalMap,\
//! CreateCloudWatchAlarmTemplate,CreateCloudWatchAlarmTemplateGroup,\
//! CreateEventBridgeRuleTemplate,CreateEventBridgeRuleTemplateGroup",
//! model_path="services/service-com-amazonaws-medialive-medialive/smithy-model/\
//! com-amazonaws-medialive-medialive.json")`). A stack that reported one created while nothing
//! created it publishes, through `Ref` and its outputs, an id and an ARN that resolve to
//! nothing: `DescribeInput` and `ListInputs` answer for no such input, a channel cannot attach
//! it, and the stack's own deletion has nothing to delete. All eleven types are therefore
//! provisioned here rather than left declared-only.
//!
//! ## What each type's identity is
//!
//! The identity in force is the `id` MediaLive assigned, which is what each type's `Ref`
//! returns and what every later call of that service on the resource takes. The `Name` a
//! declaration states is only what the resource is CALLED, so the create is made under the name
//! CloudFormation decided for the resource ([`crate::state::provisioner::declared_name`], the
//! one reading of that name every arm in this position shares) and the id and the ARN the
//! create answered REPLACE the stand-ins the naming rules computed
//! ([`crate::state::template::identity_is_service_assigned`]).
//!
//! A CHANNEL PLACEMENT GROUP is the one type addressed by a PAIR: that service nests it under
//! the cluster it was created in, so every call on one carries the cluster's id beside the
//! group's. That pair IS the resource's identity ([`composite_identity`]) — the group's own id
//! joined with its cluster's, which is what the type's `Ref` returns — so the handle the stack
//! publishes is exactly what every call on the group takes.
//!
//! ## The properties
//!
//! MediaLive's model spells its members in LOWER camel case while a resource type spells the
//! same members with an initial capital, so each declared property is the create's own member
//! re-cased at every depth ([`crate::state::provisioner::lower_camel_members`]) — with the
//! members that model types as NUMBERS read out of the text a template may have quoted them as
//! ([`modelled_scalar`]), and the `Tags` property rendered as the tag MAP every create of that
//! service takes ([`medialive_tags`]).
//!
//! A declared property none of those calls carries is REFUSED rather than dropped
//! ([`refuse_unapplied_properties`]): a resource reported created with less than its
//! declaration asked for is the shallow success these arms exist to avoid.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::{
    applicable_tags, call_rest_json_named, lower_camel, modelled_declaration, percent_encoded,
    Created, ModelledScalar, Readiness, Refusal, Removal,
};
use crate::state::provisioner::{declared_name, lower_camel_members, tags_as_map, tags_of};
use crate::state::template::{composite_identity_pair, composite_identity_pair_parts};
use crate::state::StoredResource;

/// The resource types this module provisions. Visible to the rest of this service's state
/// because more than one module answers about them: the catalogue of types a template may
/// declare, the identity in force, the renaming rules and the replacement rules each name them.
pub(in crate::state) const MEDIALIVE_CLOUDWATCH_ALARM_TEMPLATE_GROUP: &str =
    "AWS::MediaLive::CloudWatchAlarmTemplateGroup";
/// See [`MEDIALIVE_CLOUDWATCH_ALARM_TEMPLATE_GROUP`].
pub(in crate::state) const MEDIALIVE_CLOUDWATCH_ALARM_TEMPLATE: &str =
    "AWS::MediaLive::CloudWatchAlarmTemplate";
/// See [`MEDIALIVE_CLOUDWATCH_ALARM_TEMPLATE_GROUP`].
pub(in crate::state) const MEDIALIVE_EVENTBRIDGE_RULE_TEMPLATE_GROUP: &str =
    "AWS::MediaLive::EventBridgeRuleTemplateGroup";
/// See [`MEDIALIVE_CLOUDWATCH_ALARM_TEMPLATE_GROUP`].
pub(in crate::state) const MEDIALIVE_EVENTBRIDGE_RULE_TEMPLATE: &str =
    "AWS::MediaLive::EventBridgeRuleTemplate";
/// See [`MEDIALIVE_CLOUDWATCH_ALARM_TEMPLATE_GROUP`].
pub(in crate::state) const MEDIALIVE_SIGNAL_MAP: &str = "AWS::MediaLive::SignalMap";
/// See [`MEDIALIVE_CLOUDWATCH_ALARM_TEMPLATE_GROUP`].
pub(in crate::state) const MEDIALIVE_NETWORK: &str = "AWS::MediaLive::Network";
/// See [`MEDIALIVE_CLOUDWATCH_ALARM_TEMPLATE_GROUP`].
pub(in crate::state) const MEDIALIVE_CLUSTER: &str = "AWS::MediaLive::Cluster";
/// See [`MEDIALIVE_CLOUDWATCH_ALARM_TEMPLATE_GROUP`].
pub(in crate::state) const MEDIALIVE_CHANNEL_PLACEMENT_GROUP: &str =
    "AWS::MediaLive::ChannelPlacementGroup";
/// See [`MEDIALIVE_CLOUDWATCH_ALARM_TEMPLATE_GROUP`].
pub(in crate::state) const MEDIALIVE_SDI_SOURCE: &str = "AWS::MediaLive::SdiSource";
/// See [`MEDIALIVE_CLOUDWATCH_ALARM_TEMPLATE_GROUP`].
pub(in crate::state) const MEDIALIVE_INPUT: &str = "AWS::MediaLive::Input";
/// See [`MEDIALIVE_CLOUDWATCH_ALARM_TEMPLATE_GROUP`].
pub(in crate::state) const MEDIALIVE_CHANNEL: &str = "AWS::MediaLive::Channel";

/// MediaLive's signing name, which is what routes an in-process call to its own handlers (that
/// model's `sigv4Name` and `awsService.endpointPrefix`, both `medialive`). It speaks
/// `restJson1`, so each call below rides [`call_rest_json_named`] on the method and URI the
/// called operation's own `@http` binding declares.
const MEDIALIVE_SIGNING_NAME: &str = "medialive";

/// The error code MediaLive answers for a resource it does not hold (`NotFoundException`, the
/// modelled 404 of its reads and deletes), which is what says a delete has nothing left to
/// remove.
const NOT_FOUND: &str = "NotFoundException";

/// The code a refusal of this module's own carries for a declaration it cannot act on: the same
/// one every other arm of this layer uses for a property this emulator does not apply.
const NOT_IMPLEMENTED: &str = "NotImplemented";

/// The code a create that answered 2xx without the resource it made is reported under.
const UNIDENTIFIED_FAILURE: &str = "InternalFailure";

/// Which of the eleven types one resource is.
///
/// Visible to the whole of this service's state module, because it travels with
/// [`super::Owner`]: the algorithm resolves a type's owner once and passes it back here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::state) enum Kind {
    /// `AWS::MediaLive::CloudWatchAlarmTemplateGroup`.
    AlarmTemplateGroup,
    /// `AWS::MediaLive::CloudWatchAlarmTemplate`.
    AlarmTemplate,
    /// `AWS::MediaLive::EventBridgeRuleTemplateGroup`.
    RuleTemplateGroup,
    /// `AWS::MediaLive::EventBridgeRuleTemplate`.
    RuleTemplate,
    /// `AWS::MediaLive::SignalMap`.
    SignalMap,
    /// `AWS::MediaLive::Network`.
    Network,
    /// `AWS::MediaLive::Cluster`.
    Cluster,
    /// `AWS::MediaLive::ChannelPlacementGroup`.
    ChannelPlacementGroup,
    /// `AWS::MediaLive::SdiSource`.
    SdiSource,
    /// `AWS::MediaLive::Input`.
    Input,
    /// `AWS::MediaLive::Channel`.
    Channel,
}

/// The kind `resource_type` names, or `None` for a type this module does not own.
pub(in crate::state) fn kind_of(resource_type: &str) -> Option<Kind> {
    match resource_type {
        MEDIALIVE_CLOUDWATCH_ALARM_TEMPLATE_GROUP => Some(Kind::AlarmTemplateGroup),
        MEDIALIVE_CLOUDWATCH_ALARM_TEMPLATE => Some(Kind::AlarmTemplate),
        MEDIALIVE_EVENTBRIDGE_RULE_TEMPLATE_GROUP => Some(Kind::RuleTemplateGroup),
        MEDIALIVE_EVENTBRIDGE_RULE_TEMPLATE => Some(Kind::RuleTemplate),
        MEDIALIVE_SIGNAL_MAP => Some(Kind::SignalMap),
        MEDIALIVE_NETWORK => Some(Kind::Network),
        MEDIALIVE_CLUSTER => Some(Kind::Cluster),
        MEDIALIVE_CHANNEL_PLACEMENT_GROUP => Some(Kind::ChannelPlacementGroup),
        MEDIALIVE_SDI_SOURCE => Some(Kind::SdiSource),
        MEDIALIVE_INPUT => Some(Kind::Input),
        MEDIALIVE_CHANNEL => Some(Kind::Channel),
        _ => None,
    }
}

/// The property every one of these types is created under, which carries the name
/// CloudFormation decided rather than the declaration's own text.
const NAME: &str = "Name";

/// The property carrying a resource's tags, which reaches each create as a map.
const TAGS: &str = "Tags";

/// The property a channel placement group names the cluster it is created in by, which is that
/// create's and that delete's `@httpLabel` rather than a member of either body.
const CLUSTER_ID: &str = "ClusterId";

/// Every property each type publishes, which are the members its own create takes under the
/// same names with an initial capital, less the idempotency token every MediaLive create
/// carries. A declared property these lists do not carry is one no call here applies, and is
/// refused rather than dropped.
const ALARM_TEMPLATE_GROUP_PROPERTIES: &[&str] = &["Description", NAME, TAGS];
/// See [`ALARM_TEMPLATE_GROUP_PROPERTIES`].
const ALARM_TEMPLATE_PROPERTIES: &[&str] = &[
    "ComparisonOperator",
    "DatapointsToAlarm",
    "Description",
    "EvaluationPeriods",
    "GroupIdentifier",
    "MetricName",
    NAME,
    "Period",
    "Statistic",
    TAGS,
    "TargetResourceType",
    "Threshold",
    "TreatMissingData",
];
/// See [`ALARM_TEMPLATE_GROUP_PROPERTIES`].
const RULE_TEMPLATE_GROUP_PROPERTIES: &[&str] = &["Description", NAME, TAGS];
/// See [`ALARM_TEMPLATE_GROUP_PROPERTIES`].
const RULE_TEMPLATE_PROPERTIES: &[&str] = &[
    "Description",
    "EventTargets",
    "EventType",
    "GroupIdentifier",
    NAME,
    TAGS,
];
/// See [`ALARM_TEMPLATE_GROUP_PROPERTIES`].
const SIGNAL_MAP_PROPERTIES: &[&str] = &[
    "CloudWatchAlarmTemplateGroupIdentifiers",
    "Description",
    "DiscoveryEntryPointArn",
    "EventBridgeRuleTemplateGroupIdentifiers",
    NAME,
    TAGS,
];
/// See [`ALARM_TEMPLATE_GROUP_PROPERTIES`].
const NETWORK_PROPERTIES: &[&str] = &["IpPools", NAME, "Routes", TAGS];
/// See [`ALARM_TEMPLATE_GROUP_PROPERTIES`].
const CLUSTER_PROPERTIES: &[&str] = &[
    "ClusterType",
    "InstanceRoleArn",
    NAME,
    "NetworkSettings",
    TAGS,
];
/// See [`ALARM_TEMPLATE_GROUP_PROPERTIES`].
const CHANNEL_PLACEMENT_GROUP_PROPERTIES: &[&str] = &[CLUSTER_ID, NAME, "Nodes", TAGS];
/// See [`ALARM_TEMPLATE_GROUP_PROPERTIES`].
const SDI_SOURCE_PROPERTIES: &[&str] = &["Mode", NAME, TAGS, "Type"];
/// See [`ALARM_TEMPLATE_GROUP_PROPERTIES`].
const INPUT_PROPERTIES: &[&str] = &[
    "Destinations",
    "InputDevices",
    "InputNetworkLocation",
    "InputSecurityGroups",
    "MediaConnectFlows",
    "MulticastSettings",
    NAME,
    "RoleArn",
    "SdiSources",
    "Smpte2110ReceiverGroupSettings",
    "Sources",
    "SrtSettings",
    TAGS,
    "Type",
    "Vpc",
];

/// Every property `AWS::MediaLive::Channel` publishes, which are the members `CreateChannel`
/// takes under the same names with an initial capital, less the idempotency token and the member
/// its own model marks deprecated (`smithy_query(query="operation",operation="CreateChannel")`).
const CHANNEL_PROPERTIES: &[&str] = &[
    "AnywhereSettings",
    "CdiInputSpecification",
    "ChannelClass",
    "ChannelEngineVersion",
    "Destinations",
    "DryRun",
    "EncoderSettings",
    "InputAttachments",
    "InputSpecification",
    "LogLevel",
    "Maintenance",
    NAME,
    "RoleArn",
    TAGS,
    "Vpc",
];

/// Those of each type's properties that travel as the owning CREATE's own members: every
/// property it publishes except the ones carried by a rule of their own — the NAME the resource
/// is created under, the TAGS map, and the cluster a channel placement group is addressed
/// inside.
const ALARM_TEMPLATE_GROUP_MEMBERS: &[&str] = &["Description"];
/// See [`ALARM_TEMPLATE_GROUP_MEMBERS`].
const ALARM_TEMPLATE_MEMBERS: &[&str] = &[
    "ComparisonOperator",
    "DatapointsToAlarm",
    "Description",
    "EvaluationPeriods",
    "GroupIdentifier",
    "MetricName",
    "Period",
    "Statistic",
    "TargetResourceType",
    "Threshold",
    "TreatMissingData",
];
/// See [`ALARM_TEMPLATE_GROUP_MEMBERS`].
const RULE_TEMPLATE_GROUP_MEMBERS: &[&str] = &["Description"];
/// See [`ALARM_TEMPLATE_GROUP_MEMBERS`].
const RULE_TEMPLATE_MEMBERS: &[&str] =
    &["Description", "EventTargets", "EventType", "GroupIdentifier"];
/// See [`ALARM_TEMPLATE_GROUP_MEMBERS`].
const SIGNAL_MAP_MEMBERS: &[&str] = &[
    "CloudWatchAlarmTemplateGroupIdentifiers",
    "Description",
    "DiscoveryEntryPointArn",
    "EventBridgeRuleTemplateGroupIdentifiers",
];
/// See [`ALARM_TEMPLATE_GROUP_MEMBERS`].
const NETWORK_MEMBERS: &[&str] = &["IpPools", "Routes"];
/// See [`ALARM_TEMPLATE_GROUP_MEMBERS`].
const CLUSTER_MEMBERS: &[&str] = &["ClusterType", "InstanceRoleArn", "NetworkSettings"];
/// See [`ALARM_TEMPLATE_GROUP_MEMBERS`].
const CHANNEL_PLACEMENT_GROUP_MEMBERS: &[&str] = &["Nodes"];
/// See [`ALARM_TEMPLATE_GROUP_MEMBERS`].
const SDI_SOURCE_MEMBERS: &[&str] = &["Mode", "Type"];
/// See [`ALARM_TEMPLATE_GROUP_MEMBERS`].
const INPUT_MEMBERS: &[&str] = &[
    "Destinations",
    "InputDevices",
    "InputNetworkLocation",
    "InputSecurityGroups",
    "MediaConnectFlows",
    "MulticastSettings",
    "RoleArn",
    "SdiSources",
    "Smpte2110ReceiverGroupSettings",
    "Sources",
    "SrtSettings",
    "Type",
    "Vpc",
];
/// See [`ALARM_TEMPLATE_GROUP_MEMBERS`].
const CHANNEL_MEMBERS: &[&str] = &[
    "AnywhereSettings",
    "CdiInputSpecification",
    "ChannelClass",
    "ChannelEngineVersion",
    "Destinations",
    "DryRun",
    "EncoderSettings",
    "InputAttachments",
    "InputSpecification",
    "LogLevel",
    "Maintenance",
    "RoleArn",
    "Vpc",
];

/// Those of a type's properties the owning UPDATE does NOT carry, where that call carries fewer
/// than the create: `UpdateCluster` takes a cluster's name and network settings and no cluster
/// type or instance role, and `UpdateInput` takes no `type`, `vpc` or `inputNetworkLocation` at
/// all (`smithy_query(query="operation",operation="UpdateCluster,UpdateInput")`). Every property
/// named here is one CloudFormation REPLACES the resource over
/// ([`crate::state::template::replacement_properties`]), so what reaches [`update`] is a member
/// that call models — and sending a member the called operation does not model is not the
/// request a client's own update would make.
fn update_omitted(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::Cluster => &["ClusterType", "InstanceRoleArn"],
        Kind::Input => &["InputNetworkLocation", "Type", "Vpc"],
        Kind::Channel => &["ChannelClass", "Vpc"],
        _ => &[],
    }
}

/// How deeply a declared property document is already nested where the re-casing walk reaches
/// it: the property's value stands under the resource's own property document, so one level.
const PROPERTY_NESTING: usize = 1;

/// The members MediaLive's own model types as a NUMBER rather than as text, in the lower-camel
/// spelling the re-casing walk has already put them in: an alarm template's evaluation window,
/// period, datapoint count and threshold (`smithy_query(query="operation",
/// operation="CreateCloudWatchAlarmTemplate")` -> `evaluationPeriods` and `datapointsToAlarm`
/// target `__integerMin1`, `period` `__integerMin10Max86400` and `threshold` `__double`), and
/// the latency an SRT caller source waits out (`smithy_query(query="shape",
/// shape="SrtCallerSource")` -> `minimumLatency` is an integer).
const MODELLED_NUMBERS: &[&str] = &[
    "datapointsToAlarm",
    "evaluationPeriods",
    "minimumLatency",
    "period",
    "threshold",
];

/// The member carrying a resource's tags, whose KEYS and values are the caller's own data: a
/// tag key that happens to spell one of [`MODELLED_NUMBERS`] is still a tag key, so the whole
/// subtree under it travels as the text the declaration wrote.
const TAGS_MEMBER: &str = "tags";

/// The one member MediaLive's model types as a BOOLEAN rather than as text: whether a channel's
/// create or update is a dry run (`CreateChannel$DryRun`, `smithy_query(query="operation",
/// operation="CreateChannel")`).
const DRY_RUN_MEMBER: &str = "dryRun";

/// Create the resource one of these eleven declarations asks for, in AWS Elemental MediaLive
/// itself — so a client that deployed the stack can pass `!Ref <resource>` straight to that
/// service's own API, and the handle the stack publishes is the one it answered with.
///
/// The identity MediaLive minted REPLACES the stand-in the naming rules computed: it is what
/// `Ref` resolves to, and what every call of that service on the resource takes.
///
/// `Err` is MediaLive's own refusal — an enum value it does not admit, a group it does not
/// hold, a cluster a placement group cannot be made in — which is what the resource fails with.
pub(super) async fn create(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unapplied_properties(&resource.properties, resource, properties_of(kind))?;
    let mut request = carried_members(&resource.properties, create_members(kind), &[])?;
    request.insert(
        lower_camel(NAME),
        Value::String(declared_name(resource)),
    );
    let tags = medialive_tags(&resource.properties, propagated);
    if !tags.is_empty() {
        request.insert(TAGS_MEMBER.to_string(), Value::Object(tags));
    }
    request.insert(
        REQUEST_ID_MEMBER.to_string(),
        Value::String(creation_token(resource)),
    );
    let uri = match kind {
        Kind::ChannelPlacementGroup => format!(
            "/prod/clusters/{}/channelplacementgroups",
            percent_encoded(&declared_cluster_id(resource)?)
        ),
        _ => collection_uri(kind).to_string(),
    };
    let answered = call(
        ctx,
        region,
        create_operation(kind),
        "POST",
        &uri,
        Some(&modelled(Value::Object(request))),
    )
    .await?;
    created_resource(kind, resource, &answered, create_operation(kind))
}

/// Whether MediaLive reports the created resource ready.
///
/// Five of the eleven publish a state a new resource can still be COMING UP in, which this asks
/// about rather than assumes: `NetworkState`, `ClusterState` and `ChannelState` each carry a
/// `CREATING` a resource settles out of — a cluster cannot be deleted, nor a placement group made
/// in one, until that service reports it settled, and a channel can be started only once it is —
/// `ChannelPlacementGroupState` carries the `ASSIGNING` a group created with nodes is in until
/// those nodes have been assigned to it, and `SignalMapStatus` carries the `CREATE_IN_PROGRESS` a
/// map is in while that service DISCOVERS the workflow its entry point names
/// (`smithy_query(query="shape",shape="NetworkState,ClusterState,ChannelState,\
/// ChannelPlacementGroupState,SignalMapStatus")`). Each of those five is held open until that
/// service reports one of the states the resource is usable in.
///
/// The other six EXIST the moment their create answers: an alarm template, a rule template and
/// either group are documents MediaLive holds and publishes no coming-up state for, an SDI source
/// is answered in the `IDLE` it rests in until an input attaches it, and an input is answered in
/// the state that service holds it in.
pub(super) async fn readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    physical_resource_id: &str,
) -> Result<Readiness, Refusal> {
    let Some(settling) = settling_states(kind) else {
        return Ok(Readiness::Ready);
    };
    let Some(state) = reported_state(ctx, region, kind, physical_resource_id).await? else {
        return Ok(Readiness::Failed(format!(
            "MediaLive holds no {} {physical_resource_id}",
            resource_noun(kind)
        )));
    };
    if settling.ready.contains(&state.as_str()) {
        return Ok(Readiness::Ready);
    }
    if settling.coming_up.contains(&state.as_str()) {
        return Ok(Readiness::Pending(state));
    }
    Ok(Readiness::Failed(format!(
        "MediaLive reports the {} {physical_resource_id} in state {state}",
        resource_noun(kind)
    )))
}

/// Whether MediaLive has finished removing a deleted resource.
///
/// A CLUSTER, a CHANNEL PLACEMENT GROUP, a CHANNEL and an INPUT are each deleted ASYNCHRONOUSLY —
/// their deletes answer the resource in the transient state that service settles into the terminal
/// `DELETED` afterwards — and a resource something else still holds refuses its own delete: a
/// cluster still holding a group that has not reached `DELETED`, and an input a channel that has
/// not still attaches. So the teardown holds each of those four open until that service reports
/// the resource terminal. The other seven deletes take the resource away as they answer: a
/// network, an SDI source and a signal map are each gone or terminal when their own call returns,
/// and the four monitoring deletes answer `204` with the resource removed.
pub(super) async fn removal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    physical_resource_id: &str,
) -> Result<Removal, Refusal> {
    if !matches!(
        kind,
        Kind::Cluster | Kind::ChannelPlacementGroup | Kind::Channel | Kind::Input
    ) {
        return Ok(Removal::Gone);
    }
    match reported_state(ctx, region, kind, physical_resource_id).await? {
        None => Ok(Removal::Gone),
        Some(state) if state == DELETED => Ok(Removal::Gone),
        Some(state) => Ok(Removal::Pending(state)),
    }
}

/// The terminal state a deleted MediaLive resource rests in, which is what says its removal is
/// finished (`ClusterState`, `ChannelPlacementGroupState`, `ChannelState` and `InputState` all
/// publish it).
const DELETED: &str = "DELETED";

/// Apply a CHANGED declaration to the resource the stack already has, through the call
/// MediaLive publishes for changing it — so the resource keeps the identity that service minted
/// and nothing is replaced.
///
/// Each type has exactly one such call, addressing the resource by the id it was created under
/// and taking the members that CAN change on the resource that exists. A property the
/// declaration no longer states is left off the request rather than cleared: MediaLive's updates
/// are PATCH-shaped (`UpdateCloudWatchAlarmTemplate` and its siblings declare every member
/// optional and change only the ones the request carries), so there is no value that takes one
/// away — which is what `Ok(None)` reports, a change no call of that service can make, rather
/// than a success that dropped the caller's change.
pub(super) async fn update(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    // The DECLARED document, not the record's: by the time this is reached the resource carries
    // the properties it was CREATED with, so a property the new declaration introduces is only
    // in `declared`.
    refuse_unapplied_properties(declared, resource, properties_of(kind))?;
    let omitted = update_omitted(kind);
    if dropped_property(declared, &resource.properties, create_members(kind), omitted) {
        return Ok(None);
    }
    let mut request = carried_members(declared, create_members(kind), omitted)?;
    if renames_in_place(kind) {
        request.insert(
            lower_camel(NAME),
            Value::String(declared_name(resource)),
        );
    }
    if request.is_empty() {
        // Nothing this call carries is stated differently, so the resource is already as the
        // declaration asks: it keeps its identity and no call is made about it.
        return Ok(Some(Created::attributes(BTreeMap::new())));
    }
    let answered = call(
        ctx,
        region,
        update_operation(kind),
        update_method(kind),
        &addressed_at(kind, &resource.physical_resource_id)?,
        Some(&modelled(Value::Object(request))),
    )
    .await?;
    created_resource(kind, resource, &answered, update_operation(kind)).map(Some)
}

/// Delete the resource a stack created, addressed by the identifier MediaLive minted for it.
///
/// A resource that service no longer holds is already in the state the delete asks for, judged
/// on the one not-found CODE its deletes answer and never on a message.
pub(super) async fn delete(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let uri = addressed_at(kind, &resource.physical_resource_id)?;
    match call(ctx, region, delete_operation(kind), "DELETE", &uri, None).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// Every property the type of `kind` publishes, for the one check that refuses a declared
/// property no call this module makes carries.
fn properties_of(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::AlarmTemplateGroup => ALARM_TEMPLATE_GROUP_PROPERTIES,
        Kind::AlarmTemplate => ALARM_TEMPLATE_PROPERTIES,
        Kind::RuleTemplateGroup => RULE_TEMPLATE_GROUP_PROPERTIES,
        Kind::RuleTemplate => RULE_TEMPLATE_PROPERTIES,
        Kind::SignalMap => SIGNAL_MAP_PROPERTIES,
        Kind::Network => NETWORK_PROPERTIES,
        Kind::Cluster => CLUSTER_PROPERTIES,
        Kind::ChannelPlacementGroup => CHANNEL_PLACEMENT_GROUP_PROPERTIES,
        Kind::SdiSource => SDI_SOURCE_PROPERTIES,
        Kind::Input => INPUT_PROPERTIES,
        Kind::Channel => CHANNEL_PROPERTIES,
    }
}

/// Every property of `kind` the owning CREATE carries as a member of its own.
fn create_members(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::AlarmTemplateGroup => ALARM_TEMPLATE_GROUP_MEMBERS,
        Kind::AlarmTemplate => ALARM_TEMPLATE_MEMBERS,
        Kind::RuleTemplateGroup => RULE_TEMPLATE_GROUP_MEMBERS,
        Kind::RuleTemplate => RULE_TEMPLATE_MEMBERS,
        Kind::SignalMap => SIGNAL_MAP_MEMBERS,
        Kind::Network => NETWORK_MEMBERS,
        Kind::Cluster => CLUSTER_MEMBERS,
        Kind::ChannelPlacementGroup => CHANNEL_PLACEMENT_GROUP_MEMBERS,
        Kind::SdiSource => SDI_SOURCE_MEMBERS,
        Kind::Input => INPUT_MEMBERS,
        Kind::Channel => CHANNEL_MEMBERS,
    }
}

/// The collection every resource of `kind` lives in, which that type's create is bound to: the
/// `@http` URI of its own create. A CHANNEL PLACEMENT GROUP has none of its own — it is nested
/// under the cluster that holds it — so its collection is built around that cluster's id.
fn collection_uri(kind: Kind) -> &'static str {
    match kind {
        Kind::AlarmTemplateGroup => "/prod/cloudwatch-alarm-template-groups",
        Kind::AlarmTemplate => "/prod/cloudwatch-alarm-templates",
        Kind::RuleTemplateGroup => "/prod/eventbridge-rule-template-groups",
        Kind::RuleTemplate => "/prod/eventbridge-rule-templates",
        Kind::SignalMap => "/prod/signal-maps",
        Kind::Network => "/prod/networks",
        Kind::Cluster => "/prod/clusters",
        Kind::ChannelPlacementGroup => "/prod/clusters",
        Kind::SdiSource => "/prod/sdiSources",
        Kind::Input => "/prod/inputs",
        Kind::Channel => "/prod/channels",
    }
}

/// The URI that addresses ONE resource of `kind`, for the calls that read, change or delete it —
/// the one place each type's addressing is written, so a read, an update and a delete cannot come
/// to address different resources.
///
/// A CHANNEL PLACEMENT GROUP is addressed inside the cluster that holds it, and that cluster is
/// the second half of the resource's own composite identity ([`composite_identity_pair`]), so the
/// pair the stack records is exactly the pair every call on the group takes. An identity carrying
/// no cluster half addresses no group at all — the stand-in the naming rules computed for one is
/// such a value — and is REFUSED rather than written into the collection another resource lives
/// in.
fn addressed_at(kind: Kind, identity: &str) -> Result<String, Refusal> {
    if kind == Kind::ChannelPlacementGroup {
        let (id, cluster) = composite_identity_pair_parts(identity).ok_or_else(|| Refusal {
            code: NOT_IMPLEMENTED.to_string(),
            message: format!(
                "{MEDIALIVE_CHANNEL_PLACEMENT_GROUP} {identity} names no cluster to address it \
                 inside"
            ),
        })?;
        return Ok(format!(
            "/prod/clusters/{}/channelplacementgroups/{}",
            percent_encoded(cluster),
            percent_encoded(id)
        ));
    }
    Ok(format!(
        "{}/{}",
        collection_uri(kind),
        percent_encoded(identity)
    ))
}

/// The create of `kind`, as that operation's own model names it — which is part of the
/// diagnostic MediaLive's SDK words on a refused call ([`call_rest_json_named`]).
fn create_operation(kind: Kind) -> &'static str {
    match kind {
        Kind::AlarmTemplateGroup => "CreateCloudWatchAlarmTemplateGroup",
        Kind::AlarmTemplate => "CreateCloudWatchAlarmTemplate",
        Kind::RuleTemplateGroup => "CreateEventBridgeRuleTemplateGroup",
        Kind::RuleTemplate => "CreateEventBridgeRuleTemplate",
        Kind::SignalMap => "CreateSignalMap",
        Kind::Network => "CreateNetwork",
        Kind::Cluster => "CreateCluster",
        Kind::ChannelPlacementGroup => "CreateChannelPlacementGroup",
        Kind::SdiSource => "CreateSdiSource",
        Kind::Input => "CreateInput",
        Kind::Channel => "CreateChannel",
    }
}

/// The call MediaLive publishes for changing a resource of `kind`. See [`create_operation`].
fn update_operation(kind: Kind) -> &'static str {
    match kind {
        Kind::AlarmTemplateGroup => "UpdateCloudWatchAlarmTemplateGroup",
        Kind::AlarmTemplate => "UpdateCloudWatchAlarmTemplate",
        Kind::RuleTemplateGroup => "UpdateEventBridgeRuleTemplateGroup",
        Kind::RuleTemplate => "UpdateEventBridgeRuleTemplate",
        Kind::SignalMap => "StartUpdateSignalMap",
        Kind::Network => "UpdateNetwork",
        Kind::Cluster => "UpdateCluster",
        Kind::ChannelPlacementGroup => "UpdateChannelPlacementGroup",
        Kind::SdiSource => "UpdateSdiSource",
        Kind::Input => "UpdateInput",
        Kind::Channel => "UpdateChannel",
    }
}

/// The method that update is bound to: the five monitoring calls are `PATCH` ("Updates the
/// specified …", changing only the members the request carries) and the five Anywhere and media
/// calls are `PUT`, each as its own `@http` binding declares.
fn update_method(kind: Kind) -> &'static str {
    match kind {
        Kind::AlarmTemplateGroup
        | Kind::AlarmTemplate
        | Kind::RuleTemplateGroup
        | Kind::RuleTemplate
        | Kind::SignalMap => "PATCH",
        Kind::Network | Kind::Cluster | Kind::ChannelPlacementGroup | Kind::SdiSource
        | Kind::Input | Kind::Channel => "PUT",
    }
}

/// The delete of `kind`. See [`create_operation`].
fn delete_operation(kind: Kind) -> &'static str {
    match kind {
        Kind::AlarmTemplateGroup => "DeleteCloudWatchAlarmTemplateGroup",
        Kind::AlarmTemplate => "DeleteCloudWatchAlarmTemplate",
        Kind::RuleTemplateGroup => "DeleteEventBridgeRuleTemplateGroup",
        Kind::RuleTemplate => "DeleteEventBridgeRuleTemplate",
        Kind::SignalMap => "DeleteSignalMap",
        Kind::Network => "DeleteNetwork",
        Kind::Cluster => "DeleteCluster",
        Kind::ChannelPlacementGroup => "DeleteChannelPlacementGroup",
        Kind::SdiSource => "DeleteSdiSource",
        Kind::Input => "DeleteInput",
        Kind::Channel => "DeleteChannel",
    }
}

/// The read MediaLive publishes for one resource of `kind`, as that operation's own model names
/// it. See [`create_operation`].
fn read_operation(kind: Kind) -> &'static str {
    match kind {
        Kind::AlarmTemplateGroup => "GetCloudWatchAlarmTemplateGroup",
        Kind::AlarmTemplate => "GetCloudWatchAlarmTemplate",
        Kind::RuleTemplateGroup => "GetEventBridgeRuleTemplateGroup",
        Kind::RuleTemplate => "GetEventBridgeRuleTemplate",
        Kind::SignalMap => "GetSignalMap",
        Kind::Network => "DescribeNetwork",
        Kind::Cluster => "DescribeCluster",
        Kind::ChannelPlacementGroup => "DescribeChannelPlacementGroup",
        Kind::SdiSource => "DescribeSdiSource",
        Kind::Input => "DescribeInput",
        Kind::Channel => "DescribeChannel",
    }
}

/// Whether a resource of `kind` can be RENAMED in place, which decides whether the update
/// carries the name the declaration now asks for: every type's update takes a new `name` except
/// the two GROUPS, whose updates take a description and nothing else
/// (`smithy_query(query="operation",operation="UpdateCloudWatchAlarmTemplateGroup,\
/// UpdateEventBridgeRuleTemplateGroup")`). A declaration that renames one of those two replaces
/// the resource instead ([`crate::state::template::name_is_create_only`]), so this arm is never
/// reached for it.
fn renames_in_place(kind: Kind) -> bool {
    !matches!(kind, Kind::AlarmTemplateGroup | Kind::RuleTemplateGroup)
}

/// What the resource of `kind` is called in a diagnostic about it.
fn resource_noun(kind: Kind) -> &'static str {
    match kind {
        Kind::AlarmTemplateGroup => "CloudWatch alarm template group",
        Kind::AlarmTemplate => "CloudWatch alarm template",
        Kind::RuleTemplateGroup => "EventBridge rule template group",
        Kind::RuleTemplate => "EventBridge rule template",
        Kind::SignalMap => "signal map",
        Kind::Network => "network",
        Kind::Cluster => "cluster",
        Kind::ChannelPlacementGroup => "channel placement group",
        Kind::SdiSource => "SDI source",
        Kind::Input => "input",
        Kind::Channel => "channel",
    }
}

/// The states a brand-new resource of `kind` is still COMING UP in and the ones it is up in, or
/// `None` for a type MediaLive publishes no such state for.
struct Settling {
    /// The states the resource is still settling out of.
    coming_up: &'static [&'static str],
    /// The states the resource is usable in.
    ready: &'static [&'static str],
}

/// See [`Settling`] and [`readiness`].
fn settling_states(kind: Kind) -> Option<Settling> {
    match kind {
        // `NetworkState`: a network comes up `CREATING` and takes its changes `UPDATING`; it is
        // usable `ACTIVE`, and `IDLE`/`IN_USE` are the two live states a network with and
        // without a cluster on it rests in.
        Kind::Network => Some(Settling {
            coming_up: &["CREATING", "UPDATING"],
            ready: &["ACTIVE", "IDLE", "IN_USE"],
        }),
        // `ClusterState`: a cluster comes up `CREATING` and is usable `ACTIVE`.
        Kind::Cluster => Some(Settling {
            coming_up: &["CREATING"],
            ready: &["ACTIVE"],
        }),
        // `ChannelPlacementGroupState`: a group whose nodes are being attached is `ASSIGNING`
        // and one whose nodes are being released `UNASSIGNING`; it is usable in either of the
        // two settled states — `ASSIGNED` with nodes, `UNASSIGNED` without them, which is what a
        // group created with no node is.
        Kind::ChannelPlacementGroup => Some(Settling {
            coming_up: &["ASSIGNING", "UNASSIGNING"],
            ready: &["ASSIGNED", "UNASSIGNED"],
        }),
        // `ChannelState`: a channel comes up `CREATING` and takes its changes `UPDATING`; it is
        // usable `IDLE`, the state a created channel rests in until it is started, and `RUNNING`
        // once something has started it.
        Kind::Channel => Some(Settling {
            coming_up: &["CREATING", "UPDATING"],
            ready: &["IDLE", "RUNNING"],
        }),
        // `SignalMapStatus`: a map is `CREATE_IN_PROGRESS` while that service discovers the
        // workflow its entry point names, and `UPDATE_IN_PROGRESS` while it rediscovers one; the
        // states it is usable in are the ones a finished discovery leaves it in — `CREATE_COMPLETE`
        // and `UPDATE_COMPLETE`, the `UPDATE_REVERTED` a reverted change leaves, and the
        // `READY`/`NOT_READY` a monitor deployment reports.
        Kind::SignalMap => Some(Settling {
            coming_up: &["CREATE_IN_PROGRESS", "UPDATE_IN_PROGRESS"],
            ready: &[
                "CREATE_COMPLETE",
                "UPDATE_COMPLETE",
                "UPDATE_REVERTED",
                "READY",
                "NOT_READY",
            ],
        }),
        _ => None,
    }
}

/// The state MediaLive reports for one resource of `kind`, or `None` for one it no longer
/// holds.
///
/// A resource whose READ nests it under a member of its own (an SDI source) is read through that
/// member ([`read_member`]), and each kind's lifecycle is read under the member its own shape
/// publishes it as ([`lifecycle_member`]).
async fn reported_state(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    identifier: &str,
) -> Result<Option<String>, Refusal> {
    let uri = addressed_at(kind, identifier)?;
    match call(ctx, region, read_operation(kind), "GET", &uri, None).await {
        Ok(answered) => Ok(Some(
            reported(&answered, read_member(kind), lifecycle_member(kind))
                .unwrap_or_default()
                .to_string(),
        )),
        Err(refusal) if refusal.code == NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The member a resource of `kind` reports its lifecycle under: every MediaLive resource with a
/// `State` reports it as `state`, while a SIGNAL MAP's lifecycle is its `Status` — "a signal map's
/// current status which is dependent on its lifecycle actions or associated jobs"
/// (`smithy_query(query="operation",operation="GetSignalMap")`).
fn lifecycle_member(kind: Kind) -> &'static str {
    match kind {
        Kind::SignalMap => STATUS_MEMBER,
        _ => STATE_MEMBER,
    }
}

/// The member every MediaLive resource with a `State` reports it under.
const STATE_MEMBER: &str = "state";

/// The member a signal map reports its lifecycle under ([`lifecycle_member`]), which is also the
/// `Status` that type publishes as a return value.
const STATUS_MEMBER: &str = "status";

/// The attributes MediaLive publishes for a resource it now reports up.
///
/// Every create here answers each of its type's published values except the LIFECYCLE one, which
/// is the state the resource was created IN — so a type whose resource comes up through a
/// transient state has that value read again once MediaLive reports the resource settled, and
/// every other value the resource already carries. A read that service refuses leaves the records
/// as they stand, since one unanswered read is no evidence about the resource.
pub(super) async fn ready_attributes(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    physical_resource_id: &str,
) -> Result<BTreeMap<String, String>, Refusal> {
    let mut attributes = BTreeMap::new();
    // Only a type that PUBLISHES its lifecycle as a return value has one to report back; the
    // others publish the identity and the ARN their create already answered.
    if !reported_attributes(kind).contains(&upper_camel_lifecycle(kind)) {
        return Ok(attributes);
    }
    if let Some(state) = reported_state(ctx, region, kind, physical_resource_id).await? {
        if !state.is_empty() {
            attributes.insert(upper_camel_lifecycle(kind).to_string(), state);
        }
    }
    Ok(attributes)
}

/// The PROPERTY name a type publishes its lifecycle under, which is the member
/// [`lifecycle_member`] names with its initial upper-cased.
fn upper_camel_lifecycle(kind: Kind) -> &'static str {
    match kind {
        Kind::SignalMap => "Status",
        _ => "State",
    }
}

/// The member of a CREATE's or an UPDATE's answer that carries the resource it acted on, for the
/// three types whose answer nests it: `CreateSdiSource` answers `sdiSource`, `CreateInput`
/// `input` and `CreateChannel` `channel`. Every other create here answers the resource's own
/// members at the top level.
fn created_member(kind: Kind) -> Option<&'static str> {
    match kind {
        Kind::SdiSource => Some("sdiSource"),
        Kind::Input => Some("input"),
        Kind::Channel => Some("channel"),
        _ => None,
    }
}

/// The member of a READ's answer that carries the resource, which is not always the one the
/// create nests it under: `DescribeSdiSource` answers `sdiSource`, while `DescribeChannel`,
/// `DescribeInput` and every other read here answer the resource's own members at the top level
/// (`smithy_query(query="operation",operation="DescribeSdiSource,DescribeChannel,\
/// DescribeInput")`).
fn read_member(kind: Kind) -> Option<&'static str> {
    match kind {
        Kind::SdiSource => Some("sdiSource"),
        _ => None,
    }
}

/// One member of an answer about a resource, read through the member that answer nests the
/// resource under where it nests one.
fn reported<'a>(answered: &'a Value, nested: Option<&str>, member: &str) -> Option<&'a str> {
    let resource = match nested {
        Some(nested) => answered.get(nested)?,
        None => answered,
    };
    resource.get(member).and_then(Value::as_str)
}

/// What a create or an update answered: the identity MediaLive assigned the resource — which is
/// what this type's `Ref` returns and what every later call of that service on it takes — and the
/// read-only values that service reports for it beside that identity.
///
/// A call that answered 2xx WITHOUT the identifier identifies nothing, so the resource is
/// reported as failed rather than recorded as created on the strength of an empty answer.
///
/// A CHANNEL PLACEMENT GROUP's identity is the PAIR MediaLive addresses it by: that service nests
/// a group under the cluster it was created in, so the type's primary identifier is the group's
/// own id joined with that cluster's ([`composite_identity`]) — which is what its `Ref` returns,
/// while `Fn::GetAtt Id` is the group's own id.
fn created_resource(
    kind: Kind,
    resource: &StoredResource,
    answered: &Value,
    operation: &str,
) -> Result<Created, Refusal> {
    let nested = created_member(kind);
    let id = reported(answered, nested, "id")
        .filter(|id| !id.is_empty())
        .ok_or_else(|| Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!("MediaLive answered {operation} without the resource's id"),
        })?
        .to_string();
    let mut attributes = BTreeMap::new();
    attributes.insert(ID_ATTRIBUTE.to_string(), id.clone());
    for attribute in reported_attributes(kind) {
        if let Some(value) = reported(answered, nested, &lower_camel(attribute))
            .filter(|value| !value.is_empty())
        {
            attributes.insert((*attribute).to_string(), value.to_string());
        }
    }
    // The five MONITORING types publish the primary identifier every call of that service on one
    // takes under its own name, which is the id MediaLive assigned.
    if identifier_is_published(kind) {
        attributes.insert(IDENTIFIER_ATTRIBUTE.to_string(), id.clone());
    }
    let identity = match kind {
        Kind::ChannelPlacementGroup => {
            composite_identity_pair(&id, &declared_cluster_id(resource)?)
        }
        _ => id,
    };
    Ok(Created {
        physical_resource_id: Some(identity),
        attributes,
    })
}

/// The read-only values MediaLive reports for a resource of `kind` beside its identity, which the
/// type publishes as `Fn::GetAtt` attributes: the ARN that service built around the identifier,
/// the two instants it keeps for a monitoring resource, the GROUP a template was filed in, and
/// the status it reports for a signal map. Each is read off that service's own answer rather than
/// computed here.
fn reported_attributes(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::AlarmTemplateGroup | Kind::RuleTemplateGroup => {
            &[ARN_ATTRIBUTE, "CreatedAt", "ModifiedAt"]
        }
        Kind::AlarmTemplate | Kind::RuleTemplate => {
            &[ARN_ATTRIBUTE, "CreatedAt", "GroupId", "ModifiedAt"]
        }
        Kind::SignalMap => &[ARN_ATTRIBUTE, "CreatedAt", "ModifiedAt", "Status"],
        _ => &[ARN_ATTRIBUTE],
    }
}

/// Whether a resource of `kind` publishes the identifier MediaLive assigned under the
/// `Identifier` name beside `Id`: the five MONITORING types address a resource by its
/// `Identifier` on every call (`GetCloudWatchAlarmTemplate$Identifier`,
/// `DeleteSignalMap$Identifier`), and that identifier is the id those creates answer.
fn identifier_is_published(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::AlarmTemplateGroup
            | Kind::AlarmTemplate
            | Kind::RuleTemplateGroup
            | Kind::RuleTemplate
            | Kind::SignalMap
    )
}

/// The attribute each of these types publishes the identifier MediaLive minted under.
const ID_ATTRIBUTE: &str = "Id";

/// The attribute the five monitoring types publish that same identifier under, which is what
/// every call of that service on one takes ([`identifier_is_published`]).
const IDENTIFIER_ATTRIBUTE: &str = "Identifier";

/// The attribute each of them publishes that resource's ARN under.
const ARN_ATTRIBUTE: &str = "Arn";

/// The cluster a channel placement group's declaration names, which is what the create and every
/// later call on the group address it inside.
fn declared_cluster_id(resource: &StoredResource) -> Result<String, Refusal> {
    resource
        .properties
        .get(CLUSTER_ID)
        .and_then(Value::as_str)
        .filter(|cluster| !cluster.is_empty())
        .map(str::to_string)
        .ok_or_else(|| Refusal {
            code: NOT_IMPLEMENTED.to_string(),
            message: format!("{} declares no {CLUSTER_ID}", resource.resource_type),
        })
}

/// The members `properties` states, under the names MediaLive's own call takes them by, less the
/// ones `omitted` names.
///
/// Each value is the declaration's own with every member name INSIDE it re-cased the way that
/// model spells the same member ([`lower_camel_members`], the crate's own re-casing walk, which
/// refuses a document nested deeper than it carries rather than truncating it).
fn carried_members(
    properties: &Value,
    members: &[&str],
    omitted: &[&str],
) -> Result<Map<String, Value>, Refusal> {
    let mut carried = Map::new();
    for property in members {
        if omitted.contains(property) {
            continue;
        }
        let Some(value) = properties.get(*property).filter(|value| !value.is_null()) else {
            continue;
        };
        carried.insert(
            lower_camel(property),
            lower_camel_members(value, PROPERTY_NESTING)?,
        );
    }
    Ok(carried)
}

/// Whether the new declaration DROPS a property the resource was created with that no call of
/// that service can take away: MediaLive's updates change only the members the request carries,
/// so a declaration that stops stating one describes a resource no update can bring about.
/// A property the update does not carry at all (`omitted`) is one CloudFormation replaces the
/// resource over rather than one this arm reports, so it is not read here.
fn dropped_property(
    declared: &Value,
    held: &Value,
    members: &[&str],
    omitted: &[&str],
) -> bool {
    members.iter().any(|property| {
        !omitted.contains(property)
            && held.get(*property).is_some_and(|was| !was.is_null())
            && declared.get(*property).is_none_or(Value::is_null)
    })
}

/// The request with every member MediaLive's model types as a number read out of the text a
/// template may have quoted it as ([`modelled_declaration`], the one reading of a quoted scalar
/// every provisioning arm in this position shares).
fn modelled(request: Value) -> Value {
    modelled_declaration("", &request, &modelled_scalar)
}

/// What the owning model types one member as, where that is not text ([`MODELLED_NUMBERS`]) —
/// and the one member whose whole subtree is the caller's own data ([`TAGS_MEMBER`]).
fn modelled_scalar(member: &str) -> ModelledScalar {
    if member == TAGS_MEMBER {
        return ModelledScalar::TextThroughout;
    }
    if member == DRY_RUN_MEMBER {
        return ModelledScalar::Boolean;
    }
    if MODELLED_NUMBERS.contains(&member) {
        ModelledScalar::Number
    } else {
        ModelledScalar::AsWritten
    }
}

/// The member every MediaLive create takes its idempotency token under (`RequestId`,
/// `@idempotencyToken` on every one of the ten creates: "Unique request ID to be specified. This
/// is needed to prevent retries from creating multiple resources"), which MediaLive declares
/// required for a create to be retryable at all.
const REQUEST_ID_MEMBER: &str = "requestId";

/// The longest token any of those members admits (`__stringMin1Max256PatternS`, the member's own
/// `length` on the monitoring creates; the others type it as a plain string).
const MAX_REQUEST_ID: usize = 256;

/// The idempotency token a create is made under: the identity CloudFormation computed for this
/// resource, which is a function of the stack and the logical id — so the same declaration
/// deployed again is the same create, and two resources of one stack never share a token.
///
/// The member's pattern admits no whitespace (`PatternS`), so the characters the pattern excludes
/// are left out; a declaration whose computed identity carries nothing else falls back to the
/// logical id, which every resource of a stack has.
fn creation_token(resource: &StoredResource) -> String {
    let derived: String = resource
        .physical_resource_id
        .chars()
        .filter(|character| !character.is_whitespace())
        .take(MAX_REQUEST_ID)
        .collect();
    if derived.is_empty() {
        return resource
            .logical_id
            .chars()
            .filter(|character| !character.is_whitespace())
            .take(MAX_REQUEST_ID)
            .collect();
    }
    derived
}

/// Those of the tags CloudFormation gives one of these resources that MediaLive's own creates
/// will TAKE, as the map they take them in.
///
/// The resource carries the tags its declaration asks for plus the ones CloudFormation
/// propagates, less the keys in AWS's reserved namespace: MediaLive refuses a tag key in that
/// namespace on every call that takes one, so they are left off rather than sent, since a
/// deployment must not fail over tags CloudFormation adds ([`applicable_tags`], the one place
/// that rule is written).
fn medialive_tags(properties: &Value, propagated: &[(String, String)]) -> Map<String, Value> {
    tags_as_map(&tags_of(properties, &applicable_tags(propagated)))
}

/// The refusal for a declared property no call this module makes carries, naming which property
/// it was: refusing is what keeps a resource from being reported as created — or as updated —
/// with less than its declaration asked for. `properties` is the document the deployment
/// DECLARES, which on an update is not the one the record carries.
fn refuse_unapplied_properties(
    properties: &Value,
    resource: &StoredResource,
    published: &[&str],
) -> Result<(), Refusal> {
    let Value::Object(properties) = properties else {
        return Ok(());
    };
    for property in properties.keys() {
        if published.contains(&property.as_str()) {
            continue;
        }
        return Err(Refusal {
            code: NOT_IMPLEMENTED.to_string(),
            message: format!(
                "this emulator does not apply the {property} property of {}",
                resource.resource_type
            ),
        });
    }
    Ok(())
}

/// Call one AWS Elemental MediaLive operation on the `restJson1` wire its model declares, on the
/// method and URI that operation's own `@http` binding states, naming the operation so a refusal
/// carries the diagnostic that service's own SDK would word.
async fn call(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    method: &'static str,
    uri: &str,
    body: Option<&Value>,
) -> Result<Value, Refusal> {
    call_rest_json_named(
        ctx,
        MEDIALIVE_SIGNING_NAME,
        region,
        operation,
        method,
        uri,
        body,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `StoredResource` of one of these types, as a deployment hands it to the arms above.
    fn declared(resource_type: &str, properties: Value) -> StoredResource {
        StoredResource {
            logical_id: "Subject".to_string(),
            resource_type: resource_type.to_string(),
            physical_resource_id: "a-name".to_string(),
            attributes: BTreeMap::new(),
            metadata: None,
            properties,
            materialised: false,
            deletion_policy: None,
            update_replace_policy: None,
        }
    }

    /// The eleven type names this module owns are exactly the ones it claims, and nothing else: a
    /// near miss of one is another type's, which this module must not answer for.
    #[test]
    fn the_owned_types_are_the_eleven_medialive_types() {
        let cases: &[(&str, Option<Kind>)] = &[
            (
                MEDIALIVE_CLOUDWATCH_ALARM_TEMPLATE_GROUP,
                Some(Kind::AlarmTemplateGroup),
            ),
            (
                MEDIALIVE_CLOUDWATCH_ALARM_TEMPLATE,
                Some(Kind::AlarmTemplate),
            ),
            (
                MEDIALIVE_EVENTBRIDGE_RULE_TEMPLATE_GROUP,
                Some(Kind::RuleTemplateGroup),
            ),
            (MEDIALIVE_EVENTBRIDGE_RULE_TEMPLATE, Some(Kind::RuleTemplate)),
            (MEDIALIVE_SIGNAL_MAP, Some(Kind::SignalMap)),
            (MEDIALIVE_NETWORK, Some(Kind::Network)),
            (MEDIALIVE_CLUSTER, Some(Kind::Cluster)),
            (
                MEDIALIVE_CHANNEL_PLACEMENT_GROUP,
                Some(Kind::ChannelPlacementGroup),
            ),
            (MEDIALIVE_SDI_SOURCE, Some(Kind::SdiSource)),
            (MEDIALIVE_INPUT, Some(Kind::Input)),
            // The two `AWS::MediaLive::*` types no arm here owns, and near misses of the names
            // above: each is another type's, so this module answers for none of them.
            (MEDIALIVE_CHANNEL, Some(Kind::Channel)),
            ("AWS::MediaLive::InputSecurityGroup", None),
            ("AWS::MediaLive::Networks", None),
            ("AWS::MediaLive::SdiSources", None),
            ("AWS::MediaPackageV2::Channel", None),
            ("", None),
        ];
        for (resource_type, expected) in cases {
            let actual = kind_of(resource_type);
            assert_eq!(
                actual, *expected,
                "case {resource_type:?}: expected kind_of {expected:?}, got {actual:?}"
            );
        }
    }

    /// A declared property document reaches MediaLive as the members its own model spells, at
    /// every depth, with the numbers among them read out of the text a template may have quoted
    /// them as.
    ///
    /// The rows differ along what the rule generalises over: which type's document it is, how
    /// deep the re-cased members sit, whether the value is a list of structures or a structure of
    /// a list, and whether a modelled number was quoted.
    #[test]
    fn a_declaration_reaches_medialive_as_its_own_members() {
        let cases: &[(&str, Kind, Value, Value)] = &[
            (
                "a network's pools and routes, each a list of structures",
                Kind::Network,
                serde_json::json!({
                    "IpPools": [{"Cidr": "10.0.0.0/24"}],
                    "Routes": [{"Cidr": "0.0.0.0/0", "Gateway": "10.0.0.1"}]
                }),
                serde_json::json!({
                    "ipPools": [{"cidr": "10.0.0.0/24"}],
                    "routes": [{"cidr": "0.0.0.0/0", "gateway": "10.0.0.1"}]
                }),
            ),
            (
                "a cluster's network settings, a structure holding a list of structures",
                Kind::Cluster,
                serde_json::json!({
                    "ClusterType": "ON_PREMISES",
                    "NetworkSettings": {
                        "DefaultRoute": "default",
                        "InterfaceMappings": [
                            {"LogicalInterfaceName": "primary", "NetworkId": "a-network"}
                        ]
                    }
                }),
                serde_json::json!({
                    "clusterType": "ON_PREMISES",
                    "networkSettings": {
                        "defaultRoute": "default",
                        "interfaceMappings": [
                            {"logicalInterfaceName": "primary", "networkId": "a-network"}
                        ]
                    }
                }),
            ),
            (
                "an alarm template whose modelled numbers the template quoted",
                Kind::AlarmTemplate,
                serde_json::json!({
                    "ComparisonOperator": "GreaterThanThreshold",
                    "EvaluationPeriods": "5",
                    "MetricName": "4xxErrorRate",
                    "Period": "60",
                    "Statistic": "Average",
                    "TargetResourceType": "CLOUDFRONT_DISTRIBUTION",
                    "Threshold": "10.5",
                    "TreatMissingData": "notBreaching"
                }),
                serde_json::json!({
                    "comparisonOperator": "GreaterThanThreshold",
                    "evaluationPeriods": 5,
                    "metricName": "4xxErrorRate",
                    "period": 60,
                    "statistic": "Average",
                    "targetResourceType": "CLOUDFRONT_DISTRIBUTION",
                    "threshold": 10.5,
                    "treatMissingData": "notBreaching"
                }),
            ),
            (
                "an input's sources and security groups",
                Kind::Input,
                serde_json::json!({
                    "Type": "MP4_FILE",
                    "Sources": [{"Url": "s3://a-bucket/a.mp4"}],
                    "InputSecurityGroups": ["1234567"]
                }),
                serde_json::json!({
                    "type": "MP4_FILE",
                    "sources": [{"url": "s3://a-bucket/a.mp4"}],
                    "inputSecurityGroups": ["1234567"]
                }),
            ),
            (
                "a rule template's event targets",
                Kind::RuleTemplate,
                serde_json::json!({
                    "EventType": "MEDIALIVE_CHANNEL_STATE_CHANGE",
                    "GroupIdentifier": "a-group",
                    "EventTargets": [{"Arn": "arn:aws:sns:us-east-1:000000000000:a-topic"}]
                }),
                serde_json::json!({
                    "eventType": "MEDIALIVE_CHANNEL_STATE_CHANGE",
                    "groupIdentifier": "a-group",
                    "eventTargets": [{"arn": "arn:aws:sns:us-east-1:000000000000:a-topic"}]
                }),
            ),
        ];
        for (case, kind, properties, expected) in cases {
            let carried = carried_members(properties, create_members(*kind), &[])
                .unwrap_or_else(|refusal| panic!("case {case:?}: refused with {refusal}"));
            let actual = modelled(Value::Object(carried));
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected}, got {actual}"
            );
        }
    }

    /// A tag key that happens to spell a member the model types as a number is still a tag key:
    /// the whole subtree under the tag map is the caller's own data, so it travels as the text
    /// the declaration wrote.
    #[test]
    fn a_tag_set_travels_as_the_caller_wrote_it() {
        let request = serde_json::json!({
            "tags": {"period": "60", "Owner": "media"},
            "period": "60"
        });
        let actual = modelled(request);
        let expected = serde_json::json!({
            "tags": {"period": "60", "Owner": "media"},
            "period": 60
        });
        assert_eq!(
            actual, expected,
            "case \"a tag key spelling a modelled number\": expected {expected}, got {actual}"
        );
    }

    /// Each type's addressing is the one its own operations bind: the collection its create is
    /// bound to, then the identifier as one URI segment — and a channel placement group inside
    /// the cluster the second half of its composite identity names.
    #[test]
    fn a_resource_is_addressed_as_its_own_operation_binds_it() {
        let cases: &[(&str, Kind, &str, &str)] = &[
            ("a network", Kind::Network, "a-network", "/prod/networks/a-network"),
            ("a cluster", Kind::Cluster, "a-cluster", "/prod/clusters/a-cluster"),
            (
                "an SDI source",
                Kind::SdiSource,
                "a-source",
                "/prod/sdiSources/a-source",
            ),
            ("an input", Kind::Input, "an-input", "/prod/inputs/an-input"),
            (
                "a channel",
                Kind::Channel,
                "a-channel",
                "/prod/channels/a-channel",
            ),
            (
                "an alarm template",
                Kind::AlarmTemplate,
                "a-template",
                "/prod/cloudwatch-alarm-templates/a-template",
            ),
            (
                "an alarm template group",
                Kind::AlarmTemplateGroup,
                "a-group",
                "/prod/cloudwatch-alarm-template-groups/a-group",
            ),
            (
                "a rule template group",
                Kind::RuleTemplateGroup,
                "a-group",
                "/prod/eventbridge-rule-template-groups/a-group",
            ),
            ("a signal map", Kind::SignalMap, "a-map", "/prod/signal-maps/a-map"),
            (
                "a channel placement group, whose identity names its cluster",
                Kind::ChannelPlacementGroup,
                "a-group|a-cluster",
                "/prod/clusters/a-cluster/channelplacementgroups/a-group",
            ),
            (
                "an identifier carrying a character a URI gives meaning to",
                Kind::Network,
                "a/b c",
                "/prod/networks/a%2Fb%20c",
            ),
        ];
        for (case, kind, identity, expected) in cases {
            let actual = addressed_at(*kind, identity)
                .unwrap_or_else(|refusal| panic!("case {case:?}: refused with {refusal}"));
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
        // A placement group's identity that is NOT the pair MediaLive addresses one by — the
        // stand-in the naming rules computed for it is such a value — addresses no group at all,
        // so it is refused rather than written into the collection the CLUSTERS live in.
        let refusal = addressed_at(Kind::ChannelPlacementGroup, "a-group")
            .expect_err("an identity naming no cluster addresses no placement group");
        assert!(
            refusal.message.contains("a-group") && refusal.code == NOT_IMPLEMENTED,
            "case \"a placement group identity that names no cluster\": expected a refusal naming \
             it, got {refusal}"
        );
    }

    /// The cluster a channel placement group is addressed inside is the one its declaration
    /// names; a declaration naming none is refused rather than addressed at a cluster this
    /// module picked.
    #[test]
    fn a_placement_group_is_addressed_inside_the_cluster_it_declares() {
        let named = declared(
            MEDIALIVE_CHANNEL_PLACEMENT_GROUP,
            serde_json::json!({"ClusterId": "a-cluster", "Name": "a-group"}),
        );
        let cluster = declared_cluster_id(&named)
            .unwrap_or_else(|refusal| panic!("a declaration naming its cluster: {refusal}"));
        assert_eq!(
            cluster, "a-cluster",
            "case \"a declaration naming its cluster\": expected the declared cluster, got \
             {cluster:?}"
        );
        let unnamed = declared(
            MEDIALIVE_CHANNEL_PLACEMENT_GROUP,
            serde_json::json!({"Name": "a-group"}),
        );
        let refusal = declared_cluster_id(&unnamed)
            .expect_err("a declaration naming no cluster addresses no group");
        assert!(
            refusal.message.contains(CLUSTER_ID),
            "case \"a declaration naming no cluster\": expected the refusal to name the \
             property, got {refusal}"
        );
    }

    /// Every create carries an idempotency token derived from the identity CloudFormation
    /// computed for the resource: MediaLive declares the member required for a create to be
    /// retryable at all, the token is stable across a re-deployment of the same declaration, and
    /// two resources of one stack never share one.
    ///
    /// The rows differ along what the rule generalises over: whether the computed identity
    /// carries characters the member's pattern excludes, whether it is longer than the member
    /// admits, and whether there is a computed identity at all.
    #[test]
    fn a_create_carries_a_token_the_member_admits() {
        let cases: &[(&str, &str, &str)] = &[
            ("a computed name", "a-stack-Subject-ABC123", "a-stack-Subject-ABC123"),
            ("a declared name carrying whitespace", "a name", "aname"),
            ("no computed identity at all", "", "Subject"),
        ];
        for (case, identity, expected) in cases {
            let mut resource = declared(MEDIALIVE_INPUT, Value::Null);
            resource.physical_resource_id = (*identity).to_string();
            let actual = creation_token(&resource);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected the token {expected:?}, got {actual:?}"
            );
        }
        // A name longer than the member admits is cut to the longest it takes, which is still a
        // token that tells this resource apart from every other.
        let mut resource = declared(MEDIALIVE_INPUT, Value::Null);
        resource.physical_resource_id = "x".repeat(MAX_REQUEST_ID + 10);
        let actual = creation_token(&resource);
        assert_eq!(
            actual.len(),
            MAX_REQUEST_ID,
            "case \"a computed name longer than the member admits\": expected {MAX_REQUEST_ID} \
             characters, got {}",
            actual.len()
        );
    }

    /// A declared property no call this module makes carries is refused rather than dropped, so
    /// nothing is reported created with less than its declaration asked for.
    #[test]
    fn an_unapplied_property_is_refused() {
        let resource = declared(
            MEDIALIVE_NETWORK,
            serde_json::json!({"Name": "a-network", "NotAProperty": "x"}),
        );
        let refusal = refuse_unapplied_properties(
            &resource.properties,
            &resource,
            properties_of(Kind::Network),
        )
        .expect_err("a property no call carries is refused");
        assert!(
            refusal.message.contains("NotAProperty") && refusal.code == NOT_IMPLEMENTED,
            "case \"a property no call carries\": expected a refusal naming it, got {refusal}"
        );
    }
}
