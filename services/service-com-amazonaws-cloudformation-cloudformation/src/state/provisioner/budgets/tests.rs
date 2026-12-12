// SPDX-License-Identifier: CC0-1.0

//! The unit tests of [`super`]: the forms one declaration of either AWS Budgets type reaches
//! the owning API in, and the identity one budget action is addressed by.

use super::*;

/// Both types these arms provision are types a template may DECLARE and types this emulator
/// provisions: a provisioned type the catalogue of recognised types does not carry would be
/// refused at submit with "Unrecognized resource types", so no stack could ever reach the
/// arms beside this.
#[test]
fn both_budgets_types_are_recognized_and_provisioned() {
    for resource_type in [BUDGETS_BUDGET, BUDGETS_ACTION] {
        assert!(
            crate::state::resource_types::is_recognized(resource_type),
            "case {resource_type:?}: expected the catalogue of recognised types to carry it, \
             it does not"
        );
        assert!(
            crate::state::provisioner::provisioner_for(resource_type).is_some(),
            "case {resource_type:?}: expected a provisioner, got none"
        );
    }
}

/// A declared budget reaches `CreateBudget` under the name CloudFormation decided, with every
/// member the owning model types put on the wire in that form.
///
/// The rows differ along the FORM the declaration states each value in — the amount as text
/// and as a number, a period bound as epoch seconds and as ISO-8601 text, a cost-type flag as
/// each of the two words a template spells a boolean with and as a boolean already — because
/// that is what the rule generalises over. The last row is a member the model types as a
/// document, which travels exactly as the declaration resolved it.
#[test]
fn a_declared_budget_is_rendered_in_the_form_each_member_is_carried_in() {
    // (case, the declared `Budget`, the JSON pointer into the wire document, the value it
    // must carry).
    let rows: Vec<(&str, Value, &str, Value)> = vec![
        (
            "an amount declared as text stays text",
            serde_json::json!({ "BudgetLimit": { "Amount": "50.0", "Unit": "USD" } }),
            "/BudgetLimit/Amount",
            Value::String("50.0".to_string()),
        ),
        (
            "an amount declared as a number is sent as the digits it denotes",
            serde_json::json!({ "BudgetLimit": { "Amount": 50, "Unit": "USD" } }),
            "/BudgetLimit/Amount",
            Value::String("50".to_string()),
        ),
        (
            "a planned limit's amount is read the same way",
            serde_json::json!({
                "PlannedBudgetLimits": { "1704067200": { "Amount": 7, "Unit": "USD" } }
            }),
            "/PlannedBudgetLimits/1704067200/Amount",
            Value::String("7".to_string()),
        ),
        (
            "a period bound declared as epoch seconds is the number it denotes",
            serde_json::json!({ "TimePeriod": { "Start": "1704067200" } }),
            "/TimePeriod/Start",
            serde_json::json!(1_704_067_200_i64),
        ),
        (
            "a period bound declared as ISO-8601 text is converted to those seconds",
            serde_json::json!({ "TimePeriod": { "End": "2029-01-01T00:00:00Z" } }),
            "/TimePeriod/End",
            serde_json::json!(1_861_920_000.0_f64),
        ),
        (
            "a cost-type flag declared as text is the boolean the member is typed as",
            serde_json::json!({ "CostTypes": { "IncludeTax": "false" } }),
            "/CostTypes/IncludeTax",
            Value::Bool(false),
        ),
        (
            "...whichever case the template spells it in",
            serde_json::json!({ "CostTypes": { "UseBlended": "TRUE" } }),
            "/CostTypes/UseBlended",
            Value::Bool(true),
        ),
        (
            "a cost-type flag already declared as a boolean is unchanged",
            serde_json::json!({ "CostTypes": { "IncludeCredit": true } }),
            "/CostTypes/IncludeCredit",
            Value::Bool(true),
        ),
        (
            "an auto-adjusting budget's historical window is the integer it denotes",
            serde_json::json!({
                "AutoAdjustData": {
                    "AutoAdjustType": "HISTORICAL",
                    "HistoricalOptions": { "BudgetAdjustmentPeriod": "6" },
                }
            }),
            "/AutoAdjustData/HistoricalOptions/BudgetAdjustmentPeriod",
            serde_json::json!(6_i64),
        ),
        (
            "a filter expression travels exactly as the declaration resolved it",
            serde_json::json!({
                "FilterExpression": {
                    "Dimensions": { "Key": "REGION", "Values": ["us-east-1"] }
                }
            }),
            "/FilterExpression/Dimensions/Values/0",
            Value::String("us-east-1".to_string()),
        ),
    ];

    for (case, declared, pointer, expected) in rows {
        let wire = wire_budget(Some(&declared), "the-budget");
        let actual = wire.pointer(pointer).cloned().unwrap_or(Value::Null);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {pointer} to be {expected:?}, got {actual:?} in {wire:?}"
        );
        assert_eq!(
            wire.get("BudgetName"),
            Some(&Value::String("the-budget".to_string())),
            "case {case:?}: expected the budget to carry the name CloudFormation decided, got \
             {wire:?}"
        );
    }
}

/// A declaration that names the budget nowhere still reaches that call under the name
/// CloudFormation generated for the resource, which is its physical id.
#[test]
fn a_budget_is_created_under_the_name_cloudformation_decided() {
    for (case, declared) in [
        (
            "a declaration stating another name, which the naming rules already read",
            serde_json::json!({ "BudgetName": "stated-in-the-template", "TimeUnit": "MONTHLY" }),
        ),
        ("a declaration naming the budget nowhere", serde_json::json!({ "TimeUnit": "MONTHLY" })),
    ] {
        let wire = wire_budget(Some(&declared), "a-stack-Budget-ABCDEF");
        assert_eq!(
            wire.get("BudgetName"),
            Some(&Value::String("a-stack-Budget-ABCDEF".to_string())),
            "case {case:?}: expected the resource's own physical id as the budget name, got \
             {wire:?}"
        );
        assert_eq!(
            wire.get("TimeUnit"),
            Some(&Value::String("MONTHLY".to_string())),
            "case {case:?}: expected every other member to travel as declared, got {wire:?}"
        );
    }
}

/// A budget action's identity is the pair AWS Budgets addresses it by, and reading it back off
/// the physical id yields exactly the two values the create answered — which is also what the
/// ARN its tagging calls take is built from.
///
/// The rows differ along the SHAPE of the budget name the pair carries, including one that
/// carries the separator itself, which is why the FIRST separator is the joining one.
#[test]
fn an_action_identity_round_trips_through_its_physical_id() {
    // (case, the minted id, the budget that holds the action).
    let rows: [(&str, &str, &str); 4] = [
        (
            "a uuid beside a plain budget name",
            "11111111-2222-3333-4444-555555555555",
            "monthly-cost",
        ),
        (
            "a budget name carrying spaces",
            "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
            "my monthly budget",
        ),
        (
            "a budget name that is a single character",
            "00000000-0000-0000-0000-000000000000",
            "b",
        ),
        (
            "a budget name carrying the separator itself",
            "ffffffff-ffff-ffff-ffff-ffffffffffff",
            "left|right",
        ),
    ];

    for (case, action_id, budget_name) in rows {
        let identity = action_identity(action_id, budget_name);
        assert_eq!(
            identity,
            format!("{action_id}|{budget_name}"),
            "case {case:?}: expected the id joined to the budget name, got {identity:?}"
        );
        let read = addressed_action(&identity).expect("an identity carrying both parts");
        assert_eq!(
            read,
            (action_id.to_string(), budget_name.to_string()),
            "case {case:?}: expected the pair the create answered, got {read:?}"
        );
        let arn = budgets_resource_arn(BUDGETS_ACTION, &identity)
            .expect("an identity carrying both parts");
        assert_eq!(
            arn,
            format!("arn:aws:budgets::000000000000:budget/{budget_name}/action/{action_id}"),
            "case {case:?}: expected the ARN that service addresses the action's tags by, got \
             {arn:?}"
        );
    }

    // An identity carrying no separator names no action, and is reported rather than guessed
    // at.
    let refused = addressed_action("a-generated-name");
    assert!(
        refused.is_err(),
        "case \"an identity carrying no separator\": expected a refusal, got {refused:?}"
    );
}

/// A budget's own ARN is the account-scoped form AWS Budgets reports, carrying no Region.
#[test]
fn a_budgets_arn_is_the_account_scoped_form() {
    for name in ["monthly-cost", "a", "a budget with spaces"] {
        let arn = budgets_resource_arn(BUDGETS_BUDGET, name).expect("a named budget");
        assert_eq!(
            arn,
            format!("arn:aws:budgets::000000000000:budget/{name}"),
            "case {name:?}: expected the account-scoped budget ARN, got {arn:?}"
        );
    }
}

/// Every member of an action's declaration the two sides SPELL differently reaches the call
/// under the name that shape declares, and comes back under the name the TYPE publishes.
///
/// The rows differ along which member the declaration states: the threshold's two, a
/// subscriber's subscription type for each kind of address, and an SSM definition's subtype.
#[test]
fn an_actions_renamed_members_are_spelled_as_each_side_declares_them() {
    let declared = serde_json::json!({
        "BudgetName": "monthly-cost",
        "NotificationType": "ACTUAL",
        "ActionType": "APPLY_IAM_POLICY",
        "ApprovalModel": "MANUAL",
        "ExecutionRoleArn": "arn:aws:iam::000000000000:role/BudgetsExecution",
        "ActionThreshold": { "Type": "PERCENTAGE", "Value": "80" },
        "Definition": {
            "IamActionDefinition": {
                "PolicyArn": "arn:aws:iam::000000000000:policy/Deny",
                "Roles": ["TargetRole"],
            },
        },
        "Subscribers": [
            { "Type": "SNS", "Address": "arn:aws:sns:us-east-1:000000000000:alerts" },
            { "Type": "EMAIL", "Address": "someone@example.com" },
        ],
    });
    let request = Value::Object(action_request(&declared, ACTION_PROPERTIES));
    let expectations: [(&str, &str, Value); 5] = [
        (
            "the threshold's type",
            "/ActionThreshold/ActionThresholdType",
            Value::String("PERCENTAGE".to_string()),
        ),
        (
            "the threshold's value, as the double its member is typed as",
            "/ActionThreshold/ActionThresholdValue",
            serde_json::json!(80_i64),
        ),
        (
            "an SNS subscriber's subscription type",
            "/Subscribers/0/SubscriptionType",
            Value::String("SNS".to_string()),
        ),
        (
            "an email subscriber's subscription type",
            "/Subscribers/1/SubscriptionType",
            Value::String("EMAIL".to_string()),
        ),
        (
            "an IAM definition, which both sides spell identically",
            "/Definition/IamActionDefinition/Roles/0",
            Value::String("TargetRole".to_string()),
        ),
    ];
    for (case, pointer, expected) in expectations {
        let actual = request.pointer(pointer).cloned().unwrap_or(Value::Null);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {pointer} to be {expected:?}, got {actual:?} in {request:?}"
        );
    }

    // An SSM definition's subtype is the one member of that definition the two sides spell
    // differently, and it is renamed in both directions.
    let ssm = serde_json::json!({
        "SsmActionDefinition": {
            "Subtype": "STOP_EC2_INSTANCES",
            "Region": "us-east-1",
            "InstanceIds": ["i-0123456789abcdef0"],
        },
    });
    let wire = wire_definition(&ssm);
    assert_eq!(
        wire,
        serde_json::json!({
            "SsmActionDefinition": {
                "ActionSubType": "STOP_EC2_INSTANCES",
                "Region": "us-east-1",
                "InstanceIds": ["i-0123456789abcdef0"],
            },
        }),
        "case \"an SSM definition\": expected the member SsmActionDefinition declares, got \
         {wire:?}"
    );
    let back = declared_definition(&wire);
    assert_eq!(
        back, ssm,
        "case \"a reported SSM definition\": expected the member the type publishes, got \
         {back:?}"
    );

    // ...and a whole reported action comes back as the property document the type declares.
    let reported = serde_json::json!({
        "ActionId": "11111111-2222-3333-4444-555555555555",
        "BudgetName": "monthly-cost",
        "NotificationType": "ACTUAL",
        "ActionType": "APPLY_IAM_POLICY",
        "ActionThreshold": { "ActionThresholdValue": 80.0, "ActionThresholdType": "PERCENTAGE" },
        "Definition": {
            "IamActionDefinition": {
                "PolicyArn": "arn:aws:iam::000000000000:policy/Deny",
                "Roles": ["TargetRole"],
            },
        },
        "ExecutionRoleArn": "arn:aws:iam::000000000000:role/BudgetsExecution",
        "ApprovalModel": "MANUAL",
        "Status": "STANDBY",
        "Subscribers": [
            { "SubscriptionType": "SNS", "Address": "arn:aws:sns:us-east-1:000000000000:alerts" },
        ],
    });
    let actual = reported_action_properties(&reported);
    assert_eq!(
        actual,
        serde_json::json!({
            "BudgetName": "monthly-cost",
            "NotificationType": "ACTUAL",
            "ActionType": "APPLY_IAM_POLICY",
            "ActionThreshold": { "Type": "PERCENTAGE", "Value": 80.0 },
            "Definition": {
                "IamActionDefinition": {
                    "PolicyArn": "arn:aws:iam::000000000000:policy/Deny",
                    "Roles": ["TargetRole"],
                },
            },
            "ExecutionRoleArn": "arn:aws:iam::000000000000:role/BudgetsExecution",
            "ApprovalModel": "MANUAL",
            "Subscribers": [
                {
                    "Type": "SNS",
                    "Address": "arn:aws:sns:us-east-1:000000000000:alerts",
                },
            ],
        }),
        "case \"a reported action\": expected the property document the type declares, got \
         {actual:?}"
    );
}

/// The members `UpdateBudgetAction` takes are the declaration's beside the three that address
/// the action: a changed declaration carries no `BudgetName`, no `ActionType` and no tag set,
/// because that call takes none of them.
#[test]
fn an_action_update_carries_only_the_members_that_call_takes() {
    let declared = serde_json::json!({
        "BudgetName": "monthly-cost",
        "ActionType": "APPLY_IAM_POLICY",
        "NotificationType": "FORECASTED",
        "ApprovalModel": "AUTOMATIC",
        "ActionThreshold": { "Type": "ABSOLUTE_VALUE", "Value": "42.5" },
        "ResourceTags": [{ "Key": "owner", "Value": "finance" }],
        "Subscribers": [{ "Type": "EMAIL", "Address": "someone@example.com" }],
    });
    let request = action_request(&declared, ACTION_UPDATED_PROPERTIES);
    for absent in ["BudgetName", "ActionType", "ResourceTags"] {
        assert!(
            !request.contains_key(absent),
            "case {absent:?}: expected the update to carry no such member, got {request:?}"
        );
    }
    let carried = Value::Object(request);
    for (case, pointer, expected) in [
        (
            "the changed notification type",
            "/NotificationType",
            Value::String("FORECASTED".to_string()),
        ),
        (
            "the changed approval model",
            "/ApprovalModel",
            Value::String("AUTOMATIC".to_string()),
        ),
        (
            "the changed threshold, as the double its member is typed as",
            "/ActionThreshold/ActionThresholdValue",
            serde_json::json!(42.5_f64),
        ),
        (
            "the changed subscriber list",
            "/Subscribers/0/SubscriptionType",
            Value::String("EMAIL".to_string()),
        ),
    ] {
        let actual = carried.pointer(pointer).cloned().unwrap_or(Value::Null);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {pointer} to be {expected:?}, got {actual:?} in {carried:?}"
        );
    }
}

/// The tag set either resource ends up carrying is the `ResourceTags` the declaration states
/// plus the ones CloudFormation propagates under every key it does not use — and the tags AWS
/// Budgets reports are read back through the same one reader, so a resource already carrying
/// the set has nothing called about it.
#[test]
fn the_tag_set_is_the_declared_resource_tags_beside_the_propagated_ones() {
    let propagated = [
        ("aws:cloudformation:stack-name".to_string(), "a-stack".to_string()),
        ("owner".to_string(), "the-stack".to_string()),
    ];
    for (case, declared, expected) in [
        (
            "a declaration stating no tags at all",
            serde_json::json!({}),
            vec![
                ("aws:cloudformation:stack-name".to_string(), "a-stack".to_string()),
                ("owner".to_string(), "the-stack".to_string()),
            ],
        ),
        (
            "a declaration whose own key wins over the propagated one",
            serde_json::json!({ "ResourceTags": [{ "Key": "owner", "Value": "finance" }] }),
            vec![
                ("owner".to_string(), "finance".to_string()),
                ("aws:cloudformation:stack-name".to_string(), "a-stack".to_string()),
            ],
        ),
        (
            "a declaration stating a key nothing propagates",
            serde_json::json!({ "ResourceTags": [{ "Key": "team", "Value": "cost" }] }),
            vec![
                ("team".to_string(), "cost".to_string()),
                ("aws:cloudformation:stack-name".to_string(), "a-stack".to_string()),
                ("owner".to_string(), "the-stack".to_string()),
            ],
        ),
    ] {
        let desired = desired_tags(&declared, &propagated);
        assert_eq!(
            desired, expected,
            "case {case:?}: expected the declared tags beside the propagated ones, got \
             {desired:?}"
        );
        // The set is the one a resource already carrying it reports, so the delta is empty and
        // nothing is called about it.
        let reported = serde_json::json!({
            "ResourceTags": desired
                .iter()
                .map(|(key, value)| serde_json::json!({ "Key": key, "Value": value }))
                .collect::<Vec<Value>>(),
        });
        let (added, removed) = tag_delta(&held_tags(&reported), &desired);
        assert!(
            added.is_empty() && removed.is_empty(),
            "case {case:?}: expected nothing to be called about a resource already carrying the \
             set, got {added:?} and {removed:?}"
        );
    }
}
