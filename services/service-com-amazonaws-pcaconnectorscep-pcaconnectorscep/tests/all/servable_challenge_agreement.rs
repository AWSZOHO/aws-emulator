// SPDX-License-Identifier: CC0-1.0

//! The two operations that may hand a stored challenge password out answer ONE question.
//!
//! The rule under test: a stored challenge is handed out only while the connector it hangs off
//! is in the one status that lets it authenticate a certificate request with that password, and
//! that is a single property of the store
//! (`ComAmazonawsPcaconnectorscepPcaconnectorscepState::servable_challenge`), not a precondition
//! each caller composes for itself. So for any challenge, in any Region, under a connector in
//! any status, the reader (`GetChallengePassword`) hands the password back exactly when the
//! create's `ClientToken` retry (`CreateChallenge`) answers with that same challenge — and the
//! store's own accessor agrees with both.
//!
//! Every case drives the service the way a client does, one HTTP request per call through the
//! same `MultiServiceRouter` the emulator boots. The rows differ along what the rule
//! generalises over: the status the owning connector is in when the two calls are made
//! (serving, accepted for teardown, torn down), whether the challenge itself is still stored,
//! how many challenges the connector owns and which of them the row drives, the Region the
//! case runs in, and whether the calls are addressed at the Region the challenge exists in.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{self, label, new_router, Answer};
use service_com_amazonaws_pcaconnectorscep_pcaconnectorscep as scep;

/// The service's own status vocabulary, named from its constants so no row can drift off them.
const STATUS_ACTIVE: &str = scep::state::STATUS_ACTIVE;
const STATUS_DELETING: &str = scep::state::STATUS_DELETING;

/// Two Regions, neither the emulator default, so every ARN comes from the request's own SigV4
/// credential scope rather than from a Region baked into the service.
const REGIONS: [&str; 2] = ["eu-west-1", "ap-southeast-2"];

/// A private-CA ARN matching `CertificateAuthorityArn`'s own pattern, in `region`.
fn ca_arn(region: &str) -> String {
    format!(
        "arn:aws:acm-pca:{region}:000000000000:certificate-authority/\
         11111111-2222-3333-4444-555555555555"
    )
}

async fn create_connector(router: &MultiServiceRouter, region: &str) -> Answer {
    harness::call(
        router,
        region,
        "POST",
        "/connectors",
        Some(json!({ "CertificateAuthorityArn": ca_arn(region) })),
    )
    .await
}

async fn get_connector(router: &MultiServiceRouter, region: &str, arn: &str) -> Answer {
    harness::call(
        router,
        region,
        "GET",
        &format!("/connectors/{}", label(arn)),
        None,
    )
    .await
}

async fn delete_connector(router: &MultiServiceRouter, region: &str, arn: &str) -> Answer {
    harness::call(
        router,
        region,
        "DELETE",
        &format!("/connectors/{}", label(arn)),
        None,
    )
    .await
}

async fn create_challenge(
    router: &MultiServiceRouter,
    region: &str,
    connector: &str,
    token: &str,
) -> Answer {
    harness::call(
        router,
        region,
        "POST",
        "/challenges",
        Some(json!({ "ConnectorArn": connector, "ClientToken": token })),
    )
    .await
}

async fn delete_challenge(router: &MultiServiceRouter, region: &str, arn: &str) -> Answer {
    harness::call(
        router,
        region,
        "DELETE",
        &format!("/challenges/{}", label(arn)),
        None,
    )
    .await
}

async fn get_challenge_password(router: &MultiServiceRouter, region: &str, arn: &str) -> Answer {
    harness::call(
        router,
        region,
        "GET",
        &format!("/challengePasswords/{}", label(arn)),
        None,
    )
    .await
}

/// Whether the STORE itself reports the challenge as one that may be served, asked of the one
/// accessor both handlers ask — so a row pins the shared property and not just two wire answers
/// that happen to agree.
fn store_serves(engine: &engine::InMemoryEngine, region: &str, challenge_arn: &str) -> bool {
    let shared = scep::state::service_state(engine).expect("the service's own state");
    let store = shared.lock();
    store.servable_challenge(region, challenge_arn).is_some()
}

/// What happens to the challenge, or to the connector it lives under, before the two calls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Between {
    /// Nothing: the connector keeps serving and still holds the challenge.
    Nothing,
    /// `DeleteConnector` accepted and the teardown window held open, so the connector is still
    /// reported `DELETING` and still holds the challenge record.
    ConnectorDeleting,
    /// The teardown has come due: the connector and the challenges it owned are gone.
    ConnectorGone,
    /// `DeleteChallenge` removes the challenge; its connector keeps serving.
    ChallengeDeleted,
}

#[derive(Debug)]
struct Case {
    name: &'static str,
    region: &'static str,
    /// The Region the two calls are addressed at and signed for — the challenge's own Region
    /// except in the row that reads it from elsewhere.
    calling_region: &'static str,
    /// How many challenges the owning connector is given.
    challenges: usize,
    /// Which of them the row drives.
    drive: usize,
    between: Between,
    /// Whether the challenge may be served at that point, which both calls must agree on.
    servable: bool,
}

/// `ClientToken` is `@length(1, 64)` with pattern `^[!-~]+$` — any printable ASCII run; the
/// rows name different ones, so no answer can pass by echoing a single recorded value.
const TOKENS: [&str; 3] = [
    "11111111-2222-3333-4444-555555555555",
    "retry!token~one",
    // 62 bytes, so the third challenge's `-2` suffix lands exactly on the published upper
    // bound of `ClientToken`'s `@length(1, 64)`.
    "t0kent0kent0kent0kent0kent0kent0kent0kent0kent0kent0kent0kent0",
];

fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "serving connector, its only challenge",
            region: REGIONS[0],
            calling_region: REGIONS[0],
            challenges: 1,
            drive: 0,
            between: Between::Nothing,
            servable: true,
        },
        Case {
            name: "serving connector, the last of three challenges",
            region: REGIONS[1],
            calling_region: REGIONS[1],
            challenges: 3,
            drive: 2,
            between: Between::Nothing,
            servable: true,
        },
        Case {
            name: "teardown accepted, the first of two challenges",
            region: REGIONS[0],
            calling_region: REGIONS[0],
            challenges: 2,
            drive: 0,
            between: Between::ConnectorDeleting,
            servable: false,
        },
        Case {
            name: "teardown come due, the record is gone",
            region: REGIONS[1],
            calling_region: REGIONS[1],
            challenges: 1,
            drive: 0,
            between: Between::ConnectorGone,
            servable: false,
        },
        Case {
            name: "challenge deleted, connector serving",
            region: REGIONS[0],
            calling_region: REGIONS[0],
            challenges: 2,
            drive: 1,
            between: Between::ChallengeDeleted,
            servable: false,
        },
        Case {
            name: "serving connector, asked from another Region",
            region: REGIONS[1],
            calling_region: REGIONS[0],
            challenges: 1,
            drive: 0,
            between: Between::Nothing,
            servable: false,
        },
    ]
}

/// Stand a connector up in `region`, settled and serving, and answer its ARN.
async fn serving_connector(
    router: &MultiServiceRouter,
    engine: &engine::InMemoryEngine,
    region: &str,
    name: &str,
) -> String {
    let created = create_connector(router, region).await;
    assert_eq!(
        created.status, 202,
        "case {name:?}: expected 202 from CreateConnector, got {} / {:?}",
        created.status, created.body
    );
    let connector = created.text("ConnectorArn");
    harness::release_pending(engine, &connector);
    let read = get_connector(router, region, &connector).await;
    assert_eq!(
        read.connector("Status"),
        &json!(STATUS_ACTIVE),
        "case {name:?}: expected the connector to be {STATUS_ACTIVE} before the case, got {:?}",
        read.body
    );
    connector
}

#[tokio::test]
async fn the_reader_and_the_token_retry_serve_a_challenge_on_the_same_terms() {
    for case in cases() {
        let name = case.name;
        let region = case.region;
        let (router, engine) = new_router();
        let connector = serving_connector(&router, &engine, region, name).await;

        // Mint the connector's challenges, each under its own token, and keep what the create
        // reported for the one this row drives.
        let mut minted: Vec<(String, String, String)> = Vec::new();
        for index in 0..case.challenges {
            // One token per challenge, each a distinct printable-ASCII run inside the member's
            // modelled bound.
            let token = format!("{}-{index}", TOKENS[index % TOKENS.len()]);
            assert!(
                (1..=64).contains(&token.len()),
                "case {name:?}: the row's token must stay inside ClientToken's modelled \
                 length, got {} bytes",
                token.len()
            );
            let created = create_challenge(&router, region, &connector, &token).await;
            assert_eq!(
                created.status, 202,
                "case {name:?}: expected 202 from CreateChallenge #{index}, got {} / {:?}",
                created.status, created.body
            );
            let arn = created
                .challenge("Arn")
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {name:?}: expected a challenge Arn in {:?}", created.body)
                })
                .to_string();
            let password = created
                .challenge("Password")
                .as_str()
                .unwrap_or_else(|| {
                    panic!(
                        "case {name:?}: expected a challenge Password in {:?}",
                        created.body
                    )
                })
                .to_string();
            minted.push((arn, password, token));
        }
        let (challenge, password, token) = minted[case.drive].clone();

        match case.between {
            Between::Nothing => {}
            Between::ConnectorDeleting | Between::ConnectorGone => {
                let deleted = delete_connector(&router, region, &connector).await;
                assert_eq!(
                    deleted.status, 202,
                    "case {name:?}: expected 202 from DeleteConnector, got {} / {:?}",
                    deleted.status, deleted.body
                );
                if case.between == Between::ConnectorDeleting {
                    // Pin the teardown window rather than race the service's transition span.
                    harness::hold_pending(&engine, &connector);
                    let reported = get_connector(&router, region, &connector).await;
                    assert_eq!(
                        reported.connector("Status"),
                        &json!(STATUS_DELETING),
                        "case {name:?}: the row needs the connector to report {STATUS_DELETING}, \
                         got {:?}",
                        reported.body
                    );
                } else {
                    harness::release_pending(&engine, &connector);
                    let gone = get_connector(&router, region, &connector).await;
                    assert_eq!(
                        gone.status, 404,
                        "case {name:?}: the row needs the teardown to have completed, got {} / \
                         {:?}",
                        gone.status, gone.body
                    );
                }
            }
            Between::ChallengeDeleted => {
                let deleted = delete_challenge(&router, region, &challenge).await;
                assert_eq!(
                    deleted.status, 202,
                    "case {name:?}: expected 202 from DeleteChallenge, got {} / {:?}",
                    deleted.status, deleted.body
                );
            }
        }

        // The reader: it hands the stored password out exactly while the challenge may be
        // served, and answers the modelled 404 otherwise.
        let read = get_challenge_password(&router, case.calling_region, &challenge).await;
        let read_served = read.status == 200;
        assert_eq!(
            read_served, case.servable,
            "case {name:?}: expected GetChallengePassword to {} the password, got {} / {:?}",
            if case.servable { "serve" } else { "withhold" },
            read.status,
            read.body
        );
        if case.servable {
            assert_eq!(
                read.body["Password"],
                json!(password),
                "case {name:?}: expected the password the create reported ({password:?}), got \
                 {:?}",
                read.body
            );
        } else {
            assert_eq!(
                (read.status, read.error_type.as_str()),
                (404, "ResourceNotFoundException"),
                "case {name:?}: a challenge that may not be served must answer 404 \
                 ResourceNotFoundException, got {} / {:?}",
                read.status,
                read.body
            );
            assert!(
                !String::from_utf8_lossy(&read.raw).contains(password.as_str()),
                "case {name:?}: a withheld read must not leak the password, got {:?}",
                read.body
            );
        }

        // The create's retry: the same inputs under the same token answer with that very
        // challenge exactly while it may be served — and never with its password otherwise.
        let retried = create_challenge(&router, case.calling_region, &connector, &token).await;
        let retry_answered = retried.challenge("Arn").as_str() == Some(challenge.as_str());
        assert_eq!(
            retry_answered, case.servable,
            "case {name:?}: expected the ClientToken retry to {} the challenge {challenge:?}, \
             got {} / {:?}",
            if case.servable {
                "answer with"
            } else {
                "bind nothing for"
            },
            retried.status,
            retried.body
        );
        if case.servable {
            assert_eq!(
                (retried.status, retried.challenge("Password").as_str()),
                (202, Some(password.as_str())),
                "case {name:?}: the retry must carry the password the first call returned, got \
                 {} / {:?}",
                retried.status,
                retried.body
            );
        } else {
            assert!(
                !String::from_utf8_lossy(&retried.raw).contains(password.as_str()),
                "case {name:?}: a retry that binds nothing must not hand the password out, got \
                 {:?}",
                retried.body
            );
        }

        // Both answers are the store's one property, asked of the accessor they share.
        assert_eq!(
            store_serves(&engine, case.calling_region, &challenge),
            case.servable,
            "case {name:?}: the store must report the challenge as {}, the same answer both \
             calls gave",
            if case.servable {
                "servable"
            } else {
                "not servable"
            }
        );

        // Reading never changes what a later caller sees: ask both again and get the same.
        let again = get_challenge_password(&router, case.calling_region, &challenge).await;
        assert_eq!(
            (again.status, &again.body["Password"]),
            (read.status, &read.body["Password"]),
            "case {name:?}: a repeated read must answer exactly as the first, got {} / {:?}",
            again.status,
            again.body
        );
    }
}

/// Every challenge of a connector that may not serve is withheld by BOTH callers, not only the
/// one a row drives: the rule is about the owning connector, so it holds across the siblings.
#[tokio::test]
async fn a_connectors_whole_challenge_set_is_withheld_by_both_callers() {
    let region = REGIONS[1];
    let (router, engine) = new_router();
    let connector = serving_connector(&router, &engine, region, "siblings").await;

    let mut minted = Vec::new();
    for (index, token) in TOKENS.iter().enumerate() {
        let created = create_challenge(&router, region, &connector, token).await;
        assert_eq!(
            created.status, 202,
            "expected 202 from CreateChallenge #{index}, got {} / {:?}",
            created.status, created.body
        );
        minted.push((
            created.challenge("Arn").as_str().unwrap_or_default().to_string(),
            created
                .challenge("Password")
                .as_str()
                .unwrap_or_default()
                .to_string(),
            (*token).to_string(),
        ));
    }

    assert_eq!(
        delete_connector(&router, region, &connector).await.status,
        202,
        "expected 202 from DeleteConnector"
    );
    harness::hold_pending(&engine, &connector);

    for (arn, password, token) in &minted {
        let read = get_challenge_password(&router, region, arn).await;
        assert_eq!(
            (read.status, read.error_type.as_str()),
            (404, "ResourceNotFoundException"),
            "challenge {arn:?}: the reader must answer 404 ResourceNotFoundException, got {} / \
             {:?}",
            read.status,
            read.body
        );
        let retried = create_challenge(&router, region, &connector, token).await;
        assert_ne!(
            retried.challenge("Arn").as_str(),
            Some(arn.as_str()),
            "challenge {arn:?}: the retry must not answer with a challenge that may not be \
             served, got {:?}",
            retried.body
        );
        assert_eq!(
            retried.body["Challenge"],
            Value::Null,
            "challenge {arn:?}: the retry is refused like a fresh call, so it carries no \
             Challenge, got {:?}",
            retried.body
        );
        assert!(
            !String::from_utf8_lossy(&retried.raw).contains(password.as_str()),
            "challenge {arn:?}: no caller may hand the password out, got {:?}",
            retried.body
        );
        assert!(
            !store_serves(&engine, region, arn),
            "challenge {arn:?}: the store must report it as not servable"
        );
    }
}
