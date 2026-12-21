// SPDX-License-Identifier: CC0-1.0

//! A value outside the `@pattern` its member declares is refused as INVALID INPUT, before any
//! state this service holds is looked at.
//!
//! The rule: every member of an operation's input is held to the expression the model declares
//! for it, whatever that expression is written with, and a value outside it is refused with
//! `ValidationException` and the constraint clause naming that member and quoting the
//! expression the service publishes — never carried into a resource lookup and answered as a
//! resource that does not exist.
//!
//! The table below spans the class rather than the one request an issue cited: three different
//! declared expressions (the character class every `ResourceIdMaxLen1600` member carries, the
//! printable-character class a `PolicyName` carries, and the negative lookahead a
//! `ScheduledActionName` carries), the four member paths that carry one (`policyName`,
//! `resourceId`, `scheduledActionName`, `roleARN`), both a value whose offending character a
//! clause can state and one whose it cannot, and every operation of this service that takes
//! such a member. Each row also states what the SAME request answers with a legal value, so
//! what the row pins is the expression and not a request nothing accepts.
//!
//! The suite covers the other two places the same rule reaches, both of which a malformed
//! identifier used to travel past: the member an error document carries the refusal under, and
//! the identifier a registration hands to the service that OWNS the resource it names — which
//! judges it by its own model before it looks for anything — beside the order a forecast
//! resolves a target and the policy on it in.

use serde_json::{json, Value};

use super::emulator::{error_code, error_message, Emulator};

/// The `@pattern` the model declares on `ResourceIdMaxLen1600` — the shape every `ResourceId`
/// targets, and the one `DeleteScalingPolicy`'s `PolicyName`, `DeleteScheduledAction`'s
/// `ScheduledActionName` and `RegisterScalableTarget`'s `RoleARN` target too
/// (`smithy_query(query="shape",shape="com.amazonaws.applicationautoscaling#ResourceIdMaxLen1600")`).
///
/// A raw string: the `\uXXXX` escapes are part of the expression's own text, which is what a
/// clause quotes.
const RESOURCE_ID_PATTERN: &str =
    r"^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$";

/// The `@pattern` the model declares on `PolicyName`, the shape `PutScalingPolicy`'s and
/// `GetPredictiveScalingForecast`'s `PolicyName` target, same source.
const POLICY_NAME_PATTERN: &str = r"^\p{Print}+$";

/// The `@pattern` the model declares on `ScheduledActionName`, the shape
/// `PutScheduledAction`'s `ScheduledActionName` targets, same source.
const SCHEDULED_ACTION_NAME_PATTERN: &str =
    r"^(?!((^[ ]+.*)|(.*([\u0000-\u001f]|[\u007f-\u009f]|[:/|])+.*)|(.*[ ]+$))).+$";

/// The expression this service PUBLISHES for `DeleteScheduledAction`'s `ScheduledActionName`:
/// the identifier class above with `\u007C` cut out of it, because a scheduled action's name may
/// not carry a `|` at all — the model's own `ScheduledActionName` shape excludes `:`, `/` and
/// `|` from one.
const DELETED_ACTION_NAME_PATTERN: &str =
    r"^[\u0020-\u007B\u007D-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$";

/// The expression a clause QUOTES for a declared one: the body inside the `^`/`$` pair the
/// model wraps it in to turn Smithy's find into a whole-value match. Computed from the
/// declared text rather than spelled out again, so a row states the rule.
fn published(declared: &str) -> String {
    assert!(
        declared.starts_with('^') && declared.ends_with('$'),
        "case {declared:?}: expected the model to declare a whole-value expression"
    );
    declared[1..declared.len() - 1].to_string()
}

/// One request carrying a value outside a `@pattern` its member declares.
struct Row {
    case: &'static str,
    operation: &'static str,
    /// The member path a constraint clause names, as the framework's walk spells one.
    path: &'static str,
    /// The expression the model declares for that member.
    declared: &'static str,
    /// The value that breaks it, written into the member the row names.
    value: &'static str,
    /// The member the value is written into, as the API spells it on the wire.
    member: &'static str,
    /// The rest of the request: the identity members the operation needs beside `member`.
    rest: fn() -> Value,
}

/// The identity of a `dynamodb` table target, which no suite row registers: a row's refusal is
/// about the REQUEST, so it stands whether or not anything is registered — and that is exactly
/// what separates the two answers.
fn table_target() -> Value {
    json!({
        "ServiceNamespace": "dynamodb",
        "ResourceId": "table/orders",
        "ScalableDimension": "dynamodb:table:ReadCapacityUnits",
    })
}

/// [`table_target`] with the members a scaling policy needs beside its name.
fn tracking_policy() -> Value {
    let mut request = table_target();
    request["PolicyType"] = json!("TargetTrackingScaling");
    request["TargetTrackingScalingPolicyConfiguration"] = json!({
        "TargetValue": 50.0,
        "PredefinedMetricSpecification": {
            "PredefinedMetricType": "DynamoDBReadCapacityUtilization",
        },
    });
    request
}

/// [`table_target`] with the window and the instants `GetPredictiveScalingForecast` needs.
fn forecast_window() -> Value {
    let mut request = table_target();
    request["StartTime"] = json!(1_700_000_000);
    request["EndTime"] = json!(1_700_086_400);
    request
}

/// A value whose only unusual character is a TAB: a character outside `\p{Print}` that a
/// clause can still state.
const TABBED: &str = "scale\tout";

/// A value carrying a C0 control character, which no clause states.
const C0_CONTROLLED: &str = "scale\u{1}out";

/// A value carrying a vertical tab: a C0 control character the class admits none of, and one
/// the three whitespace characters it DOES admit do not include.
const VERTICAL_TABBED: &str = "scale\u{b}out";

/// A value carrying a substitute character, another C0 control character.
const SUBSTITUTED: &str = "nightly\u{1a}";

/// A value carrying a DEL character. Inside `ResourceIdMaxLen1600`'s class, which opens at
/// `\u0020` and runs to `\uD7FF`, and outside the printable class a `PolicyName` carries — so
/// which expression a member declares is what decides it
/// ([`each_member_is_held_to_the_expression_its_own_shape_declares`]).
const DELETED: &str = "scale\u{7f}out";

/// A value ending in a code point Unicode reserves as a NON-character, which no clause states.
const RESERVED: &str = "arn:aws:iam::000000000000:role/scaling\u{fffe}";

/// A value ending in a code point above the last one `ResourceIdMaxLen1600` admits
/// (`\uFFFD`), which a clause CAN state: it is no control character.
const PAST_THE_CLASS: &str = "table/orders\u{ffff}";

/// The catalog.
const ROWS: &[Row] = &[
    Row {
        case: "a policy name with a control character",
        operation: "DeleteScalingPolicy",
        path: "policyName",
        declared: RESOURCE_ID_PATTERN,
        value: C0_CONTROLLED,
        member: "PolicyName",
        rest: table_target,
    },
    Row {
        case: "a policy name with a vertical tab",
        operation: "DeleteScalingPolicy",
        path: "policyName",
        declared: RESOURCE_ID_PATTERN,
        value: VERTICAL_TABBED,
        member: "PolicyName",
        rest: table_target,
    },
    Row {
        case: "a resource id past the last code point the class admits",
        operation: "DeleteScalingPolicy",
        path: "resourceId",
        declared: RESOURCE_ID_PATTERN,
        value: PAST_THE_CLASS,
        member: "ResourceId",
        rest: || {
            let mut request = table_target();
            request["PolicyName"] = json!("tracker");
            request
        },
    },
    Row {
        case: "a scheduled action name with an unprintable character",
        operation: "DeleteScheduledAction",
        path: "scheduledActionName",
        declared: DELETED_ACTION_NAME_PATTERN,
        value: SUBSTITUTED,
        member: "ScheduledActionName",
        rest: table_target,
    },
    Row {
        case: "a scheduled action name carrying the one character the published class cuts out",
        operation: "DeleteScheduledAction",
        path: "scheduledActionName",
        declared: DELETED_ACTION_NAME_PATTERN,
        value: "nightly|scale-out",
        member: "ScheduledActionName",
        rest: table_target,
    },
    Row {
        case: "a resource id with a control character, deleting a scheduled action",
        operation: "DeleteScheduledAction",
        path: "resourceId",
        declared: RESOURCE_ID_PATTERN,
        value: C0_CONTROLLED,
        member: "ResourceId",
        rest: || {
            let mut request = table_target();
            request["ScheduledActionName"] = json!("nightly");
            request
        },
    },
    Row {
        case: "a resource id with a control character, deregistering a target",
        operation: "DeregisterScalableTarget",
        path: "resourceId",
        declared: RESOURCE_ID_PATTERN,
        value: C0_CONTROLLED,
        member: "ResourceId",
        rest: table_target,
    },
    Row {
        case: "a policy name outside the printable class",
        operation: "PutScalingPolicy",
        path: "policyName",
        declared: POLICY_NAME_PATTERN,
        value: TABBED,
        member: "PolicyName",
        rest: tracking_policy,
    },
    Row {
        case: "a policy name with a control character, putting a policy",
        operation: "PutScalingPolicy",
        path: "policyName",
        declared: POLICY_NAME_PATTERN,
        value: C0_CONTROLLED,
        member: "PolicyName",
        rest: tracking_policy,
    },
    Row {
        case: "a resource id with a control character, putting a policy",
        operation: "PutScalingPolicy",
        path: "resourceId",
        declared: RESOURCE_ID_PATTERN,
        value: C0_CONTROLLED,
        member: "ResourceId",
        rest: || {
            let mut request = tracking_policy();
            request["PolicyName"] = json!("tracker");
            request
        },
    },
    Row {
        case: "a resource id with a control character, registering a target",
        operation: "RegisterScalableTarget",
        path: "resourceId",
        declared: RESOURCE_ID_PATTERN,
        value: C0_CONTROLLED,
        member: "ResourceId",
        rest: || {
            let mut request = table_target();
            request["MinCapacity"] = json!(1);
            request["MaxCapacity"] = json!(10);
            request
        },
    },
    Row {
        case: "a role ARN with a control character",
        operation: "RegisterScalableTarget",
        path: "roleARN",
        declared: RESOURCE_ID_PATTERN,
        value: C0_CONTROLLED,
        member: "RoleARN",
        rest: || {
            let mut request = table_target();
            request["MinCapacity"] = json!(1);
            request["MaxCapacity"] = json!(10);
            request
        },
    },
    Row {
        case: "a role ARN ending in a reserved non-character",
        operation: "RegisterScalableTarget",
        path: "roleARN",
        declared: RESOURCE_ID_PATTERN,
        value: RESERVED,
        member: "RoleARN",
        rest: || {
            let mut request = table_target();
            request["MinCapacity"] = json!(1);
            request["MaxCapacity"] = json!(10);
            request
        },
    },
    Row {
        case: "a policy name outside the printable class, forecasting",
        operation: "GetPredictiveScalingForecast",
        path: "policyName",
        declared: POLICY_NAME_PATTERN,
        value: TABBED,
        member: "PolicyName",
        rest: forecast_window,
    },
    Row {
        case: "a scheduled action name carrying a character its lookahead forbids",
        operation: "PutScheduledAction",
        path: "scheduledActionName",
        declared: SCHEDULED_ACTION_NAME_PATTERN,
        value: "scale:out",
        member: "ScheduledActionName",
        rest: || {
            let mut request = table_target();
            request["Schedule"] = json!("rate(5 minutes)");
            request
        },
    },
    Row {
        case: "a scheduled action name with a control character",
        operation: "PutScheduledAction",
        path: "scheduledActionName",
        declared: SCHEDULED_ACTION_NAME_PATTERN,
        value: C0_CONTROLLED,
        member: "ScheduledActionName",
        rest: || {
            let mut request = table_target();
            request["Schedule"] = json!("rate(5 minutes)");
            request
        },
    },
];

/// Whether the clause about `row`'s member states the value it refused.
///
/// Two rules in one: a clause about the RESOURCE ID is the service's own and states the value as
/// submitted, whatever it carries; every other clause is the request validator's, which states
/// no value for one carrying a character a sentence has no form for — a control character other
/// than tab, carriage return and line feed, or a code point Unicode reserves as a non-character.
fn statable(row: &Row) -> bool {
    row.path == "resourceId"
        || row.value.chars().all(|character| {
            let code_point = u32::from(character);
            let noncharacter =
                (0xFDD0..=0xFDEF).contains(&code_point) || code_point & 0xFFFE == 0xFFFE;
            !noncharacter
                && (!character.is_control() || matches!(character, '\t' | '\r' | '\n'))
        })
}

/// The whole message a row's refusal carries.
fn expected_message(row: &Row) -> String {
    let echo = if statable(row) {
        format!("Value '{}' at '{}'", row.value, row.path)
    } else {
        format!("Value at '{}'", row.path)
    };
    format!(
        "1 validation error detected: {echo} failed to satisfy constraint: Member must satisfy \
         regular expression pattern: {}",
        published(row.declared)
    )
}

#[tokio::test]
async fn a_value_outside_its_members_pattern_is_refused_as_invalid_input() {
    let emulator = Emulator::empty();

    for row in ROWS {
        let case = row.case;
        let mut request = (row.rest)();
        request[row.member] = json!(row.value);
        let (status, body) = emulator.call(row.operation, request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected the request to be refused as invalid input, got {body:?}"
        );
        let expected = expected_message(row);
        let message = error_message(&body);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

#[tokio::test]
async fn each_member_is_held_to_the_expression_its_own_shape_declares() {
    // One value, two members both named `PolicyName`, two different declared expressions: the
    // DEL character sits INSIDE the character class `DeleteScalingPolicy`'s policy name
    // declares (`\u0020-\uD7FF`) and OUTSIDE the printable class `PutScalingPolicy`'s declares.
    // So the first request is carried into the state lookup and the second is refused as
    // invalid input — which is what makes this the model's expression per member rather than
    // one class applied to every member that looks alike.
    let emulator = Emulator::empty();

    let mut admitted = table_target();
    admitted["PolicyName"] = json!(DELETED);
    let (status, body) = emulator.call("DeleteScalingPolicy", admitted).await;
    assert_eq!(
        status, 400,
        "case \"a DEL inside the deleted policy name's class\": expected HTTP 400, got {status} \
         {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "ObjectNotFoundException",
        "case \"a DEL inside the deleted policy name's class\": expected the value to reach the \
         state lookup, got {body:?}"
    );

    let mut refused = tracking_policy();
    refused["PolicyName"] = json!(DELETED);
    let (status, body) = emulator.call("PutScalingPolicy", refused).await;
    assert_eq!(
        status, 400,
        "case \"a DEL outside the put policy name's class\": expected HTTP 400, got {status} \
         {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "ValidationException",
        "case \"a DEL outside the put policy name's class\": expected the request to be refused \
         as invalid input, got {body:?}"
    );
    let expected = format!(
        "1 validation error detected: Value at 'policyName' failed to satisfy constraint: Member \
         must satisfy regular expression pattern: {}",
        published(POLICY_NAME_PATTERN)
    );
    let message = error_message(&body);
    assert_eq!(
        message, expected,
        "case \"a DEL outside the put policy name's class\": expected {expected:?}, got \
         {message:?}"
    );
}

#[tokio::test]
async fn a_refusal_carries_its_message_under_the_member_the_error_shapes_declare() {
    // Every error shape of this service's model carries its text in `Message`, while a refusal
    // reached before any handler runs is rendered from the protocol's own synthetic error
    // shape, whose detail member is the Smithy default spelling. Both members carry the one
    // sentence, so a client reading either finds the refusal.
    let emulator = Emulator::empty();
    let mut request = table_target();
    request["PolicyName"] = json!(C0_CONTROLLED);
    let (status, body) = emulator.call("DeleteScalingPolicy", request).await;
    assert_eq!(status, 400, "expected HTTP 400, got {status} {body:?}");
    for member in ["Message", "message"] {
        assert_eq!(
            body.get(member).and_then(Value::as_str),
            Some(
                "1 validation error detected: Value at 'policyName' failed to satisfy constraint: \
                 Member must satisfy regular expression pattern: \
                 [\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\r\\n\\t]*"
            ),
            "case {member:?}: expected the refusal's sentence under that member, got {body:?}"
        );
    }
}

/// One `dynamodb` resource id whose embedded table name is outside the constraints the OWNING
/// service declares for it, and the reason that service gives.
///
/// The bounds and the expression are DynamoDB's own: the member a request carries the name in
/// (`DescribeTable`'s `TableName`, targeting `TableArn`) is `@length(min: 1, max: 1024)`, and
/// the name inside it is `@length(min: 3, max: 255)` with `@pattern("^[a-zA-Z0-9_.-]+$")`
/// (`smithy_query(model_path="services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json",query="shape",shape="com.amazonaws.dynamodb#TableName")`).
/// The rows differ along what the rule generalises over: a character the expression forbids, a
/// space, and each published bound with one value past it.
fn unresolvable_table_names() -> Vec<(&'static str, String, String)> {
    let pattern = "Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+".to_string();
    vec![
        ("a name with a tab", "orders\u{9}log".to_string(), pattern.clone()),
        ("a name with a space", "my orders".to_string(), pattern),
        (
            "a name one character short of the published minimum",
            "ab".to_string(),
            "Member must have length greater than or equal to 3".to_string(),
        ),
        (
            "a name one character past the published maximum",
            "n".repeat(256),
            "Member must have length less than or equal to 255".to_string(),
        ),
        (
            "a name past the bound the member itself declares",
            "n".repeat(1025),
            "Member must have length less than or equal to 1024".to_string(),
        ),
    ]
}

#[tokio::test]
async fn a_backing_resource_identifier_the_owning_service_refuses_is_reported_as_its_reason() {
    // A registration resolves the resource its id names in the service that OWNS it, and that
    // service judges the identifier it is handed by its own model before it looks for anything.
    // So an identifier outside those constraints is not a resource reported absent: it is the
    // value that service refuses, reported inside the envelope this service states every
    // resource-level refusal in.
    const DIMENSION: &str = "dynamodb:table:ReadCapacityUnits";
    let emulator = Emulator::empty();

    for (case, table_name, reason) in unresolvable_table_names() {
        let resource_id = format!("table/{table_name}");
        let (status, body) = emulator
            .call(
                "RegisterScalableTarget",
                json!({"ServiceNamespace": "dynamodb", "ResourceId": resource_id,
                       "ScalableDimension": DIMENSION, "MinCapacity": 1, "MaxCapacity": 10}),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {body:?}"
        );
        let expected = format!(
            "Validation failed for resource: {resource_id}, scalable dimension: {DIMENSION}. \
             Reason: 1 validation error detected: Value '{table_name}' at 'tableName' failed to \
             satisfy constraint: {reason}"
        );
        let message = error_message(&body);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }

    // A name every one of those constraints admits is resolved rather than refused for its
    // characters: it reaches the owning service's own store, which holds no such table.
    let (status, body) = emulator
        .call(
            "RegisterScalableTarget",
            json!({"ServiceNamespace": "dynamodb", "ResourceId": "table/orders",
                   "ScalableDimension": DIMENSION, "MinCapacity": 1, "MaxCapacity": 10}),
        )
        .await;
    assert_eq!(
        status, 400,
        "case \"a legal name\": expected HTTP 400, got {status} {body:?}"
    );
    let message = error_message(&body);
    assert!(
        !message.contains("at 'tableName'"),
        "case \"a legal name\": expected the resource to be resolved rather than refused for its \
         characters, got {message:?}"
    );

    // And a resource id the request validator itself refuses never reaches the owning service
    // at all: its clause names the member of THIS request, not the name inside it.
    let (status, body) = emulator
        .call(
            "RegisterScalableTarget",
            json!({"ServiceNamespace": "dynamodb", "ResourceId": "table/or\u{1}ders",
                   "ScalableDimension": DIMENSION, "MinCapacity": 1, "MaxCapacity": 10}),
        )
        .await;
    assert_eq!(
        status, 400,
        "case \"a resource id outside its own expression\": expected HTTP 400, got {status} \
         {body:?}"
    );
    let message = error_message(&body);
    assert!(
        message.contains("at 'resourceId'") && !message.contains("at 'tableName'"),
        "case \"a resource id outside its own expression\": expected the request's own member to \
         be named, got {message:?}"
    );
}

#[tokio::test]
async fn a_forecast_resolves_the_scalable_target_before_the_policy_it_holds() {
    // A forecast is of a policy ON a scalable target, so the target is resolved first: an
    // identity nothing registered holds no policy of any type, and the refusal names the
    // resource the request asked for rather than a policy that could not have existed.
    const DIMENSION: &str = "ecs:service:DesiredCount";
    /// One hour, the forecast interval, which is a window the operation accepts.
    const INTERVAL: u64 = 3_600;

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("a clock after the epoch")
        .as_secs();
    let emulator = Emulator::empty();

    // The resource ids below name no registered target: one the emulator could register and one
    // it could not, so what the refusal reports is the identity the request named.
    for (case, resource_id) in [
        ("a service of a cluster", "service/web/orders"),
        ("another service of the same cluster", "service/web/catalog"),
    ] {
        let (status, body) = emulator
            .call(
                "GetPredictiveScalingForecast",
                json!({"ServiceNamespace": "ecs", "ResourceId": resource_id,
                       "ScalableDimension": DIMENSION, "PolicyName": "forecaster",
                       "StartTime": now, "EndTime": now + INTERVAL}),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {body:?}"
        );
        let expected = format!(
            "No scalable target with the name {resource_id} found. Verify the scalable target and \
             try again."
        );
        let message = error_message(&body);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }

    // With the target registered, the POLICY is what the same request cannot resolve, and the
    // refusal moves on to name it.
    let target = emulator.given_target(DIMENSION, 1, 20).await;
    let mut request = target.clone();
    request["PolicyName"] = json!("forecaster");
    request["StartTime"] = json!(now);
    request["EndTime"] = json!(now + INTERVAL);
    let (status, body) = emulator
        .call("GetPredictiveScalingForecast", request)
        .await;
    assert_eq!(
        status, 400,
        "case \"a registered target\": expected HTTP 400, got {status} {body:?}"
    );
    let message = error_message(&body);
    assert_eq!(
        message,
        "No predictive scaling policy with the name forecaster found. Verify the policy name and \
         try again.",
        "case \"a registered target\": expected the policy to be what cannot be resolved, got \
         {message:?}"
    );
}

#[tokio::test]
async fn the_same_request_with_a_legal_value_reaches_the_state_lookup() {
    // Nothing is registered, and no table exists: every row's request then reports the state
    // it found — a target or a policy that is not there, or a backing resource that is not —
    // rather than a broken member. That is the answer the rows above REPLACE, so the two
    // together show the expression is what intervened.
    let emulator = Emulator::empty();

    for row in ROWS {
        let case = row.case;
        let mut request = (row.rest)();
        // A value every one of the three declared expressions admits.
        request[row.member] = json!(match row.member {
            "ResourceId" => "table/orders",
            "RoleARN" => "arn:aws:iam::000000000000:role/aas",
            _ => "tracker",
        });
        let (status, body) = emulator.call(row.operation, request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the legal request to be answered from state, got {status} \
             {body:?}"
        );
        let message = error_message(&body);
        assert!(
            !message.contains("regular expression pattern"),
            "case {case:?}: expected no constraint clause for a legal value, got {message:?}"
        );
    }

    // And with its resource and its registration in place the legal request SUCCEEDS, so the
    // rows above are about the value rather than about requests this service never accepts.
    let emulator = Emulator::with_tables(&["orders"]).await;
    let mut registration = table_target();
    registration["MinCapacity"] = json!(1);
    registration["MaxCapacity"] = json!(10);
    let (status, body) = emulator
        .call("RegisterScalableTarget", registration)
        .await;
    assert_eq!(
        status, 200,
        "case \"a registration whose members are all legal\": expected 200, got {status} {body:?}"
    );
    let mut policy = tracking_policy();
    policy["PolicyName"] = json!("tracker");
    let (status, body) = emulator.call("PutScalingPolicy", policy).await;
    assert_eq!(
        status, 200,
        "case \"a policy whose name is legal\": expected 200, got {status} {body:?}"
    );
}
