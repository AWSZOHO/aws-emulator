// SPDX-License-Identifier: CC0-1.0

//! What a BURST of requests to one `COGNITO_USER_POOLS`-gated method — several in flight at the
//! same time, each presenting something different at the authorizer's identity source — is
//! answered with.
//!
//! THE RULE UNDER TEST, one level above the recorded case:
//!
//! > A deployed method whose `authorizationType` is `COGNITO_USER_POOLS` decides EVERY request
//! > from what THAT request presented at the authorizer's `Authorizer$identitySource` and from
//! > the key sets the pools its `providerARNs` name publish, and answers each request
//! > TERMINALLY: a value no named pool signed authorized nobody, so it is answered `401`
//! > `{"message":"Unauthorized"}` (a token a named pool signed whose own `exp` has passed
//! > carries that class's own sentence at the same status, and one claiming a named pool that
//! > does not verify against its key set is denied `403`), and a token a named pool minted is
//! > served by the method's integration with its own claims. No request is left without an
//! > answer, and nothing of one request's verdict reaches another's answer, however many are in
//! > flight together.
//!
//! The suites beside this one drive those presentations ONE REQUEST AT A TIME
//! ([`crate::stage_cognito_token_refusal_class`] for the class each refusal belongs to,
//! [`crate::stage_cognito_gate_spares_its_backend`] for the backend a refusal does not run).
//! This one drives them CONCURRENTLY, which is what reading one sequential request at a time
//! cannot show: that each request of a burst is ANSWERED at all rather than left waiting, and
//! that the answer a leg gets is the verdict ITS OWN value earned rather than another leg's.
//! Each leg is a task of its own and is given [`ANSWERED_WITHIN`] to answer, so a leg that never
//! terminates fails this suite instead of hanging it.
//!
//! The rows differ along what the rule generalises over: WHAT the legs of one burst present
//! (nothing at all, a value that is no token, a token of a pool the authorizer does not name, a
//! named pool's token whose `exp` has passed, a named pool's token with its signature segment
//! rewritten, and the minted identity token of EACH of the two pools the authorizer names, bare
//! and under the RFC 6750 bearer scheme), the MIX of verdicts in one burst (refusals only,
//! admissions only, and both together) and HOW MANY are in flight (one leg per presentation, and
//! a wider burst carrying every presentation twice).
//!
//! The pools, the api, the gate and the dispatch are
//! [`crate::stage_cognito_token_refusal_class`]'s, reused rather than written again, so the two
//! suites cannot disagree about what a presentation earns.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::stage_cognito_token_refusal_class::{
    apigw, as_str, dispatch, emulator, gated_resource, now_seconds, parts_of,
    pool_with_signed_in_user, signed_by_pool, with_claims, Answer, Pool, REGION, TOKEN_HEADER,
};

/// The stage the api is deployed to, and the resource path of its one gated method.
const STAGE: &str = "prod";
const PATH_PART: &str = "secure";

/// What the gate owes a request that authorized nobody, and the class the endpoint names it in.
const UNAUTHORIZED: u16 = 401;
const UNAUTHORIZED_MESSAGE: &str = "Unauthorized";
const ERROR_TYPE_HEADER: &str = "x-amzn-errortype";
const UNAUTHORIZED_EXCEPTION: &str = "UnauthorizedException";

/// The sentence a request whose token has expired earns, at that same `401`.
const EXPIRED_MESSAGE: &str = "The incoming token has expired";

/// The refusal a token claiming a pool the authorizer TRUSTS that does not verify against that
/// pool's published key set earns, and the sentence it carries under the IAM-shaped member.
const DENIED: u16 = 403;
const DENIED_MESSAGE: &str = "Access Denied";

/// The sentence the configuration-error gateway responses carry: the `500` that must never
/// answer a question about a presented token, whichever leg of a burst asks it.
const CONFIGURATION_ERROR: &str = "Internal server error";

/// How long ONE leg of a burst is given to be answered before this suite calls it unanswered.
///
/// It bounds nothing the rule is about — the verdict is computed in process, with no clock-owed
/// transition to wait for — so it is far longer than a loaded host needs and tight for nothing.
/// What it pins is that a leg RETURNS a terminal answer rather than leaving its client waiting,
/// which is the one outcome a client of a protected api cannot act on.
const ANSWERED_WITHIN: Duration = Duration::from_secs(60);

/// What the gate owes one leg of a burst.
#[derive(Debug, Clone)]
enum Expected {
    /// The gate admitted the request, so the `MOCK` integration answered it with the claims of
    /// the token THAT leg presented: this `sub`.
    Served(String),
    /// The authorizer does not admit what the leg presented: `401`, carrying `sentence` under
    /// the `message` member.
    Unauthorized(&'static str),
    /// The leg presented a token of a pool the authorizer trusts that the pool never signed:
    /// `403`, carrying its sentence under the IAM-shaped `Message` member.
    Denied,
}

/// One leg of a burst: what it presents at the identity source, and what the gate owes it.
#[derive(Debug, Clone)]
struct Leg {
    case: String,
    /// The value the `Authorization` header carries, or `None` to present nothing at all.
    presented: Option<String>,
    expected: Expected,
}

/// One burst: the legs that are in flight together.
struct Row {
    case: &'static str,
    legs: Vec<Leg>,
}

/// Dispatch ONE leg, as it arrives on the wire of the api's own invoke host.
async fn leg_answer(
    router: Arc<MultiServiceRouter>,
    host: String,
    presented: Option<String>,
) -> Answer {
    let mut headers: Vec<(&str, &str)> = Vec::new();
    if let Some(value) = presented.as_deref() {
        headers.push((TOKEN_HEADER, value));
    }
    dispatch(
        &router,
        "GET",
        &host,
        &format!("/{STAGE}/{PATH_PART}"),
        &headers,
        Bytes::new(),
    )
    .await
}

/// Every leg of one burst, issued CONCURRENTLY and collected in the order the legs are written.
///
/// Each leg is its own task, so none of them waits for another to be answered first, and each
/// carries its OWN [`ANSWERED_WITHIN`] deadline INSIDE that task — started when the request is
/// issued rather than when this function gets round to reading its answer, so a leg that never
/// terminates is reported as unanswered whatever the legs written before it did.
async fn burst(
    router: &Arc<MultiServiceRouter>,
    host: &str,
    case: &str,
    legs: &[Leg],
) -> Vec<Answer> {
    let dispatched: Vec<_> = legs
        .iter()
        .map(|leg| {
            let router = Arc::clone(router);
            let host = host.to_string();
            let presented = leg.presented.clone();
            tokio::spawn(async move {
                tokio::time::timeout(ANSWERED_WITHIN, leg_answer(router, host, presented)).await
            })
        })
        .collect();
    let mut answers = Vec::with_capacity(legs.len());
    for (leg, dispatched) in legs.iter().zip(dispatched) {
        let answer = dispatched
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: the leg {:?} did not run: {error}", leg.case)
            })
            .unwrap_or_else(|_| {
                panic!(
                    "case {case:?}: the leg {:?} was not answered within {ANSWERED_WITHIN:?}; a \
                     request to a gated method must be answered terminally",
                    leg.case
                )
            });
        answers.push(answer);
    }
    answers
}

/// Assert what `answer` is, against what the leg's own presentation earned.
fn assert_leg(case: &str, leg: &Leg, answer: &Answer) {
    // A question about a presented token is never answered by the status of an authorizer whose
    // decision could not be obtained, whatever else is in flight.
    assert_ne!(
        answer.member("message"),
        CONFIGURATION_ERROR,
        "case {case:?}: leg {:?}: the authorizer must decide the call, not report a \
         configuration error; got {}",
        leg.case,
        answer.summary()
    );
    match &leg.expected {
        Expected::Unauthorized(sentence) => {
            assert_eq!(
                (answer.status, answer.member("message")),
                (UNAUTHORIZED, (*sentence).to_string()),
                "case {case:?}: leg {:?}: expected {UNAUTHORIZED} {sentence:?}, got {}",
                leg.case,
                answer.summary()
            );
            assert_eq!(
                answer.header(ERROR_TYPE_HEADER),
                Some(UNAUTHORIZED_EXCEPTION),
                "case {case:?}: leg {:?}: expected {ERROR_TYPE_HEADER} \
                 {UNAUTHORIZED_EXCEPTION:?}, got {:?}",
                leg.case,
                answer.header(ERROR_TYPE_HEADER)
            );
        }
        Expected::Denied => {
            assert_eq!(
                (answer.status, answer.member("Message")),
                (DENIED, DENIED_MESSAGE.to_string()),
                "case {case:?}: leg {:?}: expected {DENIED} {DENIED_MESSAGE:?}, got {}",
                leg.case,
                answer.summary()
            );
        }
        Expected::Served(expected_sub) => {
            assert_eq!(
                answer.status,
                200,
                "case {case:?}: leg {:?}: expected the integration's 200, got {}",
                leg.case,
                answer.summary()
            );
            // The claims the integration saw are THIS leg's token's, which is what tells one
            // leg's answer from another's in the same burst.
            assert_eq!(
                answer.member("sub"),
                *expected_sub,
                "case {case:?}: leg {:?}: expected the sub {expected_sub:?} of the token this \
                 leg presented to reach the integration, got {}",
                leg.case,
                answer.summary()
            );
            assert_eq!(
                answer.member("use"),
                "id",
                "case {case:?}: leg {:?}: expected the presented identity token's token_use to \
                 reach the integration, got {}",
                leg.case,
                answer.summary()
            );
        }
    }
}

/// The identity token of `pool`, and the `sub` the pool minted it for.
fn minted(pool: &Pool) -> (String, String) {
    let (_header, claims) = parts_of(&pool.id_token);
    let sub = as_str("the pool's identity token", &claims, "sub");
    (pool.id_token.clone(), sub)
}

/// The token `pool` signed with its own key over the minted claim set with `exp` already passed:
/// a credential that was one, and is not one now.
fn expired(engine: &Arc<engine::InMemoryEngine>, pool: &Pool) -> String {
    let (_header, claims) = parts_of(&pool.id_token);
    signed_by_pool(
        engine,
        &pool.id,
        &with_claims(&claims, &[("exp", Some(json!(now_seconds() - 3600)))]),
    )
}

/// The pool's own token with its SIGNATURE segment rewritten and everything else left as the
/// pool signed it: a value presenting itself as a credential of a trusted pool.
fn tampered(pool: &Pool) -> String {
    let (head, signature) = pool
        .id_token
        .rsplit_once('.')
        .expect("a compact JWS has a signature segment");
    let flipped: String = signature
        .chars()
        .map(|character| if character == 'A' { 'B' } else { 'A' })
        .collect();
    format!("{head}.{flipped}")
}

/// Every burst this suite drives, over the values prepared from the pools above.
fn rows(
    home: (String, String),
    second: (String, String),
    foreign_token: String,
    expired_token: String,
    tampered_token: String,
) -> Vec<Row> {
    let (home_token, home_sub) = home;
    let (second_token, second_sub) = second;
    let refusals: Vec<Leg> = vec![
        Leg {
            case: "nothing at the identity source".to_string(),
            presented: None,
            expected: Expected::Unauthorized(UNAUTHORIZED_MESSAGE),
        },
        Leg {
            case: "a value that is no token".to_string(),
            presented: Some("Bearer not-a-real-jwt.at.all".to_string()),
            expected: Expected::Unauthorized(UNAUTHORIZED_MESSAGE),
        },
        Leg {
            case: "the token of a pool this authorizer does not name".to_string(),
            presented: Some(foreign_token),
            expected: Expected::Unauthorized(UNAUTHORIZED_MESSAGE),
        },
        Leg {
            case: "a named pool's token whose exp has passed".to_string(),
            presented: Some(expired_token),
            expected: Expected::Unauthorized(EXPIRED_MESSAGE),
        },
        Leg {
            case: "a named pool's token with its signature segment rewritten".to_string(),
            presented: Some(tampered_token),
            expected: Expected::Denied,
        },
    ];
    let admissions: Vec<Leg> = vec![
        Leg {
            case: "the first named pool's minted identity token".to_string(),
            presented: Some(home_token.clone()),
            expected: Expected::Served(home_sub.clone()),
        },
        Leg {
            case: "the second named pool's minted identity token".to_string(),
            presented: Some(second_token.clone()),
            expected: Expected::Served(second_sub.clone()),
        },
        Leg {
            case: "the first pool's token under the RFC 6750 bearer scheme".to_string(),
            presented: Some(format!("Bearer {home_token}")),
            expected: Expected::Served(home_sub.clone()),
        },
        Leg {
            case: "the second pool's token under the bearer scheme".to_string(),
            presented: Some(format!("Bearer {second_token}")),
            expected: Expected::Served(second_sub.clone()),
        },
    ];
    let mixed: Vec<Leg> = refusals.iter().chain(admissions.iter()).cloned().collect();
    // The widest burst carries every presentation twice, so two legs presenting the same value
    // are in flight together as well.
    let wider: Vec<Leg> = mixed.iter().chain(mixed.iter()).cloned().collect();
    vec![
        Row {
            case: "a burst of refusals alone",
            legs: refusals,
        },
        Row {
            case: "a burst of admissions alone",
            legs: admissions,
        },
        Row {
            case: "a burst mixing every presentation",
            legs: mixed,
        },
        Row {
            case: "a wider burst carrying every presentation twice",
            legs: wider,
        },
    ]
}

/// Every leg of a burst to a `COGNITO_USER_POOLS`-gated method is answered terminally, with the
/// verdict its own presented value earned.
///
/// The runtime is given several workers, so a leg that stopped answering by BLOCKING its worker
/// rather than by parking still leaves [`burst`]'s deadline a worker to be polled on, and this
/// suite fails instead of hanging on the very symptom it is here to catch.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_leg_of_a_burst_to_a_cognito_gated_method_is_answered_on_its_own_value() {
    let (router, engine) = emulator();
    let router = Arc::new(router);

    // 1. The two pools the gate names, and a third whose tokens come from an issuer it does not
    //    name.
    let home = pool_with_signed_in_user(&router, "burst-gate-home-pool", "burst-home-user").await;
    let second =
        pool_with_signed_in_user(&router, "burst-gate-second-pool", "burst-second-user").await;
    let foreign =
        pool_with_signed_in_user(&router, "burst-gate-foreign-pool", "burst-foreign-user").await;

    // 2. The api: one gated method under the root, deployed to the stage the burst addresses.
    let api = apigw(
        &router,
        "CreateRestApi",
        "POST",
        "/restapis",
        Some(json!({ "name": "cognito-burst-api" })),
        201,
    )
    .await;
    let api_id = as_str("CreateRestApi", &api, "id");
    let root = as_str("CreateRestApi", &api, "rootResourceId");
    gated_resource(
        &router,
        &api_id,
        &root,
        PATH_PART,
        json!({
            "name": "two-pools",
            "type": "COGNITO_USER_POOLS",
            // Both pools' tokens are accepted by this one authorizer, so an admitted leg's
            // claims tell WHICH pool's token it presented.
            "providerARNs": [home.arn, second.arn],
            "identitySource": format!("method.request.header.{TOKEN_HEADER}")
        }),
        &[],
    )
    .await;
    apigw(
        &router,
        "CreateDeployment",
        "POST",
        &format!("/restapis/{api_id}/deployments"),
        Some(json!({ "stageName": STAGE })),
        201,
    )
    .await;

    let (home_token, home_sub) = minted(&home);
    let (second_token, second_sub) = minted(&second);
    assert_ne!(
        home_sub, second_sub,
        "the two pools must have minted their tokens for different subjects, got {home_sub:?} \
         twice"
    );
    let expired_token = expired(&engine, &home);
    let tampered_token = tampered(&home);

    let invoke_host = format!("{api_id}.execute-api.{REGION}.amazonaws.com");
    for row in rows(
        (home_token, home_sub),
        (second_token, second_sub),
        foreign.id_token.clone(),
        expired_token,
        tampered_token,
    ) {
        let answers = burst(&router, &invoke_host, row.case, &row.legs).await;
        assert_eq!(
            answers.len(),
            row.legs.len(),
            "case {:?}: every leg of the burst must be answered, got {} answer(s) for {} leg(s)",
            row.case,
            answers.len(),
            row.legs.len()
        );
        for (leg, answer) in row.legs.iter().zip(&answers) {
            assert_leg(row.case, leg, answer);
        }
    }
}
