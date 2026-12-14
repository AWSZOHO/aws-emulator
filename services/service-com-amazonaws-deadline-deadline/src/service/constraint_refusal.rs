// SPDX-License-Identifier: CC0-1.0

//! How this service states a refusal of a value its request carries in its BODY.
//!
//! # The rule
//!
//! A value outside a constraint the model declares is refused 400 `ValidationException`, and
//! this service validates a request in two places, each stating its own findings:
//!
//! * the values the request carries OUTSIDE the body — a path label, a query-string
//!   parameter — are checked as request PARAMETERS, and that refusal is counted and named
//!   ([`super::validation`]);
//! * the values it carries in its BODY are checked against the body's own schema, and that
//!   refusal is the schema validator's findings, in the bracketed list it renders them in,
//!   which is what this module states.
//!
//! Which half a violation belongs to is read off each operation's own input schema by this
//! service's front door ([`super`]), and every sentence of this half — and which class takes
//! which sentence — is the workspace's one home for them
//! (`service_common::validation_message::schema_finding` and the sentences beside it), so
//! nothing here words a finding itself.
//!
//! Two KINDS of finding go in that one list, and the kind is what decides the order —
//! everything the validator found wrong with the request first, everything it states about
//! ITSELF after:
//!
//! * one per rule a value broke. A required property the request left out is stated about the
//!   OBJECT that lacks it rather than about one member, naming every property of that object
//!   the request omitted as the schema spells them
//!   ([`::service_common::validation_message::missing_required_properties`]); every other
//!   class takes the sentence that layer states for it
//!   ([`::service_common::validation_message::schema_finding`]).
//! * one per distinct `format` attribute a property the request CARRIED declares and this
//!   validator implements no check for ([`unchecked_formats`]). It reports on the validator
//!   rather than on a value, so it refuses nothing on its own and names no member: a request
//!   nothing is wrong with is served whatever it carries.
//!
//! Nothing is re-validated and no envelope is rebuilt: the violations come from the
//! framework's own deserializer and constraint walk through the shared collecting walk the
//! door runs, and the status and the wire envelope come from the framework's refusal channel.
//! A refusal this layer has no wording for is left WHOLE to that channel rather than reported
//! half in this service's voice.

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::aws_smithy_schema::{Schema, ShapeType};
use ::aws_smithy_schema_server::constraints::path;
use ::service_common::validation::SubmittedEcho;
use ::service_common::validation_message::{
    absent_properties_finding, bracketed_findings, enclosing_object_path,
    format_attribute_not_supported, schema_finding,
};
use ::smithy_server_runtime::{Refused, Violation, ViolationKind};

/// The error code every constraint refusal of this service carries, which every operation of
/// it declares (`smithy_query(query="operation", operation="…")`).
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The JSON Schema `format` attribute a single-precision member of a request body declares.
///
/// A member whose model target is `smithy.api#Float` (`smithy_query(query="shape",
/// shape="Float")`) is published as `"type": "number", "format": "float"` in the request
/// schema this validator checks a body against, and it implements no check for that
/// attribute — so it states that about itself beside whatever else it found. The recordings
/// of this service show this attribute and no other, which is why no second one is stated
/// here.
///
/// `pub(crate)` so the budget plane's own validator states the same attribute
/// (`crate::state::budget_body_invalid`) rather than carrying a second copy of the sentence.
pub(crate) const FLOAT: &str = "float";

/// How this service's front door words a refused BODY: the JSON-schema layer's findings, as
/// the bracketed list that layer renders them in.
///
/// The [`BodyReport`](::service_common::front_door::BodyReport) of this service's front
/// door. Every sentence, and which class takes which sentence, is
/// `service_common::validation_message`; the echo each finding quotes is the value the caller
/// submitted, restored by the collecting walk the door ran. `None` for a refusal carrying a
/// class that layer states no finding about, which leaves the whole request to the layers
/// behind the door — so a caller never reads one layer's words around another's.
///
/// `req` and `input_schema` are what the second kind of finding needs: which properties the
/// request CARRIED, and which of them declare a `format` this validator does not implement.
pub fn body_findings(
    refused: &[(Violation, SubmittedEcho)],
    req: &RtRequest,
    input_schema: &'static Schema,
) -> Option<Refused> {
    if refused.is_empty() {
        return None;
    }
    let mut findings: Vec<String> = Vec::with_capacity(refused.len());
    // The objects whose absent properties have already been stated: a JSON Schema reports
    // every property one object lacks as ONE finding, so a second absent property of the
    // same object adds nothing to the list. Which properties that finding names, and how each
    // is spelled, is the shared rule
    // (`service_common::validation_message::absent_properties_finding`); the ORDER the
    // findings are interleaved in is this layer's.
    let violations: Vec<Violation> = refused
        .iter()
        .map(|(violation, _)| violation.clone())
        .collect();
    let mut stated_objects: Vec<&str> = Vec::new();
    for (violation, echo) in refused {
        if matches!(violation.kind, ViolationKind::MissingRequiredMember) {
            let object = enclosing_object_path(&violation.path);
            if stated_objects.contains(&object) {
                continue;
            }
            findings.push(absent_properties_finding(&violations, input_schema, object));
            stated_objects.push(object);
            continue;
        }
        findings.push(schema_finding(violation, echo)?);
    }
    findings.extend(
        unchecked_formats(req, input_schema)
            .into_iter()
            .map(format_attribute_not_supported),
    );
    Some(Refused {
        code: VALIDATION_EXCEPTION.to_string(),
        message: bracketed_findings(&findings),
    })
}

/// Every `format` attribute a property `req`'s body carried declares and this validator
/// implements no check for, each stated once and in the order the input schema declares the
/// properties.
///
/// A body this layer cannot read as a JSON object carries nothing it can report on, so it
/// contributes no finding of this kind: the findings about what was WRONG with the request
/// still stand on their own.
fn unchecked_formats(req: &RtRequest, input_schema: &'static Schema) -> Vec<&'static str> {
    let Some(bytes) = req.body().bytes() else {
        return Vec::new();
    };
    let Ok(::serde_json::Value::Object(carried)) =
        ::serde_json::from_slice::<::serde_json::Value>(bytes)
    else {
        return Vec::new();
    };
    let mut stated: Vec<&'static str> = Vec::new();
    for member in input_schema.members().iter().copied() {
        let Some(name) = member.member_name() else {
            continue;
        };
        if !::service_common::front_door::binds_to_body(input_schema, &path::member(name)) {
            continue;
        }
        let wire = member.json_name().map_or(name, |json| json.value());
        if !carried.contains_key(wire) {
            continue;
        }
        let Some(attribute) = unchecked_format(input_schema, member, name) else {
            continue;
        };
        if !stated.contains(&attribute) {
            stated.push(attribute);
        }
    }
    stated
}

/// The `format` attribute the schema of the body property `member` declares — in it or in the
/// shape it carries — and this validator implements no check for, or `None` for a property
/// that owes none.
///
/// A property whose own modelled type carries one owes it, read off the member's own schema.
/// A property that carries a STRUCTURE, a UNION or a LIST owes whatever the shape below it
/// declares, and codegen emits a member schema without its target's own members, so the
/// carried shape is named by the `(input shape, property)` pair that binds it
/// ([`carried_numeric_shapes`]) and the attribute is read off THAT shape's own members. The
/// attribute therefore follows the model in both halves: a member retyped, added or dropped
/// changes the finding with no second list to maintain.
fn unchecked_format(input_schema: &Schema, member: &Schema, name: &str) -> Option<&'static str> {
    if let Some(attribute) = numeric_format(member.shape_type()) {
        return Some(attribute);
    }
    let input = input_schema.shape_id().shape_name();
    carried_numeric_shapes()
        .into_iter()
        .filter(|(shape, property, _)| *shape == input && *property == name)
        .find_map(|(_, _, carried)| {
            carried
                .members()
                .iter()
                .copied()
                .find_map(|carried| numeric_format(carried.shape_type()))
        })
}

/// The `format` attribute a member declared with `shape_type` owes, or `None` for a type that
/// owes none.
///
/// Only the single-precision class is stated: a `float` is the one attribute every recording
/// of this service's request-schema layer shows, so no finding is invented for the other
/// numeric types the model declares.
fn numeric_format(shape_type: ShapeType) -> Option<&'static str> {
    match shape_type {
        ShapeType::Float => Some(FLOAT),
        _ => None,
    }
}

/// Every body property of this service whose own type carries no `format` attribute but whose
/// carried shape declares a member that does, as the `(input shape, property, carried shape)`
/// triple that binds it.
///
/// The SHAPE is named rather than the attribute, so which attribute the property owes is read
/// off that shape's own members ([`unchecked_format`]) rather than asserted here. One line per
/// pair is unavoidable: codegen emits a member schema WITHOUT its target's own members, so a
/// property that carries a structure, a union or a list cannot be descended from the input
/// schema alone, and nor can a collection be stepped through to its element — so the shape
/// named is the one whose MEMBERS carry the numeric value:
///
/// * `capabilities` carries `WorkerCapabilities`, whose `amounts` are
///   `WorkerAmountCapability{name, value: Float}` (`smithy_query(query="shape",
///   shape="WorkerCapabilities,WorkerAmountCapability")`) — bound by `UpdateWorker` alone,
///   because a registration does not advertise them (`smithy_query(query="operation",
///   operation="CreateWorker")`);
/// * a budget's action lists carry `BudgetActionToAdd`/`BudgetActionToRemove`, each with
///   `thresholdPercentage: ThresholdPercentage` (a `float`, `smithy_query(query="shape",
///   shape="BudgetActionToAdd,BudgetActionToRemove")`);
/// * `configuration` carries `FleetConfiguration`, whose
///   `customerManaged.workerCapabilities.customAmounts` are
///   `FleetAmountCapability{name, min: Float, max: Float}` (`smithy_query(query="shape",
///   shape="FleetConfiguration,CustomerManagedWorkerCapabilities")`);
/// * `updatedSessionActions` carries `UpdatedSessionActionInfo`, whose `progressPercent` is a
///   `float` (`smithy_query(query="shape", shape="UpdatedSessionActionInfo")`).
fn carried_numeric_shapes() -> [(&'static str, &'static str, &'static Schema); 7] {
    [
        (
            "UpdateWorkerRequest",
            "capabilities",
            crate::ops::types::WORKER_AMOUNT_CAPABILITY_SCHEMA,
        ),
        (
            "CreateBudgetRequest",
            "actions",
            crate::ops::types::BUDGET_ACTION_TO_ADD_SCHEMA,
        ),
        (
            "UpdateBudgetRequest",
            "actionsToAdd",
            crate::ops::types::BUDGET_ACTION_TO_ADD_SCHEMA,
        ),
        (
            "UpdateBudgetRequest",
            "actionsToRemove",
            crate::ops::types::BUDGET_ACTION_TO_REMOVE_SCHEMA,
        ),
        (
            "CreateFleetRequest",
            "configuration",
            crate::ops::types::FLEET_AMOUNT_CAPABILITY_SCHEMA,
        ),
        (
            "UpdateFleetRequest",
            "configuration",
            crate::ops::types::FLEET_AMOUNT_CAPABILITY_SCHEMA,
        ),
        (
            "UpdateWorkerScheduleRequest",
            "updatedSessionActions",
            crate::ops::types::UPDATED_SESSION_ACTION_INFO_SCHEMA,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::aws_smithy_schema_server::constraints::ViolationKind;
    use ::aws_smithy_types::body::SdkBody;
    use ::smithy_server_runtime::Operation;

    /// A request carrying `body` as its JSON body, which is what the second kind of finding
    /// is read from.
    fn request(body: ::serde_json::Value) -> RtRequest {
        RtRequest::new(SdkBody::from(body.to_string()))
    }

    /// A request carrying no body at all.
    fn bodiless() -> RtRequest {
        RtRequest::new(SdkBody::empty())
    }

    /// One violation of `kind` at `path`, holding `value`, with the echo the collecting walk
    /// would pair it with.
    fn refused(
        path: &str,
        kind: ViolationKind,
        value: Option<&str>,
    ) -> Vec<(Violation, SubmittedEcho)> {
        vec![one(path, kind, value)]
    }

    /// One `(violation, echo)` pair, as the collecting walk hands it over.
    fn one(path: &str, kind: ViolationKind, value: Option<&str>) -> (Violation, SubmittedEcho) {
        (
            Violation {
                path: path.to_string(),
                kind,
                value: value.map(str::to_string),
                sensitive: false,
            },
            match value {
                Some(value) => SubmittedEcho::Rendered(value.to_string()),
                None => SubmittedEcho::Absent,
            },
        )
    }

    /// The input schema of the operation named by `$op`, which is where the property names
    /// and types the findings are read off come from.
    macro_rules! input_schema {
        ($module:ident :: $operation:ident) => {
            <crate::ops::$module::$operation<::engine::InMemoryEngine> as Operation>::INPUT_SCHEMA
        };
    }

    /// A value the body carried outside its `@pattern` takes the schema layer's own sentence,
    /// inside its bracketed list — the same class the parameter layer words another way.
    #[test]
    fn a_body_pattern_violation_is_stated_by_the_schema_layer() {
        let stated = body_findings(
            &refused(
                "hostProperties.hostName",
                ViolationKind::Pattern("^[a-zA-Z0-9_\\.\\-]{0,255}$".to_string()),
                Some("render node 01"),
            ),
            &request(::serde_json::json!({"hostProperties": {"hostName": "render node 01"}})),
            input_schema!(update_worker::UpdateWorker),
        )
        .expect("the body layer states this refusal");
        assert_eq!(
            stated.message,
            "[ECMA 262 regex \"^[a-zA-Z0-9_\\.\\-]{0,255}$\" does not match input string \
             \"render node 01\"]",
            "expected the schema layer's pattern finding, got {stated:?}"
        );
    }

    /// A list past its `@length` maximum states the two counts, read from the summary the
    /// validating walk stores for a collection it length-checked.
    #[test]
    fn a_list_past_its_maximum_states_the_two_counts() {
        let stated = body_findings(
            &refused("identifiers", ViolationKind::MaxLength(10), Some("11 items")),
            &request(::serde_json::json!({"identifiers": []})),
            input_schema!(batch_get_job_entity::BatchGetJobEntity),
        )
        .expect("the body layer states this refusal");
        assert_eq!(
            stated.message,
            "[array is too long: must have at most 10 elements but instance has 11 elements]",
            "expected the schema layer's array finding, got {stated:?}"
        );
    }

    /// One row of the absent-property table: the case, the violations one request broke, and
    /// the whole message expected.
    type AbsentRow = (&'static str, Vec<(Violation, SubmittedEcho)>, &'static str);

    /// RULE: a required property the request left out is stated about the OBJECT that lacks
    /// it, naming every property of that object the request omitted — one finding for an
    /// object, whichever and however many of its properties are absent, and one per object.
    #[test]
    fn an_absent_required_property_is_stated_about_its_object() {
        let absent = |path: &str| one(path, ViolationKind::MissingRequiredMember, None);
        // (case, the violations one request broke, the whole message expected)
        let rows: [AbsentRow; 3] = [
            (
                "one absent property of the body",
                vec![absent("identityStoreId")],
                "[object has missing required properties ([\"identityStoreId\"])]",
            ),
            (
                "three absent properties of the body",
                vec![
                    absent("principalType"),
                    absent("identityStoreId"),
                    absent("membershipLevel"),
                ],
                "[object has missing required properties ([\"principalType\",\
                 \"identityStoreId\",\"membershipLevel\"])]",
            ),
            (
                "an absent property of a nested object, beside one of the body",
                vec![absent("identityStoreId"), absent("principal.someName")],
                "[object has missing required properties ([\"identityStoreId\"]), \
                 object has missing required properties ([\"someName\"])]",
            ),
        ];
        for (case, violations, expected) in rows {
            let stated = body_findings(
                &violations,
                &request(::serde_json::json!({})),
                input_schema!(associate_member_to_queue::AssociateMemberToQueue),
            )
            .unwrap_or_else(|| panic!("case {case:?}: must be refused"));
            assert_eq!(
                (stated.code.as_str(), stated.message.as_str()),
                (VALIDATION_EXCEPTION, expected),
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: the validator's statement about ITSELF is made for each distinct `format` a
    /// property the request CARRIED declares, after every finding about what is wrong with the
    /// request — and for no property the request left out.
    #[test]
    fn the_unchecked_format_is_stated_for_the_properties_the_request_carried() {
        let note = "format attribute \"float\" not supported";
        let amounts = ::serde_json::json!([
            {"name": "amount.worker.vcpu", "value": 4.0},
            {"name": "amount.worker.memory", "value": 8.0},
        ]);
        let refusal = refused(
            "hostProperties.hostName",
            ViolationKind::Pattern("^[a-zA-Z0-9_\\.\\-]{0,255}$".to_string()),
            Some("render node 01"),
        );
        let pattern_finding = "ECMA 262 regex \"^[a-zA-Z0-9_\\.\\-]{0,255}$\" does not match \
                               input string \"render node 01\"";
        // (case, the body the request carried, the whole message expected)
        let rows: [(&str, RtRequest, String); 4] = [
            (
                "a body carrying no numeric property at all",
                request(::serde_json::json!({"hostProperties": {"hostName": "render node 01"}})),
                format!("[{pattern_finding}]"),
            ),
            (
                "a body carrying a property whose shape declares a float",
                request(::serde_json::json!({
                    "hostProperties": {"hostName": "render node 01"},
                    "capabilities": {"amounts": amounts, "attributes": []},
                })),
                format!("[{pattern_finding}, {note}]"),
            ),
            (
                "a body the layer cannot read as an object",
                request(::serde_json::json!("not an object")),
                format!("[{pattern_finding}]"),
            ),
            (
                "a request carrying no body",
                bodiless(),
                format!("[{pattern_finding}]"),
            ),
        ];
        for (case, req, expected) in rows {
            let stated = body_findings(
                &refusal,
                &req,
                input_schema!(update_worker::UpdateWorker),
            )
            .unwrap_or_else(|| panic!("case {case:?}: must be refused"));
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: which properties owe the validator's statement follows the MODEL — a property
    /// whose own type is a `float`, and one whose carried shape declares one — and no other,
    /// over the operations that bind each kind.
    #[test]
    fn the_unchecked_format_follows_the_declared_type() {
        // (case, the input schema, the body carried, the attributes owed)
        let rows: [(&str, &'static Schema, ::serde_json::Value, Vec<&str>); 6] = [
            (
                "a float property of the body itself",
                input_schema!(update_budget::UpdateBudget),
                ::serde_json::json!({"approximateDollarLimit": 12.5}),
                vec![FLOAT],
            ),
            (
                "two carried properties owing the same attribute, stated once",
                input_schema!(update_budget::UpdateBudget),
                ::serde_json::json!({
                    "approximateDollarLimit": 12.5,
                    "actionsToAdd": [],
                    "actionsToRemove": [],
                }),
                vec![FLOAT],
            ),
            (
                "a list whose element declares a float",
                input_schema!(create_budget::CreateBudget),
                ::serde_json::json!({"actions": []}),
                vec![FLOAT],
            ),
            (
                "a union whose alternative declares a float",
                input_schema!(create_fleet::CreateFleet),
                ::serde_json::json!({"configuration": {}}),
                vec![FLOAT],
            ),
            (
                "a body whose every property is a string or an enum",
                input_schema!(associate_member_to_queue::AssociateMemberToQueue),
                ::serde_json::json!({
                    "principalType": "USER",
                    "identityStoreId": "d-0123456789",
                    "membershipLevel": "VIEWER",
                }),
                Vec::new(),
            ),
            (
                "an integer property, which no recording of this service states",
                input_schema!(create_limit::CreateLimit),
                ::serde_json::json!({"maxCount": 5}),
                Vec::new(),
            ),
        ];
        for (case, schema, body, expected) in rows {
            let found = unchecked_formats(&request(body), schema);
            assert_eq!(
                found, expected,
                "case {case:?}: expected {expected:?}, got {found:?}"
            );
        }
    }

    /// A class the schema layer states no finding about leaves the whole refusal to the
    /// framework's channel.
    #[test]
    fn an_unworded_class_is_declined() {
        let schema = input_schema!(update_worker::UpdateWorker);
        let withheld = vec![(
            Violation {
                path: "hostProperties.hostName".to_string(),
                kind: ViolationKind::Pattern("^[a-z]+$".to_string()),
                value: None,
                sensitive: true,
            },
            SubmittedEcho::Unrendered,
        )];
        assert!(
            body_findings(&withheld, &request(::serde_json::json!({})), schema).is_none(),
            "expected the body layer to decline a refusal whose value was withheld"
        );
        assert!(
            body_findings(&Vec::new(), &request(::serde_json::json!({})), schema).is_none(),
            "expected a refusal with no violation of this half to be declined"
        );
    }
}
