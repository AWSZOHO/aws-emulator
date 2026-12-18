// SPDX-License-Identifier: CC0-1.0

//! A `nextToken` is usable only if the store answering it ISSUED it.
//!
//! The rule under test: a continuation token carries the position it resumes at inside
//! itself, so a listing accepts one only after checking the AUTHENTICATOR the issuing
//! store minted over that position — a value a caller assembled, a value another store
//! minted, and a value a caller tampered with name no position at all and are refused
//! with the fixed pagination refusal. Checking only a token's SHAPE honours any value of
//! that shape, so a caller can name a position the service never offered and the listing
//! answers HTTP 200 with a silently short page: every item before that position is left
//! out and nothing on the wire says so.
//!
//! The rows span every paginated operation of this service and every way a token can be
//! assembled rather than issued. Each forged value carries the REAL cursor of a real
//! position — the one the service itself minted into the token of a first page — so what
//! each row tests is the authentication and not the position: these are exactly the values
//! that resume a listing in the middle when only the shape is checked.
//!
//! Each row also pins the other half: the token the service DID issue still resumes
//! exactly where the page that issued it ended, and after every refusal the listing still
//! answers its own first page unchanged.

use serde_json::{json, Map, Value};
use service_com_amazonaws_launchwizard_launchwizard::state::INVALID_NEXT_TOKEN_MESSAGE;
use service_common::page_tokens::{PageTokenKey, AUTHENTICATOR_BYTES};

use crate::deployment_lifecycle::{create, poll_until_status};
use crate::deployment_update::{error_message, every_pattern, one_pattern_per_workload};
use crate::harness::{one_page, Harness};

/// The HTTP status a refused pagination token carries (`ValidationException`,
/// `errorKind: client`, `httpError: 400`).
const STATUS: u16 = 400;
/// See [`STATUS`].
const CODE: &str = "ValidationException";

/// `maxResults` is `@range(min: 1, max: 100)`, so this is the largest page the shape
/// allows.
const WHOLE_SET: usize = 100;

/// The terminal `DeploymentStatus` of a create
/// (`tests/all/create_deployment_status_sequence.rs` drives the sequence itself). A row
/// over a deployment set waits for it so the set it pages holds every item and every
/// status it will ever hold: a listing whose items the clock is still changing cannot
/// say whether a replay skipped one.
const CREATE_TERMINAL: &str = "COMPLETED";

/// One paginated operation, with the request members that NARROW the set it pages.
struct Paged {
    label: String,
    path: &'static str,
    items: &'static str,
    scope: Value,
}

/// A request body for `scope` with the paging members these rows drive.
fn request(scope: &Value, page_size: usize, token: Option<&str>) -> Value {
    let mut request: Map<String, Value> = scope
        .as_object()
        .cloned()
        .expect("a paginated request body is an object");
    request.insert("maxResults".to_string(), json!(page_size));
    if let Some(token) = token {
        request.insert("nextToken".to_string(), json!(token));
    }
    Value::Object(request)
}

/// The bytes a token this service issued is rendered from.
fn bytes_of(case: &str, token: &str) -> Vec<u8> {
    let bytes = ::hex::decode(token)
        .unwrap_or_else(|_| panic!("case {case:?}: an issued token is rendered as hex: {token:?}"));
    assert!(
        bytes.len() > AUTHENTICATOR_BYTES,
        "case {case:?}: an issued token carries an authenticator and a cursor, got {} bytes",
        bytes.len()
    );
    bytes
}

/// The cursor the issuing store minted into `token`: the bytes after the authenticator
/// (`service_common::page_tokens::AUTHENTICATOR_BYTES`, the width that module mints).
///
/// Read off a token the service really handed back rather than rebuilt here, so a forged
/// value names the same REAL position the issued token does whatever this service's
/// cursors are built out of.
fn cursor_of(case: &str, token: &str) -> Vec<u8> {
    bytes_of(case, token)[AUTHENTICATOR_BYTES..].to_vec()
}

/// The authenticator `token` travels with.
fn authenticator_of(case: &str, token: &str) -> Vec<u8> {
    bytes_of(case, token)[..AUTHENTICATOR_BYTES].to_vec()
}

/// `prefix` followed by `cursor`, rendered the way this service renders a token.
fn forged(prefix: &[u8], cursor: &[u8]) -> String {
    let mut bytes = prefix.to_vec();
    bytes.extend_from_slice(cursor);
    ::hex::encode(bytes)
}

/// Every way a caller can assemble a value carrying the real position `issued` names,
/// each labelled by what it is.
///
/// `donor` is a token the same store issued for a DIFFERENT position, which one row takes
/// a genuine authenticator from.
fn forgeries(case: &str, issued: &str, donor: &str) -> Vec<(&'static str, String)> {
    let cursor = cursor_of(case, issued);
    let text = String::from_utf8(cursor.clone())
        .unwrap_or_else(|_| panic!("case {case:?}: a cursor of this service is text"));
    let mut tampered = bytes_of(case, issued);
    tampered[0] ^= 0x01;
    vec![
        ("the bare cursor, rendered as the token is", forged(&[], &cursor)),
        (
            "the cursor behind a version prefix, which is what a token checked for its shape \
             alone carried",
            forged(b"v1:", &cursor),
        ),
        (
            "a value with the shape of a token whose authenticator is zeros",
            forged(&[0_u8; AUTHENTICATOR_BYTES], &cursor),
        ),
        (
            "another position's genuine authenticator in front of this position's cursor",
            forged(&authenticator_of(case, donor), &cursor),
        ),
        (
            "a token minted for this position under another store's key",
            ::hex::encode(PageTokenKey::new().mint(&text)),
        ),
        (
            "the issued token with one bit of its authenticator flipped",
            ::hex::encode(tampered),
        ),
    ]
}

/// Every paginated operation of this service, each over a set holding more than one item
/// so a first page hands a token back.
///
/// The deployment rows are driven to the terminal status of a create first, so the sets
/// they page hold every item they will hold.
async fn paginated_operations(harness: &Harness) -> Vec<Paged> {
    let patterns = every_pattern(harness).await;
    // A pattern listing hands a token back only for an entry publishing several patterns.
    let (workload, pattern) = patterns
        .iter()
        .find(|(workload, pattern)| {
            patterns
                .iter()
                .any(|(entry, second)| entry == workload && second != pattern)
        })
        .cloned()
        .expect("a catalogue entry publishes more than one deployment pattern");

    // Two deployments, so the deployment listing pages a set of more than one, and each
    // one's history holds every event its create appends.
    let mut deployments = Vec::new();
    for (index, (workload, pattern)) in one_pattern_per_workload(harness)
        .await
        .into_iter()
        .take(2)
        .enumerate()
    {
        let case = format!("{workload}/{pattern}");
        let id = create(harness, &case, &workload, &pattern, &format!("tokenAuth{index}")).await;
        deployments.push((case, id));
    }
    for (case, id) in &deployments {
        poll_until_status(harness, case, id, CREATE_TERMINAL).await;
    }
    let (events_case, events_id) = deployments
        .first()
        .cloned()
        .expect("a row needs a deployment to page the events of");

    vec![
        Paged {
            label: "the seeded catalogue".to_string(),
            path: "/listWorkloads",
            items: "workloads",
            scope: json!({}),
        },
        Paged {
            label: format!("the patterns of {workload}"),
            path: "/listWorkloadDeploymentPatterns",
            items: "workloadDeploymentPatterns",
            scope: json!({"workloadName": workload}),
        },
        Paged {
            label: format!("the versions published under {workload}/{pattern}"),
            path: "/listDeploymentPatternVersions",
            items: "deploymentPatternVersions",
            scope: json!({"workloadName": workload, "deploymentPatternName": pattern}),
        },
        Paged {
            label: "the created deployments".to_string(),
            path: "/listDeployments",
            items: "deployments",
            scope: json!({}),
        },
        Paged {
            label: format!("the events of the deployment created for {events_case}"),
            path: "/listDeploymentEvents",
            items: "deploymentEvents",
            scope: json!({"deploymentId": events_id}),
        },
    ]
}

#[tokio::test]
async fn a_token_the_service_did_not_issue_names_no_position() {
    let harness = Harness::new();
    // One token this store issued for a position of its own, which the row that moves a
    // GENUINE authenticator onto another position's cursor takes it from. The seeded
    // catalogue holds more than two entries, so a page of two hands a token back whatever
    // the other sets hold.
    let (_, donor) = one_page(
        &harness,
        "authenticator donor",
        "/listWorkloads",
        request(&json!({}), 2, None),
        "workloads",
    )
    .await;
    let donor = donor.expect("the seeded catalogue is longer than two entries");
    for paged in paginated_operations(&harness).await {
        let case = format!("{} over {}", paged.path, paged.label);

        // The first two pages at one item a call: the token the first hands back is the
        // one the rows forge around, and what the second answered is what resuming must
        // still answer afterwards.
        let (first, issued) =
            one_page(&harness, &case, paged.path, request(&paged.scope, 1, None), paged.items).await;
        let issued = issued.unwrap_or_else(|| {
            panic!("case {case:?}: a set of more than one item must hand a token back")
        });
        let (second, _) = one_page(
            &harness,
            &case,
            paged.path,
            request(&paged.scope, 1, Some(&issued)),
            paged.items,
        )
        .await;
        let (whole, _) = one_page(
            &harness,
            &case,
            paged.path,
            request(&paged.scope, WHOLE_SET, None),
            paged.items,
        )
        .await;
        for (why, token) in forgeries(&case, &issued, &donor) {
            let case = format!("{case}: {why}");
            assert_ne!(
                token, issued,
                "case {case:?}: a forged value must differ from the token the service issued"
            );
            let body = harness
                .refused(
                    &case,
                    paged.path,
                    request(&paged.scope, 1, Some(&token)),
                    STATUS,
                    CODE,
                )
                .await;
            let message = error_message(&body);
            assert_eq!(
                message, INVALID_NEXT_TOKEN_MESSAGE,
                "case {case:?}: expected the fixed pagination refusal, got {message:?}"
            );
            assert!(
                !message.contains(token.as_str()),
                "case {case:?}: the refusal echoes the rejected token, got {message:?}"
            );
            assert!(
                body.get(paged.items).is_none(),
                "case {case:?}: a refused request must report no items, got {body}"
            );
        }

        // The listing is untouched by the refusals: it answers its own first page, the
        // token it issued still resumes exactly where that page ended, and the set still
        // reports every item it holds.
        let (first_again, _) =
            one_page(&harness, &case, paged.path, request(&paged.scope, 1, None), paged.items).await;
        assert_eq!(
            first_again, first,
            "case {case:?}: expected the first page to be unchanged, got {first_again:?}"
        );
        let (resumed, _) = one_page(
            &harness,
            &case,
            paged.path,
            request(&paged.scope, 1, Some(&issued)),
            paged.items,
        )
        .await;
        assert_eq!(
            resumed, second,
            "case {case:?}: expected the issued token to resume where its page ended, got \
             {resumed:?}"
        );
        let (whole_again, _) = one_page(
            &harness,
            &case,
            paged.path,
            request(&paged.scope, WHOLE_SET, None),
            paged.items,
        )
        .await;
        assert_eq!(
            whole_again, whole,
            "case {case:?}: expected the set to report every item it holds, got {} of {}",
            whole_again.len(),
            whole.len()
        );
    }
}

#[tokio::test]
async fn a_token_one_store_issued_is_refused_by_another_store() {
    // Two stores serving the same service: the catalogue they page is the SAME sequence
    // in both, so a token one of them issued carries a cursor naming a real position in
    // the other's listing too — and is still refused there, because the authenticator is
    // the issuing store's own. (A deployment listing cannot be a row: the other store
    // holds no deployment, so its sequence is empty whatever the token says.)
    let issuer = Harness::new();
    let other = Harness::new();
    let patterns = every_pattern(&issuer).await;
    let (workload, pattern) = patterns
        .iter()
        .find(|(workload, pattern)| {
            patterns
                .iter()
                .any(|(entry, second)| entry == workload && second != pattern)
        })
        .cloned()
        .expect("a catalogue entry publishes more than one deployment pattern");
    let rows = [
        ("/listWorkloads", "workloads", json!({})),
        (
            "/listWorkloadDeploymentPatterns",
            "workloadDeploymentPatterns",
            json!({"workloadName": workload}),
        ),
        (
            "/listDeploymentPatternVersions",
            "deploymentPatternVersions",
            json!({"workloadName": workload, "deploymentPatternName": pattern}),
        ),
    ];
    for (path, items, scope) in rows {
        let case = format!("{path}: a token issued by another store");
        let (_, issued) = one_page(&issuer, &case, path, request(&scope, 1, None), items).await;
        let issued = issued
            .unwrap_or_else(|| panic!("case {case:?}: a set of more than one item issues a token"));
        // The other store answers the same first page, so the position the token names is
        // a real one there.
        let (mine, own_token) = one_page(&other, &case, path, request(&scope, 1, None), items).await;
        let (theirs, _) = one_page(&issuer, &case, path, request(&scope, 1, None), items).await;
        assert_eq!(
            mine, theirs,
            "case {case:?}: both stores must page the same sequence, got {mine:?} and {theirs:?}"
        );
        let own_token = own_token
            .unwrap_or_else(|| panic!("case {case:?}: the other store issues a token too"));
        assert_ne!(
            own_token, issued,
            "case {case:?}: two stores must not mint one token for one position"
        );
        let body = other
            .refused(
                &case,
                path,
                request(&scope, 1, Some(&issued)),
                STATUS,
                CODE,
            )
            .await;
        let message = error_message(&body);
        assert_eq!(
            message, INVALID_NEXT_TOKEN_MESSAGE,
            "case {case:?}: expected the fixed pagination refusal, got {message:?}"
        );
        // And its own token is usable, so the refusal is about who minted the value: it
        // answers the page the issuing store answers for its own token of that position.
        let (resumed, _) =
            one_page(&other, &case, path, request(&scope, 1, Some(&own_token)), items).await;
        let (issuer_resumed, _) =
            one_page(&issuer, &case, path, request(&scope, 1, Some(&issued)), items).await;
        assert_eq!(
            resumed, issuer_resumed,
            "case {case:?}: a store's own token must resume its listing where the page that \
             issued it ended, got {resumed:?}"
        );
    }
}
