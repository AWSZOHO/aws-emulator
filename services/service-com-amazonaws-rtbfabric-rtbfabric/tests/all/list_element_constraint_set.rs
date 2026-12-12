// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for how this service reports a constraint one ELEMENT of a list broke.
//!
//! The rule under test, which holds for every constrained list of every operation rather
//! than for the two a report cited: such a constraint is reported ONCE, at the member the
//! list sat at — never at the element, so neither the element's 1-based position nor the
//! `member` step reaches the message — and the requirement stated there is the ELEMENT
//! shape's WHOLE declared constraint set, nested inside
//! `Member must satisfy constraint: [ … ]`. One offending element breaking two of its
//! constraints, and two offending elements of one list, are therefore ONE validation error
//! about one member, which is also what the envelope's count states. The clauses of one
//! message are stated in the order of the member paths they name.
//!
//! The rows span what the rule generalises over: how many of an element's constraints
//! broke, how many elements offended, the constraint class the element shape declares
//! (`@length` at either end, `@pattern`, an enumerated value set), where the list sits (a
//! body member, a query parameter, a member of a structure that is itself an element of
//! another list) and which operation carries it. The two recorded cases — a `subnetIds`
//! element beside a bad `description` on `CreateRequesterGateway`, and a `dependsOn` entry
//! on `UpdateLinkModuleFlow` — are two rows of it.
//!
//! The clauses of one message are stated in two passes: every clause about a member the walk
//! reported directly, in the order the input shape declares those members and with a
//! member's `@pattern` ahead of its other requirements, then every clause stated at a
//! collection for a constraint its elements broke.
//!
//! The last rows are the other side of the rule: a constraint the LIST ITSELF broke (its own
//! `@length`) is about the member rather than about an element and keeps its own clause, and
//! a member of a STRUCTURE that is an element of a list keeps its own path and its own
//! clause.

use std::sync::Arc;

use bytes::Bytes;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde_json::{json, Value};
use service_com_amazonaws_rtbfabric_rtbfabric::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region the test signs for.
const REGION: &str = "us-west-2";

/// The modelled client error every input-constraint refusal of this service answers with
/// (`smithy_query(query="operation", operation="CreateRequesterGateway")`: `errors` carries
/// `ValidationException` at `httpError` 400).
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The element constraint sets this suite expects a clause to nest, each the whole set the
/// element shape declares, in the order AWS states one — the `@length` ceiling, its floor,
/// then the expression, then an enumerated value set — and with a `@pattern` quoted without
/// the whole-value anchors the model wraps it in.
///
/// From `smithy_query(query="shape", shape="SubnetIdList,SecurityGroupIdList,TagKeyList,\
/// FlowModuleNameList,ProtocolList")`.
const SUBNET_ID_SET: &str = concat!(
    "Member must satisfy constraint: [Member must have length less than or equal to 24, ",
    "Member must have length greater than or equal to 15, Member must satisfy regular ",
    r"expression pattern: subnet-\w{8,17}]"
);
const SECURITY_GROUP_ID_SET: &str = concat!(
    "Member must satisfy constraint: [Member must have length less than or equal to 43, ",
    "Member must have length greater than or equal to 11, Member must satisfy regular ",
    "expression pattern: sg-[0-9a-f]{8,40}]"
);
const TAG_KEY_SET: &str = concat!(
    "Member must satisfy constraint: [Member must have length less than or equal to 128, ",
    "Member must have length greater than or equal to 1, Member must satisfy regular ",
    r"expression pattern: (resourceArn|internalId|[a-zA-Z0-9+\-=._:/@]+)]"
);
const FLOW_MODULE_NAME_SET: &str = concat!(
    "Member must satisfy constraint: [Member must have length less than or equal to 255, ",
    "Member must have length greater than or equal to 0, Member must satisfy regular ",
    "expression pattern: [A-Za-z0-9 -]+]"
);
const PROTOCOL_SET: &str =
    "Member must satisfy constraint: [Member must satisfy enum value set: [HTTP, HTTPS]]";

/// The one emulated service, behind the same `MultiServiceRouter` the production router
/// assembles, so these calls take the real deserialize -> validate -> handle -> serialize
/// path and the refusal is the one the centralized walk renders.
struct Fabric {
    router: MultiServiceRouter,
}

impl Fabric {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// Send one restJson1 request and return `(status, parsed body)`.
    async fn send(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let bytes = match body {
            Some(body) => Bytes::from(serde_json::to_vec(&body).expect("serialize the body")),
            None => Bytes::new(),
        };
        let request = ::http::Request::builder()
            .method(method)
            .uri(format!("https://rtbfabric.{REGION}.amazonaws.com{path}"))
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/rtbfabric/aws4_request, \
                     SignedHeaders=host, Signature=00"
                ),
            )
            .body(bytes)
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }
}

fn text(body: &Value, member: &str) -> String {
    body[member].as_str().unwrap_or_default().to_string()
}

/// What a value becomes inside one path segment or one query value: the maintained
/// `percent-encoding` crate's escaping over everything an AWS SDK escapes there.
fn encoded(value: &str) -> String {
    utf8_percent_encode(value, NON_ALPHANUMERIC).to_string()
}

/// A `CreateRequesterGateway` body whose members all satisfy their modelled constraints,
/// which each row then breaks in exactly one place.
fn requester_body() -> Value {
    json!({
        "vpcId": "vpc-0123456789abcdef0",
        "subnetIds": ["subnet-0123456789abcdef0"],
        "securityGroupIds": ["sg-0123456789abcdef0"],
        "clientToken": "token-elements",
    })
}

/// A `CreateResponderGateway` body whose members all satisfy their modelled constraints.
fn responder_body() -> Value {
    json!({
        "vpcId": "vpc-0123456789abcdef0",
        "subnetIds": ["subnet-0123456789abcdef0"],
        "securityGroupIds": ["sg-0123456789abcdef0"],
        "port": 443,
        "protocol": "HTTPS",
        "clientToken": "token-responder",
    })
}

/// An `UpdateLinkModuleFlow` body carrying `modules`, with every other member well formed.
fn module_flow_body(modules: Value) -> Value {
    json!({
        "clientToken": "token-module-flow",
        "modules": modules,
    })
}

/// The path `UpdateLinkModuleFlow` is bound to, with labels inside their own constraints.
const MODULE_FLOW_PATH: &str = "/gateway/rtb-gw-abcdef/link/link-abcdef/module-flow";

/// One row: the call that breaks a constraint, and the whole `message` the refusal carries.
struct Row {
    name: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    message: String,
}

fn rows() -> Vec<Row> {
    // An element both shorter than the element shape's `@length` floor and outside its
    // `@pattern`: two of ONE element's constraints.
    let mut two_constraints = requester_body();
    two_constraints["subnetIds"] = json!(["subnet-0123456789abcdef0", "subnet-1"]);

    // The recorded case: that element beside a `description` outside its own `@pattern`.
    let mut with_description = two_constraints.clone();
    with_description["description"] = json!("not*allowed");

    // TWO offending elements of one list, breaking different constraints of the element
    // shape: one too short and off the expression, one past the ceiling and off it too.
    let mut two_elements = requester_body();
    two_elements["subnetIds"] = json!(["subnet-1", format!("subnet-{}", "a".repeat(30))]);

    // Another top-level list of the same operation, so the set a clause nests is the one the
    // member's own element shape declares.
    let mut bad_security_group = requester_body();
    bad_security_group["securityGroupIds"] = json!(["sg-0123456789abcdef0", "sg-xyz"]);

    // A list of an enumerated type, declared on a structure the input nests.
    let mut bad_protocol = responder_body();
    bad_protocol["listenerConfig"] = json!({ "protocols": ["FTP"] });

    // The list's OWN `@length` floor, which is about the member and not about an element.
    let mut empty_list = requester_body();
    empty_list["subnetIds"] = json!([]);

    // A member that broke TWO of its own requirements, beside another member and a list:
    // the clauses about the members come first, that member's expression ahead of its bound.
    let mut two_members_and_a_list = with_description.clone();
    two_members_and_a_list["vpcId"] = json!("vpc-1");

    vec![
        Row {
            name: "a list element and another member, as recorded",
            method: "POST",
            path: "/requester-gateway".to_string(),
            body: Some(with_description),
            message: format!(
                "2 validation errors detected: Value at 'description' failed to satisfy \
                 constraint: Member must satisfy regular expression pattern: \
                 {}; Value at 'subnetIds' failed to satisfy constraint: {SUBNET_ID_SET}",
                r"([\p{L}\p{Z}\p{N}_.:/=+\-@]*)"
            ),
        },
        Row {
            name: "two members and a list, the members first and a pattern before a bound",
            method: "POST",
            path: "/requester-gateway".to_string(),
            body: Some(two_members_and_a_list),
            message: format!(
                "4 validation errors detected: Value at 'vpcId' failed to satisfy constraint: \
                 Member must satisfy regular expression pattern: vpc-[a-f0-9]{{8,17}}; Value \
                 at 'vpcId' failed to satisfy constraint: Member must have length greater \
                 than or equal to 12; Value at 'description' failed to satisfy constraint: \
                 Member must satisfy regular expression pattern: {}; Value at 'subnetIds' \
                 failed to satisfy constraint: {SUBNET_ID_SET}",
                r"([\p{L}\p{Z}\p{N}_.:/=+\-@]*)"
            ),
        },
        Row {
            name: "one element breaking two of its shape's constraints",
            method: "POST",
            path: "/requester-gateway".to_string(),
            body: Some(two_constraints),
            message: format!(
                "1 validation error detected: Value at 'subnetIds' failed to satisfy \
                 constraint: {SUBNET_ID_SET}"
            ),
        },
        Row {
            name: "two offending elements of one list",
            method: "POST",
            path: "/requester-gateway".to_string(),
            body: Some(two_elements),
            message: format!(
                "1 validation error detected: Value at 'subnetIds' failed to satisfy \
                 constraint: {SUBNET_ID_SET}"
            ),
        },
        Row {
            name: "another top-level list of the same operation",
            method: "POST",
            path: "/requester-gateway".to_string(),
            body: Some(bad_security_group),
            message: format!(
                "1 validation error detected: Value at 'securityGroupIds' failed to satisfy \
                 constraint: {SECURITY_GROUP_ID_SET}"
            ),
        },
        Row {
            name: "a list carried as a query parameter, on another operation",
            method: "DELETE",
            path: format!(
                "/tags/{}?tagKeys={}",
                encoded("arn:aws:rtbfabric:us-west-2:123456789012:gateway/rtb-gw-abcdef"),
                encoded(&"k".repeat(129))
            ),
            body: None,
            message: format!(
                "1 validation error detected: Value at 'tagKeys' failed to satisfy \
                 constraint: {TAG_KEY_SET}"
            ),
        },
        Row {
            name: "a list on a structure that is itself an element, as recorded",
            method: "POST",
            path: MODULE_FLOW_PATH.to_string(),
            body: Some(module_flow_body(json!([
                { "name": "First" },
                { "name": "Second", "dependsOn": ["a".repeat(256)] },
            ]))),
            message: format!(
                "1 validation error detected: Value at 'modules.2.member.dependsOn' failed \
                 to satisfy constraint: {FLOW_MODULE_NAME_SET}"
            ),
        },
        Row {
            name: "a list of an enumerated type, on a structure the input nests",
            method: "POST",
            path: "/responder-gateway".to_string(),
            body: Some(bad_protocol),
            message: format!(
                "1 validation error detected: Value at 'listenerConfig.protocols' failed to \
                 satisfy constraint: {PROTOCOL_SET}"
            ),
        },
        Row {
            name: "the list's own length, which is not an element's constraint",
            method: "POST",
            path: "/requester-gateway".to_string(),
            body: Some(empty_list),
            message: "1 validation error detected: Value at 'subnetIds' failed to satisfy \
                      constraint: Member must have length greater than or equal to 1"
                .to_string(),
        },
        Row {
            name: "a member of a structure that is an element, which keeps its own path",
            method: "POST",
            path: MODULE_FLOW_PATH.to_string(),
            body: Some(module_flow_body(json!([
                { "name": "First" },
                { "name": "bad*name" },
            ]))),
            message: "1 validation error detected: Value at 'modules.2.member.name' failed \
                      to satisfy constraint: Member must satisfy regular expression pattern: \
                      [A-Za-z0-9 -]+"
                .to_string(),
        },
    ]
}

#[tokio::test]
async fn an_elements_constraint_is_reported_once_at_the_list_over_the_whole_element_set() {
    let fabric = Fabric::new();
    for row in rows() {
        let case = row.name;
        let (status, body) = fabric.send(row.method, &row.path, row.body).await;

        assert_eq!(
            status, 400,
            "case {case:?}: expected the modelled ValidationException status, got {status} {body:?}"
        );
        assert_eq!(
            text(&body, "__type"),
            VALIDATION_EXCEPTION,
            "case {case:?}: expected the modelled error code, got {:?}",
            body["__type"]
        );
        let stated = text(&body, "message");
        assert_eq!(
            stated, row.message,
            "case {case:?}: expected {:?}, got {stated:?}",
            row.message
        );
        assert!(
            !stated.contains(".member'"),
            "case {case:?}: expected no clause keyed at a list element, got {stated:?}"
        );
    }
}

/// The refusal persists nothing: a create whose list carried an offending element leaves no
/// gateway behind, and the same call with every element inside its shape's constraints is
/// accepted and reads back.
#[tokio::test]
async fn a_refused_create_persists_nothing_and_a_well_formed_list_round_trips() {
    let fabric = Fabric::new();

    let mut refused_body = requester_body();
    refused_body["subnetIds"] = json!(["subnet-1"]);
    let (status, refused) = fabric
        .send("POST", "/requester-gateway", Some(refused_body))
        .await;
    assert_eq!(
        status, 400,
        "expected the offending element to be refused, got {status} {refused:?}"
    );

    let (status, listed) = fabric.send("GET", "/requester-gateways", None).await;
    assert_eq!(
        status, 200,
        "expected ListRequesterGateways to answer 200, got {status} {listed:?}"
    );
    assert_eq!(
        listed["gatewayIds"],
        json!([]),
        "expected the refused create to have persisted no gateway, got {listed:?}"
    );

    let (status, created) = fabric
        .send("POST", "/requester-gateway", Some(requester_body()))
        .await;
    assert_eq!(
        status, 200,
        "expected the well-formed create to be accepted, got {status} {created:?}"
    );
    let gateway_id = text(&created, "gatewayId");
    let (status, read) = fabric
        .send("GET", &format!("/requester-gateway/{gateway_id}"), None)
        .await;
    assert_eq!(
        status, 200,
        "expected the reader to resolve {gateway_id:?}, got {status} {read:?}"
    );
    assert_eq!(
        read["subnetIds"],
        json!(["subnet-0123456789abcdef0"]),
        "expected the reader to answer the persisted subnetIds, got {read:?}"
    );
}
