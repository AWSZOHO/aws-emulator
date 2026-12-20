// SPDX-License-Identifier: CC0-1.0

//! The tag-VALUE grammar, asserted on every operation of this service that submits a tag
//! value, end to end over the restJson1 wire.
//!
//! The rule under test, one level above the one request that filed the issue:
//!
//! > A tag value may be drawn only from the alphabet AppSync states for a tag — letters,
//! > numbers, spaces and `_ . : / = + - @` — so a value carrying any other character is
//! > refused with the service's own `BadRequestException` (400) and the one sentence that
//! > states that alphabet, and nothing is written; a value drawn from it is served and
//! > round-trips.
//!
//! The alphabet is that stated set rather than `TagValue`'s expression read character by
//! character (`@pattern "^[\s\w+-=\.:/@]*$"`, `smithy_query(query="shape",
//! shape="TagMap,TagValue")`): its `+-=` run is a regex RANGE — `+` through `=`, which spans
//! `,`, `;` and `<` as well as the digits — so a value carrying one of those three satisfies
//! the expression while standing outside the set the service admits, and a judgement made on
//! the expression alone admits values AWS refuses.
//!
//! The rows differ along what the rule generalises over: the OPERATION carrying the value
//! (every operation of this service whose input declares a `TagMap` — the four creates, over
//! both API families and both URI surfaces, and the tagging surface's own write), WHICH
//! character puts the value outside the alphabet (each of the three the expression's range
//! admits by accident, and marks outside the range as well), WHERE in the value it sits, and
//! how many entries the map holds. The served rows span the whole stated alphabet, so a
//! refusal is about the character rather than about the operation.
//!
//! The harness (`call`, `router`, `Answer`) is the error-contract suite's, the Event-API
//! configuration builder the Event-API suite's, the namespace fixture the channel-namespace
//! suite's and the tagging requests the tag suites' — reused rather than copied.

use serde_json::{json, Value};

use crate::channel_namespaces::create_event_api;
use crate::error_contract::{call, router};
use crate::event_api::event_config;
use crate::tag_resource::{list_tags, tag_map, tag_resource, TAG_WRITE_STATUS};

/// AppSync's own modelled error for a request that is not well formed, and its status:
/// `BadRequestException`, `@httpError(400)`
/// (`smithy_query(query="shape", shape="BadRequestException")`).
const BAD_REQUEST: &str = "BadRequestException";
const BAD_REQUEST_STATUS: u16 = 400;

/// The sentence the service refuses an out-of-alphabet tag with: the characters a tag may
/// hold, and nothing of the request. The service's own copy is
/// `state::INVALID_TAG_VALUE_MESSAGE`; it is transcribed here so a change of wording is
/// caught rather than followed.
const TAG_GRAMMAR: &str = "Tags can only contain letters, numbers, spaces, and the following \
                           special characters: _ . : / = + - @";

/// One tag map a call may carry: what it exercises, and its entries.
struct Map {
    case: &'static str,
    pairs: Vec<(String, String)>,
}

/// A pair, as a row writes one.
fn pair(key: &str, value: &str) -> (String, String) {
    (key.to_string(), value.to_string())
}

/// The REFUSED maps: each carries a VALUE outside the stated alphabet. Every key is inside
/// `TagKey`'s own rule, so what each row breaks is the value's.
fn refused_maps() -> Vec<Map> {
    vec![
        // The three marks the declared expression's `+-=` range admits by accident, each
        // after an otherwise legal prefix.
        Map {
            case: "a semicolon after a legal prefix",
            pairs: vec![pair("team", "team;a")],
        },
        Map {
            case: "a comma between two legal runs",
            pairs: vec![pair("stage", "beta,gamma")],
        },
        Map {
            case: "an opening angle bracket",
            pairs: vec![pair("stage", "beta<1")],
        },
        // Marks outside that range as well, so the rule is about the alphabet rather than
        // about those three.
        Map {
            case: "a closing angle bracket",
            pairs: vec![pair("stage", "beta>1")],
        },
        Map {
            case: "an asterisk at the end",
            pairs: vec![pair("stage", "beta*")],
        },
        Map {
            case: "a hash at the start",
            pairs: vec![pair("stage", "#beta")],
        },
        // Where the offending character sits, and how many entries the map holds.
        Map {
            case: "a semicolon alone as the whole value",
            pairs: vec![pair("stage", ";")],
        },
        Map {
            case: "an offending value beside two well-formed entries",
            pairs: vec![
                pair("alpha", "fine"),
                pair("zeta", "orders;more"),
                pair("note", ""),
            ],
        },
    ]
}

/// The SERVED maps: every value is drawn from the stated alphabet, spanning it whole.
fn served_maps() -> Vec<Map> {
    vec![
        Map {
            case: "a value spanning every character the sentence names",
            pairs: vec![pair("stage", "Letters09 _.:/=+-@")],
        },
        Map {
            case: "a hyphenated value beside an empty one",
            pairs: vec![pair("team", "team-a"), pair("note", "")],
        },
        Map {
            case: "a value of digits alone",
            pairs: vec![pair("build", "20261216")],
        },
    ]
}

/// One create that carries a `TagMap`: what it is called, where it is served, and the body
/// it takes for a given tag map.
struct Create {
    operation: &'static str,
    method: &'static str,
    path: String,
    /// The body carrying `tags`, given a name no other row of this suite uses and the map.
    body: fn(&str, Value) -> Value,
    /// The member of the answer the created resource is reported under, for a served row;
    /// `None` for a create this suite cannot see through to a 200 (see the served test).
    answered_under: Option<&'static str>,
}

/// A `CreateApi` body: the Event API surface, which carries `tags` beside its `eventConfig`.
fn event_api_body(name: &str, tags: Value) -> Value {
    json!({
        "name": name,
        "eventConfig": event_config(&["API_KEY"], &["API_KEY"], &["API_KEY"], &["API_KEY"], None),
        "tags": tags,
    })
}

/// A `CreateGraphqlApi` body: the v1 control plane's own API create.
fn graphql_api_body(name: &str, tags: Value) -> Value {
    json!({"name": name, "authenticationType": "API_KEY", "tags": tags})
}

/// A `CreateChannelNamespace` body: a resource created UNDER an `Api`.
fn namespace_body(name: &str, tags: Value) -> Value {
    json!({"name": name, "tags": tags})
}

/// A `CreateDomainName` body: the v1 control plane's custom-domain create, whose certificate
/// is read after the tags are judged.
fn domain_name_body(name: &str, tags: Value) -> Value {
    json!({
        "domainName": format!("{name}.example.com"),
        "certificateArn": "arn:aws:acm:us-east-1:000000000000:certificate/tag-value-0001",
        "tags": tags,
    })
}

/// Every create this service serves that carries a `TagMap`. Source: the input shapes that
/// declare the member (`smithy_query(query="operation",
/// operation="CreateApi,CreateGraphqlApi,CreateChannelNamespace,CreateDomainName")`).
fn creates(event_api_id: &str) -> Vec<Create> {
    vec![
        Create {
            operation: "CreateApi",
            method: "POST",
            path: "/v2/apis".to_string(),
            body: event_api_body,
            answered_under: Some("api"),
        },
        Create {
            operation: "CreateGraphqlApi",
            method: "POST",
            path: "/v1/apis".to_string(),
            body: graphql_api_body,
            answered_under: Some("graphqlApi"),
        },
        Create {
            operation: "CreateChannelNamespace",
            method: "POST",
            path: format!("/v2/apis/{event_api_id}/channelNamespaces"),
            body: namespace_body,
            answered_under: Some("channelNamespace"),
        },
        Create {
            operation: "CreateDomainName",
            method: "POST",
            path: "/v1/domainnames".to_string(),
            body: domain_name_body,
            // A custom domain is created only against a certificate this account holds in
            // ACM, which this router does not mount, so the served rows of this create are
            // asserted by the refusal they do NOT take rather than by a 200.
            answered_under: None,
        },
    ]
}

/// A name no other row of this suite uses, drawn from the row's own coordinates: the
/// strictest name shape among the creates below is `Namespace`
/// (`^([A-Za-z0-9](?:[A-Za-z0-9\-]{0,48}[A-Za-z0-9])?)$`,
/// `smithy_query(query="shape", shape="Namespace")`), so the spelling holds letters, digits
/// and hyphens only.
fn unique_name(operation: &str, index: usize) -> String {
    format!("{operation}-tagvalue-{index}")
}

/// RULE: a value outside the stated alphabet refuses every create that carries tags, with
/// the sentence that states the alphabet and nothing of the request.
#[tokio::test]
async fn a_tag_value_outside_the_alphabet_refuses_every_create() {
    let router = router();
    let event_api_id = create_event_api(&router, "Api_tag_value", &["API_KEY"]).await;

    for create in creates(&event_api_id) {
        for (index, map) in refused_maps().into_iter().enumerate() {
            let case = format!("{} with {}", create.operation, map.case);
            let name = unique_name(create.operation, index);
            let answer = call(
                &router,
                create.method,
                &create.path,
                Some((create.body)(&name, tag_map(&map.pairs))),
            )
            .await;
            assert_eq!(
                (answer.status, answer.error_type.as_str()),
                (BAD_REQUEST_STATUS, BAD_REQUEST),
                "case {case:?}: expected {BAD_REQUEST_STATUS} {BAD_REQUEST}, got {answer:?}"
            );
            assert_eq!(
                answer.message, TAG_GRAMMAR,
                "case {case:?}: expected the tag grammar {TAG_GRAMMAR:?}, got {:?}",
                answer.message
            );
            for (_, value) in &map.pairs {
                assert!(
                    value.is_empty() || !answer.message.contains(value.as_str()),
                    "case {case:?}: expected the sentence to echo no submitted value, got {:?}",
                    answer.message
                );
            }
        }
    }
}

/// RULE: a refused create wrote NOTHING — no API, no channel namespace and no custom domain
/// is left behind, so the listings report only the fixture.
#[tokio::test]
async fn a_create_refused_for_a_tag_value_leaves_no_resource_behind() {
    let router = router();
    let event_api_id = create_event_api(&router, "Api_tag_value_state", &["API_KEY"]).await;

    for create in creates(&event_api_id) {
        for (index, map) in refused_maps().into_iter().enumerate() {
            let name = unique_name(create.operation, index);
            let answer = call(
                &router,
                create.method,
                &create.path,
                Some((create.body)(&name, tag_map(&map.pairs))),
            )
            .await;
            assert_eq!(
                answer.status, BAD_REQUEST_STATUS,
                "case {} with {}: expected the row to be refused, got {answer:?}",
                create.operation, map.case
            );
            // The resource the refused create named is absent from its own reader too, so
            // the refusal left no record a later call could resolve.
            if create.operation == "CreateChannelNamespace" {
                let read = call(
                    &router,
                    "GET",
                    &format!("/v2/apis/{event_api_id}/channelNamespaces/{name}"),
                    None,
                )
                .await;
                assert_eq!(
                    (read.status, read.error_type.as_str()),
                    (404, "NotFoundException"),
                    "case {} with {}: expected the namespace to be absent, got {read:?}",
                    create.operation,
                    map.case
                );
            }
        }
    }

    // (the listing, the member the listed resources arrive under, how many the fixture left)
    let listings: Vec<(String, &str, usize)> = vec![
        ("/v2/apis".to_string(), "apis", 1),
        ("/v1/apis".to_string(), "graphqlApis", 0),
        (
            format!("/v2/apis/{event_api_id}/channelNamespaces"),
            "channelNamespaces",
            0,
        ),
        ("/v1/domainnames".to_string(), "domainNameConfigs", 0),
    ];
    for (path, member, expected) in listings {
        let listed = call(&router, "GET", &path, None).await;
        assert_eq!(
            listed.status, 200,
            "case the listing {path:?}: expected 200, got {listed:?}"
        );
        let held = listed.body[member]
            .as_array()
            .map(Vec::len)
            .unwrap_or_default();
        assert_eq!(
            held, expected,
            "case the listing {path:?}: expected {expected} resources after the refused \
             creates, got {listed:?}"
        );
    }
}

/// RULE: the tagging surface's own WRITE applies the same rule — a value outside the
/// alphabet is refused with the same sentence and the stored map is untouched, while a value
/// drawn from the alphabet is written and read back.
#[tokio::test]
async fn a_tag_value_outside_the_alphabet_refuses_the_tagging_write() {
    let router = router();
    let created = call(
        &router,
        "POST",
        "/v1/apis",
        Some(json!({
            "name": "Api-tag-value-write",
            "authenticationType": "API_KEY",
            "tags": {"env": "prod"},
        })),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case \"fixture\": expected CreateGraphqlApi 200, got {created:?}"
    );
    let arn = created.body["graphqlApi"]["arn"]
        .as_str()
        .expect("the created API carries an ARN")
        .to_string();

    for map in refused_maps() {
        let answer = tag_resource(&router, &arn, tag_map(&map.pairs)).await;
        assert_eq!(
            (
                answer.status,
                answer.error_type.as_str(),
                answer.message.as_str()
            ),
            (BAD_REQUEST_STATUS, BAD_REQUEST, TAG_GRAMMAR),
            "case \"TagResource with {}\": expected {BAD_REQUEST_STATUS} {BAD_REQUEST} \
             {TAG_GRAMMAR:?}, got {answer:?}",
            map.case
        );
        let listed = list_tags(&router, &arn).await;
        assert_eq!(
            listed.body["tags"],
            json!({"env": "prod"}),
            "case \"TagResource with {}\": expected the refused write to change nothing, got \
             {listed:?}",
            map.case
        );
    }

    for map in served_maps() {
        let written = tag_resource(&router, &arn, tag_map(&map.pairs)).await;
        assert_eq!(
            written.status, TAG_WRITE_STATUS,
            "case \"TagResource with {}\": expected {TAG_WRITE_STATUS}, got {written:?}",
            map.case
        );
        let listed = list_tags(&router, &arn).await;
        for (key, value) in &map.pairs {
            assert_eq!(
                listed.body["tags"][key.as_str()].as_str(),
                Some(value.as_str()),
                "case \"TagResource with {}\": expected {key:?} to round-trip, got {listed:?}",
                map.case
            );
        }
    }
}

/// RULE's other half: a map whose values are all drawn from the stated alphabet is served by
/// every create and round-trips, so the rows above are refused for the character rather than
/// for the operation. The one create whose success needs a certificate this router cannot
/// resolve is asserted by the refusal it does NOT take.
#[tokio::test]
async fn a_tag_value_inside_the_alphabet_round_trips_through_every_create() {
    let router = router();
    let event_api_id = create_event_api(&router, "Api_tag_value_served", &["API_KEY"]).await;

    for create in creates(&event_api_id) {
        for (index, map) in served_maps().into_iter().enumerate() {
            let case = format!("{} with {}", create.operation, map.case);
            let name = unique_name(create.operation, 100 + index);
            let answer = call(
                &router,
                create.method,
                &create.path,
                Some((create.body)(&name, tag_map(&map.pairs))),
            )
            .await;
            match create.answered_under {
                Some(member) => {
                    assert_eq!(
                        answer.status, 200,
                        "case {case:?}: expected the create to be served, got {answer:?}"
                    );
                    assert_eq!(
                        answer.body[member]["tags"],
                        tag_map(&map.pairs),
                        "case {case:?}: expected the tags to be reported back, got {answer:?}"
                    );
                }
                None => assert_ne!(
                    answer.message, TAG_GRAMMAR,
                    "case {case:?}: expected no tag-grammar refusal, got {answer:?}"
                ),
            }
        }
    }
}
