// SPDX-License-Identifier: CC0-1.0

//! The SPELLING this service's wire names a refused error class in.
//!
//! The rule under test: one modelled error shape has ONE spelling in this
//! service's shape discriminator — the shape's own NAME, which is what the
//! framework writes when a HANDLER raises that shape
//! (`OperationError::shape_name`, exposed by the generated shape as
//! `<Shape>::shape_name()`) — whichever layer answered the refusal and whichever
//! of the service's declared protocols carried the request. A client that
//! matches the discriminator literally must therefore see one class per modelled
//! error, never two.
//!
//! Three layers of this crate render a refusal, and each writes that
//! discriminator itself:
//!
//! * a HANDLER, through the framework's per-operation walk;
//! * the authorization gate in `Service::override_operation`, which answers the
//!   403 for a resource string naming no automation rule of this service;
//! * the two restatements rendered OUTSIDE that walk — `Service::override_refusal`
//!   for a value the modelled walk rejected, and the wrapper that restates a body
//!   this service's wire could not READ at all.
//!
//! So the rows differ along what the rule generalises over: the LAYER that
//! rendered the refusal, the modelled error SHAPE it names, the OPERATION, and
//! the PROTOCOL the request arrived in (`awsJson1_0` and `rpcv2Cbor`,
//! `smithy_query(query="service_info")`). Every row reads the discriminator
//! EXACTLY as the wire carries it — never reduced with `shape_named` first, which
//! is what lets two spellings of one class pass unnoticed.
//!
//! The classes themselves are the sibling suites' subject: which refusal each
//! input earns is pinned by [`crate::denial_in_every_wire_protocol`],
//! [`crate::unreadable_request_body`] and [`crate::organization_rule_scope_gate`].
//! Every case drives the service through the same
//! [`MultiServiceRouter`](smithy_server_runtime::MultiServiceRouter) the emulator
//! binary mounts.

use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizerautomation_computeoptimizerautomationservice::ops::types;
use smithy_server_runtime::MultiServiceRouter;

use crate::automation_rule_lifecycle::{call, emulator, minimal_rule, shape_named};
use crate::denial_in_every_wire_protocol::{cbor_dispatch, cbor_envelope};
use crate::organization_rule_scope_gate::{member_ids, organization_rule};
use crate::unreadable_request_body::{cbor_text_member, well_formed_rule_arn};

/// The modelled error shapes the rows name, each with the spelling this service's
/// wire carries for it.
///
/// The spelling is read off the shape's own accessor — the one the framework
/// writes into the discriminator for a handler-raised error of that shape — so
/// nothing here states a class by a literal of its own.
fn wire_class(shape: Shape) -> &'static str {
    match shape {
        Shape::AccessDenied => types::AccessDeniedException::shape_name(),
        Shape::InvalidParameterValue => types::InvalidParameterValueException::shape_name(),
        Shape::ResourceNotFound => types::ResourceNotFoundException::shape_name(),
    }
}

/// The schema of the same shape, which is the other half of its identity on the
/// wire: the renderer is handed both, and the two must name one shape.
fn wire_schema(shape: Shape) -> &'static aws_smithy_schema::Schema {
    match shape {
        Shape::AccessDenied => &types::SCHEMA_ACCESS_DENIED_EXCEPTION,
        Shape::InvalidParameterValue => &types::SCHEMA_INVALID_PARAMETER_VALUE_EXCEPTION,
        Shape::ResourceNotFound => &types::SCHEMA_RESOURCE_NOT_FOUND_EXCEPTION,
    }
}

/// A modelled error shape a row is refused under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// `@error("client")` at `@httpError(403)`
    /// (`smithy_query(query="shape",shape="AccessDeniedException")`).
    AccessDenied,
    /// `@error("client")` at `@httpError(400)`
    /// (`smithy_query(query="shape",shape="InvalidParameterValueException")`).
    InvalidParameterValue,
    /// `@error("client")` at `@httpError(404)`
    /// (`smithy_query(query="shape",shape="ResourceNotFoundException")`).
    ResourceNotFound,
}

/// A resource string that names no automation rule of this service at all, which
/// is what the authorization gate refuses.
const UNADDRESSED_RESOURCE: &str = "not-an-arn";

/// One row: the layer that renders the refusal, the request that earns it, and
/// the status and modelled shape it is answered under.
struct Row {
    case: &'static str,
    operation: &'static str,
    body: Value,
    status: u16,
    shape: Shape,
}

/// Every layer of this crate that writes the discriminator itself, over the
/// shapes and operations it answers for.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the authorization gate, on a rule operation",
            operation: "GetAutomationRule",
            body: json!({ "ruleArn": UNADDRESSED_RESOURCE }),
            status: 403,
            shape: Shape::AccessDenied,
        },
        Row {
            case: "the authorization gate, on a tagging operation",
            operation: "ListTagsForResource",
            body: json!({ "resourceArn": UNADDRESSED_RESOURCE }),
            status: 403,
            shape: Shape::AccessDenied,
        },
        Row {
            // The SAME modelled shape, raised inside a handler: an organization
            // rule scoped to an account no association covers.
            case: "a handler raising the same shape the gate answers",
            operation: "CreateAutomationRule",
            body: organization_rule("named-by-its-shape", Some(&member_ids(901, 1))),
            status: 403,
            shape: Shape::AccessDenied,
        },
        Row {
            case: "the restatement of a body the wire could not read",
            operation: "ListAccounts",
            body: json!({ "maxResults": "ten" }),
            status: 400,
            shape: Shape::InvalidParameterValue,
        },
        Row {
            case: "the pre-handler validation seam, on a value outside a bound",
            operation: "ListAccounts",
            body: json!({ "maxResults": 0 }),
            status: 400,
            shape: Shape::InvalidParameterValue,
        },
        Row {
            case: "the pre-handler validation seam, on an absent required member",
            operation: "CreateAutomationRule",
            body: json!({}),
            status: 400,
            shape: Shape::InvalidParameterValue,
        },
        Row {
            case: "a handler, past the gate, on a resource that does not exist",
            operation: "GetAutomationRule",
            body: json!({ "ruleArn": well_formed_rule_arn() }),
            status: 404,
            shape: Shape::ResourceNotFound,
        },
    ]
}

/// One row of the per-protocol table: a refusal a request carrying ONE text
/// member earns, which is the body both protocols can express identically.
struct TextRow {
    case: &'static str,
    operation: &'static str,
    member: &'static str,
    value: String,
    status: u16,
    shape: Shape,
}

/// The raw `__type` of one awsJson1_0 answer, exactly as the wire carries it.
fn awsjson_class(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Assert `named` is the one spelling this service's wire carries for `shape`.
fn assert_named_as_the_wire_names_it(named: &str, shape: Shape, case: &str) {
    let expected = wire_class(shape);
    assert_eq!(
        named, expected,
        "case {case:?}: expected the discriminator to name {expected:?}, got {named:?}"
    );
    // Read literally, with no namespace stripped: a client that matches the
    // whole value sees exactly the shape's name.
    assert_eq!(
        shape_named(named),
        named,
        "case {case:?}: expected the bare shape name, got {named:?}"
    );
}

/// Every layer names a modelled error shape the same way on the awsJson1_0 wire.
#[tokio::test]
async fn every_layer_names_a_modelled_error_shape_the_same_way() {
    let router = emulator();
    for row in rows() {
        let case = format!("{}: {}", row.operation, row.case);
        let (status, body) = call(&router, row.operation, &row.body).await;
        assert_eq!(
            status, row.status,
            "case {case:?}: expected HTTP {}, got {status} and {body}",
            row.status
        );
        assert_named_as_the_wire_names_it(&awsjson_class(&body), row.shape, &case);
    }
}

/// One request per protocol, for each layer whose refusal a one-member body
/// earns: the spelling does not depend on the wire the request arrived in.
///
/// A CBOR row sends the same single member as its awsJson counterpart, written
/// as CBOR text, so the only difference between the two is the codec.
#[tokio::test]
async fn the_spelling_does_not_depend_on_the_protocol() {
    let router = emulator();
    let rows: Vec<TextRow> = vec![
        TextRow {
            case: "the authorization gate",
            operation: "GetAutomationRule",
            member: "ruleArn",
            value: UNADDRESSED_RESOURCE.to_string(),
            status: 403,
            shape: Shape::AccessDenied,
        },
        TextRow {
            case: "the restatement of a body the wire could not read",
            operation: "ListAccounts",
            member: "maxResults",
            value: "ten".to_string(),
            status: 400,
            shape: Shape::InvalidParameterValue,
        },
        TextRow {
            case: "the pre-handler validation seam, on a value outside a pattern",
            operation: "ListAccounts",
            member: "nextToken",
            value: "not a token!".to_string(),
            status: 400,
            shape: Shape::InvalidParameterValue,
        },
        TextRow {
            case: "a handler, past the gate, on a resource that does not exist",
            operation: "GetAutomationRule",
            member: "ruleArn",
            value: well_formed_rule_arn(),
            status: 404,
            shape: Shape::ResourceNotFound,
        },
    ];

    for row in rows {
        let (case, operation, member, status, shape) =
            (row.case, row.operation, row.member, row.status, row.shape);
        let value = row.value.as_str();
        let json_case = format!("awsJson1_0/{operation}: {case}");
        let (json_status, json_body) = call(&router, operation, &json!({ member: value })).await;
        assert_eq!(
            json_status, status,
            "case {json_case:?}: expected HTTP {status}, got {json_status} and {json_body}"
        );
        let json_named = awsjson_class(&json_body);
        assert_named_as_the_wire_names_it(&json_named, shape, &json_case);

        let cbor_case = format!("rpcv2Cbor/{operation}: {case}");
        let (cbor_status, cbor_body) =
            cbor_dispatch(&router, operation, cbor_text_member(member, value)).await;
        assert_eq!(
            cbor_status, status,
            "case {cbor_case:?}: expected HTTP {status}, got {cbor_status} and {} bytes",
            cbor_body.len()
        );
        let (cbor_named, _) = cbor_envelope(&cbor_body);
        assert_named_as_the_wire_names_it(&cbor_named, shape, &cbor_case);
        assert_eq!(
            cbor_named, json_named,
            "case {cbor_case:?}: expected the class {json_named:?} the other protocol carries, \
             got {cbor_named:?}"
        );
    }
}

/// A create whose `ruleType` requires an organization configuration and carries
/// none: a rule the MODEL admits (the member is optional) and the HANDLER refuses,
/// so the refusal is a handler-raised `InvalidParameterValueException` rather than
/// one of the two pre-dispatch restatements.
fn organization_rule_without_its_configuration(name: &str) -> Value {
    let mut request = minimal_rule(name);
    request["ruleType"] = json!("OrganizationRule");
    request
}

/// One pair: a refusal taken before any handler ran, and a refusal of the SAME
/// modelled shape raised inside a handler.
struct Pair {
    shape: Shape,
    /// Which layer takes the first refusal — named, because the three
    /// pre-dispatch layers are distinct seams and a row must say which it drives.
    layer: &'static str,
    operation: &'static str,
    body: Value,
    /// The request a HANDLER refuses under `shape`, and the operation it is sent
    /// to.
    handler_operation: &'static str,
    handler_body: Value,
}

/// The claim each pre-dispatch site's own docs make: a refusal taken before any
/// handler ran is indistinguishable on the wire from the SAME modelled shape
/// raised inside a handler. Asserted by comparing the two discriminators
/// directly, rather than each against a constant.
///
/// All three pre-dispatch layers are paired against a handler: the authorization
/// gate, the unreadable-body restatement and the pre-handler validation seam.
#[tokio::test]
async fn a_pre_dispatch_refusal_and_a_handler_raised_one_name_one_class() {
    let router = emulator();
    let pairs: Vec<Pair> = vec![
        Pair {
            shape: Shape::AccessDenied,
            layer: "the authorization gate",
            operation: "GetAutomationRule",
            body: json!({ "ruleArn": UNADDRESSED_RESOURCE }),
            handler_operation: "CreateAutomationRule",
            handler_body: organization_rule(
                "indistinguishable-on-the-wire",
                Some(&member_ids(911, 1)),
            ),
        },
        Pair {
            shape: Shape::InvalidParameterValue,
            layer: "the restatement of a body the wire could not read",
            operation: "ListAccounts",
            body: json!({ "maxResults": "ten" }),
            handler_operation: "CreateAutomationRule",
            handler_body: organization_rule_without_its_configuration("named-by-the-handler"),
        },
        Pair {
            shape: Shape::InvalidParameterValue,
            layer: "the pre-handler validation seam",
            operation: "ListAccounts",
            body: json!({ "maxResults": 0 }),
            handler_operation: "CreateAutomationRule",
            handler_body: organization_rule_without_its_configuration("named-by-the-handler-too"),
        },
    ];

    for pair in pairs {
        let case = format!("{:?} from {}", pair.shape, pair.layer);
        let (_, before) = call(&router, pair.operation, &pair.body).await;
        let (_, raised) = call(&router, pair.handler_operation, &pair.handler_body).await;
        let before = awsjson_class(&before);
        let raised = awsjson_class(&raised);
        assert_eq!(
            before, raised,
            "case {case:?}: expected the refusal {} takes before any handler ran to name the \
             class {}'s handler answers, got {before:?} and {raised:?}",
            pair.operation, pair.handler_operation
        );
        assert_eq!(
            before,
            wire_class(pair.shape),
            "case {case:?}: expected both to name the modelled shape, got {before:?}"
        );
    }
}

/// The source of truth: the spelling each row expects is the shape's own name as
/// its SCHEMA carries it, and the schema is one this service's model declares.
///
/// The renderer is handed the schema and the class together, so a class that did
/// not come from the schema could name another shape entirely. A DRIFT GUARD, not
/// the suite's coverage: what the rule is actually asserted by are the wire
/// assertions in the tests above, which read the discriminator a request was
/// answered with.
#[test]
fn the_expected_spelling_is_the_modelled_shapes_own_name() {
    for shape in [
        Shape::AccessDenied,
        Shape::InvalidParameterValue,
        Shape::ResourceNotFound,
    ] {
        let case = format!("{shape:?}");
        let schema = wire_schema(shape);
        let named = wire_class(shape);
        assert_eq!(
            named,
            schema.shape_id().shape_name(),
            "case {case:?}: expected the schema's own shape name, got {named:?}"
        );
        assert_eq!(
            schema.shape_id().namespace(),
            "com.amazonaws.computeoptimizerautomation",
            "case {case:?}: expected a shape of this service's model, got {:?}",
            schema.shape_id().namespace()
        );
    }
}

/// A served request names no error class at all, so the rule above refuses
/// nothing a client sends correctly.
#[tokio::test]
async fn a_served_request_names_no_error_class() {
    let router: MultiServiceRouter = emulator();
    let (status, body) = call(&router, "ListAccounts", &json!({ "maxResults": 10 })).await;
    assert_eq!(
        status, 200,
        "case the served listing: expected HTTP 200, got {status} and {body}"
    );
    assert_eq!(
        awsjson_class(&body),
        "",
        "case the served listing: expected no error class, got {body}"
    );
}
