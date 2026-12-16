// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for WHICH SENTENCE each operation of this service states when the
//! identifier its URI label carries resolves to no stored resource.
//!
//! The rule pinned here: a not-found refusal's `Message` belongs to the OPERATION that
//! answered it, not to the resource or to the path — every operation that resolves an
//! identifier from its URI label states the one fixed text recorded for THAT operation, with
//! the requested identifier as the only variable part. The operations agree on everything the
//! model fixes — the status (404), the error class (`NotFoundException`, the shape each one's
//! model declares with `@httpError 404`) and the `Code` member (`NotFound`, a value of the
//! model's `ErrorCode` enum) — so the sentence is the only part of the answer that tells a
//! client WHICH lookup failed, and two operations over one path (the three routes under
//! `/voice-connectors/{VoiceConnectorId}/termination/credentials`, the three under
//! `/voice-connector-groups/{VoiceConnectorGroupId}`) are free to word it differently.
//!
//! The table below spans the operations the rule holds for — the credential write, read and
//! delete, and the group read, update and delete — crossed with the identifier forms their
//! modelled members admit: both branches of `VoiceConnectorId`'s pattern
//! (`^([a-z0-9]{21,22}|[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})$`,
//! `smithy_query(query="operation", operation="PutVoiceConnectorTerminationCredentials")`) at
//! both admitted short-form lengths, and the free `NonEmptyString` forms a group id takes
//! (pattern `\S`, `smithy_query(query="operation", operation="UpdateVoiceConnectorGroup")`).
//! The request BODY varies along the table too — no credentials, one, several, one user name
//! named for deletion or several, an empty routing list and a populated one with and without a
//! call distribution type — because the sentence is the identifier's and not the body's. The
//! last case drives an identifier the EMULATOR minted and a delete then removed, so no row is
//! the shape of one recorded request.
//!
//! One operation's fixed text is not the same for both ways an identifier can fail to resolve:
//! the group READ and the group UPDATE each report an id the store HELD a group under until a
//! delete removed it differently from an id it never held one under, which
//! `crate::voice_connector_group_read_not_found_sentence` and
//! `crate::voice_connector_group_not_found` are the suites for. Here that only decides which of
//! those sentences a row expects.
//!
//! The harness is the sibling suite's (`crate::voice_connector_lifecycle`): one shared engine,
//! the service, and the router dispatching signed restJson1 requests to it, so routing (the two
//! POSTs the model separates by the `operation` query literal included), deserialization, the
//! modelled constraints, the handler and the response envelope are all exercised.

use serde_json::{json, Value};

use crate::voice_connector_lifecycle::{call, emulator, Reply};

/// The error class every one of these refusals is answered under: the shape each operation's
/// model declares for a lookup failure (`smithy_query(query="operation",
/// operation="PutVoiceConnectorTerminationCredentials")` and its siblings list
/// `NotFoundException`, `@httpError 404`).
const NOT_FOUND_CLASS: &str = "NotFoundException";

/// The `Code` member each of them carries: the `NotFound` value of the model's `ErrorCode` enum
/// (`smithy_query(query="shape", shape="ErrorCode")`).
const NOT_FOUND_CODE: &str = "NotFound";

/// One operation of the table: what to call it in a failure, the request it is driven with, and
/// the sentence it states for the identifier the path carries.
struct Refusal {
    operation: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    expected: String,
}

/// The sentence `PutVoiceConnectorTerminationCredentials` states: the connector spelled as one
/// word, the identifier introduced by `for` and carried bare.
fn expected_credentials_write(voice_connector_id: &str) -> String {
    format!("Could not find VoiceConnector for {voice_connector_id}")
}

/// The sentence `ListVoiceConnectorTerminationCredentials` states — the write's wording, which
/// these two operations happen to share.
fn expected_credentials_read(voice_connector_id: &str) -> String {
    format!("Could not find VoiceConnector for {voice_connector_id}")
}

/// The sentence `DeleteVoiceConnectorTerminationCredentials` states: the resource spelled as
/// TWO words, the identifier introduced by a colon and quoted.
fn expected_credentials_delete(voice_connector_id: &str) -> String {
    format!("Could not find Voice Connector: '{voice_connector_id}'")
}

/// The sentence `GetVoiceConnectorGroup` states for an id that resolves to no stored group,
/// which depends on whether the store ever HELD a group under it: an id it held one under
/// until a delete removed it is labelled `Id` with a colon, and an id it never held one under
/// is named by the input member's prose words, lower-cased and with no colon. Both are quoted.
fn expected_group_read(voice_connector_group_id: &str, previously_held: bool) -> String {
    if previously_held {
        format!("Could not find VoiceConnectorGroup for Id: '{voice_connector_group_id}'")
    } else {
        format!(
            "Could not find VoiceConnectorGroup for voice connector group id \
             '{voice_connector_group_id}'"
        )
    }
}

/// The sentence `UpdateVoiceConnectorGroup` states, which like the read's depends on whether
/// the store ever held a group under the id: labelled `Id` (no colon) and quoted for one a
/// delete removed, appended bare for one never held. Taken from the suite that owns this
/// sentence's table (`crate::voice_connector_group_not_found`), so the two tables cannot drift
/// apart.
fn expected_group_update(voice_connector_group_id: &str, previously_held: bool) -> String {
    crate::voice_connector_group_not_found::expected_update_message(
        voice_connector_group_id,
        previously_held,
    )
}

/// The sentence `DeleteVoiceConnectorGroup` states: the identifier labelled `ID` in upper case,
/// with no colon, and quoted.
fn expected_group_delete(voice_connector_group_id: &str) -> String {
    format!("Could not find VoiceConnectorGroup for ID '{voice_connector_group_id}'")
}

/// The shared credentials path (`http.uri` of
/// `ListVoiceConnectorTerminationCredentials`).
fn credentials_path(voice_connector_id: &str) -> String {
    format!("/voice-connectors/{voice_connector_id}/termination/credentials")
}

/// A group's own path (`http.uri` of `GetVoiceConnectorGroup`).
fn group_path(voice_connector_group_id: &str) -> String {
    format!("/voice-connector-groups/{voice_connector_group_id}")
}

/// The three credential operations against one connector id, each with the sentence worded for
/// it. `credentials` is what the write carries and `usernames` what the delete names, so a row
/// can vary both without varying the expected answer.
fn credentials_refusals(
    voice_connector_id: &str,
    credentials: Value,
    usernames: Value,
) -> Vec<Refusal> {
    vec![
        Refusal {
            operation: "the credential write",
            method: "POST",
            path: format!("{}?operation=put", credentials_path(voice_connector_id)),
            body: Some(credentials),
            expected: expected_credentials_write(voice_connector_id),
        },
        Refusal {
            operation: "the credential read",
            method: "GET",
            path: credentials_path(voice_connector_id),
            body: None,
            expected: expected_credentials_read(voice_connector_id),
        },
        Refusal {
            operation: "the credential delete",
            method: "POST",
            path: format!("{}?operation=delete", credentials_path(voice_connector_id)),
            body: Some(usernames),
            expected: expected_credentials_delete(voice_connector_id),
        },
    ]
}

/// The three group operations against one group id, each with the sentence worded for it.
/// `previously_held` says whether the store once held a group under the id, which is what the
/// read's wording turns on.
fn group_refusals(
    voice_connector_group_id: &str,
    update_body: Value,
    previously_held: bool,
) -> Vec<Refusal> {
    vec![
        Refusal {
            operation: "the group read",
            method: "GET",
            path: group_path(voice_connector_group_id),
            body: None,
            expected: expected_group_read(voice_connector_group_id, previously_held),
        },
        Refusal {
            operation: "the group update",
            method: "PUT",
            path: group_path(voice_connector_group_id),
            body: Some(update_body),
            expected: expected_group_update(voice_connector_group_id, previously_held),
        },
        Refusal {
            operation: "the group delete",
            method: "DELETE",
            path: group_path(voice_connector_group_id),
            body: None,
            expected: expected_group_delete(voice_connector_group_id),
        },
    ]
}

/// The bodies a credential write is driven with, cycled through the rows: no `Credentials`
/// member at all, one credential, and several. Both members are optional
/// (`smithy_query(query="shape", shape="Credential")`).
fn write_bodies() -> Vec<Value> {
    vec![
        json!({}),
        json!({ "Credentials": [{ "Username": "miss-user", "Password": "Pass-Miss" }] }),
        json!({
            "Credentials": [
                { "Username": "miss-user-1", "Password": "Pass-Miss-1" },
                { "Username": "miss-user-2" },
            ],
        }),
    ]
}

/// The bodies a credential delete is driven with: `Usernames` is `@required`
/// (`smithy_query(query="operation",
/// operation="DeleteVoiceConnectorTerminationCredentials")`), so every row names at least the
/// empty list.
fn delete_bodies() -> Vec<Value> {
    vec![
        json!({ "Usernames": [] }),
        json!({ "Usernames": ["miss-user"] }),
        json!({ "Usernames": ["miss-user-1", "miss-user-2"] }),
    ]
}

/// The bodies a group update is driven with: the required members with an empty routing list, a
/// list naming one connector, and a list plus the optional call distribution type
/// (`smithy_query(query="operation", operation="UpdateVoiceConnectorGroup")`).
fn update_bodies() -> Vec<Value> {
    vec![
        json!({ "Name": "sentence-probe", "VoiceConnectorItems": [] }),
        json!({
            "Name": "sentence-probe-2",
            "VoiceConnectorItems": [
                { "VoiceConnectorId": "abcdefghijklmnopqrstu", "Priority": 1 },
            ],
        }),
        json!({
            "Name": "sentence.probe_3",
            "VoiceConnectorItems": [],
            "CallDistributionType": "LoadBalancedDistribution",
        }),
    ]
}

/// Connector id forms the modelled pattern admits, as `(case, id)`: both short-form lengths and
/// the UUID form, spelled with characters the recorded ids do not use.
const ABSENT_CONNECTOR_IDS: [(&str, &str); 4] = [
    ("a 21-character id", "zq7w3n1k5h9d2s6g4j8b0"),
    ("a 22-character id", "m4x8c2v6b0n5q9w3e7r1t5"),
    ("a digits-only 21-character id", "135792468013579246801"),
    ("a uuid-form id", "7c1e9a4b-0d3f-4a62-9b8e-15d7c0a3f2e4"),
];

/// Group id forms, as `(case, id)`: the member is `NonEmptyString` with pattern `\S`, so any
/// non-blank string is well formed.
const ABSENT_GROUP_IDS: [(&str, &str); 4] = [
    ("a 21-character id", "p3r7t1y5u9i3o7a1s5d9f"),
    ("a 22-character id", "h2j6k0l4z8x2c6v0b4n8m2"),
    ("a dashed word", "a-group-nothing-holds"),
    ("the shortest id the pattern admits", "q"),
];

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

/// Drive one row and return the sentence it stated, having checked everything the model fixes:
/// the status, the class on the wire and in the `x-amzn-errortype` header, the `Code` member,
/// and the sentence recorded for this operation.
async fn assert_refusal(
    router: &smithy_server_runtime::multi_service_router::MultiServiceRouter,
    refusal: &Refusal,
    id_case: &str,
) -> String {
    let case = format!("{} with {id_case}", refusal.operation);
    let reply = call(router, refusal.method, &refusal.path, refusal.body.clone()).await;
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
    let body = reply.json(&case);
    assert_eq!(
        body["Code"],
        json!(NOT_FOUND_CODE),
        "case {case:?}: expected the {NOT_FOUND_CODE} code, got {body}"
    );
    let message = message_of(&reply, &case);
    assert_eq!(
        message, refusal.expected,
        "case {case:?}: expected {:?}, got {message:?}",
        refusal.expected
    );
    message
}

/// Every operation that resolves a connector id under the credentials path states ITS OWN
/// sentence for an id nothing holds — over every id form the modelled pattern admits, and
/// whatever the request body carries.
#[tokio::test]
async fn each_credentials_operation_states_its_own_not_found_sentence() {
    let router = emulator();
    let writes = write_bodies();
    let deletes = delete_bodies();

    for (index, (id_case, id)) in ABSENT_CONNECTOR_IDS.iter().enumerate() {
        let rows = credentials_refusals(
            id,
            writes[index % writes.len()].clone(),
            deletes[index % deletes.len()].clone(),
        );
        let mut stated: Vec<(&'static str, String)> = Vec::new();
        for refusal in &rows {
            let message = assert_refusal(&router, refusal, id_case).await;
            stated.push((refusal.operation, message));
        }

        // The delete's wording is the one the wire words differently from the other two, so a
        // client CAN tell the delete's refusal from the write's and the read's.
        let write = &stated[0].1;
        let read = &stated[1].1;
        let delete = &stated[2].1;
        assert_eq!(
            write, read,
            "case {id_case:?}: expected the write and the read to state one sentence, got \
             {write:?} and {read:?}"
        );
        assert_ne!(
            write, delete,
            "case {id_case:?}: expected the delete to state a sentence of its own, got the \
             write's {write:?}"
        );

        // And none of them is the sentence the top-level connector read states for the same
        // miss: that one would be the shared constructor leaking into these operations.
        let connector = call(&router, "GET", &format!("/voice-connectors/{id}"), None).await;
        assert_eq!(
            connector.status, 404,
            "case {id_case:?}: expected HTTP 404 from the connector read, got {}",
            connector.status
        );
        let connector_message = message_of(&connector, id_case);
        for (operation, message) in &stated {
            assert_ne!(
                message, &connector_message,
                "case {id_case:?}: expected {operation} to state a sentence of its own, got the \
                 connector read's {connector_message:?}"
            );
        }
    }
}

/// The same rule for the three operations that resolve a GROUP id: each states its own sentence,
/// and all three differ from one another.
#[tokio::test]
async fn each_group_operation_states_its_own_not_found_sentence() {
    let router = emulator();
    let updates = update_bodies();

    for (index, (id_case, id)) in ABSENT_GROUP_IDS.iter().enumerate() {
        let rows = group_refusals(id, updates[index % updates.len()].clone(), false);
        let mut stated: Vec<String> = Vec::new();
        for refusal in &rows {
            stated.push(assert_refusal(&router, refusal, id_case).await);
        }
        for (first, second) in [(0usize, 1usize), (0, 2), (1, 2)] {
            assert_ne!(
                stated[first], stated[second],
                "case {id_case:?}: expected {} and {} to state different sentences, got \
                 {:?} and {:?}",
                rows[first].operation, rows[second].operation, stated[first], stated[second]
            );
        }
    }
}

/// The sentences are stated for a MISS the EMULATOR itself created, and stating one changes
/// nothing a later caller sees: a connector and a group are minted, used, deleted, and the six
/// refusals then name those very ids — after which the store still holds exactly what the
/// creates and the deletes left in it.
#[tokio::test]
async fn the_sentences_follow_a_minted_resource_a_delete_removed() {
    let router = emulator();
    let case = "a minted connector and group, used then deleted";

    // The connector the group will route to, and the one whose credentials are written: the
    // group has to reference a connector that exists, so the kept one is that reference.
    let mut minted: Vec<String> = Vec::new();
    for name in ["sentence-connector-one", "sentence-connector-two"] {
        let created = call(
            &router,
            "POST",
            "/voice-connectors",
            Some(json!({ "Name": name, "RequireEncryption": true })),
        )
        .await;
        assert_eq!(
            created.status,
            201,
            "case {case:?}: expected the create to answer HTTP 201, got {} with body {:?}",
            created.status,
            String::from_utf8_lossy(&created.body)
        );
        minted.push(
            created.json(case)["VoiceConnector"]["VoiceConnectorId"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected a minted VoiceConnectorId, got {}",
                        created.json(case)
                    )
                })
                .to_string(),
        );
    }
    let (removed_connector, kept_connector) = (minted[0].clone(), minted[1].clone());

    // The credentials of the connector that is about to go: written, read back, then taken away
    // with the connector itself. The credentials are a sub-resource of the connector's
    // TERMINATION configuration, so that configuration is written before the credentials are.
    let configured = call(
        &router,
        "PUT",
        &format!("/voice-connectors/{removed_connector}/termination"),
        Some(json!({ "Termination": { "CallingRegions": ["US"] } })),
    )
    .await;
    assert_eq!(
        configured.status,
        200,
        "case {case:?}: expected the termination write to answer HTTP 200, got {} with body {:?}",
        configured.status,
        String::from_utf8_lossy(&configured.body)
    );
    let written = call(
        &router,
        "POST",
        &format!("{}?operation=put", credentials_path(&removed_connector)),
        Some(json!({ "Credentials": [{ "Username": "sentence-user", "Password": "Pass-S" }] })),
    )
    .await;
    assert_eq!(
        written.status,
        204,
        "case {case:?}: expected the credential write to answer HTTP 204, got {} with body {:?}",
        written.status,
        String::from_utf8_lossy(&written.body)
    );
    let read = call(&router, "GET", &credentials_path(&removed_connector), None).await;
    assert_eq!(
        read.status,
        200,
        "case {case:?}: expected the credential read to answer HTTP 200, got {} with body {:?}",
        read.status,
        String::from_utf8_lossy(&read.body)
    );
    assert_eq!(
        read.json(case)["Usernames"],
        json!(["sentence-user"]),
        "case {case:?}: expected the stored user name reported, got {}",
        read.json(case)
    );

    let created_group = call(
        &router,
        "POST",
        "/voice-connector-groups",
        Some(json!({
            "Name": "sentence-group",
            "VoiceConnectorItems": [{ "VoiceConnectorId": kept_connector, "Priority": 1 }],
        })),
    )
    .await;
    assert_eq!(
        created_group.status,
        201,
        "case {case:?}: expected the group create to answer HTTP 201, got {} with body {:?}",
        created_group.status,
        String::from_utf8_lossy(&created_group.body)
    );
    let removed_group = created_group.json(case)["VoiceConnectorGroup"]["VoiceConnectorGroupId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a minted VoiceConnectorGroupId, got {}",
                created_group.json(case)
            )
        })
        .to_string();

    // The group routes to a connector, and a group with associated connectors cannot be
    // deleted, so the routing is emptied first — which is also the update's success path, the
    // same operation whose refusal is checked below.
    let emptied = call(
        &router,
        "PUT",
        &group_path(&removed_group),
        Some(json!({ "Name": "sentence-group", "VoiceConnectorItems": [] })),
    )
    .await;
    assert_eq!(
        emptied.status,
        202,
        "case {case:?}: expected the group update to answer HTTP 202, got {} with body {:?}",
        emptied.status,
        String::from_utf8_lossy(&emptied.body)
    );
    assert_eq!(
        emptied.json(case)["VoiceConnectorGroup"]["VoiceConnectorItems"],
        json!([]),
        "case {case:?}: expected the emptied routing reported, got {}",
        emptied.json(case)
    );

    for (what, method, path) in [
        ("the group", "DELETE", group_path(&removed_group)),
        (
            "the connector",
            "DELETE",
            format!("/voice-connectors/{removed_connector}"),
        ),
    ] {
        let deleted = call(&router, method, &path, None).await;
        assert_eq!(
            deleted.status,
            204,
            "case {case:?}: expected the delete of {what} to answer HTTP 204, got {} with body \
             {:?}",
            deleted.status,
            String::from_utf8_lossy(&deleted.body)
        );
    }

    // The ids the emulator minted now name nothing, and each operation states its own sentence
    // for them.
    for refusal in credentials_refusals(
        &removed_connector,
        json!({ "Credentials": [{ "Username": "sentence-user-after" }] }),
        json!({ "Usernames": ["sentence-user"] }),
    ) {
        assert_refusal(&router, &refusal, "a minted connector a delete removed").await;
    }
    for refusal in group_refusals(
        &removed_group,
        json!({
            "Name": "sentence-group-after",
            "VoiceConnectorItems": [{ "VoiceConnectorId": kept_connector, "Priority": 1 }],
        }),
        true,
    ) {
        assert_refusal(&router, &refusal, "a minted group a delete removed").await;
    }

    // Nothing the refusals touched became a resource: the stores hold the survivor alone.
    let connectors = call(&router, "GET", "/voice-connectors", None).await;
    let held: Vec<String> = connectors.json(case)["VoiceConnectors"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a connector list, got {}",
                connectors.json(case)
            )
        })
        .iter()
        .map(|connector| {
            connector["VoiceConnectorId"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    assert_eq!(
        held,
        vec![kept_connector.clone()],
        "case {case:?}: expected only the surviving connector {kept_connector:?} held, got \
         {held:?}"
    );
    let groups = call(&router, "GET", "/voice-connector-groups", None).await;
    let held_groups = groups.json(case)["VoiceConnectorGroups"]
        .as_array()
        .map(|listed| listed.len())
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a group list, got {}",
                groups.json(case)
            )
        });
    assert_eq!(
        held_groups, 0,
        "case {case:?}: expected no group held after the delete, got {}",
        groups.json(case)
    );
}
