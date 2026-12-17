// SPDX-License-Identifier: CC0-1.0

//! End-to-end suite for WHERE a refusal about one entity of an authorization
//! request's `entities.entityList` says the fault is.
//!
//! The rule under test: a `ValidationException$fieldList` entry about a member
//! that lives inside one element of a list the request carries addresses that
//! element by its own 0-based position (RFC 6901), so the pointer names a member
//! the request body really has and a client can resolve it against the body it
//! sent. `entityList` is a list on the wire, so a refusal about an item's
//! `attributes`, `parents` or `tags` carries that item's position between the list
//! and the member.
//!
//! Every assertion goes over the wire through the same router the emulator binary
//! serves, reusing the harness in [`crate::harness`], and every reported pointer
//! is resolved against the request body that was sent — which is what "the path to
//! the specific element" means.
//!
//! WHICH elements can be refused at all is the second rule here: `entityList` is
//! keyed by `identifier`, so an element a later element with the same identifier
//! supersedes is not processed, and no bound on its members is weighed —
//! [`a_superseded_entity_element_is_not_processed_so_refuses_nothing`].
//!
//! The third rule is one level up, about the `entities` union itself: a refusal
//! about what the payload IS — that it is no Cedar entity store — names the ARM the
//! request carried, `entityList` or `cedarJson`, and never the union
//! [`a_payload_that_is_no_entity_store_is_refused_at_the_arm_that_carried_it`].

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{self, error_code, field_list};
use crate::is_authorized_with_token::{app_client, identity_source, sign_in, SignedIn};
use crate::repeated_entity_identifiers::answered_decision;

/// `MAX_COLLECTION_LEN` in `src/state/cedar.rs`: the most elements one collection
/// inside an authorization request's payload may carry.
const MAX_COLLECTION_LEN: usize = 1_000;

/// `MAX_VALUE_DEPTH` in `src/state/cedar.rs`: how deep one attribute or tag value
/// may nest.
const MAX_VALUE_DEPTH: usize = 32;

/// The entity type every item in this suite carries. It is a RESOURCE type, not a
/// principal one, so the SAME entity list is readable by the calls that take their
/// principal from a token — those carry no caller-supplied principal entities.
const ENTITY_TYPE: &str = "App::Photo";

/// One well-formed entity item identified by `id`, carrying nothing but its
/// identifier.
fn item(id: &str) -> Value {
    json!({ "identifier": { "entityType": ENTITY_TYPE, "entityId": id } })
}

/// `count` well-formed items, the one at position `at` additionally carrying
/// `member`.
fn items(count: usize, at: usize, member: &str, value: Value) -> Vec<Value> {
    let mut list: Vec<Value> = (0..count).map(|n| item(&format!("p{n}"))).collect();
    list[at][member] = value;
    list
}

/// A map of `len` attribute (or tag) values, each a string.
fn map_of(len: usize) -> Value {
    let mut map = serde_json::Map::new();
    for n in 0..len {
        map.insert(format!("a{n}"), json!({ "string": "x" }));
    }
    Value::Object(map)
}

/// A parent list of `len` DISTINCT parent identifiers — `ParentList` is
/// `@uniqueItems` (`smithy_query(query="shape", shape="ParentList")`), so repeats
/// would be refused at the boundary instead.
fn parents_of(len: usize) -> Value {
    Value::Array(
        (0..len)
            .map(|n| json!({ "entityType": "App::Album", "entityId": format!("album{n}") }))
            .collect(),
    )
}

/// An attribute (or tag) value nesting `levels` Cedar records deep.
fn nested_value(levels: usize) -> Value {
    let mut value = json!({ "string": "x" });
    for _ in 0..levels {
        value = json!({ "record": { "k": value } });
    }
    value
}

/// The reason this service states for a collection past the length bound.
fn too_many(len: usize) -> String {
    format!("it carries {len} elements, more than the {MAX_COLLECTION_LEN} allowed")
}

/// The reason this service states for a value past the depth bound.
fn too_deep() -> String {
    format!("the value nests more than {MAX_VALUE_DEPTH} levels deep")
}

/// One row: the entity list sent, the pointer the refusal must carry and the
/// reason it must state.
struct Case {
    /// What the row is about, named in every assertion.
    name: &'static str,
    /// The `entityList` the request carries, in the order it is sent.
    items: Vec<Value>,
    /// The JSON pointer the refusal must name.
    path: String,
    /// The reason text the refusal must state.
    reason: String,
}

/// Everything the four calls under test need: a store, and a signed-in identity
/// whose tokens the store's identity source accepts.
struct Fixture {
    router: MultiServiceRouter,
    store: String,
    member: SignedIn,
}

/// Seed [`Fixture`].
async fn fixture() -> Fixture {
    let router = harness::router();
    let pool = harness::user_pool(&router, "entity-list-pointer-pool").await;
    let client = app_client(&router, &pool, "entity-list-pointer-client").await;
    let member = sign_in(&router, &pool, &client, "alice", &[], &json!([])).await;
    let store = harness::store_with_validation_off(&router).await;
    identity_source(&router, &store, &pool, &[&client], None).await;
    Fixture {
        router,
        store,
        member,
    }
}

/// The four calls that read an `entities` member, each as `(operation, body)` for
/// the given entity list.
fn bodies(fixture: &Fixture, entity_list: &[Value]) -> Vec<(&'static str, Value)> {
    bodies_carrying(fixture, &json!({ "entityList": entity_list }))
}

/// The same four calls for an `entities` member in WHICHEVER arm `entities` is:
/// the member is a union, so a suite about which arm an answer names sends the arm
/// it means rather than only the modelled list.
fn bodies_carrying(fixture: &Fixture, entities: &Value) -> Vec<(&'static str, Value)> {
    let store = fixture.store.as_str();
    let entities = entities.clone();
    let action = json!({ "actionType": "App::Action", "actionId": "view" });
    let resource = json!({ "entityType": ENTITY_TYPE, "entityId": "p0" });
    let principal = json!({ "entityType": "App::User", "entityId": "alice" });
    let token = fixture.member.access_token.as_str();
    vec![
        (
            "IsAuthorized",
            json!({
                "policyStoreId": store,
                "principal": principal,
                "action": action,
                "resource": resource,
                "entities": entities,
            }),
        ),
        (
            "BatchIsAuthorized",
            json!({
                "policyStoreId": store,
                "requests": [{
                    "principal": principal,
                    "action": action,
                    "resource": resource,
                }],
                "entities": entities,
            }),
        ),
        (
            "IsAuthorizedWithToken",
            json!({
                "policyStoreId": store,
                "accessToken": token,
                "action": action,
                "resource": resource,
                "entities": entities,
            }),
        ),
        (
            "BatchIsAuthorizedWithToken",
            json!({
                "policyStoreId": store,
                "accessToken": token,
                "requests": [{ "action": action, "resource": resource }],
                "entities": entities,
            }),
        ),
    ]
}

/// RULE: a refusal about a member of ONE `entityList` item addresses that item by
/// its own 0-based position in the list — `/entities/entityList/<position>/<member>`
/// — so the pointer resolves against the request body the client sent.
///
/// The rows span which member of the item was refused (`attributes`, `parents`,
/// `tags`), which bound it broke (a collection's length, a value's nesting depth),
/// how long the list is, and which position the offending item sits at (the only
/// item, the second of two, the middle of four, the last of five, and one that
/// follows a repeated identifier — where the item's position in the REQUEST is
/// not its position in the entity store the list collapses onto). Every row is
/// sent to each of the four operations that read an `entities` member.
#[tokio::test]
async fn a_refusal_about_one_entity_names_that_entitys_position_in_the_list() {
    let fixture = fixture().await;

    let cases: Vec<Case> = vec![
        Case {
            name: "an over-long attribute map on the only item",
            items: items(
                1,
                0,
                "attributes",
                map_of(MAX_COLLECTION_LEN + 1),
            ),
            path: "/entities/entityList/0/attributes".to_string(),
            reason: too_many(MAX_COLLECTION_LEN + 1),
        },
        Case {
            name: "an over-long attribute map on the second of two items",
            items: items(2, 1, "attributes", map_of(MAX_COLLECTION_LEN + 1)),
            path: "/entities/entityList/1/attributes".to_string(),
            reason: too_many(MAX_COLLECTION_LEN + 1),
        },
        Case {
            name: "an over-long attribute map on the last of five items",
            items: items(5, 4, "attributes", map_of(MAX_COLLECTION_LEN + 2)),
            path: "/entities/entityList/4/attributes".to_string(),
            reason: too_many(MAX_COLLECTION_LEN + 2),
        },
        Case {
            name: "an attribute value nested past the depth bound, on the third of four items",
            items: items(
                4,
                2,
                "attributes",
                json!({ "deep": nested_value(MAX_VALUE_DEPTH + 2) }),
            ),
            path: "/entities/entityList/2/attributes".to_string(),
            reason: too_deep(),
        },
        Case {
            name: "an over-long parent list on the second of three items",
            items: items(3, 1, "parents", parents_of(MAX_COLLECTION_LEN + 1)),
            path: "/entities/entityList/1/parents".to_string(),
            reason: too_many(MAX_COLLECTION_LEN + 1),
        },
        Case {
            name: "an over-long tag map on the first of three items",
            items: items(3, 0, "tags", map_of(MAX_COLLECTION_LEN + 1)),
            path: "/entities/entityList/0/tags".to_string(),
            reason: too_many(MAX_COLLECTION_LEN + 1),
        },
        Case {
            name: "a tag value nested past the depth bound, on the second of two items",
            items: items(
                2,
                1,
                "tags",
                json!({ "deep": nested_value(MAX_VALUE_DEPTH + 2) }),
            ),
            path: "/entities/entityList/1/tags".to_string(),
            reason: too_deep(),
        },
        Case {
            name: "an over-long attribute map on an item following a repeated identifier",
            // The first two items name ONE identifier, so the entity store this
            // list collapses onto holds the offending item at position 1 — the
            // pointer still names where the REQUEST carries it.
            items: vec![
                item("same"),
                item("same"),
                {
                    let mut offending = item("other");
                    offending["attributes"] = map_of(MAX_COLLECTION_LEN + 1);
                    offending
                },
            ],
            path: "/entities/entityList/2/attributes".to_string(),
            reason: too_many(MAX_COLLECTION_LEN + 1),
        },
    ];

    for case in &cases {
        for (operation, body) in bodies(&fixture, &case.items) {
            let (status, answered) = harness::call(&fixture.router, operation, &body).await;
            let case_name = case.name;
            assert_eq!(
                status, 400,
                "case {case_name:?} on {operation}: expected HTTP 400, got {status} {answered}"
            );
            assert_eq!(
                error_code(&answered),
                "ValidationException",
                "case {case_name:?} on {operation}: expected the ValidationException code, \
                 got {answered}"
            );
            let fields = field_list(&answered);
            assert_eq!(
                fields.len(),
                1,
                "case {case_name:?} on {operation}: expected one fieldList entry, got {fields:?}"
            );
            let (reported_path, reported_reason) = &fields[0];
            assert_eq!(
                reported_path, &case.path,
                "case {case_name:?} on {operation}: expected the path {:?}, got {reported_path:?}",
                case.path
            );
            assert!(
                reported_reason.contains(&case.reason),
                "case {case_name:?} on {operation}: expected the reason to state {:?}, \
                 got {reported_reason:?}",
                case.reason
            );
            // The pointer is "the path to the specific element": resolved against
            // the body that was sent, it must land on a member that body has.
            assert!(
                body.pointer(reported_path).is_some(),
                "case {case_name:?} on {operation}: the reported path {reported_path:?} does \
                 not resolve against the request body that was sent"
            );
        }
    }
}

/// RULE (the same one, on the accepting side): an entity list whose items are all
/// inside the bounds is evaluated rather than refused, at every length and with
/// each of the three describable members populated — so the rows above are
/// refusals of the member they name and not of the list's shape.
#[tokio::test]
async fn an_entity_list_inside_the_bounds_is_evaluated_by_every_caller() {
    let fixture = fixture().await;

    let described = |id: &str| {
        let mut described = item(id);
        described["attributes"] = map_of(MAX_COLLECTION_LEN);
        described["parents"] = parents_of(2);
        described["tags"] = json!({ "deep": nested_value(MAX_VALUE_DEPTH - 2) });
        described
    };

    let accepted: Vec<(&str, Vec<Value>)> = vec![
        ("an empty list", vec![]),
        ("one item at the bounds", vec![described("p0")]),
        (
            "five items, the last at the bounds",
            vec![
                item("p0"),
                item("p1"),
                item("p2"),
                item("p3"),
                described("p4"),
            ],
        ),
    ];

    for (case, entity_list) in &accepted {
        for (operation, body) in bodies(&fixture, entity_list) {
            let (status, answered) = harness::call(&fixture.router, operation, &body).await;
            assert_eq!(
                status, 200,
                "case {case:?} on {operation}: a list inside the bounds must be evaluated, \
                 got {status} {answered}"
            );
        }
    }
}

/// Permit on an ATTRIBUTE of the RESOURCE entity, so which entity the list
/// collapses onto is readable in the ANSWER and not only in the status: the call
/// is allowed exactly when the entity the request's resource resolves to is the
/// one carrying the attribute.
const PERMIT_PUBLIC_RESOURCE: &str =
    "permit(principal, action, resource) when { resource has visibility && resource.visibility == \"public\" };";

/// The item [`PERMIT_PUBLIC_RESOURCE`] allows: `id` carrying `visibility`.
fn allowing(id: &str) -> Value {
    let mut allowing = item(id);
    allowing["attributes"] = json!({ "visibility": { "string": "public" } });
    allowing
}

/// One item of `id` whose `member` breaks a bound the conversion checks.
fn breaking(id: &str, member: &str, value: Value) -> Value {
    let mut breaking = item(id);
    breaking[member] = value;
    breaking
}

/// What one list must be answered with.
enum Answer {
    /// Evaluated, with the surviving entities deciding `ALLOW`.
    Allowed,
    /// Refused 400, naming this pointer for this reason.
    Refused {
        /// The pointer the one `fieldList` entry must carry.
        path: String,
        /// The reason that entry must state.
        reason: String,
    },
}

/// One row: the entity list sent and the answer it must get.
struct SupersededCase {
    /// What the row is about, named in every assertion.
    name: &'static str,
    /// The `entityList` the request carries, in the order it is sent.
    items: Vec<Value>,
    /// What the four callers must answer it.
    answer: Answer,
}

/// RULE: `entityList` is keyed by `identifier` and only the LAST element given for
/// an identifier is processed, so an element a later one supersedes takes no part
/// in the request: none of its members is converted and none of the bounds on them
/// is weighed, and a list whose surviving elements are all well formed is evaluated
/// however badly formed the elements they supersede are.
///
/// The rows span which member of the superseded element breaks a bound
/// (`attributes`, `parents`, `tags`), which bound it breaks (a collection's length,
/// a value's nesting depth), how many superseded elements break one, and where the
/// superseded element sits among elements naming other identifiers. The refusing
/// rows are the other side of the same rule: a bound broken by an element that IS
/// processed — the last one for its identifier, or the only one for its own — still
/// refuses the call and names that element's own position, even when a superseded
/// element in the same list breaks a different bound. Every row is sent to each of
/// the four operations that read an `entities` member.
#[tokio::test]
async fn a_superseded_entity_element_is_not_processed_so_refuses_nothing() {
    let fixture = fixture().await;
    harness::ok(
        &fixture.router,
        "CreatePolicy",
        &json!({
            "policyStoreId": fixture.store,
            "definition": { "static": { "statement": PERMIT_PUBLIC_RESOURCE } },
        }),
    )
    .await;

    let deep = || json!({ "deep": nested_value(MAX_VALUE_DEPTH + 2) });
    let cases: Vec<SupersededCase> = vec![
        SupersededCase {
            name: "an over-long attribute map on the element a later one supersedes",
            items: vec![
                breaking("p0", "attributes", map_of(MAX_COLLECTION_LEN + 1)),
                allowing("p0"),
            ],
            answer: Answer::Allowed,
        },
        SupersededCase {
            name: "an over-long parent list on a superseded element",
            items: vec![
                breaking("p0", "parents", parents_of(MAX_COLLECTION_LEN + 1)),
                allowing("p0"),
            ],
            answer: Answer::Allowed,
        },
        SupersededCase {
            name: "an over-long tag map on a superseded element",
            items: vec![
                breaking("p0", "tags", map_of(MAX_COLLECTION_LEN + 2)),
                allowing("p0"),
            ],
            answer: Answer::Allowed,
        },
        SupersededCase {
            name: "an attribute value nested past the depth bound on a superseded element",
            items: vec![breaking("p0", "attributes", deep()), allowing("p0")],
            answer: Answer::Allowed,
        },
        SupersededCase {
            name: "a tag value nested past the depth bound on a superseded element",
            items: vec![breaking("p0", "tags", deep()), allowing("p0")],
            answer: Answer::Allowed,
        },
        SupersededCase {
            name: "two superseded elements, each breaking a different bound",
            items: vec![
                breaking("p0", "attributes", map_of(MAX_COLLECTION_LEN + 1)),
                breaking("p0", "tags", deep()),
                allowing("p0"),
            ],
            answer: Answer::Allowed,
        },
        SupersededCase {
            name: "a superseded element between elements naming other identifiers",
            items: vec![
                item("p1"),
                breaking("p0", "attributes", map_of(MAX_COLLECTION_LEN + 1)),
                item("p2"),
                allowing("p0"),
            ],
            answer: Answer::Allowed,
        },
        SupersededCase {
            name: "the surviving element of a repeated identifier breaks the bound",
            items: vec![
                allowing("p0"),
                breaking("p0", "attributes", map_of(MAX_COLLECTION_LEN + 1)),
            ],
            answer: Answer::Refused {
                path: "/entities/entityList/1/attributes".to_string(),
                reason: too_many(MAX_COLLECTION_LEN + 1),
            },
        },
        SupersededCase {
            name: "a superseded element and the surviving element each break a bound",
            items: vec![
                breaking("p0", "tags", map_of(MAX_COLLECTION_LEN + 2)),
                breaking("p0", "parents", parents_of(MAX_COLLECTION_LEN + 1)),
            ],
            answer: Answer::Refused {
                path: "/entities/entityList/1/parents".to_string(),
                reason: too_many(MAX_COLLECTION_LEN + 1),
            },
        },
        SupersededCase {
            name: "a superseded element breaks a bound and another identifier's only \
                   element breaks one too",
            items: vec![
                breaking("p0", "attributes", map_of(MAX_COLLECTION_LEN + 2)),
                allowing("p0"),
                breaking("p1", "tags", deep()),
            ],
            answer: Answer::Refused {
                path: "/entities/entityList/2/tags".to_string(),
                reason: too_deep(),
            },
        },
    ];

    for case in &cases {
        for (operation, body) in bodies(&fixture, &case.items) {
            let (status, answered) = harness::call(&fixture.router, operation, &body).await;
            let name = case.name;
            match &case.answer {
                Answer::Allowed => {
                    assert_eq!(
                        status, 200,
                        "case {name:?} on {operation}: the superseded element must take no \
                         part in the request, got {status} {answered}"
                    );
                    let decision = answered_decision(operation, &answered);
                    assert_eq!(
                        decision, "ALLOW",
                        "case {name:?} on {operation}: expected the surviving element to \
                         decide ALLOW, got {decision:?} in {answered}"
                    );
                }
                Answer::Refused { path, reason } => {
                    assert_eq!(
                        status, 400,
                        "case {name:?} on {operation}: an element that IS processed broke a \
                         bound, so the call must be refused, got {status} {answered}"
                    );
                    assert_eq!(
                        error_code(&answered),
                        "ValidationException",
                        "case {name:?} on {operation}: expected the ValidationException code, \
                         got {answered}"
                    );
                    let fields = field_list(&answered);
                    assert_eq!(
                        fields.len(),
                        1,
                        "case {name:?} on {operation}: expected one fieldList entry, got \
                         {fields:?}"
                    );
                    let (reported_path, reported_reason) = &fields[0];
                    assert_eq!(
                        reported_path, path,
                        "case {name:?} on {operation}: expected the refusal to name the \
                         processed element at {path:?}, got {reported_path:?}"
                    );
                    assert!(
                        reported_reason.contains(reason),
                        "case {name:?} on {operation}: expected the reason to state \
                         {reason:?}, got {reported_reason:?}"
                    );
                }
            }
        }
    }
}

/// An entity type Cedar cannot read. `EntityType`'s modelled pattern is `^.*$`
/// (`smithy_query(query="shape", shape="EntityIdentifier")`), so a string outside
/// Cedar's entity-type grammar passes the boundary and reaches the point where the
/// entity store is built.
const UNREADABLE_ENTITY_TYPE: &str = "123 Not A Type";

/// One entity in Cedar's own entity-store JSON, the form the `cedarJson` arm
/// carries (`smithy_query(query="shape", shape="EntitiesDefinition")`, member
/// `cedarJson`).
fn cedar_entity(entity_type: &str, id: &str) -> Value {
    json!({
        "uid": { "type": entity_type, "id": id },
        "attrs": {},
        "parents": [],
    })
}

/// An `entities` member in the `cedarJson` arm, carrying `text` verbatim — the arm
/// is a STRING on the wire, so a payload that is no JSON at all is sent this way
/// too.
fn cedar_json(text: &str) -> Value {
    json!({ "cedarJson": text })
}

/// The same arm carrying `value` as its JSON text.
fn cedar_json_of(value: &Value) -> Value {
    cedar_json(&value.to_string())
}

/// One row: the `entities` member sent, the pointer the refusal must carry and the
/// reason it must state.
struct ArmCase {
    /// What the row is about, named in every assertion.
    name: &'static str,
    /// The `entities` member the request carries, in the arm it is sent in.
    entities: Value,
    /// The JSON pointer the refusal must name.
    path: &'static str,
    /// The reason text the refusal must state.
    reason: &'static str,
}

/// RULE: a refusal about what an authorization request's `entities` payload IS —
/// that it is no Cedar entity store — names the union ARM the request carried
/// (`/entities/cedarJson` or `/entities/entityList`), never the union itself: only
/// the arm the client wrote can be spelled that way, which is the same reading the
/// sibling union `context` is answered under. The arm travels with the payload from
/// the member that carried it into the evaluation, so WHEN the refusal is raised —
/// at the parse, before the evaluation, or while the entity store is built — does
/// not change the pointer, and the four operations that read an `entities` member
/// answer one and the same payload with one and the same pointer.
///
/// The rows span what the payload is instead of an entity store (a JSON object, a
/// JSON string, a number, an array of non-entities, text that is no JSON at all, a
/// list of entities Cedar cannot read) and which arm carried it, and every row is
/// sent to each of the four operations.
#[tokio::test]
async fn a_payload_that_is_no_entity_store_is_refused_at_the_arm_that_carried_it() {
    let fixture = fixture().await;

    let cases: Vec<ArmCase> = vec![
        ArmCase {
            name: "a cedarJson payload that is a JSON object",
            entities: cedar_json("{}"),
            path: "/entities/cedarJson",
            reason: "Cedar entity store",
        },
        ArmCase {
            name: "a cedarJson payload that is a JSON string",
            entities: cedar_json("\"an entity store\""),
            path: "/entities/cedarJson",
            reason: "Cedar entity store",
        },
        ArmCase {
            name: "a cedarJson payload that is a JSON number",
            entities: cedar_json("7"),
            path: "/entities/cedarJson",
            reason: "Cedar entity store",
        },
        ArmCase {
            name: "a cedarJson payload that is an array of numbers",
            entities: cedar_json("[1, 2]"),
            path: "/entities/cedarJson",
            reason: "Cedar entity store",
        },
        ArmCase {
            name: "a cedarJson payload that is not JSON at all",
            entities: cedar_json("{not json"),
            path: "/entities/cedarJson",
            reason: "it is not valid JSON",
        },
        ArmCase {
            name: "a cedarJson store whose entity type Cedar cannot read",
            entities: cedar_json_of(&json!([cedar_entity(UNREADABLE_ENTITY_TYPE, "r1")])),
            path: "/entities/cedarJson",
            reason: "Cedar entity store",
        },
        ArmCase {
            name: "an entityList item whose entity type Cedar cannot read",
            entities: json!({
                "entityList": [
                    { "identifier": { "entityType": UNREADABLE_ENTITY_TYPE, "entityId": "r1" } },
                ],
            }),
            path: "/entities/entityList",
            reason: "Cedar entity store",
        },
        ArmCase {
            name: "an entityList item whose parent's entity type Cedar cannot read",
            entities: json!({
                "entityList": [{
                    "identifier": { "entityType": ENTITY_TYPE, "entityId": "p0" },
                    "parents": [
                        { "entityType": UNREADABLE_ENTITY_TYPE, "entityId": "a1" },
                    ],
                }],
            }),
            path: "/entities/entityList",
            reason: "Cedar entity store",
        },
    ];

    for case in &cases {
        for (operation, body) in bodies_carrying(&fixture, &case.entities) {
            let (status, answered) = harness::call(&fixture.router, operation, &body).await;
            let name = case.name;
            let path = case.path;
            assert_eq!(
                status, 400,
                "case {name:?} on {operation}: expected HTTP 400, got {status} {answered}"
            );
            assert_eq!(
                error_code(&answered),
                "ValidationException",
                "case {name:?} on {operation}: expected the ValidationException code, got \
                 {answered}"
            );
            let fields = field_list(&answered);
            assert_eq!(
                fields.len(),
                1,
                "case {name:?} on {operation}: expected one fieldList entry, got {fields:?}"
            );
            let (reported_path, reported_reason) = &fields[0];
            assert_eq!(
                reported_path, path,
                "case {name:?} on {operation}: expected the refusal to name the arm the \
                 request carried, {path:?}, got {reported_path:?}"
            );
            assert!(
                reported_reason.contains(case.reason),
                "case {name:?} on {operation}: expected the reason to state {:?}, got \
                 {reported_reason:?}",
                case.reason
            );
            // The pointer is "the path to the specific element": resolved against
            // the body that was sent, it must land on a member that body has.
            assert!(
                body.pointer(reported_path).is_some(),
                "case {name:?} on {operation}: the reported path {reported_path:?} does not \
                 resolve against the request body that was sent"
            );
        }
    }
}

/// RULE (the accepting side of the same one): a `cedarJson` payload that IS a Cedar
/// entity store is evaluated rather than refused, so the rows above are refusals of
/// what the payload is and not of the arm that carried it.
#[tokio::test]
async fn a_cedar_json_entity_store_is_evaluated_by_every_caller() {
    let fixture = fixture().await;

    let accepted: Vec<(&str, Value)> = vec![
        ("an empty cedarJson store", cedar_json("[]")),
        (
            "a cedarJson store of one entity",
            cedar_json_of(&json!([cedar_entity(ENTITY_TYPE, "p0")])),
        ),
        (
            "a cedarJson store of three entities",
            cedar_json_of(&json!([
                cedar_entity(ENTITY_TYPE, "p0"),
                cedar_entity(ENTITY_TYPE, "p1"),
                cedar_entity("App::Album", "a1"),
            ])),
        ),
    ];

    for (case, entities) in &accepted {
        for (operation, body) in bodies_carrying(&fixture, entities) {
            let (status, answered) = harness::call(&fixture.router, operation, &body).await;
            assert_eq!(
                status, 200,
                "case {case:?} on {operation}: a Cedar entity store must be evaluated, got \
                 {status} {answered}"
            );
        }
    }
}

/// The ONE value grammar an entity's `attributes` and its Cedar `tags` are graded by.
///
/// The rule under test: **an entity's attribute values and its Cedar tag values are the same
/// Cedar value grammar, so one submitted value is converted and bounded identically whichever
/// of the two members carries it** — `AttributeValue` and `CedarTagValue` declare the same ten
/// arms over the same targets with the same constraints
/// (`smithy_query(query="shape", shape="AttributeValue,CedarTagValue")`), so the value a policy
/// sees, and the refusal an out-of-bounds value earns, cannot depend on which member it arrived
/// in.
///
/// Every row below is submitted TWICE — once as the resource entity's `attributes`, once as its
/// Cedar `tags` — over both the single-request and the batch authorization operation, and the
/// four answers are compared with each other as well as with the expectation. An arm, an escape
/// or a bound that held on one member and not on the other fails here.
///
/// What a row proves is that the value REACHED Cedar as the value it denotes and not as a record
/// that looks like one: the policy compares it to a Cedar literal of its own type (`ip(...)`,
/// `decimal(...)`, `datetime(...)`, `duration(...)`, an entity uid, a set, a record), the
/// matching value must be permitted with no evaluation error, and a DIFFERENT value of the same
/// arm must be denied — so no answer here can come from the value being ignored.
///
/// It sits beside the pointer rules above because it is the same `entityList` item's members
/// they are about, and it reads the bounds this suite already states
/// ([`MAX_VALUE_DEPTH`], [`MAX_COLLECTION_LEN`]) rather than a second copy of them.
mod one_value_grammar {
    use serde_json::{json, Value};
    use smithy_server_runtime::MultiServiceRouter;

    use crate::harness::{self, error_code, field_list};
    use crate::repeated_entity_identifiers::answered_decision;

    use super::{MAX_COLLECTION_LEN, MAX_VALUE_DEPTH};

    /// The entity type of the resource every request asks about, and its id. The entity list
    /// describes this entity, so the value under test is the one the policy reads.
    const RESOURCE_TYPE: &str = "App::Photo";
    const RESOURCE_ID: &str = "p0";

    /// The attribute (and tag) name the value under test is carried under.
    const VALUE_KEY: &str = "v";

    /// How a policy reads a value that arrived as an entity's `attributes`.
    const ATTRIBUTE_READ: &str = "resource.v";

    /// How a policy reads the same value when it arrived as an entity's Cedar `tags`: Cedar
    /// reads a tag through `getTag` rather than as an attribute, which is what makes the two
    /// stores below differ at all.
    const TAG_READ: &str = "resource.getTag(\"v\")";

    /// The two members of an entity item that carry a value of this grammar, each with how a
    /// policy reads a value that arrived in it.
    const MEMBERS: [(&str, &str); 2] = [("attributes", ATTRIBUTE_READ), ("tags", TAG_READ)];

    /// A policy store with validation `OFF` holding one permit: the value under test, read
    /// through `read`, equals the Cedar literal `expected`.
    async fn store_permitting(router: &MultiServiceRouter, read: &str, expected: &str) -> String {
        let store = harness::store_with_validation_off(router).await;
        let statement =
            format!("permit(principal, action, resource) when {{ {read} == {expected} }};");
        harness::ok(
            router,
            "CreatePolicy",
            &json!({
                "policyStoreId": store,
                "definition": { "static": { "statement": statement } },
            }),
        )
        .await;
        store
    }

    /// The entity list of one request: the resource entity, describing the value under test in
    /// `member` (`attributes` or `tags`).
    fn entities_carrying(member: &str, value: &Value) -> Value {
        json!({ "entityList": [{
            "identifier": { "entityType": RESOURCE_TYPE, "entityId": RESOURCE_ID },
            member: { VALUE_KEY: value },
        }] })
    }

    /// The two authorization operations that read a caller-supplied `entities` member without a
    /// token, each as `(operation, body)` for one store and one entity list.
    fn bodies(store: &str, entities: &Value) -> Vec<(&'static str, Value)> {
        let principal = json!({ "entityType": "App::User", "entityId": "alice" });
        let action = json!({ "actionType": "App::Action", "actionId": "view" });
        let resource = json!({ "entityType": RESOURCE_TYPE, "entityId": RESOURCE_ID });
        vec![
            (
                "IsAuthorized",
                json!({
                    "policyStoreId": store,
                    "principal": principal,
                    "action": action,
                    "resource": resource,
                    "entities": entities,
                }),
            ),
            (
                "BatchIsAuthorized",
                json!({
                    "policyStoreId": store,
                    "requests": [{
                        "principal": principal,
                        "action": action,
                        "resource": resource,
                    }],
                    "entities": entities,
                }),
            ),
        ]
    }

    /// The evaluation errors one answer reports, whichever operation answered.
    fn answered_errors(operation: &str, answered: &Value) -> Vec<Value> {
        let errors = if operation.starts_with("Batch") {
            &answered["results"][0]["errors"]
        } else {
            &answered["errors"]
        };
        errors.as_array().cloned().unwrap_or_default()
    }

    /// One row of the grammar: a value of one arm, a DIFFERENT value of the same arm, and the
    /// Cedar literal the permit compares either of them to.
    struct Row {
        /// Which arm of the value grammar the row is about, named in every assertion.
        name: &'static str,
        /// The value that must be permitted.
        value: Value,
        /// Another value of the same arm, which must be denied.
        other: Value,
        /// The Cedar expression the permit compares the value to.
        expected: &'static str,
    }

    /// Every arm of the value grammar both unions declare
    /// (`smithy_query(query="shape", shape="AttributeValue,CedarTagValue")` lists `boolean`,
    /// `entityIdentifier`, `long`, `string`, `set`, `record`, `ipaddr`, `decimal`, `datetime`
    /// and `duration` on each), plus one nested composition of them, with the Cedar literal each
    /// value denotes.
    fn rows() -> Vec<Row> {
        vec![
            Row {
                name: "a boolean",
                value: json!({ "boolean": true }),
                other: json!({ "boolean": false }),
                expected: "true",
            },
            Row {
                name: "a long",
                value: json!({ "long": 42 }),
                other: json!({ "long": -7 }),
                expected: "42",
            },
            Row {
                name: "a string",
                value: json!({ "string": "public" }),
                other: json!({ "string": "private" }),
                expected: "\"public\"",
            },
            Row {
                name: "a set",
                value: json!({ "set": [{ "long": 1 }, { "long": 2 }] }),
                other: json!({ "set": [{ "long": 1 }, { "long": 3 }] }),
                expected: "[1, 2]",
            },
            Row {
                name: "a record",
                value: json!({ "record": { "k": { "string": "v" } } }),
                other: json!({ "record": { "k": { "string": "w" } } }),
                expected: "{ k: \"v\" }",
            },
            Row {
                name: "an entity reference",
                value: json!({
                    "entityIdentifier": { "entityType": "App::User", "entityId": "alice" }
                }),
                other: json!({
                    "entityIdentifier": { "entityType": "App::User", "entityId": "bob" }
                }),
                expected: "App::User::\"alice\"",
            },
            Row {
                name: "an IP address",
                value: json!({ "ipaddr": "10.0.1.5" }),
                other: json!({ "ipaddr": "10.0.1.6" }),
                expected: "ip(\"10.0.1.5\")",
            },
            Row {
                name: "a decimal",
                value: json!({ "decimal": "1.5" }),
                other: json!({ "decimal": "2.5" }),
                expected: "decimal(\"1.5\")",
            },
            Row {
                name: "a datetime",
                value: json!({ "datetime": "2024-01-01T00:00:00Z" }),
                other: json!({ "datetime": "2025-06-01T00:00:00Z" }),
                expected: "datetime(\"2024-01-01T00:00:00Z\")",
            },
            Row {
                name: "a duration",
                value: json!({ "duration": "1h30m" }),
                other: json!({ "duration": "2h" }),
                expected: "duration(\"1h30m\")",
            },
            Row {
                name: "an extension value inside a record inside a set",
                value: json!({ "set": [{ "record": { "addr": { "ipaddr": "10.0.1.5" } } }] }),
                other: json!({ "set": [{ "record": { "addr": { "ipaddr": "10.0.1.6" } } }] }),
                expected: "[{ addr: ip(\"10.0.1.5\") }]",
            },
        ]
    }

    /// One answer, named by where it came from: the member the value was submitted in and the
    /// operation that answered.
    #[derive(Debug)]
    struct Answer {
        /// `attributes` or `tags`.
        member: &'static str,
        /// The operation that was called.
        operation: &'static str,
        /// What it answered — a decision, or a refusal's reason.
        answered: String,
    }

    /// RULE: one submitted value denotes the same Cedar value whichever of an entity item's two
    /// value-carrying members it arrived in — so every arm of the grammar, and every escape an
    /// arm needs, decides an authorization request the same way through `attributes` and through
    /// Cedar `tags`, on both operations that read a caller-supplied entity list.
    #[tokio::test]
    async fn one_value_grammar_decides_an_entitys_attributes_and_its_cedar_tags() {
        let router = harness::router();

        for row in rows() {
            let name = row.name;
            let mut stores: Vec<String> = Vec::new();
            for (_, read) in MEMBERS {
                stores.push(store_permitting(&router, read, row.expected).await);
            }
            for (value, expected) in [(&row.value, "ALLOW"), (&row.other, "DENY")] {
                let mut answers: Vec<Answer> = Vec::new();
                for ((member, _), store) in MEMBERS.into_iter().zip(&stores) {
                    let entities = entities_carrying(member, value);
                    for (operation, body) in bodies(store, &entities) {
                        let answered = harness::ok(&router, operation, &body).await;
                        let errors = answered_errors(operation, &answered);
                        assert!(
                            errors.is_empty(),
                            "case {name:?} as an entity's {member} on {operation} with {value}: \
                             expected the value to evaluate without error, got {errors:?}"
                        );
                        answers.push(Answer {
                            member,
                            operation,
                            answered: answered_decision(operation, &answered),
                        });
                    }
                }
                for answer in &answers {
                    assert_eq!(
                        answer.answered, expected,
                        "case {name:?} as an entity's {} on {} with {value}: expected \
                         {expected}, got {:?}",
                        answer.member, answer.operation, answer.answered
                    );
                }
                // The members are compared with EACH OTHER too: one grammar is one answer,
                // whichever member carried the value and whichever operation read it.
                assert!(
                    answers
                        .iter()
                        .all(|answer| answer.answered == answers[0].answered),
                    "case {name:?} with {value}: the two members answered differently - \
                     {answers:?}"
                );
            }
        }
    }

    /// A value nesting `levels` Cedar records deep, in the arm spelling both unions share.
    fn nested_value(levels: usize) -> Value {
        let mut value = json!({ "string": "x" });
        for _ in 0..levels {
            value = json!({ "record": { "k": value } });
        }
        value
    }

    /// A set of `len` long values.
    fn set_of(len: usize) -> Value {
        json!({ "set": (0..len).map(|n| json!({ "long": n })).collect::<Vec<Value>>() })
    }

    /// RULE (the refusing side of the same rule): a value past a bound of the grammar is refused
    /// identically whichever member carried it — the same status, the same error code and the
    /// same reason — with the pointer naming the member that carried it, so the client is
    /// pointed at the part of the body it really sent.
    #[tokio::test]
    async fn a_value_past_a_bound_is_refused_the_same_on_either_member() {
        let router = harness::router();
        let store = store_permitting(&router, ATTRIBUTE_READ, "\"public\"").await;

        let cases: Vec<(&str, Value, String)> = vec![
            (
                "a value nested past the depth bound",
                nested_value(MAX_VALUE_DEPTH + 2),
                format!("the value nests more than {MAX_VALUE_DEPTH} levels deep"),
            ),
            (
                "a set one element past the length bound",
                set_of(MAX_COLLECTION_LEN + 1),
                format!(
                    "it carries {} elements, more than the {MAX_COLLECTION_LEN} allowed",
                    MAX_COLLECTION_LEN + 1
                ),
            ),
        ];

        for (name, value, reason) in cases {
            let mut refusals: Vec<Answer> = Vec::new();
            for (member, _) in MEMBERS {
                for (operation, body) in bodies(&store, &entities_carrying(member, &value)) {
                    let (status, answered) = harness::call(&router, operation, &body).await;
                    assert_eq!(
                        status, 400,
                        "case {name:?} as an entity's {member} on {operation}: expected HTTP \
                         400, got {status} ({answered})"
                    );
                    assert_eq!(
                        error_code(&answered),
                        "ValidationException",
                        "case {name:?} as an entity's {member} on {operation}: expected the \
                         ValidationException code, got {answered}"
                    );
                    let fields = field_list(&answered);
                    assert_eq!(
                        fields.len(),
                        1,
                        "case {name:?} as an entity's {member} on {operation}: expected one \
                         fieldList entry, got {fields:?}"
                    );
                    let (path, message) = fields[0].clone();
                    assert_eq!(
                        path,
                        format!("/entities/entityList/0/{member}"),
                        "case {name:?} as an entity's {member} on {operation}: expected the \
                         pointer to name the member that carried the value, got {path:?}"
                    );
                    assert!(
                        body.pointer(&path).is_some(),
                        "case {name:?} as an entity's {member} on {operation}: the reported \
                         path {path:?} does not resolve against the request body that was sent"
                    );
                    assert!(
                        message.contains(&reason),
                        "case {name:?} as an entity's {member} on {operation}: expected the \
                         reason to state {reason:?}, got {message:?}"
                    );
                    refusals.push(Answer {
                        member,
                        operation,
                        answered: message,
                    });
                }
            }
            // Everything but the pointer's member is one rule's one answer, so the refusals are
            // compared with each other as well.
            assert!(
                refusals
                    .iter()
                    .all(|refusal| refusal.answered == refusals[0].answered),
                "case {name:?}: the members were refused with different reasons - {refusals:?}"
            );
        }
    }
}
