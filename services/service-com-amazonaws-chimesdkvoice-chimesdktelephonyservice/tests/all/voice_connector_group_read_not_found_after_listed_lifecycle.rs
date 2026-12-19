// SPDX-License-Identifier: CC0-1.0

//! The sentence `GetVoiceConnectorGroup` states for a group id a DELETE removed, after the
//! group has been listed, renamed, emptied and unlisted, end to end over the wire.
//!
//! The rule pinned here: which not-found sentence the read states for a group id that resolves
//! to no stored group is settled by ONE fact — whether this account held a group under that id
//! until an accepted delete removed it — so every id of that class is refused 404
//! `NotFoundException` with `Code` `NotFound` and the `Message`
//! `Could not find VoiceConnectorGroup for Id: '<VoiceConnectorGroupId>'`, the requested id
//! being the sentence's only variable part, however the group reached its delete and whatever
//! the account did around it. Everything else a lifecycle can carry — how much the group
//! routed to and at which priorities, whether it was renamed and emptied first, how its
//! listing was paged, which other groups live beside it, whether the connectors it routed to
//! were deleted afterwards, and how many times the removed id has been read since — leaves
//! that fact, and so the sentence, untouched; an id in the same store no create ever minted a
//! group under keeps the other sentence throughout.
//!
//! The rows differ along what the rule generalises over: the routing the group held (none, one
//! member, the documented per-group maximum, each at stated priorities), whether an update
//! renamed it before the delete, the page size its listing was walked at (both published
//! `MaxResults` bounds and one between them —
//! `smithy_query(query="operation", operation="ListVoiceConnectorGroups")`), how many other
//! groups the store holds at the time, and whether its former member connectors outlive it.
//!
//! The harness is the sibling suites' (`crate::voice_connector_lifecycle`,
//! `crate::voice_connector_group_deletion` and `crate::voice_connector_group_listing`): one
//! shared engine, the service, and the router dispatching restJson1 requests to it, so
//! routing, deserialization, the modelled constraints, the handler and the response envelope
//! are all exercised.

use serde_json::{json, Value};
use smithy_server_runtime::multi_service_router::MultiServiceRouter;

use crate::voice_connector_group_deletion::{create_group, seed_connectors};
use crate::voice_connector_group_listing::walk;
use crate::voice_connector_lifecycle::{call, emulator};

/// The class the read is refused under (`smithy_query(query="operation",
/// operation="GetVoiceConnectorGroup")` lists `NotFoundException`, `@httpError 404`).
const NOT_FOUND_CLASS: &str = "NotFoundException";

/// The `Code` it carries: the `NotFound` value of the model's `ErrorCode` enum
/// (`smithy_query(query="shape", shape="ErrorCode")`).
const NOT_FOUND_CODE: &str = "NotFound";

/// The fixed text the read states for an id a group was HELD under until a delete removed it,
/// up to the opening quote.
const DELETED_PREFIX: &str = "Could not find VoiceConnectorGroup for Id: '";

/// The fixed text the read states for an id this account never held a group under.
const NEVER_HELD_PREFIX: &str = "Could not find VoiceConnectorGroup for voice connector group id '";

/// What closes either sentence after the id.
const MESSAGE_SUFFIX: &str = "'";

/// A well-formed group id (`VoiceConnectorGroupId` is `NonEmptyString`, pattern `\S` —
/// `smithy_query(query="operation", operation="GetVoiceConnectorGroup")`) of the same length as
/// the ids this emulator mints, used to show the other sentence is still reachable in the same
/// store. It carries letters a minted id cannot, so no create can ever mint it.
const NEVER_MINTED_ID: &str = "k3m5p7r9t1v3x5z7b9d1f";

/// Read `id` and assert the whole refusal for a group id a delete removed: the status, the
/// class, the `x-amzn-errortype` header, the `Code`, the labelled sentence, and that the only
/// thing between that sentence's fixed halves is the requested id.
async fn assert_read_reports_a_removed_group(router: &MultiServiceRouter, case: &str, id: &str) {
    let message = read_message(router, case, id).await;
    let expected = format!("{DELETED_PREFIX}{id}{MESSAGE_SUFFIX}");
    assert_eq!(
        message, expected,
        "case {case:?}: expected {expected:?}, got {message:?}"
    );
    let slot = message
        .strip_prefix(DELETED_PREFIX)
        .and_then(|rest| rest.strip_suffix(MESSAGE_SUFFIX));
    assert_eq!(
        slot,
        Some(id),
        "case {case:?}: expected the sentence's only variable part to be the requested id \
         {id:?}, got {slot:?} in {message:?}"
    );
}

/// Read `id` and assert the refusal's status, class, header and `Code`, handing back the
/// `Message` it stated.
async fn read_message(router: &MultiServiceRouter, case: &str, id: &str) -> String {
    let reply = call(router, "GET", &format!("/voice-connector-groups/{id}"), None).await;
    assert_eq!(
        reply.status,
        404,
        "case {case:?}: expected HTTP 404, got {} with body {:?}",
        reply.status,
        String::from_utf8_lossy(&reply.body)
    );
    let class = reply.error_code(case);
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
    let body = reply.json(case);
    assert_eq!(
        body["Code"],
        json!(NOT_FOUND_CODE),
        "case {case:?}: expected the {NOT_FOUND_CODE} code, got {body}"
    );
    body["Message"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a Message member, got {body}"))
        .to_string()
}

/// Assert `id` is among the groups a paged walk at `page_size` reports (or is absent from
/// them, for `listed` false).
async fn assert_listed(
    router: &MultiServiceRouter,
    case: &str,
    id: &str,
    page_size: usize,
    listed: bool,
) {
    let ids: Vec<String> = walk(router, case, page_size)
        .await
        .iter()
        .map(|group| {
            group["VoiceConnectorGroupId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a listed group has no id: {group}"))
                .to_string()
        })
        .collect();
    assert_eq!(
        ids.iter().any(|listed_id| listed_id == id),
        listed,
        "case {case:?}: expected the listing to {} {id:?} when paged by {page_size}, got {ids:?}",
        if listed { "report" } else { "omit" }
    );
}

/// One lifecycle a group id can stop resolving through.
#[derive(Debug, Clone, Copy)]
struct Lifecycle {
    /// What the row is called in an assertion.
    case: &'static str,
    /// The priority each member the group is created with carries; its length is how many
    /// connectors the group routes to. The documented per-group maximum is 3.
    priorities: &'static [i64],
    /// Whether the update before the delete also RENAMES the group.
    rename: bool,
    /// The page size the group's listing is walked at.
    page_size: usize,
    /// How many other groups the store holds beside it.
    survivors: usize,
    /// Whether the connectors it routed to are deleted after the group is.
    drop_connectors: bool,
}

/// The lifecycles driven below. They differ in the routing the group held and at which
/// priorities, in whether it was renamed before being emptied, in the page size its listing was
/// walked at (the published `MaxResults` bounds 1 and 100, and one between them), in how many
/// other groups stood beside it, and in whether its former members outlived it.
const LIFECYCLES: [Lifecycle; 5] = [
    Lifecycle {
        case: "a group that routed nowhere, deleted at once",
        priorities: &[],
        rename: false,
        page_size: 1,
        survivors: 0,
        drop_connectors: false,
    },
    Lifecycle {
        case: "one member at priority 3, renamed and emptied, then deleted",
        priorities: &[3],
        rename: true,
        page_size: 2,
        survivors: 1,
        drop_connectors: false,
    },
    Lifecycle {
        case: "one member at priority 1, emptied under its own name, then deleted",
        priorities: &[1],
        rename: false,
        page_size: 100,
        survivors: 2,
        drop_connectors: false,
    },
    Lifecycle {
        case: "the per-group maximum of members, renamed and emptied, then deleted",
        priorities: &[3, 2, 1],
        rename: true,
        page_size: 1,
        survivors: 0,
        drop_connectors: false,
    },
    Lifecycle {
        case: "one member at priority 2, deleted, then its connector deleted too",
        priorities: &[2],
        rename: false,
        page_size: 2,
        survivors: 1,
        drop_connectors: true,
    },
];

/// Run `lifecycle` to its delete and hand back the id the emulator minted for the group, which
/// by then names no stored group, together with the ids of the groups left standing.
async fn run_lifecycle(router: &MultiServiceRouter, lifecycle: Lifecycle) -> (String, Vec<String>) {
    let case = lifecycle.case;
    let connectors = seed_connectors(router, lifecycle.priorities.len().max(1)).await;
    let items: Vec<Value> = lifecycle
        .priorities
        .iter()
        .zip(connectors.iter())
        .map(|(priority, id)| json!({ "VoiceConnectorId": id, "Priority": priority }))
        .collect();

    let mut survivors = Vec::new();
    for index in 0..lifecycle.survivors {
        let (id, _) = create_group(
            router,
            case,
            json!({ "Name": format!("standing-by-{index}") }),
        )
        .await;
        survivors.push(id);
    }

    let (id, created) = create_group(
        router,
        case,
        json!({ "Name": "listed-then-deleted", "VoiceConnectorItems": items }),
    )
    .await;
    let path = format!("/voice-connector-groups/{id}");
    assert_listed(router, case, &id, lifecycle.page_size, true).await;

    // A group that still routes to a connector cannot be deleted, so every row that holds one
    // is emptied first; a row that also renames states a new Name in the same update.
    if !lifecycle.priorities.is_empty() || lifecycle.rename {
        let name = if lifecycle.rename {
            "renamed-before-delete"
        } else {
            created["Name"].as_str().unwrap_or("listed-then-deleted")
        };
        let updated = call(
            router,
            "PUT",
            &path,
            Some(json!({ "Name": name, "VoiceConnectorItems": [] })),
        )
        .await;
        assert_eq!(
            updated.status,
            202,
            "case {case:?}: expected the emptying update to answer HTTP 202, got {} with body {:?}",
            updated.status,
            String::from_utf8_lossy(&updated.body)
        );
        assert_eq!(
            updated.json(case)["VoiceConnectorGroup"]["Name"],
            json!(name),
            "case {case:?}: expected the update to report the name {name:?}, got {}",
            updated.json(case)["VoiceConnectorGroup"]
        );
        assert_listed(router, case, &id, lifecycle.page_size, true).await;
    }

    let deleted = call(router, "DELETE", &path, None).await;
    assert_eq!(
        deleted.status,
        204,
        "case {case:?}: expected the delete to answer HTTP 204, got {} with body {:?}",
        deleted.status,
        String::from_utf8_lossy(&deleted.body)
    );
    assert_listed(router, case, &id, lifecycle.page_size, false).await;

    if lifecycle.drop_connectors {
        for connector in &connectors {
            let gone = call(
                router,
                "DELETE",
                &format!("/voice-connectors/{connector}"),
                None,
            )
            .await;
            assert_eq!(
                gone.status,
                204,
                "case {case:?}: expected the former member connector {connector:?} to delete, \
                 got {}",
                gone.status
            );
        }
    }

    (id, survivors)
}

/// RULE: a group id an accepted delete removed is read back 404 `NotFoundException` / `Code`
/// `NotFound` with the id labelled `Id:`, however the group was routed, renamed, listed and
/// emptied on its way there — while an id of the same form in the same store that no create
/// ever minted keeps the other sentence, and the groups left standing are still read 200.
#[tokio::test]
async fn a_group_deleted_after_a_listed_lifecycle_is_read_back_with_the_labelled_sentence() {
    for lifecycle in LIFECYCLES {
        let router = emulator();
        let (id, survivors) = run_lifecycle(&router, lifecycle).await;
        let case = lifecycle.case;

        assert_read_reports_a_removed_group(&router, case, &id).await;

        // The read writes nothing, so asking again states the same sentence.
        assert_read_reports_a_removed_group(&router, &format!("{case} (read again)"), &id).await;

        // The sentence follows the store's record of THIS id, not the id's form: an id of the
        // same minted length that nothing was ever held under is worded the other way.
        let never_held_case = format!("{case}, beside an id nothing was ever held under");
        let never_held = read_message(&router, &never_held_case, NEVER_MINTED_ID).await;
        let expected = format!("{NEVER_HELD_PREFIX}{NEVER_MINTED_ID}{MESSAGE_SUFFIX}");
        assert_eq!(
            never_held, expected,
            "case {never_held_case:?}: expected {expected:?}, got {never_held:?}"
        );

        // Nothing else was swept up with the group.
        for survivor in &survivors {
            let reply = call(
                &router,
                "GET",
                &format!("/voice-connector-groups/{survivor}"),
                None,
            )
            .await;
            assert_eq!(
                reply.status,
                200,
                "case {case:?}: expected the group {survivor:?} beside it to stay readable, got \
                 {} with body {:?}",
                reply.status,
                String::from_utf8_lossy(&reply.body)
            );
        }
    }
}

/// RULE (the durability half): the fact the sentence reports is the account's, so it outlives
/// everything that happens after the delete — repeated reads, paged walks of the listing at
/// every published page size, other groups created and deleted beside it, and the removal of
/// the connectors the group once routed to. The sentence is identical after each.
#[tokio::test]
async fn the_labelled_sentence_survives_whatever_happens_after_the_delete() {
    let router = emulator();
    let lifecycle = LIFECYCLES[1];
    let (id, _) = run_lifecycle(&router, lifecycle).await;
    let expected = format!("{DELETED_PREFIX}{id}{MESSAGE_SUFFIX}");

    let connectors = seed_connectors(&router, 1).await;
    let mut steps: Vec<String> = Vec::new();

    for page_size in [1_usize, 2, 100] {
        let case = format!("after a paged walk at {page_size}");
        assert_listed(&router, &case, &id, page_size, false).await;
        steps.push(case);
    }

    // Another group minted and removed: a second entry in the account's record of removed ids
    // does not displace this one.
    let (other, _) = create_group(
        &router,
        "another group minted after the delete",
        json!({
            "Name": "minted-afterwards",
            "VoiceConnectorItems": [{ "VoiceConnectorId": connectors[0], "Priority": 1 }],
        }),
    )
    .await;
    steps.push("after another group was created".to_string());
    let other_path = format!("/voice-connector-groups/{other}");
    let emptied = call(
        &router,
        "PUT",
        &other_path,
        Some(json!({ "Name": "minted-afterwards", "VoiceConnectorItems": [] })),
    )
    .await;
    assert_eq!(
        emptied.status,
        202,
        "expected the other group's emptying update to answer HTTP 202, got {}",
        emptied.status
    );
    let gone = call(&router, "DELETE", &other_path, None).await;
    assert_eq!(
        gone.status,
        204,
        "expected the other group's delete to answer HTTP 204, got {}",
        gone.status
    );
    steps.push("after another group was deleted".to_string());

    let connector_gone = call(
        &router,
        "DELETE",
        &format!("/voice-connectors/{}", connectors[0]),
        None,
    )
    .await;
    assert_eq!(
        connector_gone.status,
        204,
        "expected the connector created afterwards to delete, got {}",
        connector_gone.status
    );
    steps.push("after that group's connector was deleted".to_string());

    for case in steps {
        let message = read_message(&router, &case, &id).await;
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        // The other removed id is reported the same way, from the same record.
        let other_case = format!("{case}, reading the group minted afterwards");
        let other_message = read_message(&router, &other_case, &other).await;
        let other_expected = format!("{DELETED_PREFIX}{other}{MESSAGE_SUFFIX}");
        assert_eq!(
            other_message, other_expected,
            "case {other_case:?}: expected {other_expected:?}, got {other_message:?}"
        );
    }
}
