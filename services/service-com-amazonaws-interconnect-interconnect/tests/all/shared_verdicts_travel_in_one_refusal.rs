// SPDX-License-Identifier: CC0-1.0

//! The ONE refusal each shared verdict of this service travels in, driven over the wire
//! through the shared [`crate::emulator`] harness.
//!
//! RULE under test: a verdict two or more handlers share is mapped onto the calling
//! operation's error channel in ONE place, so every operation that reaches that verdict
//! refuses the same fault with the same class, the same status and the same sentence; the
//! operation decides only which variant of its own modelled channel the refusal travels
//! in, never how the fault is classified or worded. This suite pins that for the two
//! verdicts whose mapping used to be written out once per handler:
//!
//! * the bandwidth-availability verdict, reached by both writers of a connection's
//!   bandwidth (`CreateConnection` allocating the first one, `UpdateConnection`
//!   allocating a new one on the same Environment);
//! * the activation-key encoding verdict, reached by both operations that take the
//!   member (`DescribeConnectionProposal`, `AcceptConnectionProposal`).
//!
//! The rows differ along what each rule generalises over: for the bandwidth verdict, the
//! requested size — one the Environment merely `supported`s, and sizes of both modelled
//! units above, below and between anything it offers — with a control row for a size it
//! does offer; for the encoding verdict, WHICH WAY the text fails to be base64 and at
//! what length, with control rows for base64 text that simply names no proposal (which
//! keeps the resource verdict, so the mapping refuses only what the verdict refuses) and
//! for a key this service itself minted.
//!
//! The values the rows are written to come from the model:
//! `smithy_query(query="shape",shape="ConnectionBandwidth")` gives length 1..8 and
//! pattern `^\d+[MG]bps$`, so every requested size below reaches the availability rule
//! instead of being stopped at the boundary, and
//! `smithy_query(query="doc",shape="Bandwidths",member="available")` gives "the list of
//! currently available bandwidths", which is the list the verdict judges against.

use serde_json::{json, Value};

use crate::emulator::{
    available_bandwidths, code, create_request, creatable_environments, message, text, Emulator,
    DEFAULT_SIGNING_REGION,
};

/// The error this service models for a fault in a request's own input, under HTTP 400.
const VALIDATION_ERROR: &str = "InterconnectValidationException";

/// The error a well-formed handle that names no resource is answered with.
const NOT_FOUND_ERROR: &str = "ResourceNotFoundException";

/// Sizes written to `ConnectionBandwidth`'s own pattern and length that no Environment of
/// the catalog currently offers: below, between and above everything offered, in both
/// modelled units. Each row is filtered against the Environment's live offered list
/// before it is driven, so a catalog that ever starts offering one of them drops the row
/// rather than asserting a refusal the rule no longer calls for.
const NEVER_OFFERED: [&str; 3] = ["1Mbps", "3Gbps", "999Gbps"];

/// Assert two operations answered one and the same refusal, and hand back the sentence
/// they agreed on.
fn one_refusal(
    case: &str,
    expected_code: &str,
    first: (&str, u16, &Value),
    second: (&str, u16, &Value),
) -> String {
    let (first_name, first_status, first_body) = first;
    let (second_name, second_status, second_body) = second;
    for (operation, status, body) in [
        (first_name, first_status, first_body),
        (second_name, second_status, second_body),
    ] {
        assert_eq!(
            status, 400,
            "case {case:?} / {operation}: expected HTTP 400 for a fault in the request, got {status} with {body:?}"
        );
        assert!(
            code(body).contains(expected_code),
            "case {case:?} / {operation}: expected {expected_code}, got {:?} with {body:?}",
            code(body)
        );
        assert!(
            !message(body).is_empty(),
            "case {case:?} / {operation}: expected the refusal to carry the verdict's sentence, got {body:?}"
        );
    }
    assert_eq!(
        second_status, first_status,
        "case {case:?}: expected {second_name} to answer the status {first_name} answered ({first_status}), got {second_status} with {second_body:?}"
    );
    assert_eq!(
        code(second_body),
        code(first_body),
        "case {case:?}: expected both operations to classify the fault alike, got {:?} from {second_name} and {:?} from {first_name}",
        code(second_body),
        code(first_body)
    );
    assert_eq!(
        message(second_body),
        message(first_body),
        "case {case:?}: expected both operations to word the fault alike, got {:?} from {second_name} and {:?} from {first_name}",
        message(second_body),
        message(first_body)
    );
    message(first_body)
}

/// `DescribeConnectionProposal` for one key, as a `(status, body)` pair.
async fn describe(emulator: &Emulator, activation_key: &str) -> (u16, Value) {
    emulator
        .ic(
            "DescribeConnectionProposal",
            json!({ "activationKey": activation_key }),
        )
        .await
}

/// `AcceptConnectionProposal` for one key, with an attach point every member constraint
/// admits so nothing but the key can be what a refusal is about.
async fn accept(emulator: &Emulator, activation_key: &str, gateway: &str) -> (u16, Value) {
    emulator
        .ic(
            "AcceptConnectionProposal",
            json!({
                "activationKey": activation_key,
                "attachPoint": { "directConnectGateway": gateway },
            }),
        )
        .await
}

/// RULE: the bandwidth-availability verdict is mapped onto one refusal, so the create
/// that allocates a connection's first bandwidth and the update that allocates a new one
/// on the same Environment refuse a size that Environment does not currently offer with
/// the same class, status and sentence — and neither of them writes anything.
#[tokio::test]
async fn both_bandwidth_writers_travel_in_one_refusal() {
    let emulator = Emulator::new();
    let gateway = emulator.attach_point().await;
    let catalog = emulator.environments().await;
    let environment = creatable_environments(&catalog)
        .into_iter()
        .next()
        .expect("the catalog offers an environment that takes connections");
    let environment_id = text(&environment, "environmentId");
    let available = available_bandwidths(&environment);

    // A size the Environment `supported`s without currently offering it is the sharpest
    // row the rule has, so it leads the table when the catalog publishes one.
    let supported_only: Vec<String> = environment["bandwidths"]["supported"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|bandwidth| bandwidth.as_str().unwrap_or_default().to_string())
        .filter(|bandwidth| !available.contains(bandwidth))
        .collect();
    let requested: Vec<String> = supported_only
        .into_iter()
        .chain(NEVER_OFFERED.iter().map(|size| (*size).to_string()))
        .filter(|bandwidth| !available.contains(bandwidth))
        .collect();

    // One connection the update rows resize, opened at a size the Environment does offer.
    let subject = emulator
        .create_connection(
            &environment_id,
            &available[0],
            &gateway,
            "shared bandwidth verdict",
        )
        .await;
    let subject_id = text(&subject, "id");

    for bandwidth in &requested {
        let case = format!("{environment_id} / {bandwidth}");

        let body = create_request(
            &emulator,
            DEFAULT_SIGNING_REGION,
            &(environment_id.clone(), bandwidth.clone()),
            900,
            None,
            None,
        )
        .await;
        let (create_status, created) = emulator.ic("CreateConnection", body).await;
        let (update_status, updated) = emulator
            .ic(
                "UpdateConnection",
                json!({ "identifier": subject_id, "bandwidth": bandwidth }),
            )
            .await;

        let sentence = one_refusal(
            &case,
            VALIDATION_ERROR,
            ("CreateConnection", create_status, &created),
            ("UpdateConnection", update_status, &updated),
        );

        // The one sentence states the availability rule: the size asked for, the
        // Environment it was asked for on, and the list that Environment does offer.
        assert!(
            sentence.contains(bandwidth.as_str()) && sentence.contains(environment_id.as_str()),
            "case {case:?}: expected the refusal to name the requested size and the environment, got {sentence:?}"
        );
        for offered in &available {
            assert!(
                sentence.contains(offered.as_str()),
                "case {case:?}: expected the refusal to render the offered list, {offered:?} is missing from {sentence:?}"
            );
        }

        // Neither refusal wrote: no connection came back from the create, and the resize
        // subject still holds the size it was opened at.
        assert!(
            created["connection"].is_null(),
            "case {case:?}: expected the refused create to allocate nothing, got {created:?}"
        );
        let fetched = emulator.get_connection(&subject_id).await.1;
        assert_eq!(
            text(&fetched["connection"], "bandwidth"),
            available[0],
            "case {case:?}: expected the refused update to leave the record alone, got {:?}",
            fetched["connection"]["bandwidth"]
        );
    }
}

/// RULE, the other side of it: the shared mapping refuses only what the verdict refuses,
/// so a size the Environment DOES offer passes both writers — the create opens a
/// connection at it and the update moves an existing one onto it.
#[tokio::test]
async fn a_bandwidth_the_environment_offers_passes_both_writers() {
    let emulator = Emulator::new();
    let gateway = emulator.attach_point().await;
    let catalog = emulator.environments().await;
    let environment = creatable_environments(&catalog)
        .into_iter()
        .next()
        .expect("the catalog offers an environment that takes connections");
    let environment_id = text(&environment, "environmentId");
    let available = available_bandwidths(&environment);
    // The last offered size differs from the first wherever the catalog offers more than
    // one, so the update below is a real re-allocation rather than a no-change request.
    let target = available
        .last()
        .expect("a creatable environment offers at least one bandwidth")
        .clone();

    let created = emulator
        .create_connection(
            &environment_id,
            &available[0],
            &gateway,
            "offered size passes",
        )
        .await;
    assert_eq!(
        text(&created, "bandwidth"),
        available[0],
        "case \"the first offered size / CreateConnection\": expected the connection to open at it, got {created:?}"
    );

    let identifier = text(&created, "id");
    let (status, updated) = emulator
        .ic(
            "UpdateConnection",
            json!({ "identifier": identifier, "bandwidth": target }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"the last offered size / UpdateConnection\": expected HTTP 200, got {status} with {updated:?}"
    );
    assert_eq!(
        text(&updated["connection"], "bandwidth"),
        target,
        "case \"the last offered size / UpdateConnection\": expected the connection to report it, got {:?}",
        updated["connection"]["bandwidth"]
    );
}

/// RULE: the activation-key encoding verdict is mapped onto one refusal, so the probe a
/// client runs first and the acceptance that follows it refuse text that is not the
/// encoding the member is written in with the same class, status and sentence — a
/// sentence that reproduces nothing of the `@sensitive` value.
#[tokio::test]
async fn both_activation_key_readers_travel_in_one_refusal() {
    let emulator = Emulator::new();
    let gateway = emulator.attach_point().await;
    let catalog = emulator.environments().await;
    let environment = creatable_environments(&catalog)
        .into_iter()
        .next()
        .expect("the catalog offers an environment that takes connections");
    let environment_id = text(&environment, "environmentId");
    let available = available_bandwidths(&environment);

    // One real proposal, so what the rows below are judged against is the key and not a
    // store holding no proposal at all.
    let connection = emulator
        .create_connection(
            &environment_id,
            &available[0],
            &gateway,
            "shared key verdict",
        )
        .await;
    let minted = text(&connection, "activationKey");

    // Rows differ in WHICH WAY the text fails to be base64, and at what length.
    let malformed: [(&str, String); 5] = [
        ("a character outside the standard alphabet", "QUJD*".to_string()),
        ("a base64url-only character", "QUJDRE-w".to_string()),
        ("padding inside the text", "QU=JDREVG".to_string()),
        ("a final group of a single character", "QUJDREVGR".to_string()),
        ("a single character, the shortest the member admits", "Q".to_string()),
    ];

    for (case, key) in &malformed {
        let (describe_status, described) = describe(&emulator, key).await;
        let (accept_status, accepted) = accept(&emulator, key, &gateway).await;
        let sentence = one_refusal(
            case,
            VALIDATION_ERROR,
            ("DescribeConnectionProposal", describe_status, &described),
            ("AcceptConnectionProposal", accept_status, &accepted),
        );
        assert!(
            !sentence.contains(key.as_str()),
            "case {case:?}: expected the @sensitive activationKey not to be echoed, got {sentence:?}"
        );
    }

    // The other side of it: base64 text the store holds no proposal for keeps the
    // RESOURCE verdict from both operations, so the shared mapping carries the encoding
    // verdict and nothing else.
    for (case, key) in [
        ("base64 text that names no proposal", "QUJDREVG".to_string()),
        ("a minted key with its case flipped", minted.to_ascii_lowercase()),
    ] {
        if key == minted {
            continue;
        }
        let (describe_status, described) = describe(&emulator, &key).await;
        let (accept_status, accepted) = accept(&emulator, &key, &gateway).await;
        one_refusal(
            case,
            NOT_FOUND_ERROR,
            ("DescribeConnectionProposal", describe_status, &described),
            ("AcceptConnectionProposal", accept_status, &accepted),
        );
    }

    // And a key this service minted is read by both: described, then accepted.
    let (status, described) = describe(&emulator, &minted).await;
    assert_eq!(
        status, 200,
        "case \"a minted key / DescribeConnectionProposal\": expected the proposal to describe, got {status} with {described:?}"
    );
    assert_eq!(
        text(&described, "environmentId"),
        environment_id,
        "case \"a minted key / DescribeConnectionProposal\": expected the proposal's own environmentId, got {described:?}"
    );
    let (status, accepted) = accept(&emulator, &minted, &gateway).await;
    assert_eq!(
        status, 200,
        "case \"a minted key / AcceptConnectionProposal\": expected the proposal to accept, got {status} with {accepted:?}"
    );
}
