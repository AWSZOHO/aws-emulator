// SPDX-License-Identifier: CC0-1.0

//! What a request the BOUNDARY refused left behind, read back through this service's own
//! reader.
//!
//! Every case drives the real request path — `MultiServiceRouter::dispatch` with `POST /`,
//! `X-Amz-Target: OpenSearchServerless.<Operation>` and an `awsJson1_0` body — so the
//! boundary validator, the protocol codec and the handlers all take part, exactly as they do
//! for an SDK client. The harness is the one `collection_lifecycle` and
//! `collection_group_lifecycle` own; nothing is rebuilt here.
//!
//! The rule under test: a request refused for one of its own members never reaches the
//! handler, so the resource it addressed is exactly as it was — the refusal is an answer and
//! not a partial write. This is the invariant the layer that STATES those refusals has to keep
//! (`crate::stated_clause_order` and `crate::quoted_refusal_value` cover what it says): it
//! answers the refusal itself, ahead of the operation, so a request it refuses must leave the
//! store untouched and a request it does NOT refuse must still be served.
//!
//! The table spans what the rule generalises over: a member refused for its length, one
//! refused for its expression, one refused for both at once, and the member the request
//! ADDRESSES as well as the one it would write — then the same group updated successfully, so
//! the suite cannot pass by nothing working at all.

use serde_json::{json, Value};

use crate::collection_group_lifecycle::{batch_get, create_group, detail_at};
use crate::collection_lifecycle::{call, emulator, text, CLIENT_ERROR};

/// The description the group is created with, which every refused request below must leave in
/// place.
const HELD_DESCRIPTION: &str = "held by the create";

/// The `description` of the single group `batch_get` reports for `id`.
async fn stored_description(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    id: &str,
) -> String {
    let answer = batch_get(router, "us-east-1", json!({ "ids": [id] })).await;
    let detail = detail_at(&answer, 0);
    assert_eq!(
        text(&detail, "id"),
        id,
        "case {case:?}: expected the read to report the group {id:?}, got {answer}"
    );
    text(&detail, "description")
}

#[tokio::test]
async fn a_request_the_boundary_refused_leaves_the_group_as_it_was() {
    let router = emulator();
    let created = create_group(
        &router,
        "us-east-1",
        json!({
            "name": "refusal-writes-nothing",
            "standbyReplicas": "DISABLED",
            "description": HELD_DESCRIPTION,
        }),
    )
    .await;
    let id = text(&created, "id");
    assert!(
        !id.is_empty(),
        "case \"the create\": expected a minted id, got {created}"
    );

    // (case, the request, the member its refusal is about)
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "a description past its maximum",
            json!({ "id": id, "description": "x".repeat(1001) }),
            "description",
        ),
        (
            "an id outside its expression",
            json!({ "id": "NOT-AN-ID", "description": "written by a refused request" }),
            "id",
        ),
        (
            "an id past its maximum and outside its expression",
            json!({ "id": "q".repeat(41), "description": "written by a refused request" }),
            "id",
        ),
        (
            "both members at fault at once",
            json!({ "id": "Q0", "description": "y".repeat(2000) }),
            "id",
        ),
    ];

    for (case, request, member) in rows {
        let (status, code, answer) = call(&router, "UpdateCollectionGroup", request).await;
        assert_eq!(
            (status, code.as_str()),
            (CLIENT_ERROR, "ValidationException"),
            "case {case:?}: expected {CLIENT_ERROR} ValidationException, got {status} {code} with {answer}"
        );
        let stated = text(&answer, "message");
        assert!(
            stated.contains(&format!("at '{member}'")),
            "case {case:?}: expected the refusal to name {member:?}, got {stated:?}"
        );
        let held = stored_description(&router, case, &id).await;
        assert_eq!(
            held, HELD_DESCRIPTION,
            "case {case:?}: expected the refused request to write nothing, got {held:?}"
        );
    }

    // And the request the boundary ACCEPTS is still served, so the rows above were refused
    // for their own members and not because nothing is served at all.
    let (status, code, answer) = call(
        &router,
        "UpdateCollectionGroup",
        json!({ "id": id, "description": "written by an accepted request" }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"an accepted update\": expected 200, got {status} {code} with {answer}"
    );
    let held = stored_description(&router, "an accepted update", &id).await;
    assert_eq!(
        held, "written by an accepted request",
        "case \"an accepted update\": expected the write to be readable, got {held:?}"
    );
}
