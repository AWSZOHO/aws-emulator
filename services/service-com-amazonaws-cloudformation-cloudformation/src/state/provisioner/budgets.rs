// SPDX-License-Identifier: CC0-1.0

//! The AWS BUDGETS arms: the budget an `AWS::Budgets::Budget` declares and the budget ACTION
//! an `AWS::Budgets::BudgetsAction` declares, each created in AWS Budgets itself through that
//! service's own `CreateBudget` / `CreateBudgetAction`, changed by its `UpdateBudget` /
//! `UpdateBudgetAction`, read back by its `DescribeBudget` / `DescribeBudgetAction` and
//! removed by its `DeleteBudget` / `DeleteBudgetAction`.
//!
//! One file of [`super`]'s per-type arms, dispatched to by its `Provisioner`.
//!
//! The two identities differ, and each is the one the owning API addresses the resource by:
//!
//! * a BUDGET is keyed by its own name inside the account — `DescribeBudget`, `UpdateBudget`
//!   and `DeleteBudget` each take `(AccountId, BudgetName)` and nothing else — so the
//!   resource's physical id is that name, which the declaration states INSIDE its `Budget`
//!   property (the naming rules read it there) and which this layer sets on the create, so
//!   the name CloudFormation decided is the name the budget is created under;
//! * an ACTION is keyed by the `ActionId` AWS Budgets MINTS beside the budget that holds it:
//!   `DescribeBudgetAction`, `UpdateBudgetAction` and `DeleteBudgetAction` each bind
//!   `(AccountId, BudgetName, ActionId)`, so the resource's physical id is the pair the
//!   create answered, joined with the separator CloudFormation joins a composite identity
//!   with, and the minted id is published as the type's one `ActionId` return value.
//!
//! A template states every scalar as TEXT — an intrinsic resolves to a string — while the
//! owning model TYPES each member, so each value is put on the wire in the form that member
//! is carried in ([`wire_budget`], [`wire_action_threshold`]): a `Spend$Amount` is a
//! `NumericValue` string, a `TimePeriod` bound is a timestamp (the seconds since the epoch an
//! awsJson member carries), a `CostTypes` member is a boolean and an action's threshold is a
//! double. A few members are also SPELLED differently on the two sides — an action's
//! threshold, its subscribers and an SSM action's subtype — and each is renamed here, in both
//! directions, so the read that reports one back reports it under the name the TYPE declares.
//!
//! The TAGS a budget and an action carry are that service's `ResourceTags`, applied through
//! its own `TagResource`/`UntagResource` ([`retag_budgets_resource`]) as well as travelling
//! with the create, so a stack that changes the set it propagates reaches a resource it
//! already created.

use super::*;

/// `AWS::Budgets::Budget`: "Ref returns the budget name", which is the name AWS Budgets keys
/// the budget by inside the account.
pub(in crate::state) const BUDGETS_BUDGET: &str = "AWS::Budgets::Budget";

/// `AWS::Budgets::BudgetsAction`: "Ref returns `<ActionId>|<BudgetName>`", the pair every
/// call of that service on one action binds.
pub(in crate::state) const BUDGETS_ACTION: &str = "AWS::Budgets::BudgetsAction";

/// AWS Budgets' signing name and `X-Amz-Target` prefix, from its own model (`sigv4Name:
/// budgets`, service shape `AWSBudgetServiceGateway`), whose protocol list is `awsJson1_1` —
/// the wire every call below is written on.
const BUDGETS_SIGNING_NAME: &str = "budgets";
/// See [`BUDGETS_SIGNING_NAME`].
const BUDGETS_TARGET_PREFIX: &str = "AWSBudgetServiceGateway";

/// The ARN namespace AWS Budgets names its resources under (`awsService.arnNamespace:
/// budgets`), and the empty Region such an ARN carries: a budget is an account-scoped
/// resource, so the Region field of its ARN is empty
/// (`arn:aws:budgets::<account>:budget/<BudgetName>`).
const BUDGETS_ARN_NAMESPACE: &str = "budgets";
const BUDGETS_ACCOUNT_SCOPED_REGION: &str = "";

/// The resource path a budget's ARN carries, and the segment one action nests under it
/// (`budget/<BudgetName>/action/<ActionId>`) — the forms that service's own tagging
/// operations resolve.
const BUDGET_ARN_PATH: &str = "budget";
const ACTION_ARN_PATH: &str = "action";

/// The operations this module calls, as AWS Budgets' own model names them.
const CREATE_BUDGET: &str = "CreateBudget";
const UPDATE_BUDGET: &str = "UpdateBudget";
const DELETE_BUDGET: &str = "DeleteBudget";
const DESCRIBE_BUDGET: &str = "DescribeBudget";
const CREATE_BUDGET_ACTION: &str = "CreateBudgetAction";
const UPDATE_BUDGET_ACTION: &str = "UpdateBudgetAction";
const DELETE_BUDGET_ACTION: &str = "DeleteBudgetAction";
const DESCRIBE_BUDGET_ACTION: &str = "DescribeBudgetAction";
const LIST_TAGS_FOR_RESOURCE: &str = "ListTagsForResource";
const TAG_RESOURCE: &str = "TagResource";
const UNTAG_RESOURCE: &str = "UntagResource";

/// The error code AWS Budgets answers for a budget or an action it does not hold — the
/// modelled 404 of every read, update and delete above — judged on the CODE and never on a
/// message that carries the request's own values.
const BUDGETS_NOT_FOUND: &str = "NotFoundException";

/// The members every call of that service carries the account and the budget under, and the
/// member its update takes the whole budget as.
const ACCOUNT_ID_MEMBER: &str = "AccountId";
const BUDGET_NAME_MEMBER: &str = "BudgetName";
const NEW_BUDGET_MEMBER: &str = "NewBudget";
const RESOURCE_ARN_MEMBER: &str = "ResourceARN";
const RESOURCE_TAG_KEYS_MEMBER: &str = "ResourceTagKeys";

/// The properties an `AWS::Budgets::Budget` publishes: the budget itself, the notifications
/// created with it, and the tag set it carries.
pub(in crate::state) const BUDGET_PROPERTY: &str = "Budget";
pub(in crate::state) const NOTIFICATIONS_PROPERTY: &str = "NotificationsWithSubscribers";
const RESOURCE_TAGS_PROPERTY: &str = "ResourceTags";

/// Every property of that type, so a declaration asking for something these arms do not
/// carry onto the create is refused rather than reported as applied by nothing.
const BUDGET_PROPERTIES: &[&str] = &[
    BUDGET_PROPERTY,
    NOTIFICATIONS_PROPERTY,
    RESOURCE_TAGS_PROPERTY,
];

/// The members of `Budget` whose wire form differs from the text a template states them as,
/// and the members inside them this layer converts.
const BUDGET_LIMIT_MEMBER: &str = "BudgetLimit";
const PLANNED_BUDGET_LIMITS_MEMBER: &str = "PlannedBudgetLimits";
const TIME_PERIOD_MEMBER: &str = "TimePeriod";
const COST_TYPES_MEMBER: &str = "CostTypes";
const AUTO_ADJUST_DATA_MEMBER: &str = "AutoAdjustData";
const HISTORICAL_OPTIONS_MEMBER: &str = "HistoricalOptions";
const BUDGET_ADJUSTMENT_PERIOD_MEMBER: &str = "BudgetAdjustmentPeriod";
const AMOUNT_MEMBER: &str = "Amount";
const TIME_PERIOD_START_MEMBER: &str = "Start";
const TIME_PERIOD_END_MEMBER: &str = "End";
const NOTIFICATION_MEMBER: &str = "Notification";
const THRESHOLD_MEMBER: &str = "Threshold";

/// The properties an `AWS::Budgets::BudgetsAction` publishes.
pub(in crate::state) const ACTION_BUDGET_NAME_PROPERTY: &str = "BudgetName";
pub(in crate::state) const ACTION_TYPE_PROPERTY: &str = "ActionType";
const ACTION_THRESHOLD_PROPERTY: &str = "ActionThreshold";
const APPROVAL_MODEL_PROPERTY: &str = "ApprovalModel";
const DEFINITION_PROPERTY: &str = "Definition";
const EXECUTION_ROLE_ARN_PROPERTY: &str = "ExecutionRoleArn";
const NOTIFICATION_TYPE_PROPERTY: &str = "NotificationType";
const SUBSCRIBERS_PROPERTY: &str = "Subscribers";

/// Every property of that type, read the way [`BUDGET_PROPERTIES`] is.
const ACTION_PROPERTIES: &[&str] = &[
    ACTION_BUDGET_NAME_PROPERTY,
    ACTION_THRESHOLD_PROPERTY,
    ACTION_TYPE_PROPERTY,
    APPROVAL_MODEL_PROPERTY,
    DEFINITION_PROPERTY,
    EXECUTION_ROLE_ARN_PROPERTY,
    NOTIFICATION_TYPE_PROPERTY,
    RESOURCE_TAGS_PROPERTY,
    SUBSCRIBERS_PROPERTY,
];

/// The properties `UpdateBudgetAction` takes beside the three that address the action: every
/// property of the type but the budget it hangs off, its `ActionType` and its tags — which is
/// why those three replace the resource instead.
const ACTION_UPDATED_PROPERTIES: &[&str] = &[
    ACTION_THRESHOLD_PROPERTY,
    APPROVAL_MODEL_PROPERTY,
    DEFINITION_PROPERTY,
    EXECUTION_ROLE_ARN_PROPERTY,
    NOTIFICATION_TYPE_PROPERTY,
    SUBSCRIBERS_PROPERTY,
];

/// The members an action's THRESHOLD is spelled with on each side: the type publishes `Type`
/// and `Value`, while `ActionThreshold` takes `ActionThresholdType` and the double
/// `ActionThresholdValue`.
const THRESHOLD_TYPE_PROPERTY: &str = "Type";
const THRESHOLD_VALUE_PROPERTY: &str = "Value";
const ACTION_THRESHOLD_TYPE_MEMBER: &str = "ActionThresholdType";
const ACTION_THRESHOLD_VALUE_MEMBER: &str = "ActionThresholdValue";

/// The member an action's SUBSCRIBER states its subscription type in on each side: the type
/// publishes `Type`, while `Subscriber` takes `SubscriptionType`. (A BUDGET's own notification
/// subscribers publish `SubscriptionType` on both sides, so nothing is renamed for them.)
const SUBSCRIBER_TYPE_PROPERTY: &str = "Type";
const SUBSCRIPTION_TYPE_MEMBER: &str = "SubscriptionType";
const SUBSCRIBER_ADDRESS_MEMBER: &str = "Address";

/// The member an SSM action's DEFINITION states its subtype in on each side: the type
/// publishes `Subtype`, while `SsmActionDefinition` takes `ActionSubType`. The IAM and SCP
/// definitions beside it are spelled identically on both sides.
const SSM_ACTION_DEFINITION_MEMBER: &str = "SsmActionDefinition";
const SSM_SUBTYPE_PROPERTY: &str = "Subtype";
const SSM_ACTION_SUB_TYPE_MEMBER: &str = "ActionSubType";

/// The member `CreateBudgetAction` answers the id it minted in, which is also the type's one
/// `Fn::GetAtt` attribute, and the member a read reports the action itself under.
pub(in crate::state) const ACTION_ID_MEMBER: &str = "ActionId";
const REPORTED_ACTION_MEMBER: &str = "Action";
const SUBSCRIBERS_MEMBER: &str = "Subscribers";

/// Call one AWS Budgets operation on the awsJson1_1 wire its model declares.
async fn call_budgets(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    request: &Value,
) -> Result<Value, Refusal> {
    call_json_rpc(
        ctx,
        BUDGETS_SIGNING_NAME,
        region,
        AWS_JSON_1_1,
        &format!("{BUDGETS_TARGET_PREFIX}.{operation}"),
        request,
    )
    .await
}

/// The account every call below is made for, which is the one account this emulator serves.
fn budgets_account_id() -> String {
    ::emulator_server::emulator_account_id().to_string()
}

// ---------------------------------------------------------------------------
// AWS::Budgets::Budget
// ---------------------------------------------------------------------------

/// Create the budget an `AWS::Budgets::Budget` declares, in AWS Budgets itself, so a client
/// that deployed the stack reads the budget back through that service's own `DescribeBudget`
/// and finds it among `DescribeBudgets` — rather than its `NotFoundException` for a budget
/// nothing created.
///
/// The budget is recorded in the service that OWNS it, so everything the declaration states
/// is judged by AWS Budgets exactly as it is for a client's own call: a name the account
/// already holds a budget under is that service's 409, a period whose start does not come
/// before its end its 400, and an account at its budget quota its 402 — each failing the
/// RESOURCE and rolling the stack back rather than reporting a budget nothing holds.
///
/// The NAME is the one CloudFormation decided — the declaration's own `Budget.BudgetName`,
/// or the generated name for a declaration that states none — so it is set on the budget this
/// create sends and is the physical id the resource keeps.
pub(super) async fn create_budgets_budget(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, BUDGET_PROPERTIES)?;
    let mut request = Map::new();
    request.insert(
        ACCOUNT_ID_MEMBER.to_string(),
        Value::String(budgets_account_id()),
    );
    request.insert(
        BUDGET_PROPERTY.to_string(),
        wire_budget(
            resource.properties.get(BUDGET_PROPERTY),
            &resource.physical_resource_id,
        ),
    );
    if let Some(declared) = resource.properties.get(NOTIFICATIONS_PROPERTY) {
        request.insert(
            NOTIFICATIONS_PROPERTY.to_string(),
            wire_notifications(declared),
        );
    }
    let tags = desired_tags(&resource.properties, propagated);
    if !tags.is_empty() {
        request.insert(
            RESOURCE_TAGS_PROPERTY.to_string(),
            tags_as_list(&tags, UPPER_CASED_TAG),
        );
    }
    call_budgets(ctx, region, CREATE_BUDGET, &Value::Object(request)).await?;
    // Nothing of the identity is that service's to mint — a budget is keyed by the name the
    // stack decided — and the type publishes no `Fn::GetAtt` attribute, so the resource keeps
    // what the naming rules computed.
    Ok(Created::default())
}

/// Apply a CHANGED declaration to the budget the stack already created, through that
/// service's own `UpdateBudget`, which takes the whole budget under the name it is keyed by.
///
/// The notifications a declaration states are NOT among that call's members — they are
/// created with the budget and changed by that service's own notification calls — which is
/// why a changed notification set replaces the resource instead; the tag set travels through
/// [`retag_budgets_resource`]. So what this carries is the budget itself, under the name the
/// resource is keyed by, and a declaration that renames it asks for a different budget.
pub(super) async fn update_budgets_budget(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    let mut request = Map::new();
    request.insert(
        ACCOUNT_ID_MEMBER.to_string(),
        Value::String(budgets_account_id()),
    );
    request.insert(
        NEW_BUDGET_MEMBER.to_string(),
        wire_budget(
            declared.get(BUDGET_PROPERTY),
            &resource.physical_resource_id,
        ),
    );
    call_budgets(ctx, region, UPDATE_BUDGET, &Value::Object(request)).await?;
    // The update answers no document, and the resource's identity is its name, so what the
    // stack publishes for it is unchanged.
    Ok(Created::default())
}

/// Delete the budget a stack created, by the name it was created under — this resource's
/// physical id. A budget AWS Budgets no longer holds ([`BUDGETS_NOT_FOUND`]) is already in
/// the state the delete asks for.
pub(super) async fn delete_budgets_budget(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let request = serde_json::json!({
        ACCOUNT_ID_MEMBER: budgets_account_id(),
        BUDGET_NAME_MEMBER: physical_resource_id,
    });
    match call_budgets(ctx, region, DELETE_BUDGET, &request).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == BUDGETS_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The budget's configuration as AWS Budgets reports it, for drift detection: that service's
/// own `DescribeBudget` under the name the budget is keyed by, reported as the one property
/// the declaration states it in. A budget it no longer holds was deleted, which is what
/// `None` reports.
///
/// The notifications and the tag set a declaration states are not part of that read, and a
/// property the actual configuration does not carry is not evidence of anything
/// ([`super::drift`]).
pub(super) async fn describe_budgets_budget(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let request = serde_json::json!({
        ACCOUNT_ID_MEMBER: budgets_account_id(),
        BUDGET_NAME_MEMBER: physical_resource_id,
    });
    let answered = match call_budgets(ctx, region, DESCRIBE_BUDGET, &request).await {
        Ok(answered) => answered,
        Err(refusal) if refusal.code == BUDGETS_NOT_FOUND => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    let Some(budget) = answered.get(BUDGET_PROPERTY) else {
        return Ok(None);
    };
    Ok(Some(serde_json::json!({ BUDGET_PROPERTY: budget.clone() })))
}

// ---------------------------------------------------------------------------
// AWS::Budgets::BudgetsAction
// ---------------------------------------------------------------------------

/// Create the budget action an `AWS::Budgets::BudgetsAction` declares, in AWS Budgets itself,
/// so a client that deployed the stack reads the action back through that service's own
/// `DescribeBudgetAction` and finds it among `DescribeBudgetActionsForBudget`.
///
/// The identity is that service's: `CreateBudgetAction` takes no identifier for the action
/// and answers the `ActionId` it minted, so that id replaces the stand-in the naming rules
/// computed and the resource's physical id is the id joined with the budget the action hangs
/// off — the pair every later call on the action binds — with the id itself published as the
/// type's one `ActionId` return value.
pub(super) async fn create_budgets_action(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, ACTION_PROPERTIES)?;
    let mut request = action_request(&resource.properties, ACTION_PROPERTIES);
    request.insert(
        ACCOUNT_ID_MEMBER.to_string(),
        Value::String(budgets_account_id()),
    );
    let tags = desired_tags(&resource.properties, propagated);
    if !tags.is_empty() {
        request.insert(
            RESOURCE_TAGS_PROPERTY.to_string(),
            tags_as_list(&tags, UPPER_CASED_TAG),
        );
    }
    let answered =
        call_budgets(ctx, region, CREATE_BUDGET_ACTION, &Value::Object(request)).await?;
    let action_id = reported_text(&answered, ACTION_ID_MEMBER).unwrap_or_default();
    let budget_name = reported_text(&answered, BUDGET_NAME_MEMBER).unwrap_or_default();
    if action_id.is_empty() || budget_name.is_empty() {
        // The create answered 2xx without the two members its output REQUIRES. Nothing
        // addresses an action by an identity nothing confirmed, so this is a failed create
        // rather than a resource publishing a handle only computed here.
        return Err(Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!(
                "{CREATE_BUDGET_ACTION} answered no {ACTION_ID_MEMBER} and \
                 {BUDGET_NAME_MEMBER} for the created action"
            ),
        });
    }
    let mut attributes = BTreeMap::new();
    attributes.insert(ACTION_ID_MEMBER.to_string(), action_id.clone());
    Ok(Created {
        physical_resource_id: Some(action_identity(&action_id, &budget_name)),
        attributes,
    })
}

/// Apply a CHANGED declaration to the action the stack already created, through that
/// service's own `UpdateBudgetAction`: it carries the action's threshold, approval model,
/// definition, execution role, notification type and subscribers beside the three values
/// that address it ([`ACTION_UPDATED_PROPERTIES`]).
///
/// The budget the action hangs off and its `ActionType` are not among them — that call takes
/// no member for either — so a declaration restating one asks for a DIFFERENT action and
/// replaces the resource.
pub(super) async fn update_budgets_action(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    let (action_id, budget_name) = addressed_action(&resource.physical_resource_id)?;
    let mut request = action_request(declared, ACTION_UPDATED_PROPERTIES);
    request.insert(
        ACCOUNT_ID_MEMBER.to_string(),
        Value::String(budgets_account_id()),
    );
    request.insert(BUDGET_NAME_MEMBER.to_string(), Value::String(budget_name));
    request.insert(
        ACTION_ID_MEMBER.to_string(),
        Value::String(action_id.clone()),
    );
    call_budgets(ctx, region, UPDATE_BUDGET_ACTION, &Value::Object(request)).await?;
    // The action keeps the identity that service minted for it, which is what the resource
    // already publishes.
    let mut attributes = BTreeMap::new();
    attributes.insert(ACTION_ID_MEMBER.to_string(), action_id);
    Ok(Created::attributes(attributes))
}

/// Delete the budget action a stack created, by the pair it is addressed by — the id AWS
/// Budgets minted and the budget that holds it, which are this resource's physical id. An
/// action that service no longer holds ([`BUDGETS_NOT_FOUND`]) is already in the state the
/// delete asks for, and so is one whose BUDGET is gone.
pub(super) async fn delete_budgets_action(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let (action_id, budget_name) = addressed_action(physical_resource_id)?;
    let request = serde_json::json!({
        ACCOUNT_ID_MEMBER: budgets_account_id(),
        BUDGET_NAME_MEMBER: budget_name,
        ACTION_ID_MEMBER: action_id,
    });
    match call_budgets(ctx, region, DELETE_BUDGET_ACTION, &request).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == BUDGETS_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The action's configuration as AWS Budgets reports it, for drift detection: that service's
/// own `DescribeBudgetAction` on the pair the action is addressed by, with the reported
/// members read back under the names the TYPE declares them in — which for the threshold, the
/// subscribers and an SSM definition's subtype means the spellings the type publishes rather
/// than the ones that service answers. An action it no longer holds was deleted, which is
/// what `None` reports.
pub(super) async fn describe_budgets_action(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let (action_id, budget_name) = addressed_action(physical_resource_id)?;
    let request = serde_json::json!({
        ACCOUNT_ID_MEMBER: budgets_account_id(),
        BUDGET_NAME_MEMBER: budget_name,
        ACTION_ID_MEMBER: action_id,
    });
    let answered = match call_budgets(ctx, region, DESCRIBE_BUDGET_ACTION, &request).await {
        Ok(answered) => answered,
        Err(refusal) if refusal.code == BUDGETS_NOT_FOUND => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    let Some(action) = answered.get(REPORTED_ACTION_MEMBER) else {
        return Ok(None);
    };
    Ok(Some(reported_action_properties(action)))
}

/// One reported action as the property document the type declares: the members spelled
/// identically on both sides read straight across, and the three that are not converted back.
fn reported_action_properties(action: &Value) -> Value {
    let mut actual = reported_as_properties(
        action,
        &[
            (ACTION_BUDGET_NAME_PROPERTY, BUDGET_NAME_MEMBER),
            (ACTION_TYPE_PROPERTY, ACTION_TYPE_PROPERTY),
            (APPROVAL_MODEL_PROPERTY, APPROVAL_MODEL_PROPERTY),
            (EXECUTION_ROLE_ARN_PROPERTY, EXECUTION_ROLE_ARN_PROPERTY),
            (NOTIFICATION_TYPE_PROPERTY, NOTIFICATION_TYPE_PROPERTY),
        ],
    );
    let Some(members) = actual.as_object_mut() else {
        return actual;
    };
    if let Some(threshold) = action.get(ACTION_THRESHOLD_PROPERTY) {
        members.insert(
            ACTION_THRESHOLD_PROPERTY.to_string(),
            declared_action_threshold(threshold),
        );
    }
    if let Some(definition) = action.get(DEFINITION_PROPERTY) {
        members.insert(
            DEFINITION_PROPERTY.to_string(),
            declared_definition(definition),
        );
    }
    if let Some(subscribers) = action.get(SUBSCRIBERS_MEMBER) {
        members.insert(
            SUBSCRIBERS_PROPERTY.to_string(),
            declared_subscribers(subscribers),
        );
    }
    actual
}

// ---------------------------------------------------------------------------
// The tags either resource carries
// ---------------------------------------------------------------------------

/// Bring the `ResourceTags` of a budget or an action the stack ALREADY has back into step
/// with the set CloudFormation gives it, through AWS Budgets' own
/// `TagResource`/`UntagResource`: the create's `ResourceTags` applies to the resource that
/// call makes and to none that already exists.
///
/// Both halves are the one tag arithmetic every re-tagging arm asks ([`tag_delta`]), so a
/// resource whose tags already agree with the set has nothing called about it — which is what
/// makes this safe to ask on every deployment. A resource that service no longer holds has no
/// tags to reconcile.
pub(super) async fn retag_budgets_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    let arn = budgets_resource_arn(&resource.resource_type, &resource.physical_resource_id)?;
    let desired = desired_tags(declared, propagated);
    let held = match call_budgets(
        ctx,
        region,
        LIST_TAGS_FOR_RESOURCE,
        &serde_json::json!({ RESOURCE_ARN_MEMBER: &arn }),
    )
    .await
    {
        Ok(answered) => held_tags(&answered),
        Err(refusal) if refusal.code == BUDGETS_NOT_FOUND => return Ok(()),
        Err(refusal) => return Err(refusal),
    };
    let (added, removed) = tag_delta(&held, &desired);
    if !added.is_empty() {
        call_budgets(
            ctx,
            region,
            TAG_RESOURCE,
            &serde_json::json!({
                RESOURCE_ARN_MEMBER: &arn,
                RESOURCE_TAGS_PROPERTY: tags_as_list(&added, UPPER_CASED_TAG),
            }),
        )
        .await?;
    }
    if !removed.is_empty() {
        call_budgets(
            ctx,
            region,
            UNTAG_RESOURCE,
            &serde_json::json!({
                RESOURCE_ARN_MEMBER: &arn,
                RESOURCE_TAG_KEYS_MEMBER: tag_keys_as_list(&removed),
            }),
        )
        .await?;
    }
    Ok(())
}

/// The tag set one declaration of either type is to end up carrying: the `ResourceTags` it
/// states, then the ones CloudFormation propagates under every key it does not use.
///
/// Both types spell their tag property `ResourceTags` rather than the `Tags` most types
/// publish, so the declared half is read under that name and handed to the ONE reader of a
/// declared tag set ([`tags_of`]) — which is what keeps the precedence between a
/// declaration's own tags and the stack's identical for every type.
fn desired_tags(properties: &Value, propagated: &[(String, String)]) -> Vec<(String, String)> {
    let declared = properties
        .get(RESOURCE_TAGS_PROPERTY)
        .cloned()
        .unwrap_or(Value::Null);
    tags_of(&serde_json::json!({ "Tags": declared }), propagated)
}

/// The tags AWS Budgets reports a resource carrying, read through that same one reader: its
/// `ListTagsForResource` answers the `[{Key, Value}]` list a declaration's own tag property
/// is written as.
fn held_tags(answered: &Value) -> Vec<(String, String)> {
    let reported = answered
        .get(RESOURCE_TAGS_PROPERTY)
        .cloned()
        .unwrap_or(Value::Null);
    declared_tags(&serde_json::json!({ "Tags": reported }))
}

/// The ARN AWS Budgets addresses the tags of ONE resource by: a budget's own
/// `budget/<BudgetName>`, or an action's `budget/<BudgetName>/action/<ActionId>` — both
/// account-scoped, so neither carries a Region.
fn budgets_resource_arn(
    resource_type: &str,
    physical_resource_id: &str,
) -> Result<String, Refusal> {
    let path = if resource_type == BUDGETS_ACTION {
        let (action_id, budget_name) = addressed_action(physical_resource_id)?;
        format!("{BUDGET_ARN_PATH}/{budget_name}/{ACTION_ARN_PATH}/{action_id}")
    } else {
        format!("{BUDGET_ARN_PATH}/{physical_resource_id}")
    };
    Ok(::emulator_server::emulator_arn(
        BUDGETS_ARN_NAMESPACE,
        BUDGETS_ACCOUNT_SCOPED_REGION,
        &path,
    ))
}

// ---------------------------------------------------------------------------
// The identity of one action, and the wire forms of one declaration
// ---------------------------------------------------------------------------

/// The physical resource id of one budget action: the id AWS Budgets minted and the budget
/// that holds it, joined with the separator CloudFormation joins the parts of a composite
/// identity with — which is what this type's `Ref` returns.
fn action_identity(action_id: &str, budget_name: &str) -> String {
    format!(
        "{action_id}{}{budget_name}",
        template::COMPOSITE_IDENTITY_SEPARATOR
    )
}

/// The pair one action is addressed by, read back off that identity: the minted id, then the
/// budget that holds it.
///
/// The id is a 36-character uuid and carries no separator, so the FIRST separator is the one
/// that joins the two — a budget name may carry one of its own, `BudgetName`'s own pattern
/// excluding only `:` and `\`.
///
/// An identity carrying no separator at all names no action this service could address, which
/// is reported rather than guessed at: nothing addresses a budget action by half its handle.
fn addressed_action(physical_resource_id: &str) -> Result<(String, String), Refusal> {
    physical_resource_id
        .split_once(template::COMPOSITE_IDENTITY_SEPARATOR)
        .map(|(action_id, budget_name)| (action_id.to_string(), budget_name.to_string()))
        .ok_or_else(|| Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!(
                "a {BUDGETS_ACTION} is addressed by its {ACTION_ID_MEMBER} and its \
                 {BUDGET_NAME_MEMBER}, which this resource's physical id does not carry"
            ),
        })
}

/// One declared budget as the `Budget` its create and its update take, under `budget_name` —
/// the name CloudFormation decided, which is the resource's physical id.
///
/// Every member a template states as TEXT that the owning model types differently is
/// converted: the amount of a `BudgetLimit` and of each `PlannedBudgetLimits` entry is a
/// `NumericValue` string, a `TimePeriod` bound is a timestamp, every `CostTypes` member is a
/// boolean and an auto-adjusting budget's `BudgetAdjustmentPeriod` is an integer. Everything
/// else travels exactly as the declaration resolved it.
fn wire_budget(declared: Option<&Value>, budget_name: &str) -> Value {
    let mut budget = declared
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_else(Map::new);
    budget.insert(
        BUDGET_NAME_MEMBER.to_string(),
        Value::String(budget_name.to_string()),
    );
    if let Some(limit) = budget.get(BUDGET_LIMIT_MEMBER).map(wire_spend) {
        budget.insert(BUDGET_LIMIT_MEMBER.to_string(), limit);
    }
    if let Some(planned) = budget.get(PLANNED_BUDGET_LIMITS_MEMBER).map(wire_planned) {
        budget.insert(PLANNED_BUDGET_LIMITS_MEMBER.to_string(), planned);
    }
    if let Some(period) = budget.get(TIME_PERIOD_MEMBER).map(wire_time_period) {
        budget.insert(TIME_PERIOD_MEMBER.to_string(), period);
    }
    if let Some(cost_types) = budget.get(COST_TYPES_MEMBER).map(wire_booleans) {
        budget.insert(COST_TYPES_MEMBER.to_string(), cost_types);
    }
    if let Some(auto_adjust) = budget.get(AUTO_ADJUST_DATA_MEMBER).map(wire_auto_adjust) {
        budget.insert(AUTO_ADJUST_DATA_MEMBER.to_string(), auto_adjust);
    }
    Value::Object(budget)
}

/// One declared `NotificationsWithSubscribers` list as that create's own member: each entry's
/// `Notification.Threshold` is a double, and its subscribers travel as the declaration states
/// them — a budget's notification subscriber spells its subscription type the way
/// `Subscriber` does.
fn wire_notifications(declared: &Value) -> Value {
    let Some(entries) = declared.as_array() else {
        return declared.clone();
    };
    Value::Array(
        entries
            .iter()
            .map(|entry| {
                let Some(members) = entry.as_object() else {
                    return entry.clone();
                };
                let mut entry = members.clone();
                if let Some(notification) = members.get(NOTIFICATION_MEMBER) {
                    entry.insert(
                        NOTIFICATION_MEMBER.to_string(),
                        wire_member(notification, THRESHOLD_MEMBER, wire_number),
                    );
                }
                Value::Object(entry)
            })
            .collect(),
    )
}

/// The request one declaration of an `AWS::Budgets::BudgetsAction` describes, over
/// `properties` — the ones that ARE members of the call, spelled identically — with the three
/// whose spelling or wire form differs converted: the threshold, the definition's SSM subtype
/// and each subscriber's subscription type.
fn action_request(declared: &Value, properties: &[&str]) -> Map<String, Value> {
    let mut request = declared_request(declared, properties);
    if let Some(threshold) = request.get(ACTION_THRESHOLD_PROPERTY) {
        let threshold = wire_action_threshold(threshold);
        request.insert(ACTION_THRESHOLD_PROPERTY.to_string(), threshold);
    }
    if let Some(definition) = request.get(DEFINITION_PROPERTY) {
        let definition = wire_definition(definition);
        request.insert(DEFINITION_PROPERTY.to_string(), definition);
    }
    if let Some(subscribers) = request.get(SUBSCRIBERS_PROPERTY) {
        let subscribers = wire_subscribers(subscribers);
        request.insert(SUBSCRIBERS_PROPERTY.to_string(), subscribers);
    }
    // The tag set is not one of the members a declaration describes: it is the DECLARED set
    // beside the ones CloudFormation propagates ([`desired_tags`]).
    request.remove(RESOURCE_TAGS_PROPERTY);
    request
}

/// One declared `ActionThreshold` as that shape takes it: the `Type` and `Value` the type
/// publishes are its `ActionThresholdType` and the double `ActionThresholdValue`.
///
/// Either spelling is read, so a declaration already written with the member names
/// `ActionThreshold` itself uses reaches that call unchanged.
fn wire_action_threshold(declared: &Value) -> Value {
    let Some(members) = declared.as_object() else {
        return declared.clone();
    };
    let mut threshold = Map::new();
    if let Some(kind) = members
        .get(THRESHOLD_TYPE_PROPERTY)
        .or_else(|| members.get(ACTION_THRESHOLD_TYPE_MEMBER))
    {
        threshold.insert(ACTION_THRESHOLD_TYPE_MEMBER.to_string(), kind.clone());
    }
    if let Some(value) = members
        .get(THRESHOLD_VALUE_PROPERTY)
        .or_else(|| members.get(ACTION_THRESHOLD_VALUE_MEMBER))
    {
        threshold.insert(
            ACTION_THRESHOLD_VALUE_MEMBER.to_string(),
            wire_number(value),
        );
    }
    Value::Object(threshold)
}

/// The reverse, for the read that reports an action's threshold back under the two names the
/// TYPE declares it with.
fn declared_action_threshold(reported: &Value) -> Value {
    let Some(members) = reported.as_object() else {
        return reported.clone();
    };
    let mut threshold = Map::new();
    if let Some(kind) = members.get(ACTION_THRESHOLD_TYPE_MEMBER) {
        threshold.insert(THRESHOLD_TYPE_PROPERTY.to_string(), kind.clone());
    }
    if let Some(value) = members.get(ACTION_THRESHOLD_VALUE_MEMBER) {
        threshold.insert(THRESHOLD_VALUE_PROPERTY.to_string(), value.clone());
    }
    Value::Object(threshold)
}

/// One declared `Definition` as that shape takes it: the IAM and SCP definitions are spelled
/// identically on both sides, while an SSM definition's `Subtype` is its `ActionSubType`.
fn wire_definition(declared: &Value) -> Value {
    renamed_definition_subtype(declared, SSM_SUBTYPE_PROPERTY, SSM_ACTION_SUB_TYPE_MEMBER)
}

/// The reverse, for the read that reports a definition back under the names the TYPE
/// declares.
fn declared_definition(reported: &Value) -> Value {
    renamed_definition_subtype(reported, SSM_ACTION_SUB_TYPE_MEMBER, SSM_SUBTYPE_PROPERTY)
}

/// One `Definition` with the SSM definition's subtype member renamed `from` to `into`, and
/// everything else — the IAM and SCP definitions, and the SSM definition's Region and
/// instances — left exactly as it came.
fn renamed_definition_subtype(definition: &Value, from: &str, into: &str) -> Value {
    let Some(members) = definition.as_object() else {
        return definition.clone();
    };
    let Some(ssm) = members.get(SSM_ACTION_DEFINITION_MEMBER).and_then(Value::as_object) else {
        return definition.clone();
    };
    let mut renamed: Map<String, Value> = ssm
        .iter()
        .filter(|(member, _)| member.as_str() != from)
        .map(|(member, value)| (member.clone(), value.clone()))
        .collect();
    if let Some(subtype) = ssm.get(from) {
        renamed.insert(into.to_string(), subtype.clone());
    }
    let mut definition = members.clone();
    definition.insert(
        SSM_ACTION_DEFINITION_MEMBER.to_string(),
        Value::Object(renamed),
    );
    Value::Object(definition)
}

/// One declared subscriber list as `Subscribers` takes it: the `Type` the type publishes is
/// the `SubscriptionType` that member carries, and the address travels as declared.
fn wire_subscribers(declared: &Value) -> Value {
    mapped_subscribers(declared, SUBSCRIBER_TYPE_PROPERTY, SUBSCRIPTION_TYPE_MEMBER)
}

/// The reverse, for the read that reports an action's subscribers back under the names the
/// TYPE declares them in.
fn declared_subscribers(reported: &Value) -> Value {
    mapped_subscribers(reported, SUBSCRIPTION_TYPE_MEMBER, SUBSCRIBER_TYPE_PROPERTY)
}

/// One subscriber list with each entry's subscription-type member renamed `from` to `into`,
/// the address kept as it is, and anything that is not a subscriber document passed through.
fn mapped_subscribers(subscribers: &Value, from: &str, into: &str) -> Value {
    let Some(entries) = subscribers.as_array() else {
        return subscribers.clone();
    };
    Value::Array(
        entries
            .iter()
            .map(|entry| {
                let Some(members) = entry.as_object() else {
                    return entry.clone();
                };
                let mut subscriber = Map::new();
                if let Some(kind) = members.get(from) {
                    subscriber.insert(into.to_string(), kind.clone());
                }
                if let Some(address) = members.get(SUBSCRIBER_ADDRESS_MEMBER) {
                    subscriber.insert(SUBSCRIBER_ADDRESS_MEMBER.to_string(), address.clone());
                }
                Value::Object(subscriber)
            })
            .collect(),
    )
}

/// One declared document with `member` put on the wire through `convert`, and every other
/// member kept as it is. A value that is not a document at all is passed through, so the
/// owning operation's own validation is what refuses it rather than this layer dropping it.
fn wire_member(declared: &Value, member: &str, convert: fn(&Value) -> Value) -> Value {
    let Some(members) = declared.as_object() else {
        return declared.clone();
    };
    let mut document = members.clone();
    if let Some(value) = members.get(member) {
        document.insert(member.to_string(), convert(value));
    }
    Value::Object(document)
}

/// One declared `Spend` as that shape takes it: its `Amount` is a `NumericValue`, which is
/// TEXT (`^([0-9]*\.)?[0-9]+$`), so a declaration that wrote the amount as a number is sent
/// as the digits it denotes.
fn wire_spend(declared: &Value) -> Value {
    wire_member(declared, AMOUNT_MEMBER, numeric_text)
}

/// One declared `PlannedBudgetLimits` map as that member takes it: each entry is a `Spend`,
/// read the way the single `BudgetLimit` is.
fn wire_planned(declared: &Value) -> Value {
    let Some(entries) = declared.as_object() else {
        return declared.clone();
    };
    Value::Object(
        entries
            .iter()
            .map(|(period, spend)| (period.clone(), wire_spend(spend)))
            .collect(),
    )
}

/// One declared `TimePeriod` as that member takes it: both bounds are timestamps.
fn wire_time_period(declared: &Value) -> Value {
    let period = wire_member(declared, TIME_PERIOD_START_MEMBER, wire_instant);
    wire_member(&period, TIME_PERIOD_END_MEMBER, wire_instant)
}

/// One declared `AutoAdjustData` as that member takes it: the only value inside it the model
/// types as a number is the historical window's `BudgetAdjustmentPeriod`.
fn wire_auto_adjust(declared: &Value) -> Value {
    let Some(members) = declared.as_object() else {
        return declared.clone();
    };
    let mut auto_adjust = members.clone();
    if let Some(historical) = members.get(HISTORICAL_OPTIONS_MEMBER) {
        auto_adjust.insert(
            HISTORICAL_OPTIONS_MEMBER.to_string(),
            wire_member(historical, BUDGET_ADJUSTMENT_PERIOD_MEMBER, wire_number),
        );
    }
    Value::Object(auto_adjust)
}

/// One declared document whose every member the model types as a BOOLEAN, as that shape takes
/// it: `CostTypes` is the one such document here, and a template states each of its members
/// as the text an intrinsic resolves to.
fn wire_booleans(declared: &Value) -> Value {
    let Some(members) = declared.as_object() else {
        return declared.clone();
    };
    Value::Object(
        members
            .iter()
            .map(|(member, value)| (member.clone(), wire_boolean(value)))
            .collect(),
    )
}

/// One declared value as the BOOLEAN its member is typed as: the two words a template spells
/// one with, matched case-insensitively as a template's own boolean values are. Anything else
/// travels as it came, for the owning operation to judge.
fn wire_boolean(declared: &Value) -> Value {
    match declared.as_str() {
        Some(text) if text.eq_ignore_ascii_case("true") => Value::Bool(true),
        Some(text) if text.eq_ignore_ascii_case("false") => Value::Bool(false),
        _ => declared.clone(),
    }
}

/// One declared value as the NUMBER its member is typed as. Text that denotes no number
/// travels as it came, for the owning operation to judge.
fn wire_number(declared: &Value) -> Value {
    let Some(text) = declared.as_str() else {
        return declared.clone();
    };
    if let Ok(whole) = text.parse::<i64>() {
        return Value::Number(whole.into());
    }
    match text
        .parse::<f64>()
        .ok()
        .and_then(::serde_json::Number::from_f64)
    {
        Some(number) => Value::Number(number),
        None => declared.clone(),
    }
}

/// One declared instant as the TIMESTAMP its member is carried as on an awsJson wire: the
/// seconds since the epoch, which that protocol's default timestamp format makes a number.
///
/// A template may state the instant either way — as those seconds, which is how a budget's
/// period is written (`PlannedBudgetLimits`' own keys are "the start of the month, `UTC` in
/// epoch seconds"), or as the ISO-8601 text a CloudFormation date value resolves to
/// ([`epoch_seconds`] is the one reading of that direction) — and anything else travels as it
/// came, for the owning operation to judge.
fn wire_instant(declared: &Value) -> Value {
    let Some(text) = declared.as_str() else {
        return declared.clone();
    };
    match wire_number(declared) {
        Value::Number(seconds) => Value::Number(seconds),
        _ => epoch_seconds(text).unwrap_or_else(|| declared.clone()),
    }
}

/// One declared amount as the TEXT a `NumericValue` member carries: a declaration that wrote
/// it as a number is sent as the digits that number denotes, and text travels unchanged.
fn numeric_text(declared: &Value) -> Value {
    match declared {
        Value::Number(number) => Value::String(number.to_string()),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests;
