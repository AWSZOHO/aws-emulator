// SPDX-License-Identifier: CC0-1.0

//! The COLLECTION a clause quotes when a collection member's own `@length` was broken, and
//! the two refusals of this service whose member path names a MAP the walk ahead of a handler
//! does not report one at.
//!
//! RULE: a constraint clause names the value it refused, and the value of a LIST or MAP
//! member is the collection the request carried — a list rendered `[<element>, …]`, a map
//! `{<key>=<value>, …}`, a modelled structure inside either one `Shape(member=value, …)` over
//! every member its shape declares, with `null` where the request set none and the
//! withheld-value marker where the model marks the member `@sensitive`. A summary of the
//! collection's SIZE (`<n> items`, `<n> entries`) is text no caller ever sent and is never
//! what a clause states.
//!
//! RULE: a constraint the model declares on a map's KEY shape is one validation error naming
//! the MAP MEMBER, quoting the map the request carried and listing the key shape's whole
//! declared constraint set — the same envelope and the same clause shape every other
//! constraint of the same request is refused in.
//!
//! The rows span what the rules generalise over: which collection and which operation carries
//! it, whether it is a list or a map, whether its elements are structures or lists of them,
//! which bound of its own `@length` the request broke (the ceiling, the floor, which renders
//! the EMPTY collection), whether an element leaves a member unset, whether the model marks a
//! member of that element, and — for a map key — which end of the key's own bound was missed.
//! Every bound is the model's own, read with `smithy_query` and named per row.

use serde_json::{json, Map, Value};

use crate::appconfig_workflow::{create_application, json_call, router, send, Answer};
use crate::resource_tags::{arn, pct};

/// An `@length` requirement as the framework words one, which is the sentence every clause
/// here states after the value it quotes.
fn at_most(bound: usize) -> String {
    format!("Member must have length less than or equal to {bound}")
}

/// See [`at_most`].
fn at_least(bound: usize) -> String {
    format!("Member must have length greater than or equal to {bound}")
}

/// The clause a collection member's own `@length` earns: the collection quoted, the member
/// named, the requirement stated.
fn clause(collection: &str, member: &str, requirement: &str) -> String {
    format!("1 validation error detected: Value '{collection}' at '{member}' failed to satisfy constraint: {requirement}")
}

/// One `Monitor` as a request sends it and as a clause quotes it — `alarm_role` absent leaves
/// that member unset, which a quoted structure states as `null`.
///
/// `smithy_query(query="shape", shape="Monitor")`: `AlarmArn` then `AlarmRoleArn`, which is
/// the order a quoted structure names them in, and `AlarmRoleArn`'s `@pattern` wants an IAM
/// role ARN.
fn monitor(index: usize, alarm_role: bool) -> (Value, String) {
    let alarm = format!("arn:aws:cloudwatch:us-east-1:000000000000:alarm:quoted-{index}");
    let role = format!("arn:aws:iam::000000000000:role/quoted-{index}");
    let mut sent = Map::new();
    sent.insert("AlarmArn".to_string(), Value::from(alarm.clone()));
    if alarm_role {
        sent.insert("AlarmRoleArn".to_string(), Value::from(role.clone()));
    }
    let rendered = match alarm_role {
        true => format!("Monitor(alarmArn={alarm}, alarmRoleArn={role})"),
        false => format!("Monitor(alarmArn={alarm}, alarmRoleArn=null)"),
    };
    (Value::Object(sent), rendered)
}

/// `count` monitors, and the list rendering a clause about them quotes. The last one leaves
/// `AlarmRoleArn` unset when `unset_role` asks for it.
fn monitors(count: usize, unset_role: bool) -> (Value, String) {
    let built: Vec<(Value, String)> = (1..=count)
        .map(|index| monitor(index, !(unset_role && index == count)))
        .collect();
    let sent: Vec<Value> = built.iter().map(|(sent, _)| sent.clone()).collect();
    let rendered: Vec<&str> = built
        .iter()
        .map(|(_, rendered)| rendered.as_str())
        .collect();
    (Value::Array(sent), format!("[{}]", rendered.join(", ")))
}

/// `count` `JSON_SCHEMA` validators, and the list rendering a clause about them quotes.
///
/// `smithy_query(query="shape", shape="Validator")`: `Type` then `Content`, and `Content` is
/// `@sensitive` — so a quoted validator states the marker where its content sat, whatever
/// content the request sent.
fn validators(count: usize) -> (Value, String) {
    let sent: Vec<Value> = (1..=count)
        .map(|index| json!({ "Type": "JSON_SCHEMA", "Content": format!("{{\"v\":{index}}}") }))
        .collect();
    let rendered: Vec<String> = (1..=count)
        .map(|_| "Validator(type=JSON_SCHEMA, content=*** REDACTED ***)".to_string())
        .collect();
    (Value::Array(sent), format!("[{}]", rendered.join(", ")))
}

/// One action bound to each of `points`, as the request's own JSON text writes them in that
/// order, and the map rendering a clause about them quotes.
///
/// `smithy_query(query="shape", shape="ActionsMap,Action")`: the map's values are
/// one-element `ActionList`s, and an `Action` is named `Name`, `Description`, `Uri`,
/// `RoleArn` — so the rendering nests a list of structures inside a map, and the
/// `Description` no row sends is stated `null`.
///
/// The entries are quoted in the order this service states a map's entries in — the order of
/// the hash TABLE the validating layer holds a submitted map in
/// (`service_common::submitted_collections::hashed_entry_order`, the one home for that
/// order) — which the assertions below pin to be neither the order this body writes them in
/// nor their key order. The body is written as TEXT rather than built as a `serde_json`
/// object, whose members a build may or may not keep in the order they were inserted.
fn actions(points: &[&str]) -> (String, String) {
    let uri = |point: &str| format!("arn:aws:lambda:us-east-1:000000000000:function:{point}");
    let role = "arn:aws:iam::000000000000:role/quoted-invoker";
    let sent: Vec<String> = points
        .iter()
        .map(|point| {
            format!(
                "\"{point}\": [{{\"Name\": \"{}\", \"Uri\": \"{}\", \"RoleArn\": \"{role}\"}}]",
                point.to_lowercase(),
                uri(point)
            )
        })
        .collect();
    let held: Vec<(String, String)> = points
        .iter()
        .map(|point| {
            (
                (*point).to_string(),
                format!(
                    "[Action(name={}, description=null, uri={}, roleArn={role})]",
                    point.to_lowercase(),
                    uri(point)
                ),
            )
        })
        .collect();
    let borrowed: Vec<(&str, &str)> = held
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    let rendered: Vec<String> = service_common::submitted_collections::hashed_entry_order(&borrowed)
        .into_iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect();
    (
        format!("{{\"Name\": \"quoted-actions\", \"Actions\": {{{}}}}}", sent.join(", ")),
        format!("{{{}}}", rendered.join(", ")),
    )
}

/// One request breaking a collection member's own `@length`, and the whole message its
/// refusal must state. The body is the request's own JSON TEXT, so a map in it reaches the
/// service in the order this suite wrote it.
struct Quoted {
    case: &'static str,
    method: &'static str,
    uri: String,
    body: String,
    message: String,
}

/// RULE: the clause about a collection member's own `@length` quotes the collection the
/// request carried, never a summary of its size.
#[tokio::test]
async fn a_collection_members_length_clause_quotes_the_collection() {
    let router = router();
    let (six_monitors, six_rendered) = monitors(6, false);
    let (six_monitors_one_unset, six_unset_rendered) = monitors(6, true);
    let (three_validators, three_rendered) = validators(3);
    // Six of the eight points `ActionPoint` publishes, which is one past `ActionsMap`'s
    // maximum of five, written in neither key order nor the order a clause quotes them in.
    let six_points = [
        "ON_DEPLOYMENT_START",
        "ON_DEPLOYMENT_STEP",
        "ON_DEPLOYMENT_BAKING",
        "ON_DEPLOYMENT_COMPLETE",
        "ON_DEPLOYMENT_ROLLED_BACK",
        "AT_DEPLOYMENT_TICK",
    ];
    let (six_points_body, six_points_rendered) = actions(&six_points);
    // The order a clause states is the hash table's, so it is neither the order this body
    // writes the entries in nor their key order: this row would hold for a service that
    // stated either of those only by accident, so it asserts that it is neither.
    let quoted_first = six_points_rendered
        .trim_start_matches('{')
        .split('=')
        .next()
        .unwrap_or_default()
        .to_string();
    let mut sorted_points = six_points;
    sorted_points.sort_unstable();
    assert_ne!(
        quoted_first, six_points[0],
        "the quoted order must not be the order the body wrote: {six_points_rendered}"
    );
    assert_ne!(
        quoted_first, sorted_points[0],
        "the quoted order must not be the key order: {six_points_rendered}"
    );

    let rows: Vec<Quoted> = vec![
        Quoted {
            case: "six monitors on a create, one past MonitorList's maximum of five",
            method: "POST",
            uri: "/applications/app/environments".to_string(),
            body: json!({ "Name": "quoted", "Monitors": six_monitors.clone() }).to_string(),
            message: clause(&six_rendered, "monitors", &at_most(5)),
        },
        Quoted {
            case: "the same list on the operation that updates an environment",
            method: "PATCH",
            uri: "/applications/app/environments/env".to_string(),
            body: json!({ "Monitors": six_monitors }).to_string(),
            message: clause(&six_rendered, "monitors", &at_most(5)),
        },
        Quoted {
            case: "a monitor that leaves its optional member unset, stated as null",
            method: "POST",
            uri: "/applications/app/environments".to_string(),
            body: json!({ "Name": "quoted", "Monitors": six_monitors_one_unset }).to_string(),
            message: clause(&six_unset_rendered, "monitors", &at_most(5)),
        },
        Quoted {
            case: "three validators, one past ValidatorList's maximum of two",
            method: "POST",
            uri: "/applications/app/configurationprofiles".to_string(),
            body: json!({
                "Name": "quoted",
                "LocationUri": "hosted",
                "Validators": three_validators,
            })
            .to_string(),
            message: clause(&three_rendered, "validators", &at_most(2)),
        },
        Quoted {
            case: "six action points, one past ActionsMap's maximum of five",
            method: "POST",
            uri: "/extensions".to_string(),
            body: six_points_body,
            message: clause(&six_points_rendered, "actions", &at_most(5)),
        },
        Quoted {
            case: "no action point at all, under ActionsMap's minimum of one",
            method: "POST",
            uri: "/extensions".to_string(),
            body: json!({ "Name": "quoted-actions", "Actions": {} }).to_string(),
            message: clause("{}", "actions", &at_least(1)),
        },
        Quoted {
            case: "an empty monitor list is inside its bound and is refused for nothing",
            method: "POST",
            uri: "/applications/app/environments".to_string(),
            body: json!({ "Name": "quoted", "Monitors": [] }).to_string(),
            message: String::new(),
        },
    ];

    for row in &rows {
        let answer = send(
            &router,
            row.method,
            &row.uri,
            "application/json",
            row.body.clone().into_bytes(),
            &[],
        )
        .await;
        let case = row.case;
        if row.message.is_empty() {
            // The row inside every bound: whatever this service answers it, a constraint
            // clause is not it.
            let rendered = String::from_utf8_lossy(&answer.body).to_string();
            assert!(
                !rendered.contains("validation error"),
                "case {case:?}: a collection inside its bound earns no constraint clause, got \
                 {rendered:?}"
            );
            continue;
        }
        assert_eq!(
            answer.status,
            400,
            "case {case:?}: expected the modelled refusal's 400, got {} / {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
        assert_eq!(
            answer.error_code(),
            "BadRequestException",
            "case {case:?}: expected BadRequestException, got {:?}",
            answer.error_code()
        );
        let actual = message_of(&answer)
            .unwrap_or_else(|| panic!("case {case:?}: no message in {}", answer.json()));
        assert_eq!(
            actual, row.message,
            "case {case:?}: expected the message {:?}, got {actual:?}",
            row.message
        );
        assert!(
            !actual.contains(" items") && !actual.contains(" entries"),
            "case {case:?}: a clause states the collection, not a count of what it held, got \
             {actual:?}"
        );
    }
}

/// A tag key exactly `length` characters long, keyed so the rendering is the same whichever
/// order the map is read back in (one entry).
fn tag_key(length: usize) -> String {
    "k".repeat(length)
}

/// The requirement list a clause states for `TagKey`
/// (`smithy_query(query="shape", shape="TagMap,TagKey")`: the map's key is `@length` 1..128,
/// and declares no `@pattern`), in the order a clause states them: the maximum, then the
/// minimum.
fn tag_key_requirements() -> String {
    format!("[{}, {}]", at_most(128), at_least(1))
}

/// RULE: a constraint the model declares on a map's KEY shape is one validation error naming
/// the map member, quoting the map the request carried and listing the key shape's whole
/// declared set.
#[tokio::test]
async fn a_tag_keys_length_is_one_validation_error_at_the_map_member() {
    let router = router();
    let over_long = tag_key(129);
    let at_the_bound = tag_key(128);
    // `TagResource` addresses a resource this account holds, so the tagging row has one to
    // address: its refusal must be the tag key's and not a missing resource's.
    let application = create_application(&router, "tagged-by-arn").await;
    let tagged = arn(&format!("application/{application}"));

    // (case, the operation's URI, the tags it sends, the map a clause must quote — empty
    // where the request is not refused for its tag keys at all)
    let rows: Vec<(&str, String, Value, String)> = vec![
        (
            "a key one character past the maximum of 128",
            "/applications".to_string(),
            json!({ over_long.clone(): "over-limit" }),
            format!("{{{over_long}=over-limit}}"),
        ),
        (
            "a key at the maximum, which is stored",
            "/applications".to_string(),
            json!({ at_the_bound: "at-the-bound" }),
            String::new(),
        ),
        (
            "an empty key, which is under the minimum of 1",
            "/applications".to_string(),
            json!({ "": "orphan" }),
            "{=orphan}".to_string(),
        ),
        (
            "the same key on the operation that tags a resource",
            format!("/tags/{}", pct(&tagged)),
            json!({ over_long.clone(): "over-limit" }),
            format!("{{{over_long}=over-limit}}"),
        ),
        (
            "an over-long key beside a shorter one, which quotes the whole map",
            "/applications".to_string(),
            json!({ over_long.clone(): "over-limit", "a-short-key": "kept" }),
            format!("{{a-short-key=kept, {over_long}=over-limit}}"),
        ),
    ];

    for (case, uri, tags, quoted) in &rows {
        // `TagResource` carries the map alone; a create carries it beside the name its own
        // model requires.
        let body = match uri.starts_with("/tags/") {
            true => json!({ "Tags": tags }),
            false => json!({ "Name": "tagged", "Tags": tags }),
        };
        let answer = json_call(&router, "POST", uri, &body).await;
        let rendered = String::from_utf8_lossy(&answer.body).to_string();
        if quoted.is_empty() {
            assert!(
                !rendered.contains("Map keys"),
                "case {case:?}: a key inside its bound earns no map-key clause, got {rendered:?}"
            );
            continue;
        }
        assert_eq!(
            answer.status,
            400,
            "case {case:?}: expected the modelled refusal's 400, got {} / {rendered}",
            answer.status
        );
        assert_eq!(
            answer.error_code(),
            "BadRequestException",
            "case {case:?}: expected BadRequestException, got {:?}",
            answer.error_code()
        );
        let expected = format!(
            "1 validation error detected: Value '{quoted}' at 'tags' failed to satisfy \
             constraint: Map keys must satisfy constraint: {}",
            tag_key_requirements()
        );
        let actual = message_of(&answer)
            .unwrap_or_else(|| panic!("case {case:?}: no message in {}", answer.json()));
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the message {expected:?}, got {actual:?}"
        );
    }
}

/// RULE: a constraint one of a map's VALUES broke is stated at the MAP MEMBER, whether that
/// map is declared on the operation's own input or on a structure the input NESTS — the
/// clause names the member path the walk reports the entry under, down to the map and no
/// deeper.
///
/// The rows are both bounds of the value shape the nested map declares
/// (`smithy_query(query="shape", shape="DeploymentParameters,DynamicParameterMap")`: the map
/// is `@sensitive` and its values target `StringWithLengthBetween1And2048`), so neither
/// clause quotes a value.
#[tokio::test]
async fn a_nested_maps_value_constraint_is_stated_at_that_map() {
    let router = router();
    let value_set = format!("[{}, {}]", at_most(2048), at_least(1));
    let past_the_ceiling = "v".repeat(2049);

    // (case, the value one entry of the nested map carries)
    let rows: Vec<(&str, String)> = vec![
        ("a value past the ceiling of 2048", past_the_ceiling),
        ("a value under the floor of 1", String::new()),
    ];

    for (case, value) in &rows {
        let answer = json_call(
            &router,
            "POST",
            "/applications/app/experimentdefinitions/def/experimentruns",
            &json!({
                "DeploymentParameters": {
                    "DynamicExtensionParameters": { "ext#limit": value },
                },
            }),
        )
        .await;
        let rendered = String::from_utf8_lossy(&answer.body).to_string();
        assert_eq!(
            answer.status,
            400,
            "case {case:?}: expected the modelled refusal's 400, got {} / {rendered}",
            answer.status
        );
        let expected = format!(
            "1 validation error detected: Value at \
             'deploymentParameters.dynamicExtensionParameters' failed to satisfy constraint: \
             Map value must satisfy constraint: {value_set}"
        );
        let actual = message_of(&answer)
            .unwrap_or_else(|| panic!("case {case:?}: no message in {}", answer.json()));
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the message {expected:?}, got {actual:?}"
        );
        assert!(
            !rendered.contains("ext#limit"),
            "case {case:?}: a marked map is quoted nowhere in the refusal, got {rendered:?}"
        );
    }
}

/// The refusal's message, in the member this service's model declares for it.
fn message_of(answer: &Answer) -> Option<String> {
    answer.string("Message")
}
