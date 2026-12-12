// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the tags a capacity provider PROPAGATES: the SHAPE of their keys,
//! HOW MANY of them a request may carry, and the COUPLING between the propagation mode and the
//! map it propagates.
//!
//! The rule under test: `PropagateTags$ExplicitTags` is a `Tags` map, so each of its keys is
//! judged against the constraints the model declares for a tag key — 1 to 128 characters of
//! the Unicode letter, separator and number categories plus `_.:/=+-@` — and a request
//! carrying a key outside them is refused with one clause at the nested map member
//! (`propagateTags.explicitTags`) before anything is written. The framework's constraint walk
//! captures a map's key as the path segment of that entry's VALUE and never checks it, so the
//! operation that accepts the map applies the key shape itself; that is as true of this map
//! as of the top-level `Tags` one ([`crate::tag_key_shape`] pins that one), and it binds both
//! operations that accept the member — `CreateCapacityProvider` and
//! `UpdateCapacityProvider`.
//!
//! The rows differ along what the rule generalises over: each character class the pattern
//! admits, a character outside every one of them, both `@length` bounds and one past each, and
//! the number of entries the map carries (one, several, and a map whose offending key is not
//! its first in key order). Every row drives real HTTP requests through the router and reads
//! the provider back, so an accepted map that was never stored, or a refused one that was,
//! fails here.
//!
//! Two further rules about the same member are pinned here, both of them about the map as a
//! WHOLE rather than about one key:
//!
//! * its `@length` maximum of 40 (`smithy_query(query="shape", shape="PropagateTags")`: the
//!   member is `@length(min: 0, max: 40)`, "you can specify up to 40 tags"), whose clause
//!   QUOTES the map the request carried, exactly as a clause about any other refused member
//!   quotes the value it held
//!   ([`a_propagated_tag_map_past_its_maximum_is_refused_quoting_the_map`]);
//! * the coupling with `PropagateTags$Mode`: the `Explicit` mode propagates "the tags
//!   specified in `ExplicitTags`", so a request asking for it and naming no tags asks for a
//!   propagation of nothing and is refused `400 InvalidParameterValueException` in AWS's own
//!   sentence for it ([`the_explicit_mode_has_to_name_the_tags_it_propagates`]).

use std::sync::Arc;

use serde_json::{json, Map, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::ComAmazonawsLambdaAwsgirapiserviceState;
use service_com_amazonaws_lambda_awsgirapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// Where `CreateCapacityProvider` is bound, from `smithy_query(query="operation",
/// operation="CreateCapacityProvider")` (`POST /2025-11-30/capacity-providers`).
const CAPACITY_PROVIDERS_URI: &str = "/2025-11-30/capacity-providers";

/// A SigV4 credential scope naming this service's signing name (`lambda`) in `us-east-1`,
/// which is what routes a request here. Nothing in it is verified: the harness turns request
/// authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=emulator-test-key/20260101/us-east-1/lambda/aws4_request, \
     SignedHeaders=host, Signature=not-verified";

/// A well-formed operator role ARN, satisfying the model's `RoleArn` pattern.
const OPERATOR_ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-capacity";

/// The sentence Lambda refuses a tag propagation that asks for the explicit mode and names no
/// tags with: wholly fixed text naming the member that is empty, the mode that needs it and
/// what makes the request complete
/// (`service_com_amazonaws_lambda_awsgirapiservice::state::capacity_provider::EXPLICIT_TAGS_REQUIRED_MESSAGE`).
const EXPLICIT_TAGS_REQUIRED: &str =
    "The ExplicitTags list can't be null or empty when PropagateTags mode is set to EXPLICIT. \
     Specify at least one tag and try again.";

/// The refusal class a broken constraint travels in: the request's SHAPE is what is wrong, so
/// it is answered the way the framework's own constraint walk answers one.
const VALIDATION: &str = "ValidationException";

/// The modelled 400 an incomplete PAIR of parameters is refused under: "one of the parameters
/// in the request is not valid" (`smithy_query(query="operation",
/// operation="CreateCapacityProvider")`, where `InvalidParameterValueException` is
/// `@httpError(400)`).
const INVALID_PARAMETER: &str = "InvalidParameterValueException";

/// The `@length` bounds the model declares for a tag key (`smithy_query(query="shape",
/// shape="Tags,TagKey")`: `@length(min: 1, max: 128)`), which are also the bounds the clause
/// below lists.
const TAG_KEY_MAX_LEN: usize = 128;

/// The `@length` maximum the model declares for `PropagateTags$ExplicitTags`
/// (`smithy_query(query="shape", shape="PropagateTags")`: `@length(min: 0, max: 40)`, which
/// the member's own documentation states as "you can specify up to 40 tags").
const EXPLICIT_TAGS_MAX: usize = 40;

/// The value every row's tag entry carries, so the quoted map a refusal states is predictable.
const TAG_VALUE: &str = "owner";

/// The one clause a request whose propagated tag map carries a key outside its shape is
/// refused with: the map the offending key was held in, quoted in key order, and every
/// requirement a key of it has.
///
/// Built from what the model declares for the key of a `Tags` map — the `@length` bounds above
/// and the pattern below — with the expression rendered the way every clause this service
/// states renders one, without the anchors a whole-value pattern is written with.
fn explicit_tags_clause(quoted_map: &str) -> String {
    format!(
        "1 validation error detected: Value '{quoted_map}' at 'propagateTags.explicitTags' \
         failed to satisfy constraint: Map keys must satisfy constraint: [Member must have \
         length less than or equal to {TAG_KEY_MAX_LEN}, Member must have length greater than \
         or equal to 1, Member must satisfy regular expression pattern: \
         ([\\p{{L}}\\p{{Z}}\\p{{N}}_.:/=+\\-@]*)]"
    )
}

/// What a dispatched request answered.
struct Answer {
    status: u16,
    headers: http::HeaderMap,
    body: bytes::Bytes,
}

impl Answer {
    /// The body as JSON, or `Value::Null` for an empty body.
    fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body).unwrap_or_else(|error| {
            panic!(
                "expected a JSON body, got {error}: {}",
                String::from_utf8_lossy(&self.body)
            )
        })
    }

    /// The `CapacityProvider` an accepted create, read or update answers with.
    fn provider(&self) -> Value {
        self.json()
            .get("CapacityProvider")
            .cloned()
            .unwrap_or(Value::Null)
    }

    /// The wire error class of an error response: its `__type` member, or the header the
    /// protocol carries it in.
    fn error_code(&self) -> String {
        self.json()
            .get("__type")
            .and_then(Value::as_str)
            .map(|value| {
                value
                    .rsplit_once('#')
                    .map_or(value, |(_, name)| name)
                    .to_string()
            })
            .or_else(|| {
                self.headers
                    .get("x-amzn-errortype")
                    .and_then(|value| value.to_str().ok())
                    .map(str::to_string)
            })
            .unwrap_or_default()
    }

    /// The `message` of a wire error, however the protocol spells the member.
    fn message(&self) -> String {
        let body = self.json();
        body.get("message")
            .or_else(|| body.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The body text, for a failure message.
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }
}

/// One service mounted on its own engine, reached the way the production router reaches it.
fn router_on(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(engine)));
    router
}

/// Dispatch one JSON request.
async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: &Value) -> Answer {
    let payload = if body.is_null() {
        Vec::new()
    } else {
        serde_json::to_vec(body).expect("the test request body must serialize")
    };
    let request = http::Request::builder()
        .method(method)
        .uri(format!("http://lambda.us-east-1.amazonaws.com{uri}"))
        .header("host", "lambda.us-east-1.amazonaws.com")
        .header("authorization", AUTHORIZATION)
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(payload))
        .expect("the test request must build");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        headers: parts.headers,
        body,
    }
}

/// A `PropagateTags` carrying `keys` as its explicit tags, built entry by entry so a key
/// holding any character travels exactly as the row states it.
fn propagate_tags(keys: &[String]) -> Value {
    let mut map = Map::new();
    for key in keys {
        map.insert(key.clone(), json!(TAG_VALUE));
    }
    json!({ "Mode": "Explicit", "ExplicitTags": Value::Object(map) })
}

/// The map a refusal quotes: every entry of the request's map, in KEY order, which is the
/// order the walk this decision stands in for reads a built map in.
fn quoted_map(keys: &[String]) -> String {
    let mut ordered: Vec<&String> = keys.iter().collect();
    ordered.sort();
    let entries: Vec<String> = ordered
        .iter()
        .map(|key| format!("{key}={TAG_VALUE}"))
        .collect();
    format!("{{{}}}", entries.join(", "))
}

/// A create request body for `provider`, with `tags` as the tag propagation when the row
/// states one.
fn create_request(provider: &str, keys: &[String]) -> Value {
    create_request_propagating(provider, propagate_tags(keys))
}

/// A create request body for `provider`, with `propagation` as its `PropagateTags` member —
/// `Value::Null` for a create that states none at all.
fn create_request_propagating(provider: &str, propagation: Value) -> Value {
    let mut body = json!({
        "CapacityProviderName": provider,
        "VpcConfig": { "SubnetIds": ["subnet-10000000"], "SecurityGroupIds": [] },
        "PermissionsConfig": { "CapacityProviderOperatorRoleArn": OPERATOR_ROLE },
    });
    if !propagation.is_null() {
        body["PropagateTags"] = propagation;
    }
    body
}

/// One row: the keys the propagated tag map carries, and whether the modelled key shape
/// admits every one of them.
struct Row {
    case: &'static str,
    keys: Vec<String>,
    admitted: bool,
}

/// The rows. They span each character class the pattern admits, a character outside every one
/// of them, both `@length` bounds and one past each, and maps of one and of several entries —
/// including one whose offending key is not the first in key order.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "letters",
            keys: vec!["Owner".to_string()],
            admitted: true,
        },
        Row {
            case: "letters and numbers",
            keys: vec!["team7".to_string()],
            admitted: true,
        },
        Row {
            case: "a separator, and every punctuation character the pattern names",
            keys: vec!["cost centre".to_string(), "_.:/=+-@".to_string()],
            admitted: true,
        },
        Row {
            case: "a non-ASCII letter",
            keys: vec!["équipe".to_string()],
            admitted: true,
        },
        Row {
            case: "a key at the length maximum",
            keys: vec!["k".repeat(TAG_KEY_MAX_LEN)],
            admitted: true,
        },
        Row {
            case: "a key one character past the length maximum",
            keys: vec!["k".repeat(TAG_KEY_MAX_LEN + 1)],
            admitted: false,
        },
        Row {
            case: "a key one character under the length minimum",
            keys: vec![String::new()],
            admitted: false,
        },
        Row {
            case: "an exclamation mark",
            keys: vec!["bad!key".to_string()],
            admitted: false,
        },
        Row {
            case: "a percent sign",
            keys: vec!["cost%".to_string()],
            admitted: false,
        },
        Row {
            case: "a comma",
            keys: vec!["team,owner".to_string()],
            admitted: false,
        },
        Row {
            case: "a tab",
            keys: vec!["team\towner".to_string()],
            admitted: false,
        },
        Row {
            case: "an admitted key beside one outside the shape, the latter second in key order",
            keys: vec!["Owner".to_string(), "team%".to_string()],
            admitted: false,
        },
    ]
}

/// RULE: a propagated tag key outside the shape the model declares for a tag key is refused
/// with the clause naming the nested map member and every requirement a key has, and nothing
/// is created; a map whose keys are all inside the shape is stored and read back whole.
#[tokio::test]
async fn a_propagated_tag_key_outside_its_modelled_shape_is_refused_by_the_create() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    for (index, row) in rows().into_iter().enumerate() {
        let provider = format!("propagate-create-{index}");
        let answered = call(
            &router,
            "POST",
            CAPACITY_PROVIDERS_URI,
            &create_request(&provider, &row.keys),
        )
        .await;
        let read = call(
            &router,
            "GET",
            &format!("{CAPACITY_PROVIDERS_URI}/{provider}"),
            &Value::Null,
        )
        .await;
        if row.admitted {
            assert_eq!(
                answered.status,
                202,
                "case {:?}: expected 202 from CreateCapacityProvider, got {} {}",
                row.case,
                answered.status,
                answered.text()
            );
            // The map is held on the record, so the read reports every entry it carried.
            assert_eq!(
                (read.status, read.provider()["PropagateTags"].clone()),
                (200, propagate_tags(&row.keys)),
                "case {:?}: expected the stored tag propagation {}, got {} {}",
                row.case,
                propagate_tags(&row.keys),
                read.status,
                read.text()
            );
        } else {
            assert_eq!(
                (answered.status, answered.error_code()),
                (400, VALIDATION.to_string()),
                "case {:?}: expected 400 {VALIDATION}, got {} {}",
                row.case,
                answered.status,
                answered.text()
            );
            let expected = explicit_tags_clause(&quoted_map(&row.keys));
            let reported = answered.message();
            assert_eq!(
                reported, expected,
                "case {:?}: expected the message {expected:?}, got {reported:?}",
                row.case
            );
            // A refused create persists nothing: there is no provider to read, and no
            // record under the name it named.
            assert_eq!(
                read.status,
                404,
                "case {:?}: expected the refused create to store no provider, got {} {}",
                row.case,
                read.status,
                read.text()
            );
            let held = {
                let state = engine.state::<ComAmazonawsLambdaAwsgirapiserviceState>();
                let store = state.lock();
                store.capacity_providers.contains_key(&provider)
            };
            assert!(
                !held,
                "case {:?}: a refused create must persist no record, but {provider:?} is stored",
                row.case
            );
        }
    }
}

/// RULE: the same shape binds the map an UPDATE carries, so an update naming a key outside it
/// is refused and the provider keeps the tag propagation it had — the rule is the map's, not
/// one operation's.
#[tokio::test]
async fn a_propagated_tag_key_outside_its_modelled_shape_is_refused_by_the_update() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let provider = "propagate-update-target";
    let stored_keys = vec!["Owner".to_string()];
    let created = call(
        &router,
        "POST",
        CAPACITY_PROVIDERS_URI,
        &create_request(provider, &stored_keys),
    )
    .await;
    assert_eq!(
        created.status,
        202,
        "setup: the create must be accepted, got {} {}",
        created.status,
        created.text()
    );

    for row in rows() {
        let answered = call(
            &router,
            "PUT",
            &format!("{CAPACITY_PROVIDERS_URI}/{provider}"),
            &json!({ "PropagateTags": propagate_tags(&row.keys) }),
        )
        .await;
        let read = call(
            &router,
            "GET",
            &format!("{CAPACITY_PROVIDERS_URI}/{provider}"),
            &Value::Null,
        )
        .await;
        if row.admitted {
            assert_eq!(
                answered.status,
                202,
                "case {:?}: expected 202 from UpdateCapacityProvider, got {} {}",
                row.case,
                answered.status,
                answered.text()
            );
            assert_eq!(
                read.provider()["PropagateTags"].clone(),
                propagate_tags(&row.keys),
                "case {:?}: expected the updated tag propagation {}, got {}",
                row.case,
                propagate_tags(&row.keys),
                read.text()
            );
            // Put the provider back to the map every refused row is checked against.
            let restored = call(
                &router,
                "PUT",
                &format!("{CAPACITY_PROVIDERS_URI}/{provider}"),
                &json!({ "PropagateTags": propagate_tags(&stored_keys) }),
            )
            .await;
            assert_eq!(
                restored.status,
                202,
                "case {:?}: restoring the stored map must be accepted, got {} {}",
                row.case,
                restored.status,
                restored.text()
            );
        } else {
            assert_eq!(
                (answered.status, answered.error_code()),
                (400, VALIDATION.to_string()),
                "case {:?}: expected 400 {VALIDATION}, got {} {}",
                row.case,
                answered.status,
                answered.text()
            );
            let expected = explicit_tags_clause(&quoted_map(&row.keys));
            let reported = answered.message();
            assert_eq!(
                reported, expected,
                "case {:?}: expected the message {expected:?}, got {reported:?}",
                row.case
            );
            // A refused update changes nothing a later caller sees.
            assert_eq!(
                read.provider()["PropagateTags"].clone(),
                propagate_tags(&stored_keys),
                "case {:?}: a refused update must leave the stored map {}, got {}",
                row.case,
                propagate_tags(&stored_keys),
                read.text()
            );
        }
    }
}

/// The clause a map past its `@length` maximum is refused with: the map the request carried,
/// quoted in key order, and the bound it broke.
///
/// The bound is the one the model declares for the member ([`EXPLICIT_TAGS_MAX`]) and the
/// requirement sentence is the framework's own for a `@length` maximum, so this is the clause
/// any other member of this model gets for the same broken constraint — with the value half
/// AWS always writes, which for a map-valued member is the map itself.
fn explicit_tags_length_clause(quoted_map: &str) -> String {
    format!(
        "1 validation error detected: Value '{quoted_map}' at 'propagateTags.explicitTags' \
         failed to satisfy constraint: Member must have length less than or equal to \
         {EXPLICIT_TAGS_MAX}"
    )
}

/// `count` tag keys for the propagated map, each inside the modelled key shape and ordering
/// the same way as text and as a number, so the map a clause quotes is predictable.
fn propagated_keys(count: usize) -> Vec<String> {
    (0..count).map(|index| format!("tag-{index:03}")).collect()
}

/// RULE: `PropagateTags$ExplicitTags` carries at most the 40 tags the model admits, and a map
/// past that bound is refused with one clause QUOTING the map the request carried — the value
/// half every AWS validation clause states — with nothing created or changed.
///
/// The rows are the published bound itself, one past it and well past it, on both operations
/// that accept the member.
#[tokio::test]
async fn a_propagated_tag_map_past_its_maximum_is_refused_quoting_the_map() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    // (case, how many tags the map carries, whether the bound admits it)
    let rows: &[(&str, usize, bool)] = &[
        ("one tag", 1, true),
        ("the published maximum", EXPLICIT_TAGS_MAX, true),
        ("one tag past the maximum", EXPLICIT_TAGS_MAX + 1, false),
        ("far past the maximum", EXPLICIT_TAGS_MAX * 3, false),
    ];

    let provider = "propagate-length-target";
    let stored_keys = propagated_keys(1);
    let created = call(
        &router,
        "POST",
        CAPACITY_PROVIDERS_URI,
        &create_request(provider, &stored_keys),
    )
    .await;
    assert_eq!(
        created.status,
        202,
        "setup: the create must be accepted, got {} {}",
        created.status,
        created.text()
    );

    for (index, (case, count, admitted)) in rows.iter().enumerate() {
        let keys = propagated_keys(*count);
        // The CREATE, under a name of its own so an accepted row cannot collide.
        let name = format!("propagate-length-{index}");
        let answered = call(
            &router,
            "POST",
            CAPACITY_PROVIDERS_URI,
            &create_request(&name, &keys),
        )
        .await;
        // And the UPDATE of a provider that already holds a map inside the bound.
        let updated = call(
            &router,
            "PUT",
            &format!("{CAPACITY_PROVIDERS_URI}/{provider}"),
            &json!({ "PropagateTags": propagate_tags(&keys) }),
        )
        .await;

        if *admitted {
            assert_eq!(
                (answered.status, updated.status),
                (202, 202),
                "case {case:?}: a map inside the bound must be accepted by both calls, got \
                 {} {} and {} {}",
                answered.status,
                answered.text(),
                updated.status,
                updated.text()
            );
            // Put the provider back to the map every refused row is measured against.
            let restored = call(
                &router,
                "PUT",
                &format!("{CAPACITY_PROVIDERS_URI}/{provider}"),
                &json!({ "PropagateTags": propagate_tags(&stored_keys) }),
            )
            .await;
            assert_eq!(
                restored.status,
                202,
                "case {case:?}: restoring the stored map must be accepted, got {} {}",
                restored.status,
                restored.text()
            );
            continue;
        }

        let expected = explicit_tags_length_clause(&quoted_map(&keys));
        for (label, refused) in [("the create", &answered), ("the update", &updated)] {
            assert_eq!(
                (refused.status, refused.error_code()),
                (400, VALIDATION.to_string()),
                "case {case:?}: {label} must be refused 400 {VALIDATION}, got {} {}",
                refused.status,
                refused.text()
            );
            let reported = refused.message();
            assert_eq!(
                reported, expected,
                "case {case:?}: {label} must state {expected:?}, got {reported:?}"
            );
        }
        // Neither refusal wrote anything: no provider under the create's name, and the
        // update's target keeps the map it held.
        let read = call(
            &router,
            "GET",
            &format!("{CAPACITY_PROVIDERS_URI}/{name}"),
            &Value::Null,
        )
        .await;
        assert_eq!(
            read.status,
            404,
            "case {case:?}: the refused create must store no provider, got {} {}",
            read.status,
            read.text()
        );
        let held = call(
            &router,
            "GET",
            &format!("{CAPACITY_PROVIDERS_URI}/{provider}"),
            &Value::Null,
        )
        .await;
        assert_eq!(
            held.provider()["PropagateTags"].clone(),
            propagate_tags(&stored_keys),
            "case {case:?}: the refused update must leave the stored map {}, got {}",
            propagate_tags(&stored_keys),
            held.text()
        );
    }
}

/// One row: the `PropagateTags` a request states, and whether the service refuses it.
struct PropagationRow {
    case: &'static str,
    propagation: Value,
    refused: bool,
}

fn propagation_rows() -> Vec<PropagationRow> {
    vec![
        // The explicit mode WITH the tags it propagates is the configuration the member
        // documents, and it is served.
        PropagationRow {
            case: "the explicit mode naming one tag",
            propagation: json!({ "Mode": "Explicit", "ExplicitTags": { "Owner": TAG_VALUE } }),
            refused: false,
        },
        PropagationRow {
            case: "the explicit mode naming several tags",
            propagation: json!({
                "Mode": "Explicit",
                "ExplicitTags": { "Owner": TAG_VALUE, "team": "payments" },
            }),
            refused: false,
        },
        // The explicit mode with NO tags propagates nothing, which is the request this rule
        // refuses — in both of its spellings.
        PropagationRow {
            case: "the explicit mode with no ExplicitTags member at all",
            propagation: json!({ "Mode": "Explicit" }),
            refused: true,
        },
        PropagationRow {
            case: "the explicit mode with an empty ExplicitTags map",
            propagation: json!({ "Mode": "Explicit", "ExplicitTags": {} }),
            refused: true,
        },
        // Every OTHER propagation configuration states what it does without naming tags, and
        // none of them is refused: the rule is about the explicit mode alone.
        PropagationRow {
            case: "propagation disabled",
            propagation: json!({ "Mode": "None" }),
            refused: false,
        },
        PropagationRow {
            case: "propagation disabled with an empty tag map beside it",
            propagation: json!({ "Mode": "None", "ExplicitTags": {} }),
            refused: false,
        },
        PropagationRow {
            case: "a configuration stating no mode at all",
            propagation: json!({ "ExplicitTags": { "Owner": TAG_VALUE } }),
            refused: false,
        },
        PropagationRow {
            case: "an empty propagation configuration",
            propagation: json!({}),
            refused: false,
        },
    ]
}

/// RULE: the `Explicit` tag-propagation mode propagates "the tags specified in
/// `ExplicitTags`", so a request that asks for that mode and names no tags — the member left
/// out, or a map carrying no entry — is refused `400 InvalidParameterValueException` in the one
/// fixed sentence AWS words it with, and nothing is created or changed; every other propagation
/// configuration is served.
#[tokio::test]
async fn the_explicit_mode_has_to_name_the_tags_it_propagates() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    // One provider holding a propagation inside the rule, which every refused update is
    // measured against.
    let target = "propagate-mode-target";
    let stored = json!({ "Mode": "Explicit", "ExplicitTags": { "Owner": TAG_VALUE } });
    let created = call(
        &router,
        "POST",
        CAPACITY_PROVIDERS_URI,
        &create_request_propagating(target, stored.clone()),
    )
    .await;
    assert_eq!(
        created.status,
        202,
        "setup: the create must be accepted, got {} {}",
        created.status,
        created.text()
    );

    for (index, row) in propagation_rows().into_iter().enumerate() {
        let case = row.case;
        let name = format!("propagate-mode-{index}");
        let answered = call(
            &router,
            "POST",
            CAPACITY_PROVIDERS_URI,
            &create_request_propagating(&name, row.propagation.clone()),
        )
        .await;
        let updated = call(
            &router,
            "PUT",
            &format!("{CAPACITY_PROVIDERS_URI}/{target}"),
            &json!({ "PropagateTags": row.propagation.clone() }),
        )
        .await;

        match row.refused {
            false => {
                assert_eq!(
                    (answered.status, updated.status),
                    (202, 202),
                    "case {case:?}: both calls must be served, got {} {} and {} {}",
                    answered.status,
                    answered.text(),
                    updated.status,
                    updated.text()
                );
                // Put the target back to the propagation every refused row is measured
                // against.
                let restored = call(
                    &router,
                    "PUT",
                    &format!("{CAPACITY_PROVIDERS_URI}/{target}"),
                    &json!({ "PropagateTags": stored.clone() }),
                )
                .await;
                assert_eq!(
                    restored.status,
                    202,
                    "case {case:?}: restoring the stored propagation must be accepted, got {} {}",
                    restored.status,
                    restored.text()
                );
            }
            true => {
                let expected = EXPLICIT_TAGS_REQUIRED;
                for (label, refused) in [("the create", &answered), ("the update", &updated)] {
                    assert_eq!(
                        (refused.status, refused.error_code()),
                        (400, INVALID_PARAMETER.to_string()),
                        "case {case:?}: {label} must be refused 400 {INVALID_PARAMETER}, got {} {}",
                        refused.status,
                        refused.text()
                    );
                    let reported = refused.message();
                    assert_eq!(
                        reported, expected,
                        "case {case:?}: {label} must state {expected:?}, got {reported:?}"
                    );
                }
                // Nothing was created under the create's name, and the update's target keeps
                // the propagation it held.
                let read = call(
                    &router,
                    "GET",
                    &format!("{CAPACITY_PROVIDERS_URI}/{name}"),
                    &Value::Null,
                )
                .await;
                assert_eq!(
                    read.status,
                    404,
                    "case {case:?}: the refused create must store no provider, got {} {}",
                    read.status,
                    read.text()
                );
                let held = call(
                    &router,
                    "GET",
                    &format!("{CAPACITY_PROVIDERS_URI}/{target}"),
                    &Value::Null,
                )
                .await;
                assert_eq!(
                    held.provider()["PropagateTags"].clone(),
                    stored,
                    "case {case:?}: the refused update must leave the stored propagation \
                     {stored}, got {}",
                    held.text()
                );
            }
        }
    }
}
