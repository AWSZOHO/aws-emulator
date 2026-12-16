// SPDX-License-Identifier: CC0-1.0

//! The CHARACTER SET a CloudFront policy name is written in, end to end over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing, restXml
//! (de)serialization, the handler, the persisted state and serialization — the same path a
//! client takes. The rule under test is the one CloudFront states for the `Name` a policy's
//! configuration identifies it by: it is written in ASCII letters, digits, dashes and
//! underscores, and a create or an update submitting a name carrying anything else is refused
//! with `InvalidArgument` (HTTP 400) naming the parameter, before anything is minted or
//! written. So:
//!
//! * a refused create mints no policy — it hands back no id, no location and no version token;
//! * a refused update writes NOTHING: the stored configuration, the name the policy holds and
//!   its version token are exactly what they were, so the token the caller already held still
//!   satisfies the `If-Match` of the next, admitted, update, and that update lands;
//! * a name inside the set round-trips: the create stores it and a read reports it.
//!
//! The rows span what the rule generalises over. The three policy kinds whose configuration
//! carries such a name — a cache policy, an origin request policy and a response headers
//! policy — are each driven through both the create and the update, over names differing along
//! the character classes the rule separates: inside the set, letters of either case, digits,
//! dashes and underscores, at the start, the middle and the end of a name; outside it,
//! whitespace, punctuation, ASCII symbols, control characters and non-ASCII letters, each in
//! each of those positions. The admitted alphabet is the crate's one reading of it
//! (`state::is_policy_name`), the same reading every published policy name in the service's own
//! catalogues is written in.
//!
//! The wire harness is the one [`crate::distribution_lifecycle`] builds and the per-kind
//! configuration documents are the three policy lifecycle suites', reused rather than copied.

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::POLICY_NAME_ILLEGAL_CHARACTERS_MESSAGE;
use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{call, emulator, is_version_token, Answer, API_VERSION};

// ---------------------------------------------------------------------------
// The policy kinds the rule holds for
// ---------------------------------------------------------------------------

/// One policy kind whose configuration carries a `Name` identifying it: the path its resource
/// collection lives under, the configuration document a client submits for a policy of that
/// kind named `name`, and the element a successful answer carries the record in.
struct Kind {
    label: &'static str,
    path: &'static str,
    config: fn(&str) -> String,
    payload: &'static str,
}

/// The `CachePolicyConfig` for a cache policy named `name`, from the cache policy suite's own
/// document builder: every other member is left at the configuration that suite's table starts
/// from, so the NAME is the only thing these rows vary.
fn cache_policy_config(name: &str) -> String {
    crate::cache_policy_lifecycle::Policy {
        case: "the policy under the name rule",
        name: name.to_string(),
        min_ttl: 1,
        ..Default::default()
    }
    .xml()
}

/// The `OriginRequestPolicyConfig` for an origin request policy named `name`, from the origin
/// request policy suite's own document builder.
fn origin_request_policy_config(name: &str) -> String {
    crate::origin_request_policy_lifecycle::Policy {
        case: "the policy under the name rule",
        name: name.to_string(),
        ..Default::default()
    }
    .xml()
}

/// The `ResponseHeadersPolicyConfig` for a response headers policy named `name`, from the
/// response headers policy suite's own document builder.
fn response_headers_policy_config(name: &str) -> String {
    crate::response_headers_policy_lifecycle::Policy {
        case: "the policy under the name rule",
        name: name.to_string(),
        ..Default::default()
    }
    .xml()
}

/// Every policy kind the rule holds for: the three whose configuration carries a `Name` the
/// policy is identified by.
fn kinds() -> Vec<Kind> {
    vec![
        Kind {
            label: "cache policy",
            path: "cache-policy",
            config: cache_policy_config,
            payload: "CachePolicy",
        },
        Kind {
            label: "origin request policy",
            path: "origin-request-policy",
            config: origin_request_policy_config,
            payload: "OriginRequestPolicy",
        },
        Kind {
            label: "response headers policy",
            path: "response-headers-policy",
            config: response_headers_policy_config,
            payload: "ResponseHeadersPolicy",
        },
    ]
}

/// `POST /2020-05-31/<collection>` with the configuration document `body`.
async fn create(router: &MultiServiceRouter, kind: &Kind, body: &str) -> Answer {
    call(
        router,
        "POST",
        &format!("/{API_VERSION}/{}", kind.path),
        Some(body),
        None,
    )
    .await
}

/// `PUT /2020-05-31/<collection>/{Id}` under the version token `if_match`.
async fn update(
    router: &MultiServiceRouter,
    kind: &Kind,
    id: &str,
    body: &str,
    if_match: &str,
) -> Answer {
    call(
        router,
        "PUT",
        &format!("/{API_VERSION}/{}/{id}", kind.path),
        Some(body),
        Some(if_match),
    )
    .await
}

/// `GET /2020-05-31/<collection>/{Id}`.
async fn read(router: &MultiServiceRouter, kind: &Kind, id: &str) -> Answer {
    call(
        router,
        "GET",
        &format!("/{API_VERSION}/{}/{id}", kind.path),
        None,
        None,
    )
    .await
}

// ---------------------------------------------------------------------------
// The names under test
// ---------------------------------------------------------------------------

/// Names INSIDE the admitted set: each character class the alphabet admits — lowercase and
/// uppercase ASCII letters, digits, the dash and the underscore — at the start, in the middle
/// and at the end of a name.
const ADMITTED: &[(&str, &str)] = &[
    ("lowercase letters alone", "policy"),
    ("uppercase letters alone", "POLICY"),
    ("mixed case", "MyPolicy"),
    ("digits alone", "20200531"),
    ("a digit first", "1st-policy"),
    ("a dash in the middle", "my-policy"),
    ("an underscore in the middle", "my_policy"),
    ("a dash first and an underscore last", "-policy_"),
    ("every admitted class at once", "Ab9-_zZ0"),
];

/// Names OUTSIDE the admitted set: a character from each class the alphabet excludes —
/// whitespace, punctuation, ASCII symbols, a control character and a non-ASCII letter — at the
/// start, in the middle and at the end of a name.
///
/// Whitespace is carried in the MIDDLE of a name: the restXml reader strips the whitespace
/// around an element's text before any handler sees it, so a name whose only offending
/// character is leading or trailing whitespace never reaches the rule over the wire — that
/// position is covered where the rule itself is, in `state::policy_names`.
const REFUSED: &[(&str, &str)] = &[
    ("a space in the middle", "my policy"),
    ("two spaces in the middle", "my  policy"),
    ("a tab in the middle", "my\tpolicy"),
    ("a trailing exclamation mark", "policy!"),
    ("a dot in the middle", "my.policy"),
    ("a leading dot", ".policy"),
    ("a slash", "my/policy"),
    ("a colon", "my:policy"),
    ("a plus sign", "my+policy"),
    ("an at sign", "my@policy"),
    ("an ampersand", "a&b"),
    ("an XML metacharacter", "my<policy"),
    ("a non-ASCII letter", "política"),
    ("a name of punctuation alone", "!!!"),
];

/// Assert `answer` is the modelled refusal of a policy name outside the admitted set: HTTP 400,
/// `InvalidArgument`, and the sentence naming the parameter — the same sentence for every such
/// name, carrying nothing of the value.
fn assert_name_refused(answer: &Answer, case: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case}: expected HTTP 400 for a name outside the admitted set, got {} with {}",
        answer.status, answer.raw
    );
    assert_eq!(
        answer.error_code(),
        "InvalidArgument",
        "case {case}: expected InvalidArgument, got {}",
        answer.raw
    );
    assert_eq!(
        answer.root().find_text("Message").unwrap_or_default(),
        POLICY_NAME_ILLEGAL_CHARACTERS_MESSAGE,
        "case {case}: expected the modelled illegal-characters sentence, got {}",
        answer.raw
    );
}

// ---------------------------------------------------------------------------
// The rule
// ---------------------------------------------------------------------------

/// A create submitting a name outside the admitted set is refused, and mints nothing: no id, no
/// location and no version token — so the name it carried is still free for the create that
/// follows.
#[tokio::test]
async fn a_create_refuses_a_name_outside_the_admitted_character_set() {
    let router = emulator();

    for kind in kinds() {
        for (case, name) in REFUSED {
            let case = format!("{} with {case}", kind.label);
            let refused = create(&router, &kind, &(kind.config)(name)).await;
            assert_name_refused(&refused, &case);
            assert!(
                refused.root().find_text("Id").is_none(),
                "case {case}: expected the refused create to mint no id, got {}",
                refused.raw
            );
            assert_eq!(
                refused.header("location"),
                "",
                "case {case}: expected the refused create to report no location, got {:?}",
                refused.header("location")
            );
            assert_eq!(
                refused.header("etag"),
                "",
                "case {case}: expected the refused create to mint no version token, got {:?}",
                refused.header("etag")
            );
        }

        // Nothing the refusals above carried was stored, so a create under an admitted name
        // still succeeds on this kind.
        let accepted = create(&router, &kind, &(kind.config)("after-the-refusals")).await;
        assert_eq!(
            accepted.status,
            201,
            "case {}: expected HTTP 201 after the refused creates, got {} with {}",
            kind.label,
            accepted.status,
            accepted.raw
        );
    }
}

/// A name inside the admitted set round-trips: the create stores it, a read reports it, and an
/// update moves the policy onto another admitted name, which the next read reports.
#[tokio::test]
async fn a_name_inside_the_admitted_character_set_round_trips() {
    let router = emulator();

    for kind in kinds() {
        for (index, (case, name)) in ADMITTED.iter().enumerate() {
            let case = format!("{} with {case}", kind.label);
            let created = create(&router, &kind, &(kind.config)(name)).await;
            assert_eq!(
                created.status, 201,
                "case {case}: expected HTTP 201 for an admitted name, got {} with {}",
                created.status, created.raw
            );
            let id = created
                .root()
                .find_text("Id")
                .unwrap_or_default()
                .to_string();
            let etag = created.header("etag").to_string();

            let fetched = read(&router, &kind, &id).await;
            assert_eq!(
                fetched.status, 200,
                "case {case}: expected the policy to be readable, got {} with {}",
                fetched.status, fetched.raw
            );
            assert_eq!(
                fetched.root().find_text("Name").unwrap_or_default(),
                *name,
                "case {case}: expected the submitted name, got {}",
                fetched.raw
            );

            // The same alphabet holds on the rename: the update lands and the read reports the
            // name it moved to.
            let renamed = format!("renamed-{index}-{}", kind.path);
            let updated = update(&router, &kind, &id, &(kind.config)(&renamed), &etag).await;
            assert_eq!(
                updated.status, 200,
                "case {case}: expected HTTP 200 for a rename inside the set, got {} with {}",
                updated.status, updated.raw
            );
            let after = read(&router, &kind, &id).await;
            assert_eq!(
                after.root().find_text("Name").unwrap_or_default(),
                renamed,
                "case {case}: expected the renamed policy to report {renamed:?}, got {}",
                after.raw
            );
        }
    }
}

/// An update submitting a name outside the admitted set is refused and writes NOTHING: the
/// policy keeps the name it holds, the configuration it holds and the version token it holds —
/// so the token the caller read before the refusal still satisfies the `If-Match` of the
/// admitted rename that follows, and that rename lands and is reported by the read after it.
#[tokio::test]
async fn an_update_refuses_a_name_outside_the_set_and_writes_nothing() {
    let router = emulator();

    for kind in kinds() {
        let created = create(&router, &kind, &(kind.config)("under-the-name-rule")).await;
        assert_eq!(
            created.status,
            201,
            "setup {}: expected HTTP 201 from the create, got {} with {}",
            kind.label,
            created.status,
            created.raw
        );
        let id = created
            .root()
            .find_text("Id")
            .unwrap_or_default()
            .to_string();
        let etag = created.header("etag").to_string();
        let before = read(&router, &kind, &id).await;
        let stored = before.raw.clone();

        for (case, name) in REFUSED {
            let case = format!("{} with {case}", kind.label);
            let refused = update(&router, &kind, &id, &(kind.config)(name), &etag).await;
            assert_name_refused(&refused, &case);

            // The refused update left the record alone, down to its version token: the policy
            // still holds the name it was created with and the configuration it was created
            // with.
            let after = read(&router, &kind, &id).await;
            assert_eq!(
                after.status, 200,
                "case {case}: expected the policy to stay readable, got {} with {}",
                after.status, after.raw
            );
            assert_eq!(
                after.root().find_text("Name").unwrap_or_default(),
                "under-the-name-rule",
                "case {case}: expected the policy to keep the name it holds, got {}",
                after.raw
            );
            assert_eq!(
                after.raw, stored,
                "case {case}: expected the refused update to write nothing, got {}",
                after.raw
            );
            assert_eq!(
                after.header("etag"),
                etag,
                "case {case}: expected the version token to stand still, got {:?}",
                after.header("etag")
            );
        }

        // The token the caller held before the refusals is still the policy's current one, so
        // the legitimate read-modify-write cycle completes.
        let accepted = update(
            &router,
            &kind,
            &id,
            &(kind.config)("renamed-after-the-refusals"),
            &etag,
        )
        .await;
        assert_eq!(
            accepted.status,
            200,
            "case {}: expected HTTP 200 from the rename after the refusals, got {} with {}",
            kind.label,
            accepted.status,
            accepted.raw
        );
        assert!(
            accepted.root().descendant(kind.payload).is_some(),
            "case {}: expected the accepted update to carry a {} payload, got {}",
            kind.label,
            kind.payload,
            accepted.raw
        );
        let fresh = accepted.header("etag").to_string();
        assert!(
            is_version_token(&fresh),
            "case {}: expected a fresh version token, got {fresh:?}",
            kind.label
        );
        assert_ne!(
            fresh, etag,
            "case {}: expected the accepted update to mint a new version token",
            kind.label
        );

        let after = read(&router, &kind, &id).await;
        assert_eq!(
            after.root().find_text("Name").unwrap_or_default(),
            "renamed-after-the-refusals",
            "case {}: expected the accepted rename to be reported, got {}",
            kind.label,
            after.raw
        );
    }
}
