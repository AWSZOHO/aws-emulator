// SPDX-License-Identifier: CC0-1.0

//! Where the rules about a request's own `resourceArns` are weighed against the answer this
//! service already holds for the request's `clientToken`.
//!
//! RULE: a `clientToken` stands for a REQUEST, so it is answered only for a request the
//! operation would weigh at all — the rules that are statements about the request's own
//! `resourceArns` (the SET first, then each entry's form) are stated ahead of the recorded
//! answer, so a body one of them refuses earns that rule's sentence and HTTP 400
//! `ValidationException` whether or not the store already answers for its token, and nothing
//! is written. The request a token is compared against holds the member as the SET it is —
//! entries once, in a stable order — which only a list the set rule has already admitted may
//! be compared as, so a list naming one resource twice can never compare equal to the list
//! it repeats and be served that list's answer.
//!
//! The consequence the suite pins last: the two operations that take resources INTO a
//! subscription answer one and the same list alike, under a replayed token as without one,
//! so neither can be made to admit a list the other refuses.
//!
//! The rows differ along what the rule generalises over: which member rule the retried body
//! breaks (a resource named twice, an entry that is not written as a resource ARN, both at
//! once), how many entries the list carries, where the repeated or malformed entry sits,
//! whether the resources it names are the ones the token's own request named, the resource
//! kind that repeats, and — on the admitted rows — the orderings of one set, which are the
//! same request and are still answered with the first call's answer.
//!
//! The HTTP harness, the body builder, the ARN builders and the settle poll are the sibling
//! suites' — the ONE harness of this crate's integration tests — and each refusal sentence
//! belongs to the suite that owns that wording, so this suite adds no second copy of any of
//! them, and no row waits on wall-clock time: it polls for the condition it needs.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::subscription_lifecycle::{
    create_body_naming, distribution, hosted_zone, key_value_store, poll_until_active, web_acl,
};
use super::subscription_refusal_surface::CONFLICT_EXCEPTION;
use super::subscription_wire_form::{call, create, router, Answer};

/// The modelled business-rule error every member rule travels in.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The plan family whose resource composition the model documents.
const CLOUDFRONT: &str = "CloudFront";

/// The tier every subject of this suite is created on.
const TIER: &str = "PRO";

/// The fixed sentence a list naming one resource more than once is refused with, written out
/// here rather than read from the service so a re-wording of it fails these rows.
const NAMED_MORE_THAN_ONCE: &str =
    "Cannot use the same resource more than once for the subscription.";

/// The sentence an entry that is not written as a resource ARN is refused with: the fixed
/// opening and the offending entry as the request carried it.
fn invalid_resource_arn(entry: &str) -> String {
    format!("Invalid resource ARN: {entry}")
}

/// What a later call carrying the token the first call used earns.
#[derive(Debug)]
enum Expected {
    /// The answer the first call produced: the later call is the request the token stands
    /// for, however its list was ordered.
    Replay,
    /// A member rule refuses the body, in that rule's own sentence.
    Refused(String),
}

/// One row: the `resourceArns` a retry carrying the first call's token names, and what it
/// earns.
struct Row {
    case: &'static str,
    named: Vec<String>,
    expected: Expected,
}

/// The subject of every row: a subscription covering the family's documented pair, with one
/// association already answered under a `clientToken`.
struct Subject {
    router: MultiServiceRouter,
    arn: String,
    /// The `If-Match` the answered association was weighed against — the one a retry of it
    /// carries.
    if_match: String,
    /// The body of the answer that association produced.
    answered: Value,
    /// The entity tag that answer published.
    answered_etag: String,
}

/// The `clientToken` the answered association carried.
const TOKEN: &str = "replayed-token";

/// The resources the answered association named, which the rows below repeat, reorder and
/// extend.
fn joined() -> Vec<String> {
    vec![hosted_zone("Z1REPLAYED"), hosted_zone("Z2REPLAYED")]
}

/// Stand up a subscription and answer one `AssociateResourcesToSubscription` under [`TOKEN`],
/// leaving the subscription settled so the version the token's request carried is no longer
/// the record's current one.
async fn stand_up(case: &str) -> Subject {
    // A router of its own per row: a resource is covered by at most one subscription, so
    // rows naming the same resources are independent accounts rather than one.
    let router = router();
    let held = vec![distribution("E1REPLAYED"), web_acl("acl-replayed")];
    let created = create(
        &router,
        create_body_naming(CLOUDFRONT, TIER, &held, Some("IMMEDIATE")),
    )
    .await;
    let arn = created.string("arn");
    let if_match = created.require_etag(case);

    let first = call(
        &router,
        "AssociateResourcesToSubscription",
        json!({"arn": arn.clone(), "resourceArns": joined(), "clientToken": TOKEN}),
        Some(&if_match),
    )
    .await;
    assert_eq!(
        first.status, 200,
        "case {case:?}: the first association must be served, got {} {:?}",
        first.status, first.body
    );
    let answered_etag = first.require_etag(case);

    // The change has taken effect by the time a retry arrives, which is the whole point: the
    // store has moved on from the version the first request was weighed against.
    poll_until_active(&router, &arn, case).await;

    Subject {
        router,
        arn,
        if_match,
        answered: first.body,
        answered_etag,
    }
}

/// The subscription as a reader reports it: `(the resources it covers, its entity tag)`.
async fn stored(subject: &Subject, case: &str) -> (Value, String) {
    let read = call(
        &subject.router,
        "GetSubscription",
        json!({"arn": subject.arn.clone()}),
        None,
    )
    .await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: the subscription must be readable, got {} {:?}",
        read.status, read.body
    );
    let etag = read.require_etag(case);
    (read.body["resourceArns"].clone(), etag)
}

/// One `AssociateResourcesToSubscription` naming `named`, under `token` and `if_match`.
async fn associate(
    router: &MultiServiceRouter,
    arn: &str,
    named: &[String],
    token: Option<&str>,
    if_match: &str,
) -> Answer {
    let mut body = json!({"arn": arn, "resourceArns": named});
    if let Some(value) = token {
        body["clientToken"] = json!(value);
    }
    call(router, "AssociateResourcesToSubscription", body, Some(if_match)).await
}

/// The rows: every shape of `resourceArns` a retry can carry, from the request the token
/// stands for to the lists its own member rules refuse.
fn rows() -> Vec<Row> {
    let bad_zone = hosted_zone("zone-for-example-com");
    let bad_distribution = distribution("not-a-distribution-id");
    let store = key_value_store("kvs-replayed");
    vec![
        Row {
            case: "the request the token stands for",
            named: joined(),
            expected: Expected::Replay,
        },
        Row {
            case: "the same resources in the other order",
            named: joined().into_iter().rev().collect(),
            expected: Expected::Replay,
        },
        Row {
            case: "one of those resources named twice beside the other",
            named: vec![
                joined()[0].clone(),
                joined()[1].clone(),
                joined()[0].clone(),
            ],
            expected: Expected::Refused(NAMED_MORE_THAN_ONCE.to_string()),
        },
        Row {
            case: "one of those resources named twice and nothing else",
            named: vec![joined()[0].clone(), joined()[0].clone()],
            expected: Expected::Refused(NAMED_MORE_THAN_ONCE.to_string()),
        },
        Row {
            case: "the whole list repeated entry for entry",
            named: joined().into_iter().chain(joined()).collect(),
            expected: Expected::Refused(NAMED_MORE_THAN_ONCE.to_string()),
        },
        Row {
            case: "a resource the token's request never named, twice",
            named: vec![store.clone(), store.clone()],
            expected: Expected::Refused(NAMED_MORE_THAN_ONCE.to_string()),
        },
        Row {
            case: "a KeyValueStore repeating behind the resources the token named",
            named: vec![
                joined()[0].clone(),
                joined()[1].clone(),
                store.clone(),
                store,
            ],
            expected: Expected::Refused(NAMED_MORE_THAN_ONCE.to_string()),
        },
        Row {
            case: "an entry that is not written as a resource ARN",
            named: vec![bad_zone.clone()],
            expected: Expected::Refused(invalid_resource_arn(&bad_zone)),
        },
        Row {
            case: "a malformed entry behind a resource the token named",
            named: vec![joined()[0].clone(), bad_distribution.clone()],
            expected: Expected::Refused(invalid_resource_arn(&bad_distribution)),
        },
        Row {
            // Both rules broken at once: the SET is weighed first, which is the order the
            // operations state them in.
            case: "a malformed entry named twice",
            named: vec![bad_distribution.clone(), bad_distribution],
            expected: Expected::Refused(NAMED_MORE_THAN_ONCE.to_string()),
        },
    ]
}

/// RULE: the rules about a request's own `resourceArns` are stated before the answer the
/// store holds for its `clientToken`, so a retry naming a list one of them refuses is refused
/// in that rule's sentence — and a retry naming the SET the token's request named, however
/// ordered, is still answered with the first call's answer. Neither writes anything.
#[tokio::test]
async fn a_replayed_token_is_answered_only_for_a_list_the_member_rules_admit() {
    for row in rows() {
        let case = row.case;
        let subject = stand_up(case).await;
        let (before_resources, before_etag) = stored(&subject, case).await;

        let answer = associate(
            &subject.router,
            &subject.arn,
            &row.named,
            Some(TOKEN),
            &subject.if_match,
        )
        .await;

        match &row.expected {
            Expected::Replay => {
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: a retry of the request the token stands for must be \
                     served, got {} {:?}",
                    answer.status, answer.body
                );
                assert_eq!(
                    answer.body, subject.answered,
                    "case {case:?}: a retry must be answered with the answer the first call \
                     produced, got {:?}",
                    answer.body
                );
                assert_eq!(
                    answer.require_etag(case),
                    subject.answered_etag,
                    "case {case:?}: a retry must carry the entity tag the first call \
                     answered with"
                );
            }
            Expected::Refused(expected) => {
                assert_eq!(
                    (answer.status, answer.error_code.as_deref()),
                    (400, Some(VALIDATION_EXCEPTION)),
                    "case {case:?}: a list the member rules refuse is 400 \
                     {VALIDATION_EXCEPTION} under a replayed token too, got {} {:?}",
                    answer.status,
                    answer.body
                );
                assert_eq!(
                    answer.message(case),
                    *expected,
                    "case {case:?}: expected {expected:?}, got {:?}",
                    answer.body
                );
                assert_eq!(
                    answer.etag, None,
                    "case {case:?}: a refused association publishes no version, got {:?}",
                    answer.etag
                );

                // The same list, under the record's CURRENT version and no token at all:
                // the two answers agree, which is what the rule says — the token changes
                // which rules are weighed about nothing.
                let untokened = associate(
                    &subject.router,
                    &subject.arn,
                    &row.named,
                    None,
                    &before_etag,
                )
                .await;
                assert_eq!(
                    (untokened.status, untokened.message(case)),
                    (400, expected.clone()),
                    "case {case:?}: the same list without a token must earn the same \
                     refusal, got {} {:?}",
                    untokened.status,
                    untokened.body
                );

                // The token still stands for the request it was given to: a refused body
                // neither consumed it nor moved what it answers for.
                let retried = associate(
                    &subject.router,
                    &subject.arn,
                    &joined(),
                    Some(TOKEN),
                    &subject.if_match,
                )
                .await;
                assert_eq!(
                    retried.status, 200,
                    "case {case:?}: the token must still answer the request it was given \
                     to, got {} {:?}",
                    retried.status, retried.body
                );
                assert_eq!(
                    retried.body, subject.answered,
                    "case {case:?}: that answer is still the first call's, got {:?}",
                    retried.body
                );
            }
        }

        // INERT either way: the record covers exactly what it covered before the row's
        // calls, at the version it already published.
        let (after_resources, after_etag) = stored(&subject, case).await;
        assert_eq!(
            (after_resources, after_etag),
            (before_resources, before_etag),
            "case {case:?}: neither a replayed answer nor a refused one may change the record"
        );
    }
}

/// RULE, the consequence: the two operations that take resources INTO a subscription state
/// the same member rules, so one and the same list earns the same refusal from both — with a
/// `clientToken` the store already answers for as without one.
#[tokio::test]
async fn both_operations_refuse_the_same_list_under_a_replayed_token() {
    let token = "shared-token";
    let held = vec![distribution("E2REPLAYED"), web_acl("acl-replayed-2")];
    let repeated: Vec<String> = held.iter().cloned().chain([held[1].clone()]).collect();

    // `CreateSubscription`: the same token, the second call naming one resource twice.
    let router = router();
    let mut body = create_body_naming(CLOUDFRONT, TIER, &held, Some("IMMEDIATE"));
    body["clientToken"] = json!(token);
    let minted = call(&router, "CreateSubscription", body.clone(), None).await;
    assert_eq!(
        minted.status, 200,
        "the mint must be served, got {} {:?}",
        minted.status, minted.body
    );
    let arn = minted.string("arn");
    let if_match = minted.require_etag("the mint");

    let mut repeating = body.clone();
    repeating["resourceArns"] = json!(repeated);
    let refused_create = call(&router, "CreateSubscription", repeating, None).await;

    // `AssociateResourcesToSubscription`: a resource joins under a token, and the retry
    // names it twice.
    let zone = hosted_zone("Z3REPLAYED");
    let joining = associate(
        &router,
        &arn,
        std::slice::from_ref(&zone),
        Some(token),
        &if_match,
    )
    .await;
    assert_eq!(
        joining.status, 200,
        "the association must be served, got {} {:?}",
        joining.status, joining.body
    );
    let refused_associate = associate(
        &router,
        &arn,
        &[zone.clone(), zone],
        Some(token),
        &if_match,
    )
    .await;

    for (case, answer) in [
        ("CreateSubscription", &refused_create),
        ("AssociateResourcesToSubscription", &refused_associate),
    ] {
        assert_eq!(
            (answer.status, answer.error_code.as_deref()),
            (400, Some(VALIDATION_EXCEPTION)),
            "case {case:?}: a list naming one resource twice is 400 {VALIDATION_EXCEPTION}, \
             got {} {:?}",
            answer.status,
            answer.body
        );
        assert_eq!(
            answer.message(case),
            NAMED_MORE_THAN_ONCE,
            "case {case:?}: expected the at-most-once sentence, got {:?}",
            answer.body
        );
        assert_ne!(
            answer.error_code.as_deref(),
            Some(CONFLICT_EXCEPTION),
            "case {case:?}: the list is refused for the set, not reported as a token reused \
             for another request"
        );
    }
}
