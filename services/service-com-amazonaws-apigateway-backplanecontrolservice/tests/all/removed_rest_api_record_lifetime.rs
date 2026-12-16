// SPDX-License-Identifier: CC0-1.0

//! How long the `RestApi` RECORD lives once `DeleteRestApi` has accepted its removal,
//! asserted on the wire.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The emulator, the request builder and the
//! `CreateRestApi` / `CreateDeployment` / `CreateDomainName` / `CreateBasePathMapping`
//! helpers are this crate's existing harness.
//!
//! The RULE under test: the record's lifetime ENDS the moment the delete is accepted, and
//! nothing lengthens it. The account then holds no API under that identifier, so every later
//! call that resolves it — a read, and the DELETE itself — is refused with the
//! account-qualified identifier sentence
//! (`crate::rest_api_identifier_refusals::no_such_api`), whether it arrives while the
//! accepted removal is still travelling through the control plane or long after it has gone
//! through, and whether or not another resource's record was pointed AT that identifier in
//! between. A delete is therefore not idempotent: the 202 reports a removal this call
//! accepted, and the 404 that every later one answers is how a client establishes the API is
//! gone.
//!
//! What this adds to its siblings: `rest_api_identifier_refusals` asserts the sentence over
//! identifiers the account never held and over a second delete issued straight away, and
//! `accepted_rest_api_delete_reference` asserts which REFERENCES the id still resolves for
//! while the accepted removal is in flight. Neither drives a delete issued AFTER that window
//! has closed, nor asserts that the reference admitted inside it leaves the record gone — the
//! two things a teardown that keeps deleting until it sees the refusal depends on.
//!
//! The rows differ along what the rule generalises over: what the API carried when it was
//! removed (a flat API, one with a deployed stage), and whether a record of another resource
//! was pointed at its identifier inside the window.

use serde_json::json;

use crate::base_path_mapping::{create_mapping, deployed_api};
use crate::domain_name_collection::created_domain;
use crate::rest_api_identifier_refusals::no_such_api;
use crate::rest_api_lifecycle::{create_api, page_items, string_member, Answer, Gateway};

/// How long this suite gives an accepted removal to go through before giving up on it: far
/// longer than the span itself, so a loaded host cannot make the wait the thing that fails.
const CLOSING_DEADLINE: ::std::time::Duration = ::std::time::Duration::from_secs(60);

/// How often the closing window is looked at again; see [`CLOSING_DEADLINE`].
const POLL_INTERVAL: ::std::time::Duration = ::std::time::Duration::from_millis(50);

/// The modelled refusal of a `restApiId` that resolves to no API of the account, as the
/// operations below declare it: `NotFoundException` at HTTP 404
/// (`smithy_query(query="operation", operation="DeleteRestApi")`).
const NOT_FOUND: (u16, &str) = (404, "NotFoundException");

/// `DeleteRestApi` for `api`.
async fn delete_api(gateway: &Gateway, api: &str) -> Answer {
    gateway.call("DELETE", &format!("/restapis/{api}"), None).await
}

/// `GetRestApi` for `api`.
async fn get_api(gateway: &Gateway, api: &str) -> Answer {
    gateway.call("GET", &format!("/restapis/{api}"), None).await
}

/// Assert `answer` is the modelled refusal of the identifier `api`: the status, the error
/// class and the account-qualified sentence, so what is asserted is the whole refusal a
/// client reads and not just its status.
fn assert_gone(answer: &Answer, api: &str, case: &str) {
    assert_eq!(
        answer.status, NOT_FOUND.0,
        "case {case}: expected {} for an API the account no longer holds, got {} with {:?}",
        NOT_FOUND.0, answer.status, answer.body
    );
    assert_eq!(
        answer.error.as_deref(),
        Some(NOT_FOUND.1),
        "case {case}: expected {}, got {:?}",
        NOT_FOUND.1,
        answer.error
    );
    assert_eq!(
        answer.body["message"].as_str(),
        Some(no_such_api(api).as_str()),
        "case {case}: expected the message {:?}, got {:?}",
        no_such_api(api),
        answer.body["message"]
    );
}

/// One row: what the API carried when its removal was accepted, and whether a record of
/// another resource was pointed at its identifier while that removal was in flight.
struct Row {
    case: &'static str,
    /// Whether the API carries a deployed stage, which is what a base path mapping may name.
    deployed: bool,
    /// Whether a `BasePathMapping` is created against the identifier inside the window.
    referenced: bool,
}

#[tokio::test]
async fn a_removed_rest_api_is_refused_by_every_later_delete_inside_the_window_and_past_it() {
    let gateway = Gateway::new();

    let rows = [
        Row {
            case: "a flat API, nothing pointed at it",
            deployed: false,
            referenced: false,
        },
        Row {
            case: "a deployed API a mapping was pointed at inside the window",
            deployed: true,
            referenced: true,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let name = format!("removal-is-final-{index}");
        let (api, stage) = if row.deployed {
            let (api, stage) = deployed_api(&gateway, &name, "prod").await;
            (api, Some(stage))
        } else {
            let (api, _root) = create_api(&gateway, &name).await;
            (api, None)
        };

        // The identifier the account HOLDS is accepted, which is what makes every refusal
        // below about the record's lifetime rather than about the call.
        let accepted = delete_api(&gateway, &api).await;
        assert_eq!(
            accepted.status, 202,
            "case {case}: expected the modelled 202 for the API the account held, got {} \
             with {:?}",
            accepted.status, accepted.body
        );

        // The record is gone with that acceptance: its own read refuses at once.
        assert_gone(&get_api(&gateway, &api).await, &api, case);
        // ...and so does a second delete, issued while the accepted removal is still in
        // flight: the 202 reported the removal this call took on, not an idempotent answer.
        assert_gone(&delete_api(&gateway, &api).await, &api, case);

        if row.referenced {
            // A record OUTSIDE the API's own tree may still be pointed at the identifier
            // while the removal travels (`crate::accepted_rest_api_delete_reference`). That
            // reference is admitted — and it does NOT bring the record back, which is the
            // whole point of asserting the delete again after it.
            let domain_name = format!("removal-is-final-{index}.example.com");
            created_domain(&gateway, &domain_name, json!({})).await;
            let mut request = json!({ "basePath": "v1", "restApiId": api });
            if let Some(stage) = stage.as_deref() {
                request["stage"] = json!(stage);
            }
            let created = create_mapping(&gateway, &domain_name, request).await;
            assert_eq!(
                created.status, 201,
                "case {case}: expected the reference written inside the window to be stored, \
                 got {} with {:?}",
                created.status, created.body
            );
            assert_gone(&get_api(&gateway, &api).await, &api, case);
            assert_gone(&delete_api(&gateway, &api).await, &api, case);
        }

        // PAST the window the answer is the same one. The wait is on that CONDITION — the
        // identifier no longer resolving for a record pointed at it, which is the one thing a
        // client can observe about the removal being through — looked for again until it
        // holds or a generous deadline passes, never on a duration.
        let closing_domain = format!("removal-closed-{index}.example.com");
        created_domain(&gateway, &closing_domain, json!({})).await;
        let giving_up_at = ::std::time::Instant::now() + CLOSING_DEADLINE;
        let mut attempt = 0_u32;
        loop {
            let reference = create_mapping(
                &gateway,
                &closing_domain,
                json!({ "basePath": format!("late-{attempt}"), "restApiId": api }),
            )
            .await;
            if reference.status == 400 {
                break;
            }
            assert!(
                ::std::time::Instant::now() < giving_up_at,
                "case {case}: expected the accepted removal to go through, a reference to \
                 {api} was still admitted with {} after {attempt} attempts",
                reference.status
            );
            attempt = attempt.saturating_add(1);
            ::tokio::time::sleep(POLL_INTERVAL).await;
        }
        assert_gone(&delete_api(&gateway, &api).await, &api, case);
        assert_gone(&get_api(&gateway, &api).await, &api, case);
    }

    // ...and the account lists none of the removed APIs, so no refusal above was a reading
    // of an identifier while the record itself stood.
    let listed = gateway.call("GET", "/restapis?limit=500", None).await;
    let ids: Vec<String> = page_items(&listed.body, "GetRestApis")
        .iter()
        .map(|item| string_member(item, "id", "GetRestApis"))
        .collect();
    assert!(
        ids.is_empty(),
        "case \"the account's collection\": expected no API left after every removal, got \
         {ids:?}"
    );
}
