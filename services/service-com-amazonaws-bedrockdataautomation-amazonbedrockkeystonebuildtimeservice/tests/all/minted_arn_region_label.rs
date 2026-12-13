// SPDX-License-Identifier: CC0-1.0

//! The Region field of every ARN this service MINTS, whatever a caller signs for.
//!
//! THE RULE under test: the Region of a request is the Region field of the caller's SigV4
//! credential scope, which is arbitrary caller text, so every ARN this service mints carries
//! that value reduced to a Region LABEL — non-empty, at most
//! `service_common::arn::MAX_REGION_LENGTH` characters, composed only of `[a-z0-9-]`, which
//! is the form each `*Arn` `@pattern` states for the field — and the service's default Region
//! for anything else. A minted ARN therefore always stays inside the modelled pattern and its
//! `@length(..128)` bound, so the resource the create answered about stays ADDRESSABLE: every
//! operation that takes the ARN back binds it to a member carrying that same pattern, and an
//! ARN outside it would be refused by the framework's constraint walk before any handler ran,
//! stranding the record with its name reservation and its quota slot.
//!
//! The suites are TABLE-driven along what the rule generalises over: the credential-scope
//! Region (a label, a label at each published length bound, a value one past the bound, and
//! values outside the character class in several ways) crossed with the resource FAMILY each
//! create mints an ARN for (blueprint, DataAutomationProject, DataAutomationLibrary).

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_bedrockdataautomation_amazonbedrockkeystonebuildtimeservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{encode_label, string_at};

/// The Region an ARN of this service carries when the request's credential scope names
/// nothing this grammar admits (`state::DEFAULT_REGION`), spelled here so the rows below
/// state their expectation without reading it from the code under test.
const DEFAULT_REGION: &str = "us-east-1";

/// A SigV4 `Authorization` header for this service's signing name (`bedrock`, per
/// `OPERATIONS.md`); the creates read the Region out of its credential scope when minting an
/// ARN. The scope's Region field is passed through verbatim — the shared parser splits the
/// `Credential=` field on `/` and rejects only an EMPTY Region — which is what makes it
/// arbitrary caller text at the handler.
fn authorization(region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTKEY/20240101/{region}/bedrock/aws4_request, \
         SignedHeaders=host, Signature=0123456789abcdef"
    )
}

/// The emulator under test: one shared engine, one mounted service, request authentication
/// off so the suite signs nothing for real.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// Dispatch one request signed for `region` and return its status and decoded JSON body
/// (`Value::Null` for an empty body).
async fn call(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    uri: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "bedrock-data-automation.amazonaws.com")
        .header("content-type", "application/json")
        .header("authorization", authorization(region))
        .body(Bytes::from(
            serde_json::to_vec(body).expect("serializable body"),
        ))
        .expect("a valid test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let decoded = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, decoded)
}

/// One credential-scope Region and the Region an ARN minted for it has to carry.
struct Row {
    case: &'static str,
    /// The Region field the request's credential scope carries.
    signed: String,
    /// The Region field the minted ARN carries: the signed value when it is a Region
    /// label, and [`DEFAULT_REGION`] otherwise.
    expected: String,
}

/// The rows: the credential-scope Region values this suite spans.
///
/// Source of the grammar the expectations are written against:
/// `service_common::arn::region_label` — non-empty, at most
/// `service_common::arn::MAX_REGION_LENGTH` (20) characters, only `[a-z0-9-]` — which is the
/// Region field every `*Arn` `@pattern` of this service states (`[a-zA-Z0-9-]*` inside a
/// `@length(..128)` value, per `smithy_query(shape="Blueprint")`,
/// `smithy_query(shape="DataAutomationProject")` and
/// `smithy_query(shape="DataAutomationLibrary")`).
///
/// The labels include both published length bounds and one past the upper bound, and the
/// rejected values differ in HOW they leave the character class, not only in value.
fn rows() -> Vec<Row> {
    let label = |case: &'static str, signed: &str| Row {
        case,
        signed: signed.to_string(),
        expected: signed.to_string(),
    };
    let reduced = |case: &'static str, signed: String| Row {
        case,
        signed,
        expected: DEFAULT_REGION.to_string(),
    };
    vec![
        label("a-label", "ap-southeast-4"),
        label("another-partitions-label", "us-gov-west-1"),
        label("a-digit-only-label", "9"),
        // The length bounds of the grammar: one character, twenty characters, and
        // twenty-one — one past `MAX_REGION_LENGTH`.
        label("the-shortest-label", "a"),
        label("the-longest-label", "abcdefghij-klmnopqrs"),
        reduced("one-past-the-longest", "abcdefghij-klmnopqrst".to_string()),
        reduced("underscores", "us_east_1".to_string()),
        reduced("dots", "us.east.1".to_string()),
        reduced("uppercase", "US-EAST-1".to_string()),
        reduced("a-trailing-space", "us-east-1 ".to_string()),
        reduced("a-plus-sign", "us-east+1".to_string()),
        // Far past the `@length(max: 128)` of the ARN it would be interpolated into.
        reduced("two-hundred-characters", "a".repeat(200)),
    ]
}

/// One resource family of this service, as the create that mints its ARN and the read that
/// takes that ARN back.
struct Family {
    /// The create operation, for the case name.
    operation: &'static str,
    /// The member the created object carries its ARN in.
    arn_member: &'static str,
    /// The `@http` URI the create is bound to, and its success code.
    create_uri: &'static str,
    create_code: u16,
    /// The member of the create's output that holds the created object, or `""` when the
    /// create answers the ARN as a member of the output itself (`CreateDataAutomationLibrary`
    /// answers `libraryArn` and `status` and no structure).
    output_member: &'static str,
    /// The URI space the read binds the ARN into, as a prefix: the read is
    /// `POST <space>{arn-encoded}/`.
    read_space: &'static str,
    /// The member of the read's output that holds the object.
    read_member: &'static str,
    /// The ARN resource TYPE the family's ids live under.
    resource_type: &'static str,
}

/// The three families whose creates mint an ARN from the request's Region.
///
/// Source: `smithy_query(query="digest")` — `CreateBlueprint`,
/// `CreateDataAutomationProject` and `CreateDataAutomationLibrary` are the operations that
/// mint a resource ARN and answer it, each with the read of the same URI space beside it.
const FAMILIES: &[Family] = &[
    Family {
        operation: "CreateBlueprint",
        arn_member: "blueprintArn",
        create_uri: "/blueprints/",
        create_code: 201,
        output_member: "blueprint",
        read_space: "/blueprints/",
        read_member: "blueprint",
        resource_type: "blueprint",
    },
    Family {
        operation: "CreateDataAutomationProject",
        arn_member: "projectArn",
        create_uri: "/data-automation-projects/",
        create_code: 201,
        output_member: "",
        read_space: "/data-automation-projects/",
        read_member: "project",
        resource_type: "data-automation-project",
    },
    Family {
        operation: "CreateDataAutomationLibrary",
        arn_member: "libraryArn",
        create_uri: "/data-automation-libraries/",
        create_code: 201,
        output_member: "",
        read_space: "/data-automation-libraries/",
        read_member: "library",
        resource_type: "data-automation-library",
    },
];

/// A create body for `family`, naming the resource `name`: the members each create REQUIRES
/// and nothing else, so the case turns on the Region alone.
fn create_body(family: &Family, name: &str) -> Value {
    match family.arn_member {
        "blueprintArn" => json!({
            "blueprintName": name,
            "type": "DOCUMENT",
            "schema": r#"{"class":"invoice"}"#,
        }),
        "projectArn" => json!({
            "projectName": name,
            "standardOutputConfiguration": {},
        }),
        _ => json!({ "libraryName": name }),
    }
}

/// Assert `arn` is a resource ARN of this service in `expected_region` whose id is 12..36
/// characters of `[a-zA-Z0-9-]`, and which stays inside the `@length(..128)` bound every
/// `*Arn` shape of this service carries.
fn assert_arn_inside_the_pattern(arn: &str, family: &Family, expected_region: &str, case: &str) {
    assert!(
        arn.len() <= 128,
        "case {case:?}: {} is {} characters, over the modelled 128: {arn}",
        family.arn_member,
        arn.len()
    );
    let fields: Vec<&str> = arn.splitn(6, ':').collect();
    assert_eq!(
        fields.len(),
        6,
        "case {case:?}: {} has {} colon-separated fields, expected 6: {arn}",
        family.arn_member,
        fields.len()
    );
    assert_eq!(fields[0], "arn", "case {case:?}: ARN prefix, got {arn}");
    assert_eq!(fields[1], "aws", "case {case:?}: ARN partition, got {arn}");
    assert_eq!(fields[2], "bedrock", "case {case:?}: ARN service, got {arn}");
    assert_eq!(
        fields[3], expected_region,
        "case {case:?}: expected the ARN region {expected_region:?}, got {arn}"
    );
    assert!(
        !fields[3].is_empty()
            && fields[3].len() <= service_common::arn::MAX_REGION_LENGTH
            && fields[3]
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
        "case {case:?}: the ARN region must be a region label, got {:?} in {arn}",
        fields[3]
    );
    assert!(
        fields[4].len() == 12 && fields[4].bytes().all(|b| b.is_ascii_digit()),
        "case {case:?}: ARN account must be 12 digits, got {arn}"
    );
    let id = fields[5]
        .strip_prefix(&format!("{}/", family.resource_type))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: ARN resource must be {}/<id>, got {arn}",
                family.resource_type
            )
        });
    assert!(
        (12..=36).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'),
        "case {case:?}: ARN resource id must be 12..36 of [a-zA-Z0-9-], got {id:?}"
    );
}

/// RULE: whatever Region a caller signs for, every create mints an ARN whose Region field is
/// that value reduced to a Region label (the default Region for a value the grammar does not
/// admit), and the resource it names reads back — the ARN is one the modelled pattern admits,
/// so the read reaches the handler instead of being refused by the constraint walk.
#[tokio::test]
async fn a_minted_arn_carries_the_requests_region_as_a_label() {
    for family in FAMILIES {
        let router = emulator();
        for (index, row) in rows().into_iter().enumerate() {
            let case = format!("{} signed for {}", family.operation, row.case);
            let name = format!("arn_region_{index}");
            let (status, payload) = call(
                &router,
                &row.signed,
                "PUT",
                family.create_uri,
                &create_body(family, &name),
            )
            .await;
            assert_eq!(
                status, family.create_code,
                "case {case:?}: expected HTTP {}, got {status} with {payload:?}",
                family.create_code
            );
            let created = if family.output_member.is_empty() {
                payload.clone()
            } else {
                payload.get(family.output_member).cloned().unwrap_or_else(|| {
                    panic!("case {case:?}: no {} in {payload:?}", family.output_member)
                })
            };
            let arn = string_at(&created, family.arn_member, &case);
            assert_arn_inside_the_pattern(&arn, family, &row.expected, &case);

            // ADDRESSABLE: the ARN the create answered takes the record back. A value
            // outside the member's pattern would be refused 400 by the framework's
            // constraint walk, and the record would be unreachable for the life of the
            // store.
            let (status, read) = call(
                &router,
                &row.signed,
                "POST",
                &format!("{}{}/", family.read_space, encode_label(&arn)),
                &json!({}),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: the minted ARN {arn} must read back 200, got {status} with \
                 {read:?}"
            );
            let fetched = read
                .get(family.read_member)
                .cloned()
                .unwrap_or_else(|| panic!("case {case:?}: no {} in {read:?}", family.read_member));
            assert_eq!(
                string_at(&fetched, family.arn_member, &case),
                arn,
                "case {case:?}: the read must report the ARN the create minted: {fetched:?}"
            );
        }
    }
}

/// RULE, in its consequence for the store: a record created under ANY credential-scope
/// Region is releasable, so its name and its quota slot come back. A create whose ARN the
/// modelled pattern refused would keep both for the life of the process, and the name could
/// never be created again.
#[tokio::test]
async fn a_record_created_under_any_signed_region_can_be_deleted_and_recreated() {
    let router = emulator();

    for row in rows() {
        let case = format!("a blueprint signed for {}", row.case);
        let body = create_body(&FAMILIES[0], "releasable");
        let (status, payload) = call(&router, &row.signed, "PUT", "/blueprints/", &body).await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected CreateBlueprint 201, got {status} with {payload:?}"
        );
        let arn = string_at(
            payload
                .get("blueprint")
                .unwrap_or_else(|| panic!("case {case:?}: no blueprint in {payload:?}")),
            "blueprintArn",
            &case,
        );

        let (status, deleted) = call(
            &router,
            &row.signed,
            "DELETE",
            &format!("/blueprints/{}/", encode_label(&arn)),
            &json!({}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the minted ARN {arn} must delete 200, got {status} with {deleted:?}"
        );

        // The name reservation came back with the record: the next create under it is
        // accepted rather than answered as a conflict.
        let (status, recreated) = call(&router, &row.signed, "PUT", "/blueprints/", &body).await;
        assert_eq!(
            status, 201,
            "case {case:?}: the released name must be creatable again, got {status} with \
             {recreated:?}"
        );
        let arn = string_at(
            recreated
                .get("blueprint")
                .unwrap_or_else(|| panic!("case {case:?}: no blueprint in {recreated:?}")),
            "blueprintArn",
            &case,
        );
        let (status, deleted) = call(
            &router,
            &row.signed,
            "DELETE",
            &format!("/blueprints/{}/", encode_label(&arn)),
            &json!({}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the recreated blueprint must delete 200, got {status} with \
             {deleted:?}"
        );
    }
}
