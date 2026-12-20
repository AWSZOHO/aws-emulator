// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of AWS Auto Scaling's own control plane: the scaling plan an
//! `AWS::AutoScalingPlans::ScalingPlan` declares. One file of [`super`]'s per-type arms,
//! dispatched to by its `Provisioner`, with the type's own name and the attributes it publishes
//! beside them, so the registry of recognised types, the return-value catalogue and the arms
//! that provision it cannot spell them differently.
//!
//! ## Why the plan is really created
//!
//! `CreateScalingPlan` takes the plan's whole definition — the application source it covers and
//! the scaling instructions it applies — and that service then "creates target tracking scaling
//! policies based on the scaling instructions", so a stack that reported the plan created while
//! nothing created it would publish a plan `DescribeScalingPlans` reports nothing for and leave
//! the scalable resources it named unmanaged. CloudFormation is also the ONLY way to bind a plan
//! to a stack — `ApplicationSource$CloudFormationStackARN` names one — so a declaration of this
//! type is the normal way the resource is made at all.
//!
//! ## The properties
//!
//! The type publishes `ApplicationSource` and `ScalingInstructions`, which are
//! `CreateScalingPlan`'s own members under the SAME names (that model spells its members with
//! an upper-case initial, `smithy_query(query="operation",operation="CreateScalingPlan")`), so
//! each declared value travels as written — read as the TYPE the owning model declares that
//! member as ([`modelled`]), a template stating every property value as a scalar of the author's
//! own choosing.
//!
//! The plan's NAME is no property of the type at all: `CreateScalingPlan$ScalingPlanName` is
//! required, nothing in a declaration states it, so it is CloudFormation's to decide and the
//! naming rules generate it. The resource's IDENTITY is the plan's ARN
//! ([`scaling_plan_arn`]) — what the type's `Ref` returns and what its own `ScalingPlanArn`
//! attribute carries — and the plan's name is the segment of it these arms address the plan by
//! ([`scaling_plan_name`]), beside the version that service assigned. The type publishes no
//! `Tags` property: a scaling plan is no taggable resource of that service, so there is no call
//! a propagated tag could travel on.
//!
//! A declared property no call carries is REFUSED rather than dropped
//! ([`refuse_unmapped_properties`]): a plan reported created with fewer instructions than its
//! declaration asked for is the shallow success this arm exists to avoid.
//!
//! ## What a declaration that service refuses does
//!
//! Nothing here checks a declared value: every constraint is that service's own — an
//! application source naming neither a stack nor a tag set, a source another plan already
//! covers, an instruction whose maximum capacity is below its minimum — so a declaration
//! outside one of them is refused BY that service, and that refusal is what fails the resource
//! and rolls the stack back, in that service's own wording.

use super::*;

/// AWS Auto Scaling's signing name, from its model (`sigv4Name: autoscaling-plans`, which is
/// also its `awsService.arnNamespace`), and the `X-Amz-Target` prefix its service shape's own
/// name gives: it speaks `awsJson1_1`, so its calls ride on [`call_json_rpc_named`], naming the
/// operation so a refusal is reported the way that service's own SDK raises it.
pub(in crate::state) const AUTOSCALING_PLANS_SIGNING_NAME: &str = "autoscaling-plans";
const AUTOSCALING_PLANS_TARGET_PREFIX: &str = "AnyScaleScalingPlannerFrontendService";

/// The resource type this module provisions. The middle segment is that model's own
/// `awsService.cloudFormationName` (`AutoScalingPlans`).
pub(in crate::state) const AUTOSCALING_PLANS_SCALING_PLAN: &str =
    "AWS::AutoScalingPlans::ScalingPlan";

/// The operations this module calls, as that service's own model names them.
const CREATE_SCALING_PLAN: &str = "CreateScalingPlan";
const UPDATE_SCALING_PLAN: &str = "UpdateScalingPlan";
const DELETE_SCALING_PLAN: &str = "DeleteScalingPlan";
const DESCRIBE_SCALING_PLANS: &str = "DescribeScalingPlans";

/// The error code that service answers for a plan it does not hold
/// (`ObjectNotFoundException`, the modelled 400 of its update and its delete), which is what
/// says a delete has nothing left to remove. Judged on the CODE and never on a message, which
/// carries the request's own values.
const OBJECT_NOT_FOUND: &str = "ObjectNotFoundException";

/// The two members every call on ONE plan is addressed by: the name it was created under and
/// the version that service holds it at.
const SCALING_PLAN_NAME_MEMBER: &str = "ScalingPlanName";
const SCALING_PLAN_VERSION_MEMBER: &str = "ScalingPlanVersion";

/// The members `DescribeScalingPlans` narrows its read by, and the member it answers the
/// matching plans in.
const SCALING_PLAN_NAMES_MEMBER: &str = "ScalingPlanNames";
const SCALING_PLANS_MEMBER: &str = "ScalingPlans";

/// The members of a reported plan this module reads: the status that service holds it in and
/// the sentence it states about that status.
const STATUS_CODE_MEMBER: &str = "StatusCode";
const STATUS_MESSAGE_MEMBER: &str = "StatusMessage";

/// The statuses `ScalingPlanStatusCode` publishes that this module decides a created plan's
/// readiness from: the two the plan is ACTIVE in, the two it is still being brought up or
/// changed in, and the two that service settles a plan it could not bring up or change in.
///
/// Source: `ScalingPlanStatusCode`'s own documentation
/// (`smithy_query(query="shape",shape="ScalingPlan")`, member `StatusCode`) — "`Active` - the
/// scaling plan is active", "`ActiveWithProblems` - the scaling plan is active, but the scaling
/// configuration for one or more resources could not be applied",
/// "`CreationInProgress` - the scaling plan is being created".
const STATUS_ACTIVE: &str = "Active";
const STATUS_ACTIVE_WITH_PROBLEMS: &str = "ActiveWithProblems";
const STATUS_CREATION_IN_PROGRESS: &str = "CreationInProgress";
const STATUS_UPDATE_IN_PROGRESS: &str = "UpdateInProgress";

/// The properties `AWS::AutoScalingPlans::ScalingPlan` publishes, each a member of
/// `CreateScalingPlan` and of `UpdateScalingPlan` under the same name. A declared property this
/// list does not carry belongs to no such resource and is refused rather than dropped.
const SCALING_PLAN_PROPERTIES: &[&str] = &[APPLICATION_SOURCE_PROPERTY, SCALING_INSTRUCTIONS_PROPERTY];
/// See [`SCALING_PLAN_PROPERTIES`].
const APPLICATION_SOURCE_PROPERTY: &str = "ApplicationSource";
/// See [`SCALING_PLAN_PROPERTIES`].
const SCALING_INSTRUCTIONS_PROPERTY: &str = "ScalingInstructions";

/// Every `Fn::GetAtt` attribute an [`AUTOSCALING_PLANS_SCALING_PLAN`] publishes, in the sorted
/// order a resource's own attribute map holds them in: the plan's ARN — which is also what its
/// `Ref` returns and its primary identifier — beside the NAME it was created under and the
/// VERSION that service holds it at.
///
/// The name and the version are members of `ScalingPlan`, the record that service's own read
/// answers (`smithy_query(query="shape",shape="ScalingPlan")`), so both are reported off what it
/// answered rather than guessed; the ARN is built around the name ([`scaling_plan_arn`]).
pub(in crate::state) const SCALING_PLAN_ATTRIBUTES: &[&str] = &[
    SCALING_PLAN_ARN_ATTRIBUTE,
    SCALING_PLAN_NAME_ATTRIBUTE,
    SCALING_PLAN_VERSION_ATTRIBUTE,
];
/// See [`SCALING_PLAN_ATTRIBUTES`].
pub(in crate::state) const SCALING_PLAN_ARN_ATTRIBUTE: &str = "ScalingPlanArn";
/// See [`SCALING_PLAN_ATTRIBUTES`].
pub(in crate::state) const SCALING_PLAN_NAME_ATTRIBUTE: &str = SCALING_PLAN_NAME_MEMBER;
/// See [`SCALING_PLAN_ATTRIBUTES`].
pub(in crate::state) const SCALING_PLAN_VERSION_ATTRIBUTE: &str = SCALING_PLAN_VERSION_MEMBER;

/// The resource path a scaling plan's ARN carries, which names the plan by BOTH halves of the
/// handle every call of that service on it takes: the resource kind, then the plan's name and the
/// version under their own segments — the multi-segment resource form AWS Auto Scaling's own ARNs
/// take, exactly as an Auto Scaling group's carries `autoScalingGroupName/<name>`.
const SCALING_PLAN_ARN_KIND: &str = "scalingPlan";
const SCALING_PLAN_ARN_NAME_SEGMENT: &str = "scalingPlanName/";
const SCALING_PLAN_ARN_VERSION_SEGMENT: &str = "scalingPlanVersion/";

/// The version a scaling plan's ARN carries, in that service's own words: `CreateScalingPlan`'s
/// `ScalingPlanVersion` is "the version number of the scaling plan. This value is always 1.
/// Currently, you cannot have multiple scaling plan versions"
/// (`smithy_query(query="operation",operation="CreateScalingPlan")`), so the identity the naming
/// rules compute carries that version and the create reports the one that service answered as the
/// resource's own `ScalingPlanVersion` attribute.
pub(in crate::state) const FIRST_SCALING_PLAN_VERSION: u32 = 1;

/// The ARN of the scaling plan `name` at `version`, which is this resource's IDENTITY: AWS Auto
/// Scaling's own ARN namespace (that model's `awsService.arnNamespace`, which is also its
/// `sigv4Name`), the Region the plan belongs to, and the plan's name and version under the
/// segments this type's ARN names them by.
///
/// Written once, here beside the arms that address the plan, because the naming rules compute it
/// for the resource ([`crate::state::template::return_values`]) and those arms read the plan's
/// NAME back out of it ([`scaling_plan_name`]): the two cannot be allowed to build or read the
/// same identity differently.
pub(in crate::state) fn scaling_plan_arn(region: &str, name: &str, version: u32) -> String {
    ::emulator_server::emulator_arn(
        AUTOSCALING_PLANS_SIGNING_NAME,
        region,
        &format!(
            "{SCALING_PLAN_ARN_KIND}:{SCALING_PLAN_ARN_NAME_SEGMENT}{name}:\
             {SCALING_PLAN_ARN_VERSION_SEGMENT}{version}"
        ),
    )
}

/// The plan's NAME, read off the identity that carries it: the segment of [`scaling_plan_arn`]
/// under `scalingPlanName/`, which is the name every call of that service on a plan takes.
///
/// A plan's name carries neither of the characters the ARN separates its segments with
/// (`CreateScalingPlan$ScalingPlanName`, `@pattern ^[\p{Print}&&[^|:/]]+$` — "names cannot contain
/// vertical bars, colons, or forward slashes"), so the segment ends at the next `:` whatever the
/// name is.
fn scaling_plan_name(identity: &str) -> &str {
    let Some((_, rest)) = identity.split_once(SCALING_PLAN_ARN_NAME_SEGMENT) else {
        return identity;
    };
    rest.split(':').next().unwrap_or(rest)
}

/// Create the scaling plan an `AWS::AutoScalingPlans::ScalingPlan` declares, so a client that
/// deployed the stack reads the plan back through that service's own `DescribeScalingPlans` and
/// the scalable resources its instructions name really are steered by the policies the plan put
/// there.
///
/// The declared properties ARE the create's own members; the NAME is CloudFormation's, so the
/// plan is created under the name the naming rules generated — the one the resource's identity
/// carries ([`scaling_plan_name`]).
///
/// What the create answers is the VERSION that service assigned the plan, which is the other
/// half of the handle every later call on it takes — so it is read off that answer and reported
/// as the resource's own `ScalingPlanVersion` attribute.
pub(super) async fn create_autoscaling_plans_scaling_plan(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, SCALING_PLAN_PROPERTIES)?;
    let name = scaling_plan_name(&resource.physical_resource_id).to_string();
    let mut request = declared_members(&resource.properties);
    request.insert(
        SCALING_PLAN_NAME_MEMBER.to_string(),
        Value::String(name.clone()),
    );
    let answered =
        call_autoscaling_plans(ctx, region, CREATE_SCALING_PLAN, &Value::Object(request)).await?;
    let Some(version) = reported_text(&answered, SCALING_PLAN_VERSION_MEMBER) else {
        // Without it there is no handle a later call on the plan could be addressed by, so
        // this is a failed create rather than a created resource.
        return Err(unanswered(CREATE_SCALING_PLAN, SCALING_PLAN_VERSION_MEMBER));
    };
    Ok(Created::attributes(BTreeMap::from([
        (SCALING_PLAN_NAME_ATTRIBUTE.to_string(), name),
        (SCALING_PLAN_VERSION_ATTRIBUTE.to_string(), version),
    ])))
}

/// Apply a CHANGED declaration to the plan the stack already has, through the one call that
/// rewrites one: `UpdateScalingPlan` takes the plan's name and version together with the two
/// members a declaration states, so the plan keeps the identity the stack published and the
/// policies already installed against it are reconciled rather than replaced.
pub(super) async fn update_autoscaling_plans_scaling_plan(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    refuse_unmapped_properties_of(declared, &resource.resource_type)?;
    let name = scaling_plan_name(&resource.physical_resource_id).to_string();
    let Some(version) = plan_version(ctx, region, resource).await? else {
        return Err(unaddressed(&name));
    };
    let mut request = declared_members(declared);
    request.insert(
        SCALING_PLAN_NAME_MEMBER.to_string(),
        Value::String(name.clone()),
    );
    request.insert(SCALING_PLAN_VERSION_MEMBER.to_string(), version.clone());
    call_autoscaling_plans(ctx, region, UPDATE_SCALING_PLAN, &Value::Object(request)).await?;
    // The update answers no document, so what the resource publishes is the identity it was
    // addressed by — the name it keeps and the version that service still holds it at.
    Ok(Created::attributes(BTreeMap::from([
        (SCALING_PLAN_NAME_ATTRIBUTE.to_string(), name),
        (
            SCALING_PLAN_VERSION_ATTRIBUTE.to_string(),
            version_text(&version),
        ),
    ])))
}

/// Delete the scaling plan a stack created, by the name and version it was created under —
/// which is what `DeleteScalingPlan` takes. A plan that service no longer holds
/// (`ObjectNotFoundException`), or one nothing addresses any more, is already in the state the
/// delete asks for.
pub(super) async fn delete_autoscaling_plans_scaling_plan(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let Some(version) = plan_version(ctx, region, resource).await? else {
        return Ok(());
    };
    let request = plan_handle(scaling_plan_name(&resource.physical_resource_id), version);
    match call_autoscaling_plans(ctx, region, DELETE_SCALING_PLAN, &Value::Object(request)).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == OBJECT_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The plan's configuration as that service reports it, for drift detection: a plan it still
/// holds reports an EMPTY property document, and a plan it no longer holds reports as deleted
/// (`None`).
///
/// Neither property of this type is a SCALAR — `ApplicationSource` is a structure and
/// `ScalingInstructions` a list — so neither takes part in the comparison, which is the
/// position every arm whose properties are not scalars is in and what [`super::drift`]
/// documents: a property the read does not report is not evidence of anything.
pub(super) async fn describe_autoscaling_plans_scaling_plan(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    Ok(
        reported_scaling_plan(ctx, region, scaling_plan_name(physical_resource_id))
            .await?
            .map(|_| Value::Object(Map::new())),
    )
}

/// Whether AWS Auto Scaling reports the created plan ready for a client to use.
///
/// `CreateScalingPlan` leaves the plan in `CreationInProgress` — "the scaling plan is being
/// created" — in which that service has not yet put the target tracking scaling policies the
/// instructions ask for, so the stack holds the resource's creation open until the plan is
/// reported ACTIVE and a client that reads the stack as complete finds a plan that is really
/// steering its resources. `ActiveWithProblems` is active too — "the scaling plan is active, but
/// the scaling configuration for one or more resources could not be applied" — so the plan is
/// up in either. A plan that settled anywhere else, or one that service holds none of, fails
/// the resource with what that service reports rather than waiting the window out.
pub(in crate::state) async fn autoscaling_plans_scaling_plan_readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Readiness, Refusal> {
    let name = scaling_plan_name(physical_resource_id);
    let Some(plan) = reported_scaling_plan(ctx, region, name).await? else {
        return Ok(Readiness::Failed(format!(
            "AWS Auto Scaling holds no scaling plan named {name}"
        )));
    };
    match reported_text(&plan, STATUS_CODE_MEMBER).as_deref() {
        Some(STATUS_ACTIVE | STATUS_ACTIVE_WITH_PROBLEMS) => Ok(Readiness::Ready),
        Some(status @ (STATUS_CREATION_IN_PROGRESS | STATUS_UPDATE_IN_PROGRESS)) => {
            Ok(Readiness::Pending(status.to_string()))
        }
        _ => Ok(Readiness::Failed(unstabilised_plan_reason(name, &plan))),
    }
}

/// Why this provider could not stabilise the plan, from what AWS Auto Scaling reported about it.
///
/// `ScalingPlan$StatusMessage` is "a simple message about the current status of the scaling
/// plan" — the sentence that says WHY the plan is where it is — so a plan carrying one is
/// reported with that message. A plan carrying none leaves nothing to quote, so what is
/// reported is the status that service DID state, and for a plan it reported no status for at
/// all, that there was none. Neither is given an invented description.
fn unstabilised_plan_reason(scaling_plan_name: &str, plan: &Value) -> String {
    match reported_text(plan, STATUS_MESSAGE_MEMBER) {
        Some(message) => message,
        None => match reported_text(plan, STATUS_CODE_MEMBER) {
            Some(status) => format!(
                "AWS Auto Scaling reports scaling plan {scaling_plan_name} in status {status}"
            ),
            None => format!(
                "AWS Auto Scaling reports no status for scaling plan {scaling_plan_name}"
            ),
        },
    }
}

/// The plan that service reports for one name, or `None` where it reports none — which for a
/// READ is a plan that is gone rather than a failure.
///
/// AWS Auto Scaling publishes no read of a single plan: `DescribeScalingPlans` is the one
/// operation that reports one, narrowed here to the plan's own name so exactly the plan asked
/// about is read rather than a page of the account's.
async fn reported_scaling_plan(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    scaling_plan_name: &str,
) -> Result<Option<Value>, Refusal> {
    let mut request = Map::new();
    request.insert(
        SCALING_PLAN_NAMES_MEMBER.to_string(),
        Value::Array(vec![Value::String(scaling_plan_name.to_string())]),
    );
    let answered =
        match call_autoscaling_plans(ctx, region, DESCRIBE_SCALING_PLANS, &Value::Object(request))
            .await
        {
            Ok(answered) => answered,
            Err(refusal) if refusal.code == OBJECT_NOT_FOUND => return Ok(None),
            Err(refusal) => return Err(refusal),
        };
    let Some(Value::Array(reported)) = answered.get(SCALING_PLANS_MEMBER) else {
        return Ok(None);
    };
    Ok(reported
        .iter()
        .find(|plan| {
            reported_text(plan, SCALING_PLAN_NAME_MEMBER).as_deref() == Some(scaling_plan_name)
        })
        .cloned())
}

/// The version that service holds the plan at, which every call on one takes beside its name:
/// the value the resource's own `ScalingPlanVersion` attribute carries — read off the create's
/// own answer — or, for a record that carries none, the version that service's own report
/// states. `None` where it reports no such plan at all, so nothing addresses one.
async fn plan_version(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    if let Some(version) = resource
        .attributes
        .get(SCALING_PLAN_VERSION_ATTRIBUTE)
        .and_then(|text| text.parse::<i64>().ok())
    {
        return Ok(Some(Value::from(version)));
    }
    Ok(reported_scaling_plan(
        ctx,
        region,
        scaling_plan_name(&resource.physical_resource_id),
    )
    .await?
    .and_then(|plan| plan.get(SCALING_PLAN_VERSION_MEMBER).cloned()))
}

/// The request one call on a single plan is addressed by: the two members every such call takes.
fn plan_handle(scaling_plan_name: &str, version: Value) -> Map<String, Value> {
    let mut request = Map::new();
    request.insert(
        SCALING_PLAN_NAME_MEMBER.to_string(),
        Value::String(scaling_plan_name.to_string()),
    );
    request.insert(SCALING_PLAN_VERSION_MEMBER.to_string(), version);
    request
}

/// The version as the TEXT an attribute carries, a resource's attribute map being
/// string-valued while `ScalingPlanVersion` is a `long` on the wire.
fn version_text(version: &Value) -> String {
    match version {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// The two properties a declaration states, as the MEMBERS the owning API takes them as: the
/// type and that API spell each one identically, so every value goes through as the template
/// wrote it — read as the TYPE the owning model declares that member as ([`modelled`]).
///
/// A property the declaration does not state is absent from the request rather than sent as a
/// value this module guessed; which of them a call REQUIRES is that service's own to enforce.
fn declared_members(declared: &Value) -> Map<String, Value> {
    let mut request = Map::new();
    for property in SCALING_PLAN_PROPERTIES {
        if let Some(stated) = declared.get(*property).filter(|value| !value.is_null()) {
            request.insert((*property).to_string(), modelled(property, stated));
        }
    }
    request
}

/// The members this type declares that the owning API models as NUMBERS.
///
/// Source: `ScalingInstruction`'s own member list and the structures it carries
/// (`smithy_query(query="shape",shape="ScalingInstruction")` and
/// `smithy_query(query="shape",shape="TargetTrackingConfiguration")`): the band's two
/// capacities, the predictive buffer, the scheduled-action buffer time, a target tracking
/// configuration's target value and its two cooldowns, and a customized metric's own
/// dimensions-free scalars.
const NUMERIC_MEMBERS: &[&str] = &[
    "EstimatedInstanceWarmup",
    "MaxCapacity",
    "MinCapacity",
    "PredictiveScalingMaxCapacityBuffer",
    "ScaleInCooldown",
    "ScaleOutCooldown",
    "ScheduledActionBufferTime",
    "TargetValue",
];

/// The members it declares that the owning API models as BOOLEANS: whether dynamic scaling is
/// disabled for the instruction, and whether scale in is disabled for one of its target
/// tracking configurations.
const BOOLEAN_MEMBERS: &[&str] = &["DisableDynamicScaling", "DisableScaleIn"];

/// One declared value as the TYPE the owning API models that member as, through the one walk
/// every provisioning arm in this position shares ([`modelled_declaration`]): the members this
/// type declares as NUMBERS are [`NUMERIC_MEMBERS`] and the ones it declares as BOOLEANS are
/// [`BOOLEAN_MEMBERS`], and every other member travels as the template wrote it.
fn modelled(member: &str, value: &Value) -> Value {
    modelled_declaration(member, value, &|member| {
        if NUMERIC_MEMBERS.contains(&member) {
            ModelledScalar::Number
        } else if BOOLEAN_MEMBERS.contains(&member) {
            ModelledScalar::Boolean
        } else {
            ModelledScalar::AsWritten
        }
    })
}

/// [`refuse_unmapped_properties`] over the document a DEPLOYMENT declares, which on an update
/// is not the one the record carries.
fn refuse_unmapped_properties_of(declared: &Value, resource_type: &str) -> Result<(), Refusal> {
    let Value::Object(properties) = declared else {
        return Ok(());
    };
    match unmapped_property(properties, SCALING_PLAN_PROPERTIES) {
        Some(property) => Err(Refusal {
            code: NOT_IMPLEMENTED.to_string(),
            message: format!(
                "this emulator does not apply the {property} property of {resource_type}"
            ),
        }),
        None => Ok(()),
    }
}

/// One operation of that service on the awsJson1_1 wire its model declares, named so a refusal
/// is reported the way that service's own SDK raises it.
async fn call_autoscaling_plans(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    request: &Value,
) -> Result<Value, Refusal> {
    call_json_rpc_named(
        ctx,
        AUTOSCALING_PLANS_SIGNING_NAME,
        region,
        AWS_JSON_1_1,
        &format!("{AUTOSCALING_PLANS_TARGET_PREFIX}.{operation}"),
        operation,
        request,
    )
    .await
}

/// The refusal for a 2xx answer that carried none of the members its own output models.
fn unanswered(operation: &str, member: &str) -> Refusal {
    Refusal {
        code: UNIDENTIFIED_FAILURE.to_string(),
        message: format!("{operation} answered no {member}"),
    }
}

/// The refusal for a change asked of a plan nothing addresses any more: neither the record nor
/// that service states the version every call on one takes, so there is no plan to change.
fn unaddressed(scaling_plan_name: &str) -> Refusal {
    Refusal {
        code: OBJECT_NOT_FOUND.to_string(),
        message: format!("AWS Auto Scaling holds no scaling plan named {scaling_plan_name}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: every member these arms send is a published property of the type, so a declaration
    /// is carried out in the owning service's own vocabulary and nothing is invented for it.
    #[test]
    fn every_sent_member_is_a_published_property() {
        let declared = ::serde_json::json!({
            APPLICATION_SOURCE_PROPERTY: {"CloudFormationStackARN": "arn:aws:cloudformation:us-east-1:000000000000:stack/s/1"},
            SCALING_INSTRUCTIONS_PROPERTY: [],
        });
        for member in declared_members(&declared).keys() {
            assert!(
                SCALING_PLAN_PROPERTIES.contains(&member.as_str()),
                "case {member:?}: expected the sent member to be a published property of \
                 {AUTOSCALING_PLANS_SCALING_PLAN}, got {SCALING_PLAN_PROPERTIES:?}"
            );
        }
    }

    /// RULE: a template states every property value as a scalar of the author's own choosing, so
    /// the capacities and the target value reach the owning API as the NUMBERS it models them
    /// as — at every depth the declaration nests them — while the identifiers stay text.
    #[test]
    fn declared_scalars_reach_the_api_as_the_types_it_models() {
        let declared = ::serde_json::json!({
            SCALING_INSTRUCTIONS_PROPERTY: [{
                "ServiceNamespace": "dynamodb",
                "ResourceId": "table/orders",
                "ScalableDimension": "dynamodb:table:ReadCapacityUnits",
                "MinCapacity": "3",
                "MaxCapacity": "6",
                "DisableDynamicScaling": "true",
                "TargetTrackingConfigurations": [{"TargetValue": "70.5", "DisableScaleIn": "false"}],
            }],
        });
        let sent = declared_members(&declared);
        let instruction = sent
            .get(SCALING_INSTRUCTIONS_PROPERTY)
            .and_then(|value| value.get(0))
            .unwrap_or_else(|| panic!("expected one instruction, got {sent:?}"));
        // (case, the path to the value, the value expected on the wire)
        let rows: &[(&str, &str, Value)] = &[
            ("a quoted minimum capacity", "MinCapacity", Value::from(3)),
            ("a quoted maximum capacity", "MaxCapacity", Value::from(6)),
            (
                "a quoted flag",
                "DisableDynamicScaling",
                Value::Bool(true),
            ),
            (
                "an identifier that is text",
                "ResourceId",
                Value::String("table/orders".to_string()),
            ),
        ];
        for (case, member, expected) in rows {
            let actual = instruction.get(member);
            assert_eq!(
                actual,
                Some(expected),
                "case {case:?}: expected {expected:?} for {member}, got {actual:?}"
            );
        }
        let nested = instruction
            .get("TargetTrackingConfigurations")
            .and_then(|value| value.get(0))
            .unwrap_or_else(|| panic!("expected one configuration, got {instruction:?}"));
        assert_eq!(
            nested.get("TargetValue"),
            Some(&Value::from(70.5)),
            "case \"a quoted target value nested two levels down\": expected 70.5, got {nested:?}"
        );
        assert_eq!(
            nested.get("DisableScaleIn"),
            Some(&Value::Bool(false)),
            "case \"a quoted flag nested two levels down\": expected false, got {nested:?}"
        );
    }

    /// RULE: a declared property no call of the owning service carries is refused rather than
    /// dropped, so a plan is never reported as deployed with less than its declaration asked
    /// for.
    #[test]
    fn a_property_no_call_carries_is_refused() {
        let declared = ::serde_json::json!({
            APPLICATION_SOURCE_PROPERTY: {"TagFilters": []},
            "ScalingPlanName": "named-by-the-template",
        });
        let refusal = refuse_unmapped_properties_of(&declared, AUTOSCALING_PLANS_SCALING_PLAN)
            .expect_err("a property outside the type's own is refused");
        assert!(
            refusal.message.contains("ScalingPlanName"),
            "case \"a declaration naming the plan itself\": expected the refusal to name the \
             property, got {refusal:?}"
        );
        refuse_unmapped_properties_of(
            &::serde_json::json!({APPLICATION_SOURCE_PROPERTY: {"TagFilters": []}}),
            AUTOSCALING_PLANS_SCALING_PLAN,
        )
        .expect("a declaration of the type's own properties alone is applied");
    }

    /// RULE: the identity a resource of this type carries is the plan's ARN, and the NAME every
    /// call of that service on the plan takes is the segment of it after the resource path — so
    /// the identity the naming rules publish and the plan these arms address are the one plan.
    #[test]
    fn the_name_these_arms_address_is_the_one_the_identity_carries() {
        // (case, the Region the plan belongs to, the name the naming rules generated)
        let rows: &[(&str, &str, &str)] = &[
            ("a generated name", "us-east-1", "my-stack-BoundPlan-ABCDEF123456"),
            ("another Region", "eu-west-3", "other-stack-Plan-0123456789AB"),
            ("a name with dots", "ap-south-1", "stack.with.dots-Plan-9Z8Y7X6W5V4U"),
            ("a one-character name", "us-west-2", "p"),
        ];
        for (case, region, name) in rows {
            let arn = scaling_plan_arn(region, name, FIRST_SCALING_PLAN_VERSION);
            assert!(
                arn.starts_with(&format!("arn:aws:{AUTOSCALING_PLANS_SIGNING_NAME}:{region}:")),
                "case {case:?}: expected the service's own ARN namespace and the Region, got \
                 {arn:?}"
            );
            assert!(
                arn.ends_with(&format!(
                    ":{SCALING_PLAN_ARN_KIND}:{SCALING_PLAN_ARN_NAME_SEGMENT}{name}:\
                     {SCALING_PLAN_ARN_VERSION_SEGMENT}{FIRST_SCALING_PLAN_VERSION}"
                )),
                "case {case:?}: expected the plan's name and version under their own segments, \
                 got {arn:?}"
            );
            let read = scaling_plan_name(&arn);
            assert_eq!(
                read, *name,
                "case {case:?}: expected the identity to carry the plan's name, got {read:?}"
            );
        }
    }

    /// RULE: a resource's attribute map is string-valued while `ScalingPlanVersion` is a `long`
    /// on the wire, so the version is reported as the text that number spells however the
    /// answer carried it.
    #[test]
    fn the_version_is_reported_as_the_text_it_spells() {
        // (case, the value the answer carried, the text the attribute carries)
        let rows: &[(&str, Value, &str)] = &[
            ("a number", Value::from(1), "1"),
            ("a later version", Value::from(12), "12"),
            ("text", Value::String("3".to_string()), "3"),
        ];
        for (case, carried, expected) in rows {
            let actual = version_text(carried);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
