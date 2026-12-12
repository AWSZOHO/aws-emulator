// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH record an operation reaches when it addresses a resource
//! that lives UNDER a web function — an endpoint, a revision — by that resource's ARN.
//!
//! RULE: an ARN states the Region, the account, the service and the FUNCTION of the
//! resource it names, so all four are part of the identity it addresses: an identifier in
//! the ARN form reaches a sub-resource only of the function the request addressed, in the
//! Region the call was signed for and under this account, and one naming any other names
//! no sub-resource there at all. The reporting and writing operations then report that
//! sub-resource absent, while the `@idempotent` deletes settle as their modelled success
//! having removed nothing — never a same-named sub-resource of another function.
//!
//! It matters most for an ENDPOINT, whose name is the caller's own and unique only within
//! one function, so two functions carry an endpoint of one name and a loose read of the
//! ARN form would carry a call from one to the other. The sibling suite
//! `single_resource_region_scope` pins the same reading of the ARN's Region and account
//! for the identifier of a FUNCTION; this one pins it one member along.
//!
//! Every assertion goes over the wire through the same [`Emulator`] harness the
//! `web_function_lifecycle` suite uses: a request is built, dispatched through the
//! production router, and only the HTTP status, the `x-amzn-errortype` header and the JSON
//! body are inspected. The tests are tables: the rows differ along which field of the ARN
//! names another resource (its service, its Region, its account, the function it hangs
//! off, the segment that names the sub-resource at all) and, for the values that DO
//! resolve, along the form the identifier arrived in.

use serde_json::{json, Value};

use crate::web_function_endpoint::{
    create_endpoint, function_with_a_revision, member, poll_until_active,
};
use crate::web_function_lifecycle::{percent_encoded, Emulator, Reply};

/// The Region every call of this suite is signed for, and so the Region every function it
/// creates belongs to.
const REGION: &str = "us-east-1";

/// A Region that is not the one the functions were created in, for the rows whose axis is
/// the Region field of the ARN.
const ANOTHER_REGION: &str = "eu-west-1";

/// A 12-digit account id that is not the emulator's own, for the rows whose axis is the
/// account field of the ARN.
const ANOTHER_ACCOUNT: &str = "999999999999";

/// The one endpoint name both functions of the endpoint table carry: an `endpointName` is
/// the caller's own, so the same name names a DIFFERENT endpoint under each function.
const SHARED_ENDPOINT: &str = "api";

/// The ARN of the web function `function` in `region` under `account`, with both fields
/// free so a row can name another one. Written out here rather than taken from the
/// service's helper, so the test pins the form.
fn function_arn_under(region: &str, account: &str, function: &str) -> String {
    format!("arn:aws:lambda:{region}:{account}:web-function/{function}")
}

/// The ARN of one endpoint of that function: `<functionArn>/endpoint/<endpointName>`, the
/// other form a request may address an endpoint by ("The endpoint name … The endpoint
/// ARN").
fn endpoint_arn_under(region: &str, account: &str, function: &str, endpoint: &str) -> String {
    format!(
        "{}/endpoint/{endpoint}",
        function_arn_under(region, account, function)
    )
}

/// The ARN of one revision of that function: `<functionArn>/revision/<revisionId>`, the
/// other form a request may address a revision by ("The revision identifier … The revision
/// ARN").
fn revision_arn_under(region: &str, account: &str, function: &str, revision: &str) -> String {
    format!(
        "{}/revision/{revision}",
        function_arn_under(region, account, function)
    )
}

/// One request at `/web-functions/{functionName}/endpoints/{endpointName}`. Each
/// identifier travels as ONE percent-encoded URI segment, which is what an SDK does with
/// an ARN it puts in a path label.
async fn endpoint_request(
    emulator: &Emulator,
    method: &str,
    function: &str,
    endpoint: &str,
    body: Option<Value>,
) -> Reply {
    emulator
        .send(
            method,
            &format!(
                "/web-functions/{}/endpoints/{}",
                percent_encoded(function),
                percent_encoded(endpoint)
            ),
            REGION,
            body,
        )
        .await
}

/// One request at `/web-functions/{functionName}/revisions/{revisionId}`, addressing both
/// resources the way [`endpoint_request`] does.
async fn revision_request(
    emulator: &Emulator,
    method: &str,
    function: &str,
    revision: &str,
) -> Reply {
    emulator
        .send(
            method,
            &format!(
                "/web-functions/{}/revisions/{}",
                percent_encoded(function),
                percent_encoded(revision)
            ),
            REGION,
            None,
        )
        .await
}

/// The sentence this service reports an endpoint a function does not carry with, naming
/// the endpoint by the identifier the request addressed it by and the function by the name
/// the store holds it under.
fn absent_endpoint_message(identifier: &str, function: &str) -> String {
    format!("The endpoint {identifier} doesn't exist on web function {function}.")
}

/// The same, for a revision.
fn absent_revision_message(identifier: &str, function: &str) -> String {
    format!("The revision {identifier} of web function {function} doesn't exist.")
}

/// Assert `reply` is the modelled 404 for an absent sub-resource, carrying `message`.
fn assert_absent(case: &str, reply: &Reply, message: &str) {
    assert_eq!(
        reply.status, 404,
        "case {case}: expected HTTP 404, got {} with {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error(),
        "ResourceNotFoundException",
        "case {case}: expected ResourceNotFoundException, got {:?}",
        reply.body
    );
    assert_eq!(
        reply.string("message").unwrap_or_default(),
        message,
        "case {case}: expected the absent-sub-resource sentence, got {:?}",
        reply.body
    );
}

/// Assert `reply` is the delete's modelled success: HTTP 204 and an empty body.
fn assert_settled(case: &str, reply: &Reply) {
    assert_eq!(
        reply.status, 204,
        "case {case}: expected HTTP 204, got {} with {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.body,
        Value::Null,
        "case {case}: expected an empty body, got {:?}",
        reply.body
    );
}

/// A web function with one revision and one Active endpoint named `endpoint`, and that
/// revision's `revisionId`.
async fn function_with_an_endpoint(emulator: &Emulator, function: &str, endpoint: &str) -> String {
    let revision = function_with_a_revision(emulator, function).await;
    let created = create_endpoint(
        emulator,
        function,
        json!({
            "endpointName": endpoint,
            "endpointType": "HomeRegion",
            "authType": "IamAuth",
            "revisionWeights": [{ "revisionId": revision, "weight": 100 }],
        }),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "the endpoint {endpoint} of {function} must be created, got {} with {:?}",
        created.status, created.body
    );
    poll_until_active(emulator, function, endpoint).await;
    revision
}

/// The endpoint identifiers that name no endpoint of the function they are sent to: the
/// case and the identifier, built against `addressed` (the function the request is sent to)
/// and `other` (a function of the same account and Region carrying an endpoint of the same
/// name).
fn foreign_endpoint_identifiers(addressed: &str, other: &str) -> Vec<(String, String)> {
    vec![
        (
            "another function's endpoint ARN, same endpoint name".to_string(),
            endpoint_arn_under(REGION, engine::EMULATOR_ACCOUNT_ID, other, SHARED_ENDPOINT),
        ),
        (
            "this endpoint's ARN in another Region".to_string(),
            endpoint_arn_under(
                ANOTHER_REGION,
                engine::EMULATOR_ACCOUNT_ID,
                addressed,
                SHARED_ENDPOINT,
            ),
        ),
        (
            "this endpoint's ARN under another account".to_string(),
            endpoint_arn_under(REGION, ANOTHER_ACCOUNT, addressed, SHARED_ENDPOINT),
        ),
        (
            "this endpoint's ARN under another service".to_string(),
            format!(
                "arn:aws:s3:{REGION}:{account}:web-function/{addressed}/endpoint/{SHARED_ENDPOINT}",
                account = engine::EMULATOR_ACCOUNT_ID
            ),
        ),
        (
            "an ARN carrying no endpoint segment".to_string(),
            function_arn_under(REGION, engine::EMULATOR_ACCOUNT_ID, addressed),
        ),
        (
            "an ARN whose sub-resource segment is a revision's".to_string(),
            revision_arn_under(
                REGION,
                engine::EMULATOR_ACCOUNT_ID,
                addressed,
                SHARED_ENDPOINT,
            ),
        ),
        (
            "an endpoint ARN naming no endpoint at all".to_string(),
            endpoint_arn_under(REGION, engine::EMULATOR_ACCOUNT_ID, addressed, ""),
        ),
    ]
}

#[tokio::test]
async fn an_endpoint_arn_naming_another_function_region_or_account_reaches_no_endpoint() {
    // RULE: the Region, the account, the service and the function an endpoint ARN names
    // are part of the identity it addresses, so an `endpointName` in that form reaches
    // only an endpoint of the function the request addressed — the reader and the update
    // report every other value's endpoint absent, and the delete settles having removed
    // nothing.
    let emulator = Emulator::new();
    let addressed = "arn-identity-alpha";
    let other = "arn-identity-beta";
    function_with_an_endpoint(&emulator, addressed, SHARED_ENDPOINT).await;
    function_with_an_endpoint(&emulator, other, SHARED_ENDPOINT).await;

    // What each function's endpoint reads back as before any of the rows runs: the answer
    // every row has to leave untouched.
    let before_addressed = endpoint_request(&emulator, "GET", addressed, SHARED_ENDPOINT, None)
        .await
        .body;
    let before_other = endpoint_request(&emulator, "GET", other, SHARED_ENDPOINT, None)
        .await
        .body;

    for (case, identifier) in foreign_endpoint_identifiers(addressed, other) {
        // The reader reports the endpoint the request named absent, naming it by the
        // identifier it was addressed by and the function the lookup resolved.
        let read = endpoint_request(&emulator, "GET", addressed, &identifier, None).await;
        assert_absent(
            &format!("{case}, read"),
            &read,
            &absent_endpoint_message(&identifier, addressed),
        );

        // The update changes no record for the same reason.
        let updated = endpoint_request(
            &emulator,
            "PATCH",
            addressed,
            &identifier,
            Some(json!({ "description": "a value no stored endpoint may take" })),
        )
        .await;
        assert_absent(
            &format!("{case}, update"),
            &updated,
            &absent_endpoint_message(&identifier, addressed),
        );

        // The delete states an END STATE the store already satisfies — the identifier
        // names no endpoint of this function — so it settles as the modelled success
        // having removed nothing. Repeated, because that end state is the same however
        // many times it is asked for.
        for repeat in 0..2 {
            assert_settled(
                &format!("{case}, delete, repeat {repeat}"),
                &endpoint_request(&emulator, "DELETE", addressed, &identifier, None).await,
            );
        }

        // Neither function's endpoint moved: not the one the request was sent to, and
        // not the same-named one of the function the ARN named.
        for (function, before) in [(addressed, &before_addressed), (other, &before_other)] {
            let after = endpoint_request(&emulator, "GET", function, SHARED_ENDPOINT, None).await;
            assert_eq!(
                after.status, 200,
                "case {case}: the endpoint of {function} is still stored, got {} with {:?}",
                after.status, after.body
            );
            assert_eq!(
                after.body, *before,
                "case {case}: the endpoint of {function} changed, got {:?}",
                after.body
            );
        }
    }
}

#[tokio::test]
async fn an_endpoints_own_identifiers_still_reach_it() {
    // RULE's other half: a value that DOES name the addressed function's endpoint reaches
    // it, so the reader reports it, the update changes it and the delete removes it — and
    // only it. The rows span the forms such a value arrives in: the bare name, the
    // endpoint's own ARN, and the ARN with its Region or its account field left empty,
    // which names no other Region and no other account.
    let emulator = Emulator::new();
    let addressed = "own-identifier-alpha";
    let other = "own-identifier-beta";
    function_with_an_endpoint(&emulator, addressed, SHARED_ENDPOINT).await;
    function_with_an_endpoint(&emulator, other, SHARED_ENDPOINT).await;
    let account = engine::EMULATOR_ACCOUNT_ID;
    let own_arn = endpoint_arn_under(REGION, account, addressed, SHARED_ENDPOINT);

    let rows: Vec<(&str, String)> = vec![
        ("the bare endpoint name", SHARED_ENDPOINT.to_string()),
        ("the endpoint's own ARN", own_arn.clone()),
        (
            "its ARN with an empty Region field",
            endpoint_arn_under("", account, addressed, SHARED_ENDPOINT),
        ),
        (
            "its ARN with an empty account field",
            endpoint_arn_under(REGION, "", addressed, SHARED_ENDPOINT),
        ),
    ];

    for (case, identifier) in &rows {
        let read = endpoint_request(&emulator, "GET", addressed, identifier, None).await;
        assert_eq!(
            read.status, 200,
            "case {case}: expected HTTP 200, got {} with {:?}",
            read.status, read.body
        );
        assert_eq!(
            member(&read.body, "endpointArn"),
            json!(own_arn),
            "case {case}: every form names the one record, got {:?}",
            read.body
        );

        // The function may equally be addressed by its own ARN.
        let by_function_arn = endpoint_request(
            &emulator,
            "GET",
            &function_arn_under(REGION, account, addressed),
            identifier,
            None,
        )
        .await;
        assert_eq!(
            by_function_arn.status, 200,
            "case {case}, under the function ARN: expected HTTP 200, got {} with {:?}",
            by_function_arn.status, by_function_arn.body
        );

        // The update reaches the same record, and what it changed is what the reader
        // reports afterwards.
        let description = format!("updated through {case}");
        let updated = endpoint_request(
            &emulator,
            "PATCH",
            addressed,
            identifier,
            Some(json!({ "description": description })),
        )
        .await;
        assert_eq!(
            updated.status, 202,
            "case {case}: the update expected HTTP 202, got {} with {:?}",
            updated.status, updated.body
        );
        let after = endpoint_request(&emulator, "GET", addressed, SHARED_ENDPOINT, None).await;
        assert_eq!(
            member(&after.body, "description"),
            json!(description),
            "case {case}: the update changed the addressed endpoint, got {:?}",
            after.body
        );
    }

    // The delete takes the endpoint the ARN names, and only it: the same-named endpoint of
    // the other function is still stored and still readable.
    assert_settled(
        "the delete by the endpoint's own ARN",
        &endpoint_request(&emulator, "DELETE", addressed, &own_arn, None).await,
    );
    let gone = endpoint_request(&emulator, "GET", addressed, SHARED_ENDPOINT, None).await;
    assert_absent(
        "the deleted endpoint's reader",
        &gone,
        &absent_endpoint_message(SHARED_ENDPOINT, addressed),
    );
    let survivor = endpoint_request(&emulator, "GET", other, SHARED_ENDPOINT, None).await;
    assert_eq!(
        survivor.status, 200,
        "the same-named endpoint of the other function is untouched, got {} with {:?}",
        survivor.status, survivor.body
    );
}

#[tokio::test]
async fn a_revision_arn_naming_another_function_region_or_account_reaches_no_revision() {
    // The same rule, one sub-resource along: a `revisionId` in the ARN form reaches a
    // revision only of the function the request addressed, in the Region the call was
    // signed for and under this account. The rows differ along which field of the ARN
    // names another resource; the control rows at the end are the forms that DO name the
    // addressed function's revision.
    let emulator = Emulator::new();
    let addressed = "revision-identity-alpha";
    let other = "revision-identity-beta";
    let account = engine::EMULATOR_ACCOUNT_ID;
    let revision = function_with_a_revision(&emulator, addressed).await;
    let other_revision = function_with_a_revision(&emulator, other).await;

    let foreign: Vec<(&str, String)> = vec![
        (
            "another function's revision ARN",
            revision_arn_under(REGION, account, other, &other_revision),
        ),
        (
            "this revision's ARN in another Region",
            revision_arn_under(ANOTHER_REGION, account, addressed, &revision),
        ),
        (
            "this revision's ARN under another account",
            revision_arn_under(REGION, ANOTHER_ACCOUNT, addressed, &revision),
        ),
        (
            "this revision's ARN under another service",
            format!("arn:aws:s3:{REGION}:{account}:web-function/{addressed}/revision/{revision}"),
        ),
        (
            "an ARN carrying no revision segment",
            function_arn_under(REGION, account, addressed),
        ),
        (
            "an ARN whose sub-resource segment is an endpoint's",
            endpoint_arn_under(REGION, account, addressed, &revision),
        ),
    ];

    for (case, identifier) in &foreign {
        let read = revision_request(&emulator, "GET", addressed, identifier).await;
        assert_absent(
            &format!("{case}, read"),
            &read,
            &absent_revision_message(identifier, addressed),
        );
        assert_settled(
            &format!("{case}, delete"),
            &revision_request(&emulator, "DELETE", addressed, identifier).await,
        );
        // Neither function's revision was removed.
        for (function, id) in [(addressed, &revision), (other, &other_revision)] {
            let after = revision_request(&emulator, "GET", function, id).await;
            assert_eq!(
                after.status, 200,
                "case {case}: the revision of {function} is still stored, got {} with {:?}",
                after.status, after.body
            );
        }
    }

    // The forms that DO name the addressed function's revision still reach it, the empty
    // Region and account fields included, and the delete by its own ARN removes it without
    // touching the other function's.
    let own_arn = revision_arn_under(REGION, account, addressed, &revision);
    let rows: Vec<(&str, String)> = vec![
        ("the bare revision id", revision.clone()),
        ("the revision's own ARN", own_arn.clone()),
        (
            "its ARN with an empty Region field",
            revision_arn_under("", account, addressed, &revision),
        ),
        (
            "its ARN with an empty account field",
            revision_arn_under(REGION, "", addressed, &revision),
        ),
    ];
    for (case, identifier) in &rows {
        let read = revision_request(&emulator, "GET", addressed, identifier).await;
        assert_eq!(
            read.status, 200,
            "case {case}: expected HTTP 200, got {} with {:?}",
            read.status, read.body
        );
        assert_eq!(
            member(&read.body, "revisionArn"),
            json!(own_arn),
            "case {case}: every form names the one record, got {:?}",
            read.body
        );
    }

    assert_settled(
        "the delete by the revision's own ARN",
        &revision_request(&emulator, "DELETE", addressed, &own_arn).await,
    );
    let gone = revision_request(&emulator, "GET", addressed, &revision).await;
    assert_absent(
        "the deleted revision's reader",
        &gone,
        &absent_revision_message(&revision, addressed),
    );
    let survivor = revision_request(&emulator, "GET", other, &other_revision).await;
    assert_eq!(
        survivor.status, 200,
        "the other function's revision is untouched, got {} with {:?}",
        survivor.status, survivor.body
    );
}
