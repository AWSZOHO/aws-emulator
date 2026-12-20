// SPDX-License-Identifier: CC0-1.0

//! What a `GetLatestConfiguration` request has to supply for its token to be judged at
//! all, and how long the token it supplies stays good for — driven end to end over HTTP
//! through the router harness the polling suite sets up
//! ([`super::configuration_session_poll::Emulator`]), which mounts AppConfigData and the
//! AppConfig control plane over one shared engine.
//!
//! Two rules, neither of them about one token value or one payload:
//!
//! * a request that supplies NO usable value for a `@required` input member is refused
//!   as the validation failure it is, naming that member and where its value comes from,
//!   before anything is looked up in state — so the refusal carries no verdict about a
//!   value the caller never sent. A verdict (the modelled
//!   `Details.InvalidParameters[…].Problem`) is reserved for a value that WAS supplied,
//!   which is what keeps "I sent no token" distinguishable from "the token I sent means
//!   nothing here";
//! * a value the request DOES supply is held to the member's own modelled `@pattern`
//!   (`^\S{1,8192}$`) before it is resolved against anything: an expression on an input member
//!   is a rule about the REQUEST, so a value it does not admit is refused as the constraint
//!   violation it is — the standard validation clause naming the member, the value and the
//!   expression — and never looked up, which is what keeps "the token I sent is malformed"
//!   distinguishable from "the token I sent means nothing here";
//! * a configuration token answers a poll for as long as its lifetime runs. The model states
//!   that bound on the member itself — "This token should only be used once. To support
//!   long poll use cases, the token is valid for up to 24 hours. If a
//!   `GetLatestConfiguration` call uses an expired token, the system returns
//!   `BadRequestException`" — and names ONE thing that earns the refusal: a token whose
//!   lifetime has run out. So a session is polled by presenting the successor each poll
//!   hands back, which is what makes each answer the state of the session as of the poll
//!   that asked, while a token presented again inside its lifetime is served again with the
//!   answer its own entry describes. What a session's negotiated
//!   poll floor bounds is the RATE the session may poll at
//!   ([`super::next_poll_token_poll_rate`]), so the polls below are made at the cadence the
//!   session asked for;
//! * WHICH modelled problem a refused token is given is a property of the TOKEN, not of
//!   what the session store still happens to hold: a token this service minted whose
//!   lifetime has run out is `Expired` whether or not the entry it resolved to has since
//!   been reclaimed, and `Corrupted` stays reserved for a value the service cannot
//!   recognise at all. So no amount of unrelated traffic — another client minting a
//!   session, another session polling — changes the answer a given token earns, and that
//!   holds for every lookup one call makes: a poll reads other services' stores and takes
//!   them one at a time, so it resolves the token it was given again under each guard of
//!   its own store that it takes, asking the clock as it stands under THAT guard, and an
//!   entry swept while it was reading another store — the identity gate's, or the control
//!   plane it serves from — must not move the verdict.
//!
//! The one input no operation takes is the passage of time, so a token's expiry instant
//! is moved in the session store rather than waited out: the answer the handler computes
//! from it is the same either way.
//!
//! What a token's lifetime does NOT turn on is how often it has been presented
//! ([`a_token_presented_again_earns_the_same_answer_however_far_the_chain_has_moved_on`]):
//! the successor each answer hands back is the token the next poll SHOULD present, while the
//! token that asked keeps describing the state it described, so presenting it again inside
//! its lifetime earns that same answer. Which state that is belongs to the token too
//! ([`a_replayed_token_is_served_the_configuration_of_the_session_it_names`]): a token names
//! the session it was minted for, so a replay is answered from that session's own resolution
//! however many other sessions are alive and whatever order the replays come in.
//!
//! Where a token's lifetime STARTS belongs to the same rule
//! ([`a_mint_parked_between_its_stores_records_the_instant_it_writes_at`]): the mint reads
//! other services' stores and takes them one at a time too, so the instant it records the
//! session with — the instant the lifetime the model documents is measured from, and the
//! instant its own housekeeping sweep is decided at — is the clock as it stands under the
//! guard the mint is WRITTEN under, never one read before a guard it has since released.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use service_com_amazonaws_appconfigdata_appconfigdata::state::{
    ComAmazonawsAppconfigdataAppconfigdataState, TokenLookup, DEFAULT_POLL_INTERVAL_IN_SECONDS,
    MAX_RECLAIMED_TOKENS, MAX_SESSIONS, TOKEN_LIFETIME,
};

use super::configuration_session_poll::{
    is_modelled_token, resolved_triple, Emulator, Hierarchy, Reply,
};

/// The sentence AppConfigData answers a request that supplied no token with. It names
/// the input member and the operation that mints a token, and interpolates nothing from
/// the request.
const TOKEN_REQUIRED_MESSAGE: &str = "ConfigurationToken must be provided. \
     Use the StartConfigurationSession API to obtain an InitialConfigurationToken";

/// How the refusal is expected to read for one request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// No usable value was supplied for the member: the missing-parameter refusal, with
    /// no verdict attached.
    MissingParameter,
    /// A value was supplied and resolves to no session: the modelled `Corrupted` verdict
    /// on the token that was presented.
    CorruptedVerdict,
}

/// One `configuration_token` query parameter, as it travels on the wire.
struct TokenParameterCase {
    name: &'static str,
    /// The whole query string, or `None` for a request that carries no
    /// `configuration_token` parameter at all.
    query: Option<&'static str>,
    expected: Expected,
}

/// The rows differ along what the rule generalises over: whether the parameter is there
/// at all, and — when it is — whether its value supplies any character a token could be
/// made of. Each whitespace form is a distinct way of spelling "blank" on the wire
/// (`%20` a space, `%09` a tab, `%0A` a newline, `+` a space per
/// application/x-www-form-urlencoded), and none of them can satisfy the modelled `Token`
/// pattern `^\S{1,8192}$` (smithy_query query="shape" shape="Token"). The last rows are
/// the other side of the rule: a well-formed value that really was supplied earns a verdict.
///
/// A value that supplies characters a token could be made of AND breaks that pattern — one
/// with whitespace INSIDE it, one past the repetition's maximum — is neither of those: it is
/// a constraint violation, refused with the clause naming the member and the expression
/// ([`a_token_outside_the_modelled_pattern_is_refused_as_a_constraint_violation`], whose own
/// table carries those values).
const TOKEN_PARAMETER_CASES: &[TokenParameterCase] = &[
    TokenParameterCase {
        name: "no configuration_token parameter at all",
        query: None,
        expected: Expected::MissingParameter,
    },
    TokenParameterCase {
        name: "the parameter present with an empty value",
        query: Some("configuration_token="),
        expected: Expected::MissingParameter,
    },
    TokenParameterCase {
        name: "a single space",
        query: Some("configuration_token=%20"),
        expected: Expected::MissingParameter,
    },
    TokenParameterCase {
        name: "a tab",
        query: Some("configuration_token=%09"),
        expected: Expected::MissingParameter,
    },
    TokenParameterCase {
        name: "spaces and tabs together",
        query: Some("configuration_token=%20%09%20"),
        expected: Expected::MissingParameter,
    },
    TokenParameterCase {
        name: "a newline",
        query: Some("configuration_token=%0A"),
        expected: Expected::MissingParameter,
    },
    TokenParameterCase {
        name: "a form-encoded space",
        query: Some("configuration_token=+"),
        expected: Expected::MissingParameter,
    },
    TokenParameterCase {
        name: "a value this emulator never minted",
        query: Some("configuration_token=not-a-real-token"),
        expected: Expected::CorruptedVerdict,
    },
    TokenParameterCase {
        name: "a hex-shaped value this emulator never minted",
        query: Some(
            "configuration_token=\
             0000000000000000000000000000000000000000000000000000000000000000",
        ),
        expected: Expected::CorruptedVerdict,
    },
];

/// A request that supplies no usable `ConfigurationToken` is refused as a missing
/// parameter — the modelled `BadRequestException` (400) whose `Message` names the member
/// and the operation that mints a token, carrying NO `Reason` and no `Details` union,
/// because there is no presented token for a verdict to be about. A request that does
/// supply a value gets the verdict instead.
#[tokio::test]
async fn a_request_that_supplies_no_usable_token_is_refused_as_a_missing_parameter() {
    let emulator = Emulator::new();
    // A hierarchy with a deployed configuration exists throughout, so no row is refused
    // merely because there is nothing to serve.
    let hierarchy = emulator
        .create_hierarchy("MyApp", "Prod", "MyProfile")
        .await;
    emulator
        .deploy(
            &hierarchy,
            &hierarchy.profile_id,
            br#"{"feature":"on"}"#,
            "application/json",
            Some("v-one"),
        )
        .await;

    for case in TOKEN_PARAMETER_CASES {
        let name = case.name;
        let reply = emulator.get_configuration(case.query).await;
        assert_eq!(
            reply.status,
            400,
            "case {name}: expected 400, got {} body {}",
            reply.status,
            reply.text()
        );
        assert_eq!(
            reply.error_code(),
            "BadRequestException",
            "case {name}: expected BadRequestException, got {}",
            reply.text()
        );
        assert_eq!(
            reply.header("x-amzn-errortype"),
            Some("BadRequestException"),
            "case {name}: expected the error type header, got {:?}",
            reply.header("x-amzn-errortype")
        );
        assert_eq!(
            reply.header("next-poll-configuration-token"),
            None,
            "case {name}: a refusal rotates no token, got {:?}",
            reply.header("next-poll-configuration-token")
        );
        let body = reply.json();
        match case.expected {
            Expected::MissingParameter => {
                assert_eq!(
                    body["Message"].as_str(),
                    Some(TOKEN_REQUIRED_MESSAGE),
                    "case {name}: expected the missing-parameter sentence, got {}",
                    reply.text()
                );
                assert!(
                    body["Details"].is_null(),
                    "case {name}: a request that presented no token must carry no verdict \
                     about one, got {}",
                    reply.text()
                );
                assert!(
                    body["Reason"].is_null(),
                    "case {name}: a missing parameter is not a parameter the service could \
                     not use, so no Reason is reported, got {}",
                    reply.text()
                );
            }
            Expected::CorruptedVerdict => {
                assert_eq!(
                    body["Reason"].as_str(),
                    Some("InvalidParameters"),
                    "case {name}: expected the modelled Reason, got {}",
                    reply.text()
                );
                assert_eq!(
                    body["Details"]["InvalidParameters"]["ConfigurationToken"]["Problem"].as_str(),
                    Some("Corrupted"),
                    "case {name}: expected the verdict on the presented token, got {}",
                    reply.text()
                );
                assert_ne!(
                    body["Message"].as_str(),
                    Some(TOKEN_REQUIRED_MESSAGE),
                    "case {name}: a presented token must not be answered as an absent one, \
                     got {}",
                    reply.text()
                );
            }
        }
    }
}

/// One `configuration_token` value the modelled `@pattern` does not admit: how it travels in
/// the query string, and the value that spelling carries.
struct PatternViolationCase {
    name: &'static str,
    /// The `configuration_token` query value exactly as a client sends it, percent-encoded.
    sent: String,
    /// The value that encoding carries — the value the clause quotes back, since a constraint
    /// clause states the value the request SUPPLIED rather than the bytes it was spelled with.
    received: String,
}

/// The clause AWS refuses a value outside a member's modelled `@pattern` with: the standard
/// validation envelope naming the member as the wire spells it, quoting the value the request
/// carried and the expression that value has to satisfy.
///
/// The expression is the member's own (`smithy_query(query="shape", shape="Token")`:
/// `^\S{1,8192}$`), quoted as the service publishes it — without the `^`/`$` pair the model
/// writes around it to make the match a whole-value one.
fn constraint_clause(received: &str) -> String {
    format!(
        "1 validation error detected: Value '{received}' at 'configurationToken' failed to \
         satisfy constraint: Member must satisfy regular expression pattern: \\S{{1,8192}}"
    )
}

/// A value the `ConfigurationToken` member's modelled `@pattern` does not admit is refused as
/// the CONSTRAINT VIOLATION it is — HTTP 400, `BadRequestException`, the standard validation
/// clause naming the member, the value and the expression — before the value is resolved
/// against session state at all, so the refusal carries no verdict about a token (no `Reason`,
/// no `Details`) and rotates nothing.
///
/// The rows differ along what the expression bounds: which character the class excludes, where
/// in the value it sits, and how long the value is — one row being a token this very emulator
/// minted with a word appended after a space, which is the shape a client reaches by logging,
/// shell quoting or re-encoding the token it was handed. The last rows are the other side of
/// the rule: a value the expression ADMITS is not a constraint violation, so a well-formed
/// value this emulator never minted still earns the token verdict, and the session's own token
/// is still served.
#[tokio::test]
async fn a_token_outside_the_modelled_pattern_is_refused_as_a_constraint_violation() {
    let emulator = Emulator::new();
    let hierarchy = emulator
        .create_hierarchy("MyApp", "Prod", "MyProfile")
        .await;
    emulator
        .deploy(
            &hierarchy,
            &hierarchy.profile_id,
            br#"{"feature":"on"}"#,
            "application/json",
            Some("v-one"),
        )
        .await;
    // A live session, so no row is refused merely because there is nothing to serve, and the
    // token the first row breaks is one this emulator really minted.
    let minted = emulator
        .session_token(&hierarchy.application_id, &hierarchy.environment_id, &hierarchy.profile_id)
        .await;
    assert!(
        is_modelled_token(&minted),
        "the minted token {minted:?} must itself satisfy the modelled pattern"
    );

    // One character past the repetition's maximum of 8192, the only other way a value leaves
    // the expression.
    let past_the_maximum = "a".repeat(8193);
    let cases = [
        PatternViolationCase {
            name: "a minted token with a word appended after a space",
            sent: format!("{minted}%20probe"),
            received: format!("{minted} probe"),
        },
        PatternViolationCase {
            name: "a space inside the value",
            sent: "not%20a%20token".to_string(),
            received: "not a token".to_string(),
        },
        PatternViolationCase {
            name: "a tab inside the value",
            sent: "not%09a%20token".to_string(),
            received: "not\ta token".to_string(),
        },
        PatternViolationCase {
            name: "a newline inside the value",
            sent: "not%0Aa%20token".to_string(),
            received: "not\na token".to_string(),
        },
        PatternViolationCase {
            name: "a minted token with a trailing space",
            sent: format!("{minted}%20"),
            received: format!("{minted} "),
        },
        PatternViolationCase {
            name: "a form-encoded space inside the value",
            sent: "not+a+token".to_string(),
            received: "not a token".to_string(),
        },
        PatternViolationCase {
            name: "one character past the repetition's maximum",
            sent: past_the_maximum.clone(),
            received: past_the_maximum.clone(),
        },
    ];

    for case in &cases {
        let name = case.name;
        let reply = emulator
            .get_configuration(Some(&format!("configuration_token={}", case.sent)))
            .await;
        assert_eq!(
            reply.status,
            400,
            "case {name}: expected 400, got {} body {}",
            reply.status,
            reply.text()
        );
        assert_eq!(
            reply.error_code(),
            "BadRequestException",
            "case {name}: expected BadRequestException, got {}",
            reply.text()
        );
        let body = reply.json();
        assert_eq!(
            body["Message"].as_str(),
            Some(constraint_clause(&case.received).as_str()),
            "case {name}: expected the constraint clause, got {}",
            reply.text()
        );
        assert!(
            body["Reason"].is_null(),
            "case {name}: a value outside a modelled constraint is not a parameter the service \
             could not use, so no Reason is reported, got {}",
            reply.text()
        );
        assert!(
            body["Details"].is_null(),
            "case {name}: a constraint violation carries no verdict about a token, got {}",
            reply.text()
        );
        assert_eq!(
            reply.header("next-poll-configuration-token"),
            None,
            "case {name}: a refusal rotates no token, got {:?}",
            reply.header("next-poll-configuration-token")
        );
    }

    // A value the expression admits is judged as a token: unknown here, so the modelled
    // verdict on the token that WAS presented.
    let unknown = emulator.get_latest_configuration("not-a-real-token").await;
    assert_eq!(
        unknown.json()["Details"]["InvalidParameters"]["ConfigurationToken"]["Problem"].as_str(),
        Some("Corrupted"),
        "a well-formed value this emulator never minted must earn the token verdict, got {}",
        unknown.text()
    );

    // ... and the session's own token is still served: the check refuses a value the
    // expression excludes and nothing else.
    let served = emulator.get_latest_configuration(&minted).await;
    assert_eq!(
        served.status,
        200,
        "the minted token must still be served, got {} body {}",
        served.status,
        served.text()
    );
}

/// One session, polled by following the rotation. The rows differ along the
/// poll floor the session negotiated (none, and each end of the modelled
/// `range 15..86400`) and along the form, size and content type of the configuration,
/// because none of that changes how long a token lasts or how many calls it answers.
struct LifetimeCase {
    name: &'static str,
    /// `RequiredMinimumPollIntervalInSeconds` the session asks for; `None` for a session
    /// that asks for no floor.
    requested: Option<i32>,
    /// The interval every served poll must report, which is also the one it enforces.
    reported: i32,
    content: &'static [u8],
    content_type: &'static str,
    version_label: Option<&'static str>,
}

const LIFETIME_CASES: &[LifetimeCase] = &[
    LifetimeCase {
        name: "no floor negotiated, json document",
        requested: None,
        reported: DEFAULT_POLL_INTERVAL_IN_SECONDS,
        content: br#"{"feature":"on"}"#,
        content_type: "application/json",
        version_label: Some("v-one"),
    },
    LifetimeCase {
        name: "the modelled minimum floor, plain text",
        requested: Some(15),
        reported: 15,
        content: b"on",
        content_type: "text/plain",
        version_label: None,
    },
    LifetimeCase {
        name: "a one-minute floor, yaml document",
        requested: Some(60),
        reported: 60,
        content: b"feature: on\nextra: 2\n",
        content_type: "application/x-yaml",
        version_label: Some("release-1"),
    },
    LifetimeCase {
        name: "the modelled maximum floor, non-utf8 blob",
        requested: Some(86_400),
        reported: 86_400,
        content: &[0x00, 0x9f, 0x92, 0x96, 0xff],
        content_type: "application/octet-stream",
        version_label: Some("binary-1"),
    },
];

/// A configuration token answers a poll for as long as its own lifetime runs. Following the
/// rotation, each poll of a session is served — the first with the deployed configuration,
/// the ones after it with the modelled no-change answer, each rotating a fresh successor —
/// and each token of the chain, presented again, is served the very same answer it earned
/// the first time. What ends a token is that lifetime alone: one margin short of its expiry
/// the poll is served, and at it refused `Expired`.
#[tokio::test]
async fn a_token_answers_a_poll_for_as_long_as_its_lifetime_runs() {
    for case in LIFETIME_CASES {
        let name = case.name;
        let emulator = Emulator::new();
        let hierarchy = emulator
            .create_hierarchy("MyApp", "Prod", "MyProfile")
            .await;
        emulator
            .deploy(
                &hierarchy,
                &hierarchy.profile_id,
                case.content,
                case.content_type,
                case.version_label,
            )
            .await;
        let initial = start_session(&emulator, &hierarchy, case.requested).await;

        // Three polls of the session, each presenting the token the one before it handed
        // back — the successor a client is told to poll with next — and each made at
        // the cadence the session negotiated, because the floor a session asks for bounds
        // the rate it may poll at (`super::next_poll_token_poll_rate`). A session that asked
        // for no floor has nothing to honour and polls at once.
        let mut holding = initial.clone();
        let mut rotated: Vec<String> = Vec::new();
        for (index, poll) in ["the first poll", "the second poll", "the third poll"]
            .into_iter()
            .enumerate()
        {
            if index > 0 {
                honour_the_negotiated_cadence(&emulator, &holding, case);
            }
            let reply = emulator.get_latest_configuration(&holding).await;
            assert_eq!(
                reply.status,
                200,
                "case {name}: {poll} expected 200, got {} body {}",
                reply.status,
                reply.text()
            );
            // The first poll of a session has served it nothing yet, so it carries the
            // configuration and its label; the polls after it already hold that version and
            // are answered the modelled no-change form, whose content type is reported
            // either way because the format is known either way.
            let expected_body: &[u8] = if index == 0 { case.content } else { &[] };
            let expected_label = if index == 0 { case.version_label } else { None };
            assert_eq!(
                reply.body.as_ref(),
                expected_body,
                "case {name}: {poll} expected the payload {expected_body:?}, got {:?}",
                reply.body.as_ref()
            );
            assert_eq!(
                reply.header("content-type"),
                Some(case.content_type),
                "case {name}: {poll} must report the deployed content type, got {:?}",
                reply.header("content-type")
            );
            assert_eq!(
                reply.header("version-label"),
                expected_label,
                "case {name}: {poll} expected the version label {expected_label:?}, got {:?}",
                reply.header("version-label")
            );
            let reported = case.reported.to_string();
            assert_eq!(
                reply.header("next-poll-interval-in-seconds"),
                Some(reported.as_str()),
                "case {name}: {poll} must report the negotiated interval, got {:?}",
                reply.header("next-poll-interval-in-seconds")
            );
            let next = reply.next_token();
            assert!(
                is_modelled_token(&next) && next != initial && !rotated.contains(&next),
                "case {name}: {poll} must rotate a fresh, well-formed token, got {next:?}"
            );
            rotated.push(next.clone());

            // The token that poll presented keeps answering: it is served the same payload,
            // label and interval however often it is presented, because the answer is the
            // state of the entry that token names and the poll it answered did not change
            // that entry.
            for presentation in ["once", "twice"] {
                let replayed = emulator.get_latest_configuration(&holding).await;
                assert_eq!(
                    replayed.status,
                    200,
                    "case {name}: the token {poll} presented, {presentation} after it had \
                     answered, expected 200, got {} body {}",
                    replayed.status,
                    replayed.text()
                );
                assert_eq!(
                    replayed.body.as_ref(),
                    expected_body,
                    "case {name}: the token {poll} presented, {presentation} after it had \
                     answered, expected the payload {expected_body:?}, got {:?}",
                    replayed.body.as_ref()
                );
                assert_eq!(
                    replayed.header("version-label"),
                    expected_label,
                    "case {name}: the token {poll} presented, {presentation} after it had \
                     answered, expected the version label {expected_label:?}, got {:?}",
                    replayed.header("version-label")
                );
                assert_eq!(
                    replayed.header("next-poll-interval-in-seconds"),
                    Some(reported.as_str()),
                    "case {name}: the token {poll} presented, {presentation} after it had \
                     answered, must report the negotiated interval, got {:?}",
                    replayed.header("next-poll-interval-in-seconds")
                );
                assert!(
                    is_modelled_token(&replayed.next_token()),
                    "case {name}: the token {poll} presented, {presentation} after it had \
                     answered, must rotate a well-formed successor of its own"
                );
            }
            holding = next;
        }

        // What ends the token the client is HOLDING is its lifetime: one margin short
        // of its expiry it is still inside it, so the poll is served.
        set_expiry(&emulator, &holding, SystemTime::now() + MARGIN);
        honour_the_negotiated_cadence(&emulator, &holding, case);
        let inside = emulator.get_latest_configuration(&holding).await;
        assert_eq!(
            inside.status,
            200,
            "case {name}: a token one margin short of its expiry is still served, got {} \
             body {}",
            inside.status,
            inside.text()
        );

        // And the successor that poll minted, at its expiry, is refused with the modelled
        // verdict for a token past its lifetime — nothing is served.
        let holding = inside.next_token();
        set_expiry(&emulator, &holding, SystemTime::now());
        let expired = emulator.get_latest_configuration(&holding).await;
        assert_expired(&expired, name);
    }
}

/// Put the instant the poll that minted `token` was served one whole negotiated interval
/// into the past, so the poll that follows is the poll of a client honouring the cadence it
/// was told to poll at — which is what a test about the token's LIFETIME has to be, since a
/// session's floor refuses a poll made before that interval has elapsed since its last one.
/// A session that negotiated no floor has nothing to honour, so nothing is moved.
///
/// The interval is up to a day long and the passage of time is the one input no operation
/// takes, so the stored instant is moved instead of waited for.
fn honour_the_negotiated_cadence(emulator: &Emulator, token: &str, case: &LifetimeCase) {
    if let Some(requested) = case.requested {
        let interval = Duration::from_secs(u64::from(requested.unsigned_abs()));
        emulator.backdate_token_mint(token, interval);
    }
}

/// The whole refusal owed to a token past its lifetime: HTTP 400, the modelled code and
/// reason, the `Expired` discriminator under the input member, and no rotated token.
fn assert_expired(reply: &Reply, name: &str) {
    assert_eq!(
        reply.status,
        400,
        "case {name}: a token past its lifetime expected 400, got {} body {}",
        reply.status,
        reply.text()
    );
    assert_eq!(
        reply.error_code(),
        "BadRequestException",
        "case {name}: expected BadRequestException, got {}",
        reply.text()
    );
    let body = reply.json();
    assert_eq!(
        body["Reason"].as_str(),
        Some("InvalidParameters"),
        "case {name}: expected the modelled Reason, got {}",
        reply.text()
    );
    assert_eq!(
        body["Details"]["InvalidParameters"]["ConfigurationToken"]["Problem"].as_str(),
        Some("Expired"),
        "case {name}: expected the Expired verdict, got {}",
        reply.text()
    );
    assert_eq!(
        reply.header("next-poll-configuration-token"),
        None,
        "case {name}: a refusal rotates no token, got {:?}",
        reply.header("next-poll-configuration-token")
    );
}

/// How much of a token's lifetime is left when it is presented "just before" its expiry.
///
/// A request through the harness takes a noticeable fraction of a second and the clock
/// keeps running while it does, so the slice left has to be wider than one dispatch for
/// the poll to still be inside the lifetime when the handler reads the clock. It is a
/// property of the harness, not of the rule: the rule is about the boundary, which the
/// refused poll above sits exactly on.
const MARGIN: Duration = Duration::from_secs(3);

/// Set the instant `token` stops being usable, as if its lifetime were running out now.
///
/// The lifetime is a day long and the passage of time is the one input no operation
/// takes, so the stored instant is moved instead of waited for.
fn set_expiry(emulator: &Emulator, token: &str, expires_at: SystemTime) {
    let state = emulator.state();
    let mut store = state.lock();
    let session = store
        .sessions
        .get_mut(token)
        .expect("the session is still stored under the token the client holds");
    session.expires_at = expires_at;
}

/// Start a session over `hierarchy`, asking for `requested` as the minimum poll
/// interval, and answer its initial token.
async fn start_session(
    emulator: &Emulator,
    hierarchy: &Hierarchy,
    requested: Option<i32>,
) -> String {
    let minimum = requested
        .map(|seconds| format!(r#","RequiredMinimumPollIntervalInSeconds":{seconds}"#))
        .unwrap_or_default();
    let started = emulator
        .post_json(
            "/configurationsessions",
            &format!(
                r#"{{"ApplicationIdentifier":"{application}",
                      "EnvironmentIdentifier":"{environment}",
                      "ConfigurationProfileIdentifier":"{profile}"{minimum}}}"#,
                application = hierarchy.application_name,
                environment = hierarchy.environment_name,
                profile = hierarchy.profile_name,
            ),
        )
        .await;
    assert_eq!(
        started.status,
        201,
        "StartConfigurationSession({requested:?}): expected 201, got {} body {}",
        started.status,
        started.text()
    );
    started.string("InitialConfigurationToken")
}

/// The service's own fixed sentence for a token past its lifetime.
const EXPIRED_MESSAGE: &str = "Token expired";

/// The service's own fixed sentence for a token it cannot make sense of.
const CORRUPTED_MESSAGE: &str = "Token not valid";

/// A value this emulator never minted, shaped like a token it does mint (64 hex
/// characters), so what earns it the `Corrupted` verdict is only that the service does
/// not recognise it.
const NEVER_MINTED: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// What runs between the instant a token's lifetime ends and the poll that presents it.
///
/// Every row but the quiet one is a call that STORES a session — which is what makes the
/// store reclaim the entries that can no longer serve a poll — so the rows differ along
/// the kind, origin and number of those calls: a mint over the very same triple, a mint
/// over an unrelated hierarchy, a successful poll of another live session (which rotates
/// a successor and so stores one too), and a burst of mints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Interleaved {
    /// Nothing at all runs between the expiry and the poll.
    Nothing,
    /// Another session is started over the same triple.
    MintOverTheSameTriple,
    /// Another session is started over a hierarchy this token knows nothing about.
    MintOverAnotherTriple,
    /// Another live session polls successfully, rotating its own successor.
    PollAnotherLiveSession,
    /// Several sessions are started in a row.
    MintBurst(usize),
}

const INTERLEAVED_CASES: &[(&str, Interleaved)] = &[
    ("nothing in between", Interleaved::Nothing),
    (
        "another session minted over the same triple",
        Interleaved::MintOverTheSameTriple,
    ),
    (
        "another session minted over an unrelated triple",
        Interleaved::MintOverAnotherTriple,
    ),
    (
        "another live session polling successfully",
        Interleaved::PollAnotherLiveSession,
    ),
    ("a burst of session mints", Interleaved::MintBurst(5)),
];

/// A token past its lifetime is answered `Expired` whatever the store has done in
/// between: the verdict belongs to the token, so unrelated traffic — which is what
/// makes the store give up the entries that can no longer serve a poll — cannot turn it
/// into the `Corrupted` verdict reserved for a value the service never minted.
#[tokio::test]
async fn an_expired_token_keeps_its_verdict_whatever_else_the_store_has_seen() {
    let emulator = Emulator::new();
    let here = emulator
        .create_hierarchy("MyApp", "Prod", "MyProfile")
        .await;
    emulator
        .deploy(
            &here,
            &here.profile_id,
            br#"{"feature":"on"}"#,
            "application/json",
            Some("v-one"),
        )
        .await;
    // A second hierarchy, so a row's traffic can come from a client that shares nothing
    // with the session under test.
    let elsewhere = emulator
        .create_hierarchy("OtherApp", "Staging", "OtherProfile")
        .await;
    emulator
        .deploy(
            &elsewhere,
            &elsewhere.profile_id,
            b"other",
            "text/plain",
            None,
        )
        .await;

    for (name, interleaved) in INTERLEAVED_CASES {
        // The token under test, and a second session minted BEFORE its lifetime is cut
        // short — so the only thing that happens after the expiry is the row's own
        // traffic.
        let token = start_session(&emulator, &here, None).await;
        let companion = start_session(&emulator, &here, None).await;
        set_expiry(&emulator, &token, SystemTime::now());

        match interleaved {
            Interleaved::Nothing => {}
            Interleaved::MintOverTheSameTriple => {
                start_session(&emulator, &here, None).await;
            }
            Interleaved::MintOverAnotherTriple => {
                start_session(&emulator, &elsewhere, None).await;
            }
            Interleaved::PollAnotherLiveSession => {
                let served = emulator.get_latest_configuration(&companion).await;
                assert_eq!(
                    served.status,
                    200,
                    "case {name}: the unrelated session's own poll must be served, got {} \
                     body {}",
                    served.status,
                    served.text()
                );
            }
            Interleaved::MintBurst(count) => {
                for _ in 0..*count {
                    start_session(&emulator, &here, None).await;
                }
            }
        }

        // What the rows differ in is exactly this: traffic that stores a session reclaims
        // the expired entry, and the quiet row leaves it in place. The verdict below is
        // the same either way, which is the rule.
        let state = emulator.state();
        let still_held = state.lock().sessions.contains_key(&token);
        drop(state);
        assert_eq!(
            still_held,
            *interleaved == Interleaved::Nothing,
            "case {name}: expected the expired entry to be held = {}, got {still_held}",
            *interleaved == Interleaved::Nothing
        );

        let refused = emulator.get_latest_configuration(&token).await;
        assert_expired(&refused, name);
        assert_eq!(
            refused.json()["Message"].as_str(),
            Some(EXPIRED_MESSAGE),
            "case {name}: expected the service's sentence for an expired token, got {}",
            refused.text()
        );
    }
}

/// Two presentations of the same unusable token are answered identically, however much
/// traffic ran in between: an expired token keeps its `Expired` refusal verbatim, and a
/// value the service never minted keeps its `Corrupted` one — so a client branching on
/// the problem never sees the branch move under it.
#[tokio::test]
async fn an_unusable_tokens_refusal_reads_the_same_on_every_presentation() {
    let emulator = Emulator::new();
    let hierarchy = emulator
        .create_hierarchy("MyApp", "Prod", "MyProfile")
        .await;
    emulator
        .deploy(
            &hierarchy,
            &hierarchy.profile_id,
            br#"{"feature":"on"}"#,
            "application/json",
            Some("v-one"),
        )
        .await;
    let expired_token = start_session(&emulator, &hierarchy, None).await;
    set_expiry(&emulator, &expired_token, SystemTime::now());

    let mut expired_bodies: Vec<String> = Vec::new();
    let mut corrupted_bodies: Vec<String> = Vec::new();
    for presentation in [
        "the first presentation",
        "after one more session was minted",
        "after another two sessions were minted",
    ] {
        let expired = emulator.get_latest_configuration(&expired_token).await;
        assert_expired(&expired, presentation);
        assert_eq!(
            expired.json()["Message"].as_str(),
            Some(EXPIRED_MESSAGE),
            "case {presentation}: expected the sentence for an expired token, got {}",
            expired.text()
        );
        expired_bodies.push(expired.text());

        let corrupted = emulator.get_latest_configuration(NEVER_MINTED).await;
        assert_eq!(
            corrupted.status,
            400,
            "case {presentation}: a value never minted expected 400, got {} body {}",
            corrupted.status,
            corrupted.text()
        );
        assert_eq!(
            corrupted.json()["Details"]["InvalidParameters"]["ConfigurationToken"]["Problem"]
                .as_str(),
            Some("Corrupted"),
            "case {presentation}: expected the Corrupted verdict, got {}",
            corrupted.text()
        );
        assert_eq!(
            corrupted.json()["Message"].as_str(),
            Some(CORRUPTED_MESSAGE),
            "case {presentation}: expected the sentence for a token not understood, got {}",
            corrupted.text()
        );
        corrupted_bodies.push(corrupted.text());

        // More traffic before the next presentation, each round storing one more session
        // than the last.
        for _ in 0..=expired_bodies.len() {
            start_session(&emulator, &hierarchy, None).await;
        }
    }

    for (index, body) in expired_bodies.iter().enumerate() {
        assert_eq!(
            body, &expired_bodies[0],
            "case presentation {index}: the expired token's refusal must read exactly as the \
             first one, got {body}"
        );
    }
    for (index, body) in corrupted_bodies.iter().enumerate() {
        assert_eq!(
            body, &corrupted_bodies[0],
            "case presentation {index}: the unrecognised token's refusal must read exactly as \
             the first one, got {body}"
        );
    }
}

/// The store's side of the rule, driven against the state API because reaching its caps
/// takes more sessions than an HTTP test should mint: what a reclaimed token's own
/// expiry says about it outlives the entry, is never granted to a token the store never
/// minted, and is itself bounded.
#[test]
fn a_reclaimed_tokens_expiry_outlives_its_entry() {
    let now = SystemTime::now();
    let past_every_lifetime = now + TOKEN_LIFETIME + Duration::from_secs(1);

    // An entry swept because its own lifetime ran out: the entry goes, what its token
    // says about itself stays.
    let mut store = ComAmazonawsAppconfigdataAppconfigdataState::default();
    let bucket = store.mint_rollout_bucket(now);
    let stale = store.start_session(
        "MyApp",
        "Prod",
        "MyProfile",
        resolved_triple(),
        None,
        None,
        bucket,
        now,
    );
    store
        .sessions
        .get_mut(&stale)
        .expect("the session was persisted under its token")
        .expires_at = now - Duration::from_secs(1);
    let bucket = store.mint_rollout_bucket(now);
    let fresh = store.start_session(
        "MyApp",
        "Prod",
        "MyProfile",
        resolved_triple(),
        None,
        None,
        bucket,
        now,
    );
    assert!(
        store.session(&stale).is_none(),
        "case expired entry: an entry past its expiry must be reclaimed, it is still held"
    );
    assert!(
        store.reclaimed_token_has_expired(&stale, now),
        "case expired entry: the reclaimed token's lifetime has run out, so the store must \
         still say so"
    );
    assert!(
        !store.reclaimed_token_has_expired(&fresh, now),
        "case live entry: a token whose entry is held is answered from the entry, not from \
         the reclaimed record"
    );
    assert!(
        !store.reclaimed_token_has_expired(NEVER_MINTED, past_every_lifetime),
        "case never minted: a value the store never minted must stay unrecognised, however \
         late it is presented"
    );

    // An entry given up at the session cap while its own lifetime was still running: it
    // is not expired yet, and it is once its lifetime has run out.
    let mut store = ComAmazonawsAppconfigdataAppconfigdataState::default();
    let earlier = now - Duration::from_secs(60);
    let bucket = store.mint_rollout_bucket(earlier);
    let oldest = store.start_session(
        "MyApp",
        "Prod",
        "MyProfile",
        resolved_triple(),
        None,
        None,
        bucket,
        earlier,
    );
    for _ in 1..=MAX_SESSIONS {
        let bucket = store.mint_rollout_bucket(now);
        store.start_session(
            "MyApp",
            "Prod",
            "MyProfile",
            resolved_triple(),
            None,
            None,
            bucket,
            now,
        );
    }
    assert!(
        store.session(&oldest).is_none(),
        "case cap reached: the entry touched longest ago must be the one given up"
    );
    assert!(
        !store.reclaimed_token_has_expired(&oldest, now),
        "case cap reached: the token's own lifetime is still running, so it is not expired"
    );
    assert!(
        store.reclaimed_token_has_expired(&oldest, past_every_lifetime),
        "case cap reached: past its lifetime the token is expired, entry or no entry"
    );

    // And the record of reclaimed tokens is bounded, forgetting the tokens whose
    // lifetime ran out longest ago and keeping the most recent.
    let mut store = ComAmazonawsAppconfigdataAppconfigdataState::default();
    let rounds = MAX_RECLAIMED_TOKENS + 32;
    let mut first = String::new();
    let mut last = String::new();
    for round in 0..rounds {
        let bucket = store.mint_rollout_bucket(now);
        let token = store.start_session(
            "MyApp",
            "Prod",
            "MyProfile",
            resolved_triple(),
            None,
            None,
            bucket,
            now,
        );
        // Each round's token ran out of lifetime later than the one before it, so what
        // the record gives up under its cap is decided by the expiry rather than by the
        // token's spelling.
        let ran_out = u64::try_from(rounds - round).expect("the round count fits a u64");
        store
            .sessions
            .get_mut(&token)
            .expect("the session was persisted under its token")
            .expires_at = now - Duration::from_secs(ran_out);
        assert!(
            store.reclaimed_token_count() <= MAX_RECLAIMED_TOKENS,
            "case round {round}: the reclaimed record must stay within \
             {MAX_RECLAIMED_TOKENS} entries, holds {}",
            store.reclaimed_token_count()
        );
        if round == 0 {
            first = token.clone();
        }
        last = token;
    }
    // The last token minted was expired but not swept yet (nothing has stored a session
    // since), so one more mint reclaims it — and the record remembers it.
    let bucket = store.mint_rollout_bucket(now);
    store.start_session(
        "MyApp",
        "Prod",
        "MyProfile",
        resolved_triple(),
        None,
        None,
        bucket,
        now,
    );
    assert!(
        store.reclaimed_token_has_expired(&last, now),
        "case bounded record: the most recently reclaimed token must be the one kept"
    );
    assert!(
        !store.reclaimed_token_has_expired(&first, now),
        "case bounded record: past the cap the token that ran out of lifetime first is the \
         one forgotten"
    );
}

/// What the session store holds for a presented token: every standing its own
/// housekeeping can leave one in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Standing {
    /// The entry is held and its token's own lifetime is still running.
    Held,
    /// The entry is held and the token's lifetime has run out.
    HeldPastItsLifetime,
    /// The entry is held and its token has already answered a poll, while that
    /// token's own lifetime is still running.
    HeldAndHasAnswered,
    /// The entry was swept because the token's lifetime had run out, so all the store
    /// keeps of it is the expiry that entry carried.
    ReclaimedPastItsLifetime,
    /// The entry was given up at the store's cap while the token's own lifetime was still
    /// running.
    GivenUpAtTheCap,
    /// Its token had answered a poll and the entry was then given up at
    /// the store's cap — the entries touched longest ago — while that token's own
    /// lifetime was still running.
    AnsweredAndGivenUpAtTheCap,
    /// A value the store never minted at all.
    NeverMinted,
}

/// Which verdict a presented token earns, as the store's own classification names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verdict {
    /// The token resolves to a session and may be used.
    Usable,
    /// A token this store minted that can no longer be used, because its lifetime has run
    /// out: the modelled `Expired`.
    Expired,
    /// A value this store cannot recognise: the modelled `Corrupted`.
    Unrecognised,
}

/// The rows differ along what the rule generalises over: what the store still holds for
/// the token (the entry, only the instant that entry stopped being usable, or nothing at
/// all), how it came to hold that, and whether the token can still be used — each asked
/// both while a lifetime may still be running and once every lifetime has run out.
const STANDINGS: &[(Standing, Verdict, Verdict)] = &[
    (Standing::Held, Verdict::Usable, Verdict::Expired),
    (
        Standing::HeldPastItsLifetime,
        Verdict::Expired,
        Verdict::Expired,
    ),
    (
        Standing::HeldAndHasAnswered,
        Verdict::Usable,
        Verdict::Expired,
    ),
    (
        Standing::ReclaimedPastItsLifetime,
        Verdict::Expired,
        Verdict::Expired,
    ),
    (
        Standing::GivenUpAtTheCap,
        Verdict::Unrecognised,
        Verdict::Expired,
    ),
    (
        Standing::AnsweredAndGivenUpAtTheCap,
        Verdict::Unrecognised,
        Verdict::Expired,
    ),
    (
        Standing::NeverMinted,
        Verdict::Unrecognised,
        Verdict::Unrecognised,
    ),
];

/// The verdict the store gives `token` at `now`.
fn verdict_of(
    store: &ComAmazonawsAppconfigdataAppconfigdataState,
    token: &str,
    now: SystemTime,
) -> Verdict {
    match store.lookup_token(token, now) {
        TokenLookup::Usable(_) => Verdict::Usable,
        TokenLookup::Expired => Verdict::Expired,
        TokenLookup::Unrecognised => Verdict::Unrecognised,
    }
}

/// Mint one session against the state API and answer the token it is stored under.
fn mint_session(store: &mut ComAmazonawsAppconfigdataAppconfigdataState, at: SystemTime) -> String {
    let bucket = store.mint_rollout_bucket(at);
    store.start_session(
        "MyApp",
        "Prod",
        "MyProfile",
        resolved_triple(),
        None,
        None,
        bucket,
        at,
    )
}

/// How far into the past a token's expiry is moved when a case needs its lifetime to have
/// run out.
///
/// Generously far, because one of the callers below moves it while a poll of that token is
/// already in flight: that poll read the clock before this call, and what the case is
/// about is a token whose lifetime had run out by the poll's OWN reading of it, so the
/// instant has to sit before any reading a dispatch in progress can have taken. It is a
/// margin, never a measurement — no verdict turns on its size.
const RAN_OUT_SINCE: Duration = Duration::from_secs(600);

/// Cut the lifetime of `token` short in `store`, as if it had run out [`RAN_OUT_SINCE`]
/// before `now`.
fn expire_in_store(
    store: &mut ComAmazonawsAppconfigdataAppconfigdataState,
    token: &str,
    now: SystemTime,
) {
    store
        .sessions
        .get_mut(token)
        .expect("the session is stored under the token it was minted for")
        .expires_at = now - RAN_OUT_SINCE;
}

/// A store holding `standing` for the token it answers.
fn store_in(
    standing: Standing,
    now: SystemTime,
) -> (ComAmazonawsAppconfigdataAppconfigdataState, String) {
    let mut store = ComAmazonawsAppconfigdataAppconfigdataState::default();
    // The token under test is minted before any other, so once the cap is reached it is
    // the entry touched longest ago — the one the store gives up first.
    let earlier = now - Duration::from_secs(60);
    let token = match standing {
        Standing::NeverMinted => NEVER_MINTED.to_string(),
        _ => mint_session(&mut store, earlier),
    };
    match standing {
        Standing::Held | Standing::NeverMinted => {}
        Standing::HeldPastItsLifetime => expire_in_store(&mut store, &token, now),
        Standing::HeldAndHasAnswered => store.record_poll(&token, earlier),
        Standing::ReclaimedPastItsLifetime => {
            expire_in_store(&mut store, &token, now);
            // Another caller's mint is what sweeps an entry whose lifetime has run out.
            mint_session(&mut store, now);
        }
        Standing::GivenUpAtTheCap => {
            // The store holds itself to MAX_SESSIONS entries, giving up the one least
            // likely to serve another poll — while that token's own lifetime is still
            // running, so nothing about the token itself has run out.
            for _ in 1..=MAX_SESSIONS {
                mint_session(&mut store, now);
            }
            assert!(
                store.session(&token).is_none(),
                "case {standing:?}: the entry touched longest ago must be the one given up"
            );
        }
        Standing::AnsweredAndGivenUpAtTheCap => {
            // Having answered a poll keeps an entry no longer than any other: what decides
            // which entry the store gives up at its cap is when each was last touched, and
            // this one was touched before every entry minted below.
            store.record_poll(&token, earlier);
            for _ in 1..=MAX_SESSIONS {
                mint_session(&mut store, now);
            }
            assert!(
                store.session(&token).is_none(),
                "case {standing:?}: the entry touched longest ago must be the one given up"
            );
        }
    }
    (store, token)
}

/// A presented token earns its verdict from the token — its own lifetime against the
/// clock — and not from what the store still happens to hold for it, so asking again, and
/// running the store's housekeeping in between, cannot move it. This is the one
/// classification every lookup of a call goes through, so no two lookups of one token can
/// disagree.
#[test]
fn the_verdict_a_token_earns_does_not_turn_on_what_the_store_still_holds() {
    let now = SystemTime::now();
    let past_every_lifetime = now + TOKEN_LIFETIME + Duration::from_secs(1);

    for (standing, while_running, once_every_lifetime_has_run_out) in STANDINGS {
        let (mut store, token) = store_in(*standing, now);

        let answered = verdict_of(&store, &token, now);
        assert_eq!(
            answered, *while_running,
            "case {standing:?}: expected {while_running:?} at the presentation instant, got \
             {answered:?}"
        );
        // Asking twice answers the same: the lookup decides a verdict, it records nothing.
        let again = verdict_of(&store, &token, now);
        assert_eq!(
            again, answered,
            "case {standing:?}: the same question must answer {answered:?} again, got {again:?}"
        );
        let later = verdict_of(&store, &token, past_every_lifetime);
        assert_eq!(
            later, *once_every_lifetime_has_run_out,
            "case {standing:?}: expected {once_every_lifetime_has_run_out:?} once every \
             lifetime has run out, got {later:?}"
        );

        // And the housekeeping itself — another caller storing a session, which sweeps
        // every entry whose lifetime has run out — moves neither answer.
        mint_session(&mut store, now);
        let swept = verdict_of(&store, &token, now);
        assert_eq!(
            swept, answered,
            "case {standing:?}: another caller's mint must leave the verdict at {answered:?}, \
             got {swept:?}"
        );
        let swept_later = verdict_of(&store, &token, past_every_lifetime);
        assert_eq!(
            swept_later, later,
            "case {standing:?}: another caller's mint must leave the later verdict at \
             {later:?}, got {swept_later:?}"
        );
    }
}

/// Which token of a session's poll chain the in-flight poll presents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Presented {
    /// The token `StartConfigurationSession` handed back.
    InitialToken,
    /// The successor a served poll minted, which is the token a client following the
    /// rotation presents next.
    TokenAServedPollMinted,
    /// The initial token of a session that negotiated a poll floor of its own.
    InitialTokenOfASessionWithAPollFloor,
}

const PRESENTED_CASES: &[Presented] = &[
    Presented::InitialToken,
    Presented::TokenAServedPollMinted,
    Presented::InitialTokenOfASessionWithAPollFloor,
];

/// How long the test is prepared to wait for a condition another thread has to reach.
/// Generous, because it bounds a wait rather than measuring one: the conditions below
/// hold within microseconds of the thread being scheduled.
const PATIENCE: Duration = Duration::from_secs(60);

/// How long the test gives the in-flight poll to reach the store read it parks on.
///
/// The poll CANNOT finish while this test holds that store, so this bound is not what the
/// assertions rest on — they hold whichever side of the window the sweep lands on — it is
/// what gives the poll its turn on a thread of its own. Generous for the same reason.
const SETTLING: Duration = Duration::from_secs(3);

/// How long the test waits between two looks at a condition.
const LOOK_AGAIN: Duration = Duration::from_millis(20);

/// The token each row of [`PRESENTED_CASES`] presents to the poll under test.
async fn token_presented(emulator: &Emulator, case: Presented, hierarchy: &Hierarchy) -> String {
    match case {
        Presented::InitialToken => start_session(emulator, hierarchy, None).await,
        Presented::InitialTokenOfASessionWithAPollFloor => {
            start_session(emulator, hierarchy, Some(60)).await
        }
        Presented::TokenAServedPollMinted => {
            let initial = start_session(emulator, hierarchy, None).await;
            let served = emulator.get_latest_configuration(&initial).await;
            assert_eq!(
                served.status,
                200,
                "case {case:?}: the first poll of the chain must be served, got {} body {}",
                served.status,
                served.text()
            );
            served.next_token()
        }
    }
}

/// Look again until `condition` holds, or [`PATIENCE`] has passed without it holding.
///
/// The thread waits between looks rather than spinning, because what it is waiting for is
/// another thread's progress; it never waits for a fixed time and never measures one.
fn wait_until(case: impl std::fmt::Debug, what: &str, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !condition() {
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {what} never happened"
        );
        std::thread::sleep(LOOK_AGAIN);
    }
}

/// A poll already in flight on a live token, whose entry is swept while it reads the
/// control plane with no guard of the session store held, answers that token exactly as a
/// poll presenting it one moment earlier or later does: the modelled `Expired` problem for
/// a token this service minted whose lifetime has run out, never the `Corrupted` one
/// reserved for a value it never minted.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_token_swept_while_its_own_poll_is_in_flight_is_still_expired() {
    let emulator = Arc::new(Emulator::new());
    let hierarchy = emulator
        .create_hierarchy("MyApp", "Prod", "MyProfile")
        .await;
    emulator
        .deploy(
            &hierarchy,
            &hierarchy.profile_id,
            br#"{"feature":"on"}"#,
            "application/json",
            Some("v-one"),
        )
        .await;

    for case in PRESENTED_CASES.iter().copied() {
        let token = token_presented(&emulator, case, &hierarchy).await;

        // Park the poll exactly where its second lookup exists for: reading the AppConfig
        // control plane, which takes THAT store's lock. The guard is taken before the poll
        // is dispatched, so the poll cannot get past its first lookup of the token — which
        // finds it live and serveable — until this test lets go of it.
        let control_plane = emulator.control_plane();
        let parked = control_plane.lock();

        // The poll runs on its own thread, on a runtime of its own: this thread holds a
        // store guard while the poll is in flight, and a guard cannot be held across an
        // await.
        let dispatched = Arc::new(AtomicBool::new(false));
        let polling = std::thread::spawn({
            let emulator = Arc::clone(&emulator);
            let dispatched = Arc::clone(&dispatched);
            let token = token.clone();
            move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("the in-flight poll's own runtime is built");
                runtime.block_on(async move {
                    dispatched.store(true, Ordering::SeqCst);
                    emulator.get_latest_configuration(&token).await
                })
            }
        });
        wait_until(case, "the poll was dispatched", || {
            dispatched.load(Ordering::SeqCst)
        });
        // Give the poll its turn on its own thread, looking again rather than waiting a
        // fixed time: it cannot finish while this test holds the control-plane store, so
        // this loop ends at its deadline and the poll is then parked on that read.
        let settled = Instant::now() + SETTLING;
        while !polling.is_finished() && Instant::now() < settled {
            std::thread::sleep(LOOK_AGAIN);
        }
        assert!(
            !polling.is_finished(),
            "case {case:?}: the poll must still be in flight, parked on the control-plane read \
             whose store this test is holding"
        );

        // The window itself: the token reaches its expiry, and another caller's mint
        // sweeps the entry it resolved to — which is what every call that stores a session
        // does, to every entry whose lifetime has run out.
        {
            let state = emulator.state();
            let mut store = state.lock();
            let swept_at = SystemTime::now();
            expire_in_store(&mut store, &token, swept_at);
            mint_session(&mut store, swept_at);
            assert!(
                store.session(&token).is_none(),
                "case {case:?}: the mint must have swept the entry whose lifetime ran out"
            );
        }

        // Let the parked poll run on into the lookup it makes under the guard its rotation
        // is recorded under.
        drop(parked);
        let answered = polling.join().expect("the in-flight poll ran to completion");
        assert_expired(&answered, &format!("{case:?} swept mid-poll"));
        assert_eq!(
            answered.json()["Message"].as_str(),
            Some(EXPIRED_MESSAGE),
            "case {case:?}: expected the service's sentence for an expired token, got {}",
            answered.text()
        );
    }
}

/// Which side of an instant the in-flight poll has ALREADY read the token's lifetime runs
/// out on — one of the two dimensions the rule generalises over, since nothing else about
/// the rows differs: either way the token is one this service minted, either way its
/// lifetime is over by the time the poll takes its own store again, and either way the
/// entry it resolved to was swept by another caller while the poll was parked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RanOut {
    /// Already run out when the poll read the clock, which is the side a lookup asked for
    /// an instant the poll read earlier can see.
    BeforeThePollReadTheClock,
    /// Still running when the poll read the clock, and run out by the time the poll takes
    /// its own store again: the side that is invisible to a lookup asked for an instant
    /// read before the window opened.
    WhileThePollWasInFlight,
}

const RAN_OUT_CASES: &[RanOut] = &[
    RanOut::BeforeThePollReadTheClock,
    RanOut::WhileThePollWasInFlight,
];

/// Which of a poll's windows the lifetime runs out in — the other dimension.
///
/// A poll takes this service's session store, releases it, reads ANOTHER service's store
/// with no guard of this one held, and takes its own again; and it does that twice over, so
/// the rule has to hold at EVERY one of those windows and not only at the last.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Window {
    /// Between the lookup that names the configuration the authorization decision is taken
    /// against and the lookup that decides what the presented token is worth: the identity
    /// gate runs in between, resolving WHO is calling out of the token service's store and
    /// the policies in force on it out of IAM's.
    TheIdentityGate,
    /// Between the verdict about the token and the rotation that records the poll: the
    /// control plane is read in between, which is the only thing that says which
    /// configuration is in force.
    TheControlPlaneRead,
}

const WINDOWS: &[Window] = &[Window::TheIdentityGate, Window::TheControlPlaneRead];

/// How long after the window opens the token's lifetime runs out, for the row whose expiry
/// has to land strictly AFTER an instant the in-flight poll has already read.
///
/// The instant is what that row is about, so it is deliberately close to the window's own
/// opening; the test then looks again until the clock has passed it rather than waiting a
/// fixed time for it, and the sweep that follows is made at the sweeping caller's own,
/// later reading of the clock. It is a placement, never a measurement — no verdict turns
/// on its size.
const RUNS_OUT_IN: Duration = Duration::from_millis(100);

/// The tokens the rows are driven with: the one a session is STARTED with and the one a
/// served poll MINTED — the two a client ever presents. What a session's negotiated poll
/// floor bounds is the RATE it may poll at and not its tokens' lifetimes
/// ([`super::next_poll_token_poll_rate`]), so it is not a dimension of this rule.
const PRESENTED_IN_FLIGHT: &[Presented] =
    &[Presented::InitialToken, Presented::TokenAServedPollMinted];

/// A poll in flight resolves the token it was given again under EVERY guard of its own
/// store it takes, and each of those lookups is asked of the clock as it stands under that
/// guard — so whichever window of the call the token's lifetime runs out in, and whichever
/// side of an instant the poll has already read it runs out on, a token this service minted
/// earns the modelled `Expired` problem and never the `Corrupted` one reserved for a value
/// it never minted.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_lifetime_that_runs_out_while_a_poll_is_in_flight_is_expired_not_corrupted() {
    let emulator = Arc::new(Emulator::new());
    let hierarchy = emulator
        .create_hierarchy("MyApp", "Prod", "MyProfile")
        .await;
    emulator
        .deploy(
            &hierarchy,
            &hierarchy.profile_id,
            br#"{"feature":"on"}"#,
            "application/json",
            Some("v-one"),
        )
        .await;

    for (window, ran_out) in WINDOWS.iter().copied().flat_map(|window| {
        RAN_OUT_CASES
            .iter()
            .copied()
            .map(move |ran_out| (window, ran_out))
    }) {
        for case in PRESENTED_IN_FLIGHT.iter().copied() {
            let label = format!("{window:?}, {ran_out:?}, presenting {case:?}");
            let token = token_presented(&emulator, case, &hierarchy).await;

            // Park the poll on the store the window under test opens around, which it reads
            // with no guard of the session store held: that store is held before the poll is
            // dispatched, so the poll gets past the lookup of the token that precedes the
            // read — which finds it live — and no further until this test lets go of it.
            let identity_gate = emulator.caller_resolution_store();
            let control_plane = emulator.control_plane();
            let mut parked_in_the_gate = None;
            let mut parked_on_the_control_plane = None;
            match window {
                Window::TheIdentityGate => parked_in_the_gate = Some(identity_gate.lock()),
                Window::TheControlPlaneRead => {
                    parked_on_the_control_plane = Some(control_plane.lock());
                }
            }

            let dispatched = Arc::new(AtomicBool::new(false));
            let polling = std::thread::spawn({
                let emulator = Arc::clone(&emulator);
                let dispatched = Arc::clone(&dispatched);
                let token = token.clone();
                move || {
                    let runtime = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .expect("the in-flight poll's own runtime is built");
                    runtime.block_on(async move {
                        dispatched.store(true, Ordering::SeqCst);
                        emulator.get_latest_configuration(&token).await
                    })
                }
            });
            wait_until(case, &format!("{label}: the poll was dispatched"), || {
                dispatched.load(Ordering::SeqCst)
            });
            // Give the poll its turn on its own thread, looking again rather than waiting a
            // fixed time: it cannot finish while this test holds the store it is parked on,
            // so this loop ends at its deadline with the poll still inside the window.
            let settled = Instant::now() + SETTLING;
            while !polling.is_finished() && Instant::now() < settled {
                std::thread::sleep(LOOK_AGAIN);
            }
            assert!(
                !polling.is_finished(),
                "case {label}: the poll must still be in flight, parked on the read whose \
                 store this test is holding"
            );

            // The window. Its opening is read AFTER every instant the poll has read so far,
            // so an expiry placed past it is one no reading of the poll's can have reached.
            let window_opened = SystemTime::now();
            let ran_out_at = match ran_out {
                RanOut::BeforeThePollReadTheClock => window_opened - RAN_OUT_SINCE,
                RanOut::WhileThePollWasInFlight => window_opened + RUNS_OUT_IN,
            };
            set_expiry(&emulator, &token, ran_out_at);
            wait_until(
                case,
                &format!("{label}: the token's lifetime ran out"),
                || SystemTime::now() >= ran_out_at,
            );
            // Another caller's mint is what sweeps an entry whose lifetime has run out, and
            // it sweeps at that caller's own reading of the clock — which is why the test
            // waits for the lifetime to be over before minting rather than naming a future
            // instant no caller could have read.
            {
                let state = emulator.state();
                let mut store = state.lock();
                mint_session(&mut store, SystemTime::now());
                assert!(
                    store.session(&token).is_none(),
                    "case {label}: the mint must have swept the entry whose lifetime ran out"
                );
            }

            // Let the parked poll run on into the next lookup it makes of its own store.
            drop(parked_in_the_gate);
            drop(parked_on_the_control_plane);
            let answered = polling.join().expect("the in-flight poll ran to completion");
            assert_expired(&answered, &label);
            assert_eq!(
                answered.json()["Message"].as_str(),
                Some(EXPIRED_MESSAGE),
                "case {label}: expected the service's sentence for an expired token, got {}",
                answered.text()
            );
            assert_ne!(
                answered.json()["Details"]["InvalidParameters"]["ConfigurationToken"]["Problem"]
                    .as_str(),
                Some("Corrupted"),
                "case {label}: a token this service minted is never answered as a value it \
                 never minted, got {}",
                answered.text()
            );
        }
    }
}

/// One token of one poll chain, presented again after the chain has been walked as far as
/// the row says.
///
/// The rows differ along what the rule generalises over: how deep in the poll chain the
/// replayed token sits, how far the chain has been walked PAST it, how many times it is
/// replayed, and the form, size and content type of the configuration being served.
struct ReuseCase {
    name: &'static str,
    /// How many polls of the chain are served before the token under test is reached: 0 is
    /// the token the session was STARTED with, which has been served nothing.
    depth: usize,
    /// How many further polls the chain is walked after the token under test answered its
    /// first poll — so the row covers a token the rotation has moved well past.
    walk_past: usize,
    /// How many times the token under test is presented again.
    replays: usize,
    content: &'static [u8],
    content_type: &'static str,
    version_label: Option<&'static str>,
}

const REUSE_CASES: &[ReuseCase] = &[
    ReuseCase {
        name: "the token the session was started with, replayed twice",
        depth: 0,
        walk_past: 0,
        replays: 2,
        content: br#"{"feature":"on"}"#,
        content_type: "application/json",
        version_label: Some("release-1"),
    },
    ReuseCase {
        name: "the token the session was started with, replayed after the chain moved on",
        depth: 0,
        walk_past: 2,
        replays: 3,
        content: b"on",
        content_type: "text/plain",
        version_label: None,
    },
    ReuseCase {
        name: "a token one poll into the chain, non-utf8 blob",
        depth: 1,
        walk_past: 0,
        replays: 2,
        content: &[0x00, 0x9f, 0x92, 0x96, 0xff],
        content_type: "application/octet-stream",
        version_label: Some("binary-1"),
    },
    ReuseCase {
        name: "a token two polls in, superseded by a later poll",
        depth: 2,
        walk_past: 1,
        replays: 5,
        content: b"tier: one\nextra: 2\n",
        content_type: "application/x-yaml",
        version_label: Some("release-2"),
    },
    ReuseCase {
        name: "a one-byte configuration, replayed five times far behind the chain",
        depth: 1,
        walk_past: 3,
        replays: 5,
        content: b"1",
        content_type: "text/plain",
        version_label: None,
    },
];

/// The part of a poll's answer that is the state of the session the presented token names,
/// which every presentation of that token has to earn.
#[derive(Debug, PartialEq, Eq)]
struct Answer {
    status: u16,
    body: Vec<u8>,
    content_type: Option<String>,
    version_label: Option<String>,
    poll_interval: Option<String>,
}

impl Answer {
    fn of(reply: &Reply) -> Self {
        Self {
            status: reply.status,
            body: reply.body.to_vec(),
            content_type: reply.header("content-type").map(str::to_string),
            version_label: reply.header("version-label").map(str::to_string),
            poll_interval: reply
                .header("next-poll-interval-in-seconds")
                .map(str::to_string),
        }
    }
}

/// THE RULE, stated over a set of positions in a poll chain: answering a poll does not use a
/// configuration token up. Every further presentation of a token, inside its own lifetime,
/// earns the same answer the entry that token names describes — the configuration for the
/// token the session was started with, which has been served nothing, and the modelled
/// no-change answer for a token a poll minted carrying the version it served — however far
/// the rotation has moved on past it. Each response still rotates a successor of its own.
#[tokio::test]
async fn a_token_presented_again_earns_the_same_answer_however_far_the_chain_has_moved_on() {
    for case in REUSE_CASES {
        let name = case.name;
        let emulator = Emulator::new();
        let hierarchy = emulator
            .create_hierarchy("ReuseApp", "ReuseEnvironment", "ReuseProfile")
            .await;
        emulator
            .deploy(
                &hierarchy,
                &hierarchy.profile_id,
                case.content,
                case.content_type,
                case.version_label,
            )
            .await;

        // Walk the chain to the token under test, following the rotation each answer hands
        // back. The session negotiated no floor of its own, so no interval has to elapse
        // between the polls (`super::next_poll_token_poll_rate` is where the floor is
        // asserted).
        let under_test = walk_the_chain(&emulator, &hierarchy, case.depth, name).await;

        // Its own first poll, and what that poll had to answer.
        let first = emulator.get_latest_configuration(&under_test).await;
        let expected = Answer {
            status: 200,
            body: if case.depth == 0 {
                case.content.to_vec()
            } else {
                Vec::new()
            },
            content_type: Some(case.content_type.to_string()),
            version_label: case
                .version_label
                .filter(|_| case.depth == 0)
                .map(str::to_string),
            poll_interval: Some(DEFAULT_POLL_INTERVAL_IN_SECONDS.to_string()),
        };
        let answered = Answer::of(&first);
        assert_eq!(
            answered, expected,
            "case {name}: the first poll of the token under test expected {expected:?}, got \
             {answered:?}"
        );
        let mut successors = vec![first.next_token()];

        // Walk the chain PAST it, so the rotation has moved on from the token about to be
        // replayed.
        let mut walking = successors[0].clone();
        for step in 0..case.walk_past {
            let served = emulator.get_latest_configuration(&walking).await;
            assert_eq!(
                served.status,
                200,
                "case {name}: poll {step} past the token under test expected 200, got {} body {}",
                served.status,
                served.text()
            );
            walking = served.next_token();
            successors.push(walking.clone());
        }

        // Every further presentation of that token earns the same answer, because the answer
        // is the state of the session that token names and nothing since has changed it.
        for replay in 1..=case.replays {
            let again = emulator.get_latest_configuration(&under_test).await;
            let answered = Answer::of(&again);
            assert_eq!(
                answered, expected,
                "case {name}: replay {replay} of the token under test expected {expected:?}, \
                 got {answered:?}"
            );
            let rotated = again.next_token();
            assert!(
                !successors.contains(&rotated) && rotated != under_test,
                "case {name}: replay {replay} must rotate a successor of its own, got \
                 {rotated} back"
            );
            successors.push(rotated);
        }
    }
}

/// Several polls of one token overlapping in flight are all served, and all served the
/// same answer: a token is not a claim on the one call it first answered, so no caller
/// loses the race.
#[tokio::test]
async fn overlapping_polls_of_one_token_are_all_served_the_same_answer() {
    const CONTENT: &[u8] = br#"{"feature":"shared"}"#;

    let emulator = Emulator::new();
    let hierarchy = emulator
        .create_hierarchy("ConcurrentApp", "ConcurrentEnvironment", "ConcurrentProfile")
        .await;
    emulator
        .deploy(
            &hierarchy,
            &hierarchy.profile_id,
            CONTENT,
            "application/json",
            Some("shared-1"),
        )
        .await;
    let token = emulator
        .session_token(
            &hierarchy.application_id,
            &hierarchy.environment_id,
            &hierarchy.profile_id,
        )
        .await;

    // Five polls of the one token, all in flight together.
    let (a, b, c, d, e) = tokio::join!(
        emulator.get_latest_configuration(&token),
        emulator.get_latest_configuration(&token),
        emulator.get_latest_configuration(&token),
        emulator.get_latest_configuration(&token),
        emulator.get_latest_configuration(&token),
    );
    let replies = [a, b, c, d, e];

    let expected = Answer {
        status: 200,
        body: CONTENT.to_vec(),
        content_type: Some("application/json".to_string()),
        version_label: Some("shared-1".to_string()),
        poll_interval: Some(DEFAULT_POLL_INTERVAL_IN_SECONDS.to_string()),
    };
    let mut rotated: Vec<String> = Vec::new();
    for (index, reply) in replies.iter().enumerate() {
        let answered = Answer::of(reply);
        assert_eq!(
            answered, expected,
            "case overlapping polls: poll {index} expected {expected:?}, got {answered:?}"
        );
        let successor = reply.next_token();
        assert!(
            !rotated.contains(&successor),
            "case overlapping polls: poll {index} must rotate a successor of its own, got \
             {successor} back"
        );
        rotated.push(successor);
    }
}

/// One configuration the control plane holds, as a session's triple names it: the
/// environment and the configuration profile a deployment has put it into, under the one
/// application each row creates.
struct Binding {
    environment: &'static str,
    profile: &'static str,
    content: &'static [u8],
    content_type: &'static str,
    version_label: Option<&'static str>,
}

/// Several sessions alive at once, each over the binding its own triple names, with every
/// session's INITIAL token presented again once all of them have polled.
///
/// The rows differ along what the rule generalises over: how many sessions are alive, which
/// level of the triple tells them apart (the configuration profile, the environment, or
/// nothing at all — two sessions over one and the same triple), the form, size and content
/// type of what each session is bound to, and the order the tokens are replayed in, repeats
/// included.
struct ScopedReuseCase {
    name: &'static str,
    /// The configurations deployed before any session is started. No two entries name the
    /// same (environment, configuration profile) pair, so each is a binding of its own.
    bindings: &'static [Binding],
    /// One session per entry, naming by index the binding it is started over.
    sessions: &'static [usize],
    /// The order the sessions' initial tokens are presented again in, by index into
    /// `sessions`.
    replays: &'static [usize],
}

const SCOPED_REUSE_CASES: &[ScopedReuseCase] = &[
    ScopedReuseCase {
        name: "two configuration profiles of one environment, replayed in reverse order",
        bindings: &[
            Binding {
                environment: "Prod",
                profile: "Alpha",
                content: br#"{"profile":"alpha","flag":false}"#,
                content_type: "application/json",
                version_label: Some("alpha-1"),
            },
            Binding {
                environment: "Prod",
                profile: "Bravo",
                content: br#"{"profile":"bravo","flag":true}"#,
                content_type: "application/json",
                version_label: Some("bravo-1"),
            },
        ],
        sessions: &[0, 1],
        replays: &[1, 0],
    },
    ScopedReuseCase {
        name: "three configuration profiles, replayed out of order with repeats",
        bindings: &[
            Binding {
                environment: "Prod",
                profile: "Alpha",
                content: b"alpha",
                content_type: "text/plain",
                version_label: None,
            },
            Binding {
                environment: "Prod",
                profile: "Bravo",
                content: &[0x00, 0x9f, 0x92, 0x96, 0xff],
                content_type: "application/octet-stream",
                version_label: Some("bravo-binary"),
            },
            Binding {
                environment: "Prod",
                profile: "Charlie",
                content: b"tier: charlie\n",
                content_type: "application/x-yaml",
                version_label: Some("charlie-1"),
            },
        ],
        sessions: &[0, 1, 2],
        replays: &[2, 0, 1, 0, 2],
    },
    ScopedReuseCase {
        name: "sibling environments of one configuration profile, replayed in reverse order",
        bindings: &[
            Binding {
                environment: "Prod",
                profile: "Shared",
                content: br#"{"environment":"prod"}"#,
                content_type: "application/json",
                version_label: Some("prod-1"),
            },
            Binding {
                environment: "Staging",
                profile: "Shared",
                content: br#"{"environment":"staging"}"#,
                content_type: "application/json",
                version_label: Some("staging-1"),
            },
        ],
        sessions: &[0, 1],
        replays: &[1, 0],
    },
    ScopedReuseCase {
        name: "two sessions over one and the same triple, each replayed twice",
        bindings: &[Binding {
            environment: "Prod",
            profile: "Shared",
            content: b"1",
            content_type: "text/plain",
            version_label: None,
        }],
        sessions: &[0, 0],
        replays: &[1, 0, 1, 0],
    },
];

/// THE RULE over sessions alive at once: a configuration token names the session it was
/// minted for, so presenting it again inside its own lifetime is served that session's own
/// configuration — the one the triple it was started over resolved to — however many other
/// sessions have polled in between and whatever order the replays come in. Each replay still
/// rotates a successor of its own.
#[tokio::test]
async fn a_replayed_token_is_served_the_configuration_of_the_session_it_names() {
    for case in SCOPED_REUSE_CASES {
        let name = case.name;
        let emulator = Emulator::new();
        let hierarchies = deploy_the_bindings(&emulator, case).await;

        // One session per entry, every one of them alive at once, and what each owes the
        // poll that presents a token of it: the configuration ITS triple resolved to.
        let mut tokens: Vec<String> = Vec::new();
        let mut expected: Vec<Answer> = Vec::new();
        for binding in case.sessions {
            let hierarchy = &hierarchies[*binding];
            tokens.push(
                emulator
                    .session_token(
                        &hierarchy.application_id,
                        &hierarchy.environment_id,
                        &hierarchy.profile_id,
                    )
                    .await,
            );
            expected.push(expected_answer(&case.bindings[*binding]));
        }

        // Every session polls once, in the order they were started.
        let mut successors: Vec<String> = Vec::new();
        for (session, token) in tokens.iter().enumerate() {
            let served = emulator.get_latest_configuration(token).await;
            let answered = Answer::of(&served);
            assert_eq!(
                answered, expected[session],
                "case {name}: the first poll of session {session} expected {:?}, got {answered:?}",
                expected[session]
            );
            successors.push(served.next_token());
        }

        // And every session's initial token, presented again in the row's order, is served
        // its own session's answer: the binding lives in the token, so no replay is answered
        // from a sibling session's resolution and none is refused.
        for (attempt, session) in case.replays.iter().enumerate() {
            let again = emulator.get_latest_configuration(&tokens[*session]).await;
            let answered = Answer::of(&again);
            assert_eq!(
                answered, expected[*session],
                "case {name}: replay {attempt} of session {session}'s initial token expected \
                 {:?}, got {answered:?}",
                expected[*session]
            );
            let rotated = again.next_token();
            assert!(
                !successors.contains(&rotated) && !tokens.contains(&rotated),
                "case {name}: replay {attempt} of session {session} must rotate a successor of \
                 its own, got {rotated} back"
            );
            successors.push(rotated);
        }
    }
}

/// The whole answer a poll of a session bound to `binding` owes, as that binding describes
/// it: the deployed bytes, their content type and version label, and the session's poll
/// interval.
fn expected_answer(binding: &Binding) -> Answer {
    Answer {
        status: 200,
        body: binding.content.to_vec(),
        content_type: Some(binding.content_type.to_string()),
        version_label: binding.version_label.map(str::to_string),
        poll_interval: Some(DEFAULT_POLL_INTERVAL_IN_SECONDS.to_string()),
    }
}

/// Create one application holding every environment and configuration profile the case's
/// bindings name, deploy each binding's configuration into its own pair, and answer the
/// triple each binding is addressed by.
async fn deploy_the_bindings(emulator: &Emulator, case: &ScopedReuseCase) -> Vec<Hierarchy> {
    let first = &case.bindings[0];
    let base = emulator
        .create_hierarchy("ScopedReuseApp", first.environment, first.profile)
        .await;
    let mut environments: Vec<(&str, String)> =
        vec![(first.environment, base.environment_id.clone())];
    let mut profiles: Vec<(&str, String)> = vec![(first.profile, base.profile_id.clone())];

    let mut hierarchies: Vec<Hierarchy> = Vec::new();
    for binding in case.bindings {
        // An environment and a configuration profile are both children of the application,
        // so each name is created once however many bindings address it.
        if !environments
            .iter()
            .any(|(named, _)| *named == binding.environment)
        {
            let created = emulator
                .create_environment(&base.application_id, binding.environment)
                .await;
            environments.push((binding.environment, created));
        }
        if !profiles.iter().any(|(named, _)| *named == binding.profile) {
            let created = emulator
                .create_profile(&base.application_id, binding.profile)
                .await;
            profiles.push((binding.profile, created));
        }
        let hierarchy = Hierarchy {
            environment_id: identifier_of(&environments, binding.environment),
            environment_name: binding.environment.to_string(),
            profile_id: identifier_of(&profiles, binding.profile),
            profile_name: binding.profile.to_string(),
            ..base.clone()
        };
        emulator
            .deploy(
                &hierarchy,
                &hierarchy.profile_id,
                binding.content,
                binding.content_type,
                binding.version_label,
            )
            .await;
        hierarchies.push(hierarchy);
    }
    hierarchies
}

/// The id the control plane minted for the record called `name`, which the caller has just
/// made sure is there.
fn identifier_of(created: &[(&str, String)], name: &str) -> String {
    created
        .iter()
        .find(|(named, _)| *named == name)
        .map(|(_, id)| id.clone())
        .unwrap_or_else(|| panic!("the record called {name} was created before it was addressed"))
}

/// Start a session over `hierarchy` and walk its poll chain `depth` served polls forward,
/// answering the token the walk ends on.
async fn walk_the_chain(
    emulator: &Emulator,
    hierarchy: &Hierarchy,
    depth: usize,
    case: &str,
) -> String {
    let mut token = emulator
        .session_token(
            &hierarchy.application_id,
            &hierarchy.environment_id,
            &hierarchy.profile_id,
        )
        .await;
    for step in 0..depth {
        let served = emulator.get_latest_configuration(&token).await;
        assert_eq!(
            served.status,
            200,
            "case {case}: poll {step} of the walk to the token under test expected 200, got {} \
             body {}",
            served.status,
            served.text()
        );
        token = served.next_token();
    }
    token
}

/// How the request the parked mint carries spells the three identifiers.
///
/// The rows differ along what the rule generalises over: each identifier is "the ID or the
/// name" of its level, and a NAME is what this service resolves through its own bindings and
/// records one for — so the spelling decides whether the write the mint makes under its
/// final guard records a name binding beside the session or the session alone. The instant
/// both are recorded with is the same question either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spelled {
    /// Every identifier as the id the control plane minted: no name is looked up, so nothing
    /// is bound.
    Ids,
    /// Every identifier as the name its record carries: each name is resolved through this
    /// service's bindings, and the ones it learns are bound under the guard the session is
    /// stored under.
    Names,
    /// The application and the configuration profile by id, the environment by name — a
    /// request may spell each level either way independently.
    Mixed,
}

const SPELLINGS: &[Spelled] = &[Spelled::Ids, Spelled::Names, Spelled::Mixed];

/// The three identifiers `case` spells `hierarchy` with.
fn identifiers(case: Spelled, hierarchy: &Hierarchy) -> (String, String, String) {
    match case {
        Spelled::Ids => (
            hierarchy.application_id.clone(),
            hierarchy.environment_id.clone(),
            hierarchy.profile_id.clone(),
        ),
        Spelled::Names => (
            hierarchy.application_name.clone(),
            hierarchy.environment_name.clone(),
            hierarchy.profile_name.clone(),
        ),
        Spelled::Mixed => (
            hierarchy.application_id.clone(),
            hierarchy.environment_name.clone(),
            hierarchy.profile_id.clone(),
        ),
    }
}

/// THE RULE for the other end of a token's lifetime: a mint reads this service's store, the
/// AppConfig control plane and — for a profile whose bytes live elsewhere — that source's
/// store, taking them one at a time, so every instant it records is the clock as it stands
/// under the guard that record is WRITTEN under. The token is minted inside that last guard,
/// after those reads, so its `minted_at` and the `expires_at` the documented lifetime runs
/// to are dated from there — not from before the reads, which would spend part of the
/// lifetime before the response was even written — and the housekeeping sweep the same write
/// performs is decided at that instant too, so an entry whose own lifetime ran out while the
/// mint was reading those stores is reclaimed rather than surviving a sweep asked about a
/// moment the clock has moved past.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_mint_parked_between_its_stores_records_the_instant_it_writes_at() {
    let emulator = Arc::new(Emulator::new());
    let hierarchy = emulator
        .create_hierarchy("MintApp", "Prod", "MintProfile")
        .await;
    emulator
        .deploy(
            &hierarchy,
            &hierarchy.profile_id,
            br#"{"feature":"on"}"#,
            "application/json",
            Some("v-one"),
        )
        .await;

    for case in SPELLINGS.iter().copied() {
        // An entry of this store whose own lifetime is made to run out INSIDE the window the
        // mint is parked in: whether the mint's sweep gives it up is how the instant that
        // sweep is decided at shows up in the store.
        let doomed = start_session(&emulator, &hierarchy, None).await;

        // Park the mint exactly where it reads the AppConfig control plane, which takes THAT
        // store's lock. The guard is taken before the request is dispatched, so the mint
        // gets as far as that read — past the guard it takes to read its own bindings, which
        // it releases — and no further until this test lets go of it.
        let control_plane = emulator.control_plane();
        let parked = control_plane.lock();

        // The mint runs on its own thread, on a runtime of its own: this thread holds a
        // store guard while the mint is in flight, and a guard cannot be held across an
        // await.
        let (application, environment, profile) = identifiers(case, &hierarchy);
        let dispatched = Arc::new(AtomicBool::new(false));
        let minting = std::thread::spawn({
            let emulator = Arc::clone(&emulator);
            let dispatched = Arc::clone(&dispatched);
            move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("the in-flight mint's own runtime is built");
                runtime.block_on(async move {
                    dispatched.store(true, Ordering::SeqCst);
                    emulator
                        .post_json(
                            "/configurationsessions",
                            &format!(
                                r#"{{"ApplicationIdentifier":"{application}",
                                      "EnvironmentIdentifier":"{environment}",
                                      "ConfigurationProfileIdentifier":"{profile}"}}"#
                            ),
                        )
                        .await
                })
            }
        });
        wait_until(case, "the mint was dispatched", || {
            dispatched.load(Ordering::SeqCst)
        });
        // Give the mint its turn on its own thread, looking again rather than waiting a
        // fixed time: it cannot finish while this test holds the control-plane store, so
        // this loop ends at its deadline and the mint is then parked on that read.
        let settled = Instant::now() + SETTLING;
        while !minting.is_finished() && Instant::now() < settled {
            std::thread::sleep(LOOK_AGAIN);
        }
        assert!(
            !minting.is_finished(),
            "case {case:?}: the mint must still be in flight, parked on the control-plane read \
             whose store this test is holding"
        );

        // The window itself: the planted entry's lifetime runs out while the mint is parked,
        // which is strictly after any instant the mint can have read before it got here.
        set_expiry(&emulator, &doomed, SystemTime::now());
        // Read while the mint is STILL parked, so everything the mint goes on to record is
        // recorded after it. Nothing is measured: the assertions below are about the ORDER
        // of the instants, which is what the rule is about.
        let still_parked_at = SystemTime::now();
        drop(parked);

        let started = minting.join().expect("the in-flight mint ran to completion");
        assert_eq!(
            started.status,
            201,
            "case {case:?}: the parked mint expected 201, got {} body {}",
            started.status,
            started.text()
        );
        let token = started.string("InitialConfigurationToken");
        assert!(
            is_modelled_token(&token),
            "case {case:?}: expected a token the model admits, got {token:?}"
        );

        let state = emulator.state();
        let store = state.lock();
        let session = store
            .session(&token)
            .unwrap_or_else(|| panic!("case {case:?}: no session is stored under the minted token"));
        assert!(
            session.minted_at >= still_parked_at,
            "case {case:?}: expected the token to be dated from the write that minted it, at or \
             after {still_parked_at:?}, got {:?}",
            session.minted_at
        );
        assert_eq!(
            session.created_at, session.minted_at,
            "case {case:?}: a session's first token is minted when the session is started, \
             expected {:?}, got {:?}",
            session.minted_at, session.created_at
        );
        assert_eq!(
            session.expires_at,
            session.minted_at + TOKEN_LIFETIME,
            "case {case:?}: expected the whole documented lifetime to run from the mint, to {:?}, \
             got {:?}",
            session.minted_at + TOKEN_LIFETIME,
            session.expires_at
        );
        assert!(
            store.session(&doomed).is_none(),
            "case {case:?}: the mint's own sweep must give up an entry whose lifetime ran out \
             while the mint was reading another store, got it still held"
        );
        // And what the swept entry leaves behind is what its token is worth: the verdict a
        // refused token earns is a property of the token, not of the housekeeping.
        assert!(
            store.reclaimed_token_has_expired(&doomed, SystemTime::now()),
            "case {case:?}: the swept entry's token must still be answered as the expired token \
             it is"
        );
    }
}

