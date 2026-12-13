// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the character class this service applies to a group name.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is
//! what a signed AWS SDK request observes.
//!
//! The rule under test: the class a refusal ADVERTISES for a member is the class the
//! request boundary APPLIED to it, so a value that class admits is served and a value it
//! does not is refused. For an investigation group name that class is the one this crate
//! declares (`smithy-model/local-additions.json`, documented in
//! `smithy-model/LOCAL-ADDITIONS.md`) and the one a recorded 400 `ValidationException`
//! quotes: the alphanumerics, the hyphen, the underscore, the three bracket pairs, the
//! period, the colon, the space, `!`, `?`, `@` and `;`, matched against the WHOLE value —
//! wider than the published snapshot's class
//! (`smithy_query(query="shape",shape="StringWithPatternAndLengthLimits")`:
//! `^[\-_A-Za-z0-9\[\]\(\)\{\}\.: ]+$`), which the snapshot carries for every READ of a
//! name as well.
//!
//! The rows differ along what the rule generalises over: which character of the class a
//! name is built from (each of the class's non-alphanumeric characters on its own, and
//! letters and digits), which character OUTSIDE the class a name carries, where that
//! character sits (so a name whose other characters are all admitted is still refused —
//! the class decides the whole value, not a run inside it), and the length bounds the same
//! member declares.

use std::sync::Arc;

use aws_smithy_schema::Schema;
use aws_smithy_schema_server::constraints::{LengthTrait, PatternTrait};
use serde_json::{json, Value};
use service_com_amazonaws_aiops_aiops::ops::types::CREATE_INVESTIGATION_GROUP_INPUT_SCHEMA;
use service_com_amazonaws_aiops_aiops::state;
use smithy_server_runtime::{MultiServiceRouter, ViolationKind};

/// A role ARN that satisfies the modelled `RoleArn` (len 20..2048, `^arn:.*$`).
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/AIOpsAssistantRole";

/// The Region every request below signs for. Each case runs against an emulator of its
/// own, because an account holds one investigation group per Region.
const REGION: &str = "us-west-2";

/// The expression this service DECLARES for a group name, and so applies to it: the
/// snapshot's class plus `!`, `?`, `@` and `;`, anchored because the class decides the
/// whole value (`smithy-model/local-additions.json`).
const DECLARED_NAME_CLASS: &str = r"^[\-_A-Za-z0-9\[\]\(\)\{\}\.:!?@; ]+$";

/// The same expression as a refusal advertises it: the anchors a model spells a
/// whole-value match with are not part of the expression a value has to satisfy, so the
/// service's clauses quote the class without them — the form a recorded 400
/// `ValidationException` for this member carries.
const REPORTED_NAME_CLASS: &str = r"[\-_A-Za-z0-9\[\]\(\)\{\}\.:!?@; ]+";

/// The error code a refused input is reported with
/// (`smithy_query(query="shape",shape="ValidationException")`: `@httpError 400`).
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// One emulator with an empty store, mounted exactly as the router mounts it.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_aiops_aiops::EmulatedService::new(
        engine,
    ));
    router
}

/// A request signed for `aiops` in [`REGION`], the signal the router routes on.
fn request(method: &str, uri: &str, body: Option<&Value>) -> http::Request<bytes::Bytes> {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("aiops.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDAIOPSTEST/20260101/{REGION}/aiops/aws4_request, \
                 SignedHeaders=host, Signature=0000"
            ),
        );
    let payload = match body {
        Some(value) => {
            builder = builder.header("content-type", "application/json");
            bytes::Bytes::from(serde_json::to_vec(value).expect("serialize the request body"))
        }
        None => bytes::Bytes::new(),
    };
    builder.body(payload).expect("a well-formed test request")
}

/// Status and parsed body of one call. An empty body reads as `Value::Null`, and the
/// framework's `x-amzn-errortype` header is folded into `__type` so one accessor reads
/// either.
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let response = router.dispatch(request(method, uri, body)).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let raw = response.into_body();
    let mut parsed: Value = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
    };
    if let (Some(error_type), Value::Object(map)) = (error_type, &mut parsed) {
        map.entry("__type")
            .or_insert_with(|| Value::String(error_type));
    }
    (status, parsed)
}

/// `CreateInvestigationGroup` with `name` and nothing else optional.
async fn create(router: &MultiServiceRouter, name: &str) -> (u16, Value) {
    call(
        router,
        "POST",
        "/investigationGroups",
        Some(&json!({ "name": name, "roleArn": ROLE_ARN })),
    )
    .await
}

/// `GetInvestigationGroup` addressed by the ARN a create answered with.
async fn get_group(router: &MultiServiceRouter, arn: &str) -> (u16, Value) {
    call(
        router,
        "GET",
        &format!("/investigationGroups/{}", urlencode(arn)),
        None,
    )
    .await
}

/// How many groups `ListInvestigationGroups` reports.
async fn listed_groups(router: &MultiServiceRouter) -> usize {
    let (status, body) = call(router, "GET", "/investigationGroups", None).await;
    assert_eq!(status, 200, "the listing must answer 200, got {body:?}");
    body.get("investigationGroups")
        .and_then(Value::as_array)
        .map_or(0, Vec::len)
}

/// The modelled error shape a failed call reported.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        // An error `__type` may be namespaced (`com.amazonaws.aiops#Foo`).
        .rsplit('#')
        .next()
        .unwrap_or("<no __type>")
        .to_string()
}

/// The `message` a failed call carried.
fn message(body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Percent-encode everything a URI component may not carry literally — what an SDK does
/// for a non-greedy `@httpLabel` path segment.
fn urlencode(value: &str) -> String {
    value
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            other => format!("%{other:02X}"),
        })
        .collect()
}

/// The generated schema of one member of `input` — the lookup the boundary walk makes.
fn member_schema<'a>(input: &'a Schema, member: &str) -> Option<&'a Schema> {
    input
        .members()
        .iter()
        .copied()
        .find(|candidate| candidate.member_name() == Some(member))
}

/// The `@pattern` expression the generated input schema carries for one member: the same
/// trait map the boundary walk reads, so what this answers is what was APPLIED.
fn declared_member_pattern(input: &Schema, member: &str) -> Option<&'static str> {
    let declared = member_schema(input, member)?
        .traits()?
        .get(&PatternTrait::TRAIT_ID)?;
    Some(declared.as_any().downcast_ref::<PatternTrait>()?.regex)
}

/// The `@length` bounds the generated input schema carries for one member.
fn declared_member_length(input: &Schema, member: &str) -> Option<(Option<i64>, Option<i64>)> {
    let declared = member_schema(input, member)?
        .traits()?
        .get(&LengthTrait::TRAIT_ID)?;
    let length = declared.as_any().downcast_ref::<LengthTrait>()?;
    Some((length.min, length.max))
}

/// The message a refusal of `name` must carry: the service's own envelope over one clause
/// naming the member and the class it had to satisfy, with no value in it.
fn name_pattern_refusal() -> String {
    state::validation_message(
        "name",
        &format!("Member must satisfy regular expression pattern: {REPORTED_NAME_CLASS}"),
    )
}

/// The characters the applied class admits beside the alphanumerics, each on its own row
/// below — read off the class this crate declares for the member rather than invented
/// here, and spanning every one of them so a class narrowed by one character fails the row
/// naming it.
const ADMITTED_CHARACTERS: &[(&str, char)] = &[
    ("the hyphen", '-'),
    ("the underscore", '_'),
    ("the opening square bracket", '['),
    ("the closing square bracket", ']'),
    ("the opening parenthesis", '('),
    ("the closing parenthesis", ')'),
    ("the opening brace", '{'),
    ("the closing brace", '}'),
    ("the period", '.'),
    ("the colon", ':'),
    ("the space", ' '),
    ("the exclamation mark", '!'),
    ("the question mark", '?'),
    ("the at sign", '@'),
    ("the semicolon", ';'),
    ("a lowercase letter", 'a'),
    ("an uppercase letter", 'Z'),
    ("a digit", '9'),
];

/// Characters OUTSIDE the applied class, one per row: the neighbours of its punctuation a
/// caller is most likely to try. None of them appears in the class above.
const REFUSED_CHARACTERS: &[(&str, char)] = &[
    ("the number sign", '#'),
    ("the asterisk", '*'),
    ("the solidus", '/'),
    ("the tilde", '~'),
    ("the comma", ','),
    ("the percent sign", '%'),
    ("the plus sign", '+'),
    ("the equals sign", '='),
    ("the ampersand", '&'),
    ("the vertical bar", '|'),
    ("the apostrophe", '\''),
    ("the dollar sign", '$'),
];

/// The class the boundary APPLIES is the class a clause ADVERTISES: one declaration, read
/// by both halves.
#[tokio::test]
async fn the_class_a_refusal_advertises_is_the_class_the_boundary_applied() {
    let declared = declared_member_pattern(CREATE_INVESTIGATION_GROUP_INPUT_SCHEMA, "name");
    assert_eq!(
        declared,
        Some(DECLARED_NAME_CLASS),
        "the class the boundary applies to 'name' must be the one this crate declares"
    );

    let reported = state::applied_pattern(DECLARED_NAME_CLASS);
    assert_eq!(
        reported, REPORTED_NAME_CLASS,
        "case {:?}: expected {REPORTED_NAME_CLASS:?}, got {reported:?}",
        "the class a clause quotes"
    );
}

/// Every character the applied class admits is admitted on the wire, and every neighbour
/// of the class is refused — the same expression deciding both.
#[tokio::test]
async fn each_character_of_the_applied_class_decides_a_name() {
    for (case, character) in ADMITTED_CHARACTERS {
        let router = emulator();
        // A name of that character alone, so the row turns on nothing else.
        let name = String::from(*character).repeat(3);
        let (status, body) = create(&router, &name).await;
        assert_eq!(
            status, 201,
            "case {case:?} ({name:?}): expected 201, got {status} / {body:?}"
        );
    }

    for (case, character) in REFUSED_CHARACTERS {
        let router = emulator();
        // The character sits INSIDE a run the class admits, so only the whole-value
        // reading of the class refuses this name.
        let name = format!("ops-group{character}1");
        let (status, body) = create(&router, &name).await;
        let answered = message(&body);
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, VALIDATION_EXCEPTION),
            "case {case:?} ({name:?}): expected 400 {VALIDATION_EXCEPTION}, \
             got {status} / {body:?}"
        );
        assert_eq!(
            answered,
            name_pattern_refusal(),
            "case {case:?} ({name:?}): expected {:?}, got {answered:?}",
            name_pattern_refusal()
        );
        assert!(
            !answered.contains(&name),
            "case {case:?} ({name:?}): the clause must not echo the refused value, \
             got {answered:?}"
        );
        assert_eq!(
            listed_groups(&router).await,
            0,
            "case {case:?} ({name:?}): a refused create must mint no group"
        );
    }
}

/// A name the applied class admits is STORED: the create answers 201 and the group reports
/// that name back through its own reader.
#[tokio::test]
async fn a_name_the_applied_class_admits_is_created_and_read_back() {
    // Rows: the four characters the published snapshot leaves out, one each and all
    // together; a name drawn from the snapshot's own class; the shortest name the length
    // bound admits; and a name carrying every character of the applied class at once.
    let whole_class: String = ADMITTED_CHARACTERS
        .iter()
        .map(|(_, character)| *character)
        .collect();
    let cases: Vec<(&str, String)> = vec![
        ("an exclamation mark", "My Group!".to_string()),
        ("a question mark", "who-broke-prod?".to_string()),
        ("an at sign", "team@ops".to_string()),
        ("a semicolon", "alpha;beta".to_string()),
        ("all four at once", "ops!? team@now;".to_string()),
        (
            "only characters the snapshot's class admits",
            "Group-1_[a](b){c}.d: e".to_string(),
        ),
        ("the shortest name the bounds admit", "a".to_string()),
        ("every character of the class", whole_class),
    ];

    for (case, name) in cases {
        let router = emulator();
        let (status, created) = create(&router, &name).await;
        assert_eq!(
            status, 201,
            "case {case:?} ({name:?}): expected 201, got {status} / {created:?}"
        );
        let arn = created
            .get("arn")
            .and_then(Value::as_str)
            .unwrap_or_else(|| {
                panic!("case {case:?} ({name:?}): the create answered no arn, got {created:?}")
            })
            .to_string();

        let (status, group) = get_group(&router, &arn).await;
        assert_eq!(
            (status, group.get("name").and_then(Value::as_str)),
            (200, Some(name.as_str())),
            "case {case:?} ({name:?}): the stored group must report the name it was \
             created with, got {status} / {group:?}"
        );
        assert_eq!(
            listed_groups(&router).await,
            1,
            "case {case:?} ({name:?}): the created group must be the one the listing reports"
        );
    }
}

/// The length bounds the same member declares still decide a name, at each published bound
/// and one past it — widening the class changed how long a name may be by nothing.
#[tokio::test]
async fn the_declared_length_bounds_still_decide_a_name() {
    let (min, max) = declared_member_length(CREATE_INVESTIGATION_GROUP_INPUT_SCHEMA, "name")
        .expect("the name member declares @length");
    let min = usize::try_from(min.expect("a declared minimum")).expect("a positive minimum");
    let max = usize::try_from(max.expect("a declared maximum")).expect("a positive maximum");

    // Rows: each published bound, and one character past it at either end. Every name is
    // drawn from a character the class admits, so only the bound is in question. A name
    // one character under the minimum is empty, which the class refuses as well — hence a
    // refused row states the BOUND's own requirement among its clauses rather than being
    // the whole message.
    let min_requirement = state::requirement_text(ViolationKind::MinLength(
        i64::try_from(min).expect("the minimum fits an i64"),
    ));
    let max_requirement = state::requirement_text(ViolationKind::MaxLength(
        i64::try_from(max).expect("the maximum fits an i64"),
    ));
    for (case, length, expected, requirement) in [
        ("at the minimum", min, 201, None),
        ("at the maximum", max, 201, None),
        (
            "one past the minimum",
            min - 1,
            400,
            Some(min_requirement.as_str()),
        ),
        (
            "one past the maximum",
            max + 1,
            400,
            Some(max_requirement.as_str()),
        ),
    ] {
        let router = emulator();
        let name = "a".repeat(length);
        let (status, body) = create(&router, &name).await;
        assert_eq!(
            status, expected,
            "case {case:?} (a name of {length} characters): expected {expected}, \
             got {status} / {body:?}"
        );
        if let Some(requirement) = requirement {
            let answered = message(&body);
            assert_eq!(
                error_code(&body),
                VALIDATION_EXCEPTION,
                "case {case:?}: expected {VALIDATION_EXCEPTION}, got {body:?}"
            );
            assert!(
                answered.contains(requirement),
                "case {case:?}: expected a clause stating {requirement:?}, got {answered:?}"
            );
        }
    }
}
