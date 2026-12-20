// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the SENTENCE a Voice Connector GROUP operation is refused with
//! when the group id in its URI label names no stored group.
//!
//! The rule pinned here: this service words a not-found refusal per OPERATION, not once for
//! the resource. The three operations that resolve a group id — the read, the update and the
//! delete — agree on the status (404), the error class (`NotFoundException`, the shape each
//! one's model declares with `@httpError 404`) and the `Code` (`NotFound`, a value of the
//! model's `ErrorCode` enum), so the `Message` is the only part of the answer that tells a
//! client WHICH call failed: the read names the id by the input member's prose words
//! ("voice connector group id") for an id the store never held a group under and labels it
//! `Id:` for one a delete removed, the update appends it bare for an id never held and labels
//! it `Id` (no colon) and quotes it for one a delete removed, and the delete labels it `ID` in
//! upper case and quotes it.
//!
//! The table spans the id forms the modelled `VoiceConnectorGroupId` admits (`NonEmptyString`,
//! pattern `\S`, `smithy_query(query="operation", operation="GetVoiceConnectorGroup")`): the
//! two lengths of the ids this emulator mints, a UUID, a dashed word, a digits-only id and a
//! single character — and, in the last case below, an id the EMULATOR minted and a delete then
//! removed, so no row is the shape of one recorded request. The update's body varies across
//! the rows too (an empty routing list, a list naming a connector, with and without a call
//! distribution type), because the sentence is the id's and not the body's.
//!
//! The REMOVED-id branch of the update's sentence has a table of its own at the end of this
//! suite: a set of ids this emulator minted for groups that differ in what they routed to, how
//! their calls were distributed and how they were named, each removed by a delete, so the one
//! sentence the update states for every removed id is pinned over a set of them.
//!
//! The harness is the sibling suite's (`crate::voice_connector_lifecycle`): one shared engine,
//! the service, and the router dispatching signed restJson1 requests to it, so routing,
//! deserialization, the modelled constraints, the handler and the response envelope are all
//! exercised.

use serde_json::{json, Value};

use crate::voice_connector_lifecycle::{call, emulator, Reply};

/// The class every one of the three refusals is answered under: the shape each operation's
/// model declares for a lookup failure (`smithy_query(query="operation",
/// operation="GetVoiceConnectorGroup")` and its update and delete counterparts list
/// `NotFoundException`, `@httpError 404`).
const NOT_FOUND_CLASS: &str = "NotFoundException";

/// The `Code` member each of them carries: the `NotFound` value of the model's `ErrorCode`
/// enum (`smithy_query(query="shape", shape="ErrorCode")`).
const NOT_FOUND_CODE: &str = "NotFound";

/// The sentence the group READ states for an id that resolves to nothing. It depends on
/// whether the store ever HELD a group under that id: one it held until a delete removed it is
/// reported with the id labelled `Id` and a colon, and one it never held is reported with the
/// id named by the input member's prose words, lower-cased and with no colon. Both quote the
/// id, and `crate::voice_connector_group_read_not_found_sentence` is the suite that pins the
/// read's two sentences; here they only decide which one a row expects.
fn expected_read_message(voice_connector_group_id: &str, previously_held: bool) -> String {
    if previously_held {
        format!("Could not find VoiceConnectorGroup for Id: '{voice_connector_group_id}'")
    } else {
        format!(
            "Could not find VoiceConnectorGroup for voice connector group id \
             '{voice_connector_group_id}'"
        )
    }
}

/// The fixed half of the sentence the group UPDATE states for an id the store NEVER held a
/// group under. The only variable part that follows is the id the request's URI label carried,
/// appended bare.
const UPDATE_NEVER_HELD_PREFIX: &str = "Could not find VoiceConnectorGroup for ";

/// The fixed half of the sentence the group UPDATE states for an id a delete removed, up to
/// the opening quote; the id and a closing quote follow.
const UPDATE_DELETED_PREFIX: &str = "Could not find VoiceConnectorGroup for Id '";

/// The sentence the group UPDATE states for a miss, which like the read's depends on whether
/// the store ever HELD a group under the id: one it held until a delete removed it is labelled
/// `Id` (mixed case, no colon) and quoted, and one it never held is appended bare.
pub fn expected_update_message(voice_connector_group_id: &str, previously_held: bool) -> String {
    if previously_held {
        format!("{UPDATE_DELETED_PREFIX}{voice_connector_group_id}'")
    } else {
        format!("{UPDATE_NEVER_HELD_PREFIX}{voice_connector_group_id}")
    }
}

/// The sentence the group DELETE states for the same miss: its own wording, with the id
/// labelled in upper case and quoted.
fn expected_delete_message(voice_connector_group_id: &str) -> String {
    format!("Could not find VoiceConnectorGroup for ID '{voice_connector_group_id}'")
}

/// The three calls that resolve a group id, each with the sentence worded for it:
/// `(case, method, path, body, the sentence)`. `update_body` is what the update carries, so a
/// row can vary it without varying the expected answer; `previously_held` says whether the
/// store once held a group under the id, which is what the read's wording turns on.
fn group_calls(
    voice_connector_group_id: &str,
    update_body: Value,
    previously_held: bool,
) -> Vec<(&'static str, &'static str, String, Option<Value>, String)> {
    let path = format!("/voice-connector-groups/{voice_connector_group_id}");
    vec![
        (
            "the group read",
            "GET",
            path.clone(),
            None,
            expected_read_message(voice_connector_group_id, previously_held),
        ),
        (
            "the group update",
            "PUT",
            path.clone(),
            Some(update_body),
            expected_update_message(voice_connector_group_id, previously_held),
        ),
        (
            "the group delete",
            "DELETE",
            path,
            None,
            expected_delete_message(voice_connector_group_id),
        ),
    ]
}

/// The bodies the update rows carry, cycled through the id forms below: the required members
/// with an empty routing list, a list naming one connector, and a list plus the optional call
/// distribution type (`smithy_query(query="operation",
/// operation="UpdateVoiceConnectorGroup")`).
fn update_bodies() -> Vec<Value> {
    vec![
        json!({ "Name": "group-miss-probe", "VoiceConnectorItems": [] }),
        json!({
            "Name": "group-miss-probe-2",
            "VoiceConnectorItems": [
                { "VoiceConnectorId": "abcdefghijklmnopqrstu", "Priority": 1 },
            ],
        }),
        json!({
            "Name": "group.miss_probe-3",
            "VoiceConnectorItems": [],
            "CallDistributionType": "LoadBalancedDistribution",
        }),
    ]
}

/// The `Message` member of a refusal, or a panic naming the case.
fn message_of(reply: &Reply, case: &str) -> String {
    reply.json(case)["Message"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a Message member, got {}",
                reply.json(case)
            )
        })
        .to_string()
}

/// Id forms a group id can take, as `(case, id)`. The member is `NonEmptyString` with pattern
/// `\S` (`smithy_query(query="operation", operation="GetVoiceConnectorGroup")`), so any
/// non-blank string is well formed; these span the lengths this emulator mints, the UUID form,
/// a dashed word, a digits-only id and the shortest id the pattern admits.
const ABSENT_IDS: [(&str, &str); 6] = [
    ("the 21-character minted form", "abcdefghijklmnopqrstu"),
    ("the 22-character minted form", "k2m4p6r8t0v2x4z6b8d0f2"),
    ("the uuid form", "0f1e2d3c-4b5a-6978-8765-43210fedcba9"),
    ("a dashed word", "a-group-id-nothing-holds"),
    ("a digits-only id", "123456789012345678901"),
    ("the shortest id the pattern admits", "x"),
];

/// Each of the three group operations refuses an id nothing holds with ITS OWN sentence, the
/// requested id its only variable part — over every id form, and with the status, the class
/// and the `Code` the model declares.
#[tokio::test]
async fn each_group_operation_states_its_own_not_found_sentence() {
    let router = emulator();
    let bodies = update_bodies();

    for (index, (id_case, id)) in ABSENT_IDS.iter().enumerate() {
        let body = bodies[index % bodies.len()].clone();
        for (call_case, method, path, request_body, expected) in group_calls(id, body, false) {
            let case = format!("{call_case} with {id_case}");
            let reply = call(&router, method, &path, request_body.clone()).await;
            assert_eq!(
                reply.status,
                404,
                "case {case:?}: expected HTTP 404, got {} with body {:?}",
                reply.status,
                String::from_utf8_lossy(&reply.body)
            );
            let class = reply.error_code(&case);
            assert_eq!(
                class, NOT_FOUND_CLASS,
                "case {case:?}: expected the {NOT_FOUND_CLASS} class, got {class:?}"
            );
            assert_eq!(
                reply.error_type.as_deref(),
                Some(NOT_FOUND_CLASS),
                "case {case:?}: expected x-amzn-errortype {NOT_FOUND_CLASS}, got {:?}",
                reply.error_type
            );
            let code = reply.json(&case)["Code"].clone();
            assert_eq!(
                code,
                json!(NOT_FOUND_CODE),
                "case {case:?}: expected the {NOT_FOUND_CODE} code, got {code}"
            );
            let message = message_of(&reply, &case);
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );

            // A refused call writes nothing, so asking again states the same sentence.
            let again = call(&router, method, &path, request_body).await;
            let repeated = message_of(&again, &case);
            assert_eq!(
                repeated, message,
                "case {case:?}: expected a second call to state {message:?}, got {repeated:?}"
            );
        }
    }
}

/// The sentence belongs to the OPERATION: for one id, the read, the update and the delete
/// state three sentences that differ from one another, so no two of these calls are reported
/// alike.
#[tokio::test]
async fn the_three_group_operations_state_different_sentences() {
    let router = emulator();
    let bodies = update_bodies();

    for (index, (id_case, id)) in ABSENT_IDS.iter().enumerate() {
        let body = bodies[index % bodies.len()].clone();
        let mut stated: Vec<String> = Vec::new();
        for (call_case, method, path, request_body, _) in group_calls(id, body, false) {
            let case = format!("{call_case} with {id_case}");
            let reply = call(&router, method, &path, request_body).await;
            assert_eq!(
                reply.status, 404,
                "case {case:?}: expected HTTP 404, got {}",
                reply.status
            );
            let message = message_of(&reply, &case);
            assert!(
                !stated.contains(&message),
                "case {case:?}: expected a sentence of its own, got {message:?}, already stated \
                 by another operation"
            );
            stated.push(message);
        }
    }
}

/// The sentences are stated for a MISS only: a group the store holds is read, updated and
/// deleted rather than refused, and the id the EMULATOR minted for it then states each
/// operation's own sentence once the delete has removed it.
#[tokio::test]
async fn a_stored_group_is_served_rather_than_refused() {
    let router = emulator();
    let case = "a stored group, then the same id after its delete";

    let created = call(
        &router,
        "POST",
        "/voice-connector-groups",
        Some(json!({ "Name": "group-miss-subject", "VoiceConnectorItems": [] })),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {case:?}: expected the create to answer HTTP 201, got {} with body {:?}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    let id = created.json(case)["VoiceConnectorGroup"]["VoiceConnectorGroupId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a minted VoiceConnectorGroupId, got {}",
                created.json(case)
            )
        })
        .to_string();
    let path = format!("/voice-connector-groups/{id}");

    let read = call(&router, "GET", &path, None).await;
    assert_eq!(
        read.status,
        200,
        "case {case:?}: expected HTTP 200 from the read of a stored group, got {} with body {:?}",
        read.status,
        String::from_utf8_lossy(&read.body)
    );
    let updated = call(
        &router,
        "PUT",
        &path,
        Some(json!({ "Name": "group-miss-subject-renamed", "VoiceConnectorItems": [] })),
    )
    .await;
    assert_eq!(
        updated.status,
        202,
        "case {case:?}: expected HTTP 202 from the update of a stored group, got {} with body {:?}",
        updated.status,
        String::from_utf8_lossy(&updated.body)
    );
    let deleted = call(&router, "DELETE", &path, None).await;
    assert_eq!(
        deleted.status,
        204,
        "case {case:?}: expected HTTP 204 from the delete of a stored group, got {} with body {:?}",
        deleted.status,
        String::from_utf8_lossy(&deleted.body)
    );

    // The group is gone, so every one of the three calls states the sentence worded for it,
    // with an id this emulator minted rather than one written by hand.
    let body = json!({ "Name": "group-miss-subject-again", "VoiceConnectorItems": [] });
    for (call_case, method, call_path, request_body, expected) in group_calls(&id, body, true) {
        let after_delete = call(&router, method, &call_path, request_body).await;
        assert_eq!(
            after_delete.status,
            404,
            "case {case:?}: expected HTTP 404 from {call_case} after the delete, got {} with \
             body {:?}",
            after_delete.status,
            String::from_utf8_lossy(&after_delete.body)
        );
        let message = message_of(&after_delete, case);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {call_case} to state {expected:?}, got {message:?}"
        );
    }
}

/// The UPDATE's sentence is a TEMPLATE per miss: for an id the store never held a group under,
/// the fixed text `Could not find VoiceConnectorGroup for ` and then the id, bare; for an id a
/// delete removed, `Could not find VoiceConnectorGroup for Id '`, the id and a closing quote.
/// Checked structurally rather than against a second copy of the string, over every id form
/// above and over an id this emulator minted and a delete then removed, so a never-held id
/// labelled or quoted, and a removed id left bare or labelled with a colon, both fail.
#[tokio::test]
async fn the_group_update_words_each_miss_with_its_own_template() {
    let router = emulator();
    let bodies = update_bodies();

    // The hand-written forms, which no group was ever held under, plus one the emulator minted
    // for a group a delete removed: the two misses are worded apart.
    let created = call(
        &router,
        "POST",
        "/voice-connector-groups",
        Some(json!({ "Name": "group-update-template-subject", "VoiceConnectorItems": [] })),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {:?}: expected the create to answer HTTP 201, got {} with body {:?}",
        "the minted group",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    let minted = created.json("the minted group")["VoiceConnectorGroup"]["VoiceConnectorGroupId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: expected a minted VoiceConnectorGroupId, got {}",
                "the minted group",
                created.json("the minted group")
            )
        })
        .to_string();
    let deleted = call(
        &router,
        "DELETE",
        &format!("/voice-connector-groups/{minted}"),
        None,
    )
    .await;
    assert_eq!(
        deleted.status,
        204,
        "case {:?}: expected HTTP 204 from the delete, got {} with body {:?}",
        "the minted group",
        deleted.status,
        String::from_utf8_lossy(&deleted.body)
    );

    let mut rows: Vec<(String, String, bool)> = ABSENT_IDS
        .iter()
        .map(|(id_case, id)| ((*id_case).to_string(), (*id).to_string(), false))
        .collect();
    rows.push((
        "an id this emulator minted, then deleted".to_string(),
        minted,
        true,
    ));

    for (index, (id_case, id, previously_held)) in rows.iter().enumerate() {
        let case = format!("the group update with {id_case}");
        let reply = call(
            &router,
            "PUT",
            &format!("/voice-connector-groups/{id}"),
            Some(bodies[index % bodies.len()].clone()),
        )
        .await;
        assert_eq!(
            reply.status,
            404,
            "case {case:?}: expected HTTP 404, got {} with body {:?}",
            reply.status,
            String::from_utf8_lossy(&reply.body)
        );
        let message = message_of(&reply, &case);
        let (prefix, expected_rest) = if *previously_held {
            (UPDATE_DELETED_PREFIX, format!("{id}'"))
        } else {
            (UPDATE_NEVER_HELD_PREFIX, id.to_string())
        };
        let Some(rest) = message.strip_prefix(prefix) else {
            panic!("case {case:?}: expected a sentence starting {prefix:?}, got {message:?}");
        };
        assert_eq!(
            rest, expected_rest,
            "case {case:?}: expected {expected_rest:?} after the fixed text {prefix:?}, got \
             {rest:?}"
        );
    }
}

/// The groups a removed id can have been: `(case, the create body, whether its routing has to
/// be emptied before the delete)`. `{connector-<n>}` stands for the id of the `n`th Voice
/// Connector seeded below, since a group may only route to connectors that exist.
///
/// The rows differ along everything the removed-id rule generalises over — how many connectors
/// the group routed to (none, one, the per-group maximum of three:
/// `smithy_query(query="shape", shape="VoiceConnectorItem")` documents "Limit: 3
/// VoiceConnectorItems per Voice Connector group"), whether its items stated a priority, which
/// `CallDistributionType` it carried (both values of `smithy_query(query="shape",
/// shape="CallDistributionType")`, and none at all) and the form of its name (a dashed word, a
/// name with a space, one with a dot and an underscore, and the shortest
/// `VoiceConnectorGroupName` the modelled `length 1..256` admits) — because the sentence is the
/// removed ID's and nothing else's.
const REMOVED_GROUPS: [(&str, &str, bool); 4] = [
    (
        "a group that routed to nothing",
        r#"{ "Name": "removed-group-empty", "VoiceConnectorItems": [] }"#,
        false,
    ),
    (
        "a group that routed to one connector, priority weighted",
        r#"{
            "Name": "removed group one member",
            "CallDistributionType": "PriorityWeightedDistribution",
            "VoiceConnectorItems": [{ "VoiceConnectorId": "{connector-0}", "Priority": 2 }]
        }"#,
        true,
    ),
    (
        "a group that routed to the per-group maximum of connectors",
        r#"{
            "Name": "removed.group_three_members",
            "VoiceConnectorItems": [
                { "VoiceConnectorId": "{connector-0}", "Priority": 1 },
                { "VoiceConnectorId": "{connector-1}", "Priority": 2 },
                { "VoiceConnectorId": "{connector-2}", "Priority": 3 }
            ]
        }"#,
        true,
    ),
    (
        "a load-balanced group whose items stated no priority",
        r#"{
            "Name": "r",
            "CallDistributionType": "LoadBalancedDistribution",
            "VoiceConnectorItems": [{ "VoiceConnectorId": "{connector-1}" }]
        }"#,
        true,
    ),
];

/// RULE: the UPDATE states ONE sentence for every id this account HELD a group under until a
/// delete removed it — the fixed text `Could not find VoiceConnectorGroup for Id '`, the id the
/// request's URI label carried, and a closing quote — whatever the group had been and whatever
/// the refused update's body carries, and never the sentence the READ or the DELETE states for
/// that same id.
///
/// Every id here is one the EMULATOR minted and a delete then removed, so the removed-id branch
/// is pinned over a SET of ids rather than the single one the other suites drive, and no row is
/// the shape of a recorded request.
#[tokio::test]
async fn the_group_update_states_one_sentence_for_every_removed_group_id() {
    let router = emulator();
    let bodies = update_bodies();
    // The connectors the groups below route to: as many as the per-group maximum, so a row can
    // name three distinct ones.
    let connectors = crate::voice_connector_group_deletion::seed_connectors(&router, 3).await;

    for (index, (group_case, create_body, empty_first)) in REMOVED_GROUPS.iter().enumerate() {
        let mut create_json = (*create_body).to_string();
        for (seeded, connector) in connectors.iter().enumerate() {
            create_json = create_json.replace(&format!("{{connector-{seeded}}}"), connector);
        }
        let body: Value = serde_json::from_str(&create_json)
            .unwrap_or_else(|e| panic!("case {group_case:?}: expected a JSON create body ({e})"));
        let created = call(&router, "POST", "/voice-connector-groups", Some(body)).await;
        assert_eq!(
            created.status,
            201,
            "case {group_case:?}: expected the create to answer HTTP 201, got {} with body {:?}",
            created.status,
            String::from_utf8_lossy(&created.body)
        );
        let id = created.json(group_case)["VoiceConnectorGroup"]["VoiceConnectorGroupId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {group_case:?}: expected a minted VoiceConnectorGroupId, got {}",
                    created.json(group_case)
                )
            })
            .to_string();
        let path = format!("/voice-connector-groups/{id}");

        // A group that still routes to connectors cannot be deleted, so its routing is emptied
        // first — the same operation whose refusal is checked below, on its success path.
        if *empty_first {
            let emptied = call(
                &router,
                "PUT",
                &path,
                Some(json!({ "Name": "removed-group-emptied", "VoiceConnectorItems": [] })),
            )
            .await;
            assert_eq!(
                emptied.status,
                202,
                "case {group_case:?}: expected the emptying update to answer HTTP 202, got {} \
                 with body {:?}",
                emptied.status,
                String::from_utf8_lossy(&emptied.body)
            );
        }
        let deleted = call(&router, "DELETE", &path, None).await;
        assert_eq!(
            deleted.status,
            204,
            "case {group_case:?}: expected the delete to answer HTTP 204, got {} with body {:?}",
            deleted.status,
            String::from_utf8_lossy(&deleted.body)
        );

        // The id now names nothing, so the update states the removed-id sentence for it. The
        // body varies per row; the sentence does not.
        let update_body = bodies[index % bodies.len()].clone();
        let case = format!("the update of {group_case} after its delete");
        let refused = call(&router, "PUT", &path, Some(update_body.clone())).await;
        assert_eq!(
            refused.status,
            404,
            "case {case:?}: expected HTTP 404, got {} with body {:?}",
            refused.status,
            String::from_utf8_lossy(&refused.body)
        );
        let class = refused.error_code(&case);
        assert_eq!(
            class, NOT_FOUND_CLASS,
            "case {case:?}: expected the {NOT_FOUND_CLASS} class, got {class:?}"
        );
        let code = refused.json(&case)["Code"].clone();
        assert_eq!(
            code,
            json!(NOT_FOUND_CODE),
            "case {case:?}: expected the {NOT_FOUND_CODE} code, got {code}"
        );
        let message = message_of(&refused, &case);
        let expected = expected_update_message(&id, true);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        let Some(rest) = message.strip_prefix(UPDATE_DELETED_PREFIX) else {
            panic!(
                "case {case:?}: expected a sentence starting {UPDATE_DELETED_PREFIX:?}, got \
                 {message:?}"
            );
        };
        assert_eq!(
            rest,
            format!("{id}'"),
            "case {case:?}: expected the requested id quoted after the fixed text, got {rest:?}"
        );

        // Refusing wrote nothing, so the same call states the same sentence again.
        let again = call(&router, "PUT", &path, Some(update_body)).await;
        let repeated = message_of(&again, &case);
        assert_eq!(
            repeated, message,
            "case {case:?}: expected a second update to state {message:?}, got {repeated:?}"
        );

        // And the two sibling operations over the same path word the same removed id their own
        // way, so the three helpers are not one.
        let read = call(&router, "GET", &path, None).await;
        let read_message = message_of(&read, &case);
        assert_eq!(
            read_message,
            expected_read_message(&id, true),
            "case {case:?}: expected the read to state {:?}, got {read_message:?}",
            expected_read_message(&id, true)
        );
        let delete = call(&router, "DELETE", &path, None).await;
        let delete_message = message_of(&delete, &case);
        assert_eq!(
            delete_message,
            expected_delete_message(&id),
            "case {case:?}: expected the delete to state {:?}, got {delete_message:?}",
            expected_delete_message(&id)
        );
        for (sibling, stated) in [("the read", &read_message), ("the delete", &delete_message)] {
            assert_ne!(
                stated, &message,
                "case {case:?}: expected {sibling} to state a sentence of its own, got the \
                 update's {message:?}"
            );
        }
    }
}
