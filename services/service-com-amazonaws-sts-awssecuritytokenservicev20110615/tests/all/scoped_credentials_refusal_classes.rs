// SPDX-License-Identifier: CC0-1.0

//! WHICH refusal a `GetScopedCredentials` request earns, and what its sentence states.
//!
//! Three rules, each asserted over a table rather than over one recorded request.
//!
//! **The class.** A request this service refuses over the request's OWN members — a
//! combination of members the operation does not admit, or a documented limit on what the
//! calling session may be asked for — is a client VALIDATION refusal: HTTP 400 under the error
//! code `ValidationError`, the code this service answers every value rule its model cannot
//! carry with. `AccessDenied`/403 is what an AUTHORIZATION decision earns — a trust policy
//! that does not admit the caller, or an operation a credential of the caller's class may not
//! call (pinned beside this file, in `scoped_credentials.rs`) — so a layer limit is never
//! stated as a permissions problem.
//!
//! **The remaining lifetime.** `GetScopedCredentials` "cannot extend a session beyond its
//! original expiration", and its `InsufficientSessionLifetimeException` asks the caller to
//! "request a duration that is less than or equal to the calling session's remaining lifetime"
//! (this service's model) — so the refusal states that remaining lifetime, in whole seconds,
//! measured on the calling session at the instant of the call. A caller can compute a duration
//! that fits from the sentence alone.
//!
//! **The value a clause quotes.** A constraint refusal quotes the value the request carried,
//! and quotes it as TEXT: a character with no rendering — a C0 or C1 control character — is
//! stated as `U+FFFD`, the Unicode replacement character, so the sentence is renderable and
//! still shows where the offending character sits. Every character that IS text is quoted as
//! itself, whether or not the member's own pattern admits it, because the rule is about what a
//! message can carry rather than about which characters a member accepts.
//!
//! Every call goes over the awsQuery wire through the same `MultiServiceRouter` the emulator
//! serves with.

use super::scoped_credentials::{
    allow, given_a_role_session, scope_down, stated_remaining_seconds,
};
use super::sts_sessions::{call, element, emulator, member, seed_demo_role, LONG_TERM_KEY};

/// The error code STS answers a request it refused over the values it carried.
const VALIDATION_ERROR: &str = "ValidationError";

/// The action every scope-down document below allows.
const ALLOWED_ACTION: &str = "s3:GetObject";

/// How AWS states the rule a request carrying neither member breaks
/// (`GetScopedCredentialsRequest$Policy`: "both parameters are optional individually, but you
/// must specify at least one of them").
const NEITHER_MEMBER: &str =
    "At least one of the Policy or DurationSeconds parameters must be specified.";

/// How AWS states the layer limit (`GetScopedCredentialsResponse$ScopedPoliciesCount`: "a
/// maximum of 3 scope down policy layers are allowed per session").
const SCOPE_DOWN_LIMIT: &str =
    "Credentials have reached the maximum scope down limit and cannot be scoped down further.";

/// One row: what the calling session already carries, what the request asks for, and the
/// refusal it earns — `None` for a request that is served.
struct Row {
    case: &'static str,
    /// How many scope-down layers the calling session already carries.
    carried_layers: usize,
    /// Whether the request supplies a `Policy`, which is what appends a layer.
    appends_a_policy: bool,
    duration_seconds: Option<i32>,
    refused_with: Option<&'static str>,
}

/// RULE (the class): a scope-down refused over the request's own members is `ValidationError`
/// at HTTP 400, and nothing is vended for it.
///
/// The rows span what the rule generalises over: which members the request carries (neither,
/// a policy alone, a policy beside a duration, a duration alone), how many layers the calling
/// session already carries (inside the limit and at it), and so which of the two rules the
/// request breaks — with the served rows beside them, because a rule that refused everything
/// would pass a check that only looked at the refusals.
#[tokio::test]
async fn a_scope_down_refused_over_its_own_members_is_a_validation_error() {
    let rows = [
        Row {
            case: "neither Policy nor DurationSeconds",
            carried_layers: 0,
            appends_a_policy: false,
            duration_seconds: None,
            refused_with: Some(NEITHER_MEMBER),
        },
        Row {
            case: "neither member, of a session already carrying layers",
            carried_layers: 2,
            appends_a_policy: false,
            duration_seconds: None,
            refused_with: Some(NEITHER_MEMBER),
        },
        Row {
            case: "a fourth layer, a policy alone",
            carried_layers: 3,
            appends_a_policy: true,
            duration_seconds: None,
            refused_with: Some(SCOPE_DOWN_LIMIT),
        },
        Row {
            case: "a fourth layer, a policy beside a duration",
            carried_layers: 3,
            appends_a_policy: true,
            duration_seconds: Some(60),
            refused_with: Some(SCOPE_DOWN_LIMIT),
        },
        Row {
            case: "the third layer, which is inside the limit",
            carried_layers: 2,
            appends_a_policy: true,
            duration_seconds: None,
            refused_with: None,
        },
        Row {
            case: "a duration alone at the limit, which appends no layer",
            carried_layers: 3,
            appends_a_policy: false,
            duration_seconds: Some(60),
            refused_with: None,
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let (router, engine) = emulator();
        let (role_arn, _role_id) = seed_demo_role(&engine);
        let case = row.case;
        let (mut key, _expires) = given_a_role_session(
            &router,
            case,
            &format!("classes-{index}"),
            &role_arn,
            3600,
            None,
        )
        .await;
        // The layers the CALLING session carries, stacked the only way a session gets them:
        // one served scope-down each.
        for layer in 1..=row.carried_layers {
            let (status, body) =
                scope_down(&router, &key, Some(&allow(&[ALLOWED_ACTION])), None, None).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the fixture layer {layer} must be served, got {status} {body}"
            );
            key = member(case, &body, "AccessKeyId");
        }

        let policy = row.appends_a_policy.then(|| allow(&[ALLOWED_ACTION]));
        let (status, body) = scope_down(
            &router,
            &key,
            policy.as_deref(),
            row.duration_seconds,
            None,
        )
        .await;
        let Some(message) = row.refused_with else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the scope-down served, got {status} {body}"
            );
            continue;
        };
        assert_eq!(
            (status, element(&body, "Code").as_deref()),
            (400, Some(VALIDATION_ERROR)),
            "case {case:?}: expected a 400 {VALIDATION_ERROR}, got {status} {body}"
        );
        assert_eq!(
            member(case, &body, "Message"),
            message,
            "case {case:?}: expected {message:?}, got {body}"
        );
        assert!(
            element(&body, "Credentials").is_none() && element(&body, "AccessKeyId").is_none(),
            "case {case:?}: a refused scope-down must vend no credential, got {body}"
        );
    }
}

/// RULE (the remaining lifetime): a duration past what the calling session has left is refused
/// `InsufficientSessionLifetime` at HTTP 400, and the sentence names that remaining lifetime in
/// whole seconds.
///
/// The rows span what the rule generalises over: how long the calling session is (so the
/// number the sentence states differs row by row) and how far past its remainder the request
/// reaches — one second past its own length, double it, and the modelled ceiling
/// (`scopedCredentialDurationSecondsType`, range 1..129600) — with a served row beside them.
#[tokio::test]
async fn the_insufficient_session_lifetime_refusal_names_the_remaining_lifetime() {
    // (case, the calling session's own length, the duration asked for, whether it is served)
    let rows: [(&str, i32, i32, bool); 7] = [
        ("one second past a short session", 900, 901, false),
        ("double a short session", 900, 1800, false),
        ("the modelled ceiling, of a short session", 900, 129_600, false),
        ("one second past a longer session", 1200, 1201, false),
        ("the modelled ceiling, of the longest caller", 3600, 129_600, false),
        ("well inside the remainder", 900, 300, true),
        ("the shortest session the model allows", 3600, 1, true),
    ];

    for (index, (case, caller_seconds, asked_for, served)) in rows.into_iter().enumerate() {
        let (router, engine) = emulator();
        let (role_arn, _role_id) = seed_demo_role(&engine);
        let (caller_key, _expires) = given_a_role_session(
            &router,
            case,
            &format!("lifetime-{index}"),
            &role_arn,
            caller_seconds,
            None,
        )
        .await;
        let (status, body) = scope_down(&router, &caller_key, None, Some(asked_for), None).await;
        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the scope-down served, got {status} {body}"
            );
            continue;
        }
        assert_eq!(
            (status, element(&body, "Code").as_deref()),
            (400, Some("InsufficientSessionLifetime")),
            "case {case:?}: expected a 400 InsufficientSessionLifetime, got {status} {body}"
        );
        // The one number the sentence carries is the calling session's remaining lifetime:
        // inside its own length, and never zero, however long this test takes to run.
        let message = member(case, &body, "Message");
        let stated = stated_remaining_seconds(&message);
        assert!(
            stated.is_some_and(|stated| stated > 0 && stated <= caller_seconds),
            "case {case:?}: expected the remaining lifetime of a {caller_seconds} second \
             session named, got {message:?}"
        );
        let remaining = stated.unwrap_or_default();
        assert_eq!(
            message,
            format!(
                "The requested DurationSeconds exceeds the remaining lifetime of the calling \
                 session. Remaining session lifetime is {remaining} seconds."
            ),
            "case {case:?}: expected the error's own sentence, got {message:?}"
        );
    }
}

/// The member whose character class the rows below cross: `scopedSessionDescriptionType`,
/// length 2..256 over `^[\u0009\u000A\u000D\u0020-\u007E\u00A1-\u00FF]*$`
/// (`smithy_query(query="operation", operation="GetScopedCredentials")`).
const DESCRIPTION_MEMBER: &str = "scopedSessionDescription";

/// The requirement a value outside that class breaks, as the clause states it: the member's
/// own expression without the anchor pair a whole-value pattern wraps it in.
const DESCRIPTION_PATTERN: &str =
    r"Member must satisfy regular expression pattern: [\u0009\u000A\u000D\u0020-\u007E\u00A1-\u00FF]*";

/// RULE (the value a clause quotes): the clause quotes the value the request carried with
/// every character that has no rendering stated as `U+FFFD`, and every character that is text
/// stated as itself.
///
/// The rows span what the rule generalises over: which character makes the value refusable
/// (each published bound of the C0 and C1 control ranges, and the delete character between
/// them), where in the value it sits, how many there are, characters that are text but outside
/// the member's class (the one the class opens below, and the Latin-1 printables it admits),
/// the whitespace controls the class itself admits, and a clause about a DIFFERENT constraint
/// — a length bound — whose value half the rule leaves alone. A served row is there because a
/// rule that refused every description would pass a check that only read the refusals.
#[tokio::test]
async fn a_constraint_clause_quotes_a_character_with_no_rendering_as_the_replacement_character()
{
    // (case, the description as submitted, the clause the refusal states — `None` for a
    //  description that is served)
    let rows: [(&str, String, Option<String>); 11] = [
        (
            "a description that is all text",
            "nightly export".to_string(),
            None,
        ),
        (
            "the whitespace controls the class admits",
            "night\tly\nex\rport".to_string(),
            None,
        ),
        (
            "the Latin-1 printables the class admits",
            "n\u{A1}ghtly-\u{FF}xport".to_string(),
            None,
        ),
        (
            "the delete character",
            "nightly\u{7F}export".to_string(),
            Some(quoted_pattern_clause("nightly\u{FFFD}export")),
        ),
        (
            "the bottom of the C0 range",
            "nightly\u{0}export".to_string(),
            Some(quoted_pattern_clause("nightly\u{FFFD}export")),
        ),
        (
            "the top of the C0 range",
            "nightly\u{1F}export".to_string(),
            Some(quoted_pattern_clause("nightly\u{FFFD}export")),
        ),
        (
            "the bottom of the C1 range",
            "nightly\u{80}export".to_string(),
            Some(quoted_pattern_clause("nightly\u{FFFD}export")),
        ),
        (
            "the top of the C1 range",
            "nightly\u{9F}export".to_string(),
            Some(quoted_pattern_clause("nightly\u{FFFD}export")),
        ),
        (
            "several, at the head and the tail of the value",
            "\u{7F}nightly\u{9F}".to_string(),
            Some(quoted_pattern_clause("\u{FFFD}nightly\u{FFFD}")),
        ),
        (
            // `U+00A0` sits in the gap the class leaves between the tilde and the inverted
            // exclamation mark, so the value is refused — and it is text, so it is quoted as
            // itself.
            "a character outside the class that is text",
            "night\u{A0}export".to_string(),
            Some(quoted_pattern_clause("night\u{A0}export")),
        ),
        (
            "a clause about a length bound, whose value is all text",
            "n".to_string(),
            Some(format!(
                "1 validation error detected: Value 'n' at '{DESCRIPTION_MEMBER}' failed to \
                 satisfy constraint: Member must have length greater than or equal to 2"
            )),
        ),
    ];

    let (router, engine) = emulator();
    let (role_arn, _role_id) = seed_demo_role(&engine);

    for (index, (case, description, clause)) in rows.into_iter().enumerate() {
        let (caller_key, _expires) = given_a_role_session(
            &router,
            case,
            &format!("quoted-{index}"),
            &role_arn,
            3600,
            None,
        )
        .await;
        // A duration beside the description, so the only thing a row can be refused for is
        // the description it carries.
        let (status, body) = scope_down(
            &router,
            &caller_key,
            None,
            Some(60),
            Some(description.as_str()),
        )
        .await;
        let Some(clause) = clause else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the scope-down served, got {status} {body}"
            );
            continue;
        };
        assert_eq!(
            (status, element(&body, "Code").as_deref()),
            (400, Some(VALIDATION_ERROR)),
            "case {case:?}: expected a 400 {VALIDATION_ERROR}, got {status} {body}"
        );
        let message = member(case, &body, "Message");
        assert_eq!(
            message, clause,
            "case {case:?}: expected {clause:?}, got {message:?}"
        );
        // Whatever the clause quotes, the bytes that have no rendering reach no part of the
        // answer: a client logging the body is logging text.
        assert!(
            !body.chars().any(|character| character.is_control()
                && !matches!(character, '\t' | '\n' | '\r')),
            "case {case:?}: the answer must carry no character with no rendering, got \
             {message:?}"
        );
    }
}

/// The clause a description outside its character class earns, quoting `quoted`.
fn quoted_pattern_clause(quoted: &str) -> String {
    format!(
        "1 validation error detected: Value '{quoted}' at '{DESCRIPTION_MEMBER}' failed to \
         satisfy constraint: {DESCRIPTION_PATTERN}"
    )
}

/// The rule holds for the OTHER operations of this service too: it is about what a message can
/// carry, not about one operation's members. `AssumeRole`'s `RoleSessionName` is
/// `^[\w+=,.@-]*$`, so a name carrying a control character is refused by the same walk and its
/// clause quotes the same way.
#[tokio::test]
async fn the_quoting_rule_holds_for_every_operation_of_this_service() {
    let (router, engine) = emulator();
    let (role_arn, _role_id) = seed_demo_role(&engine);
    // (case, the session name as submitted, the value the clause quotes)
    let rows: [(&str, String, &str); 3] = [
        ("the delete character", "probe\u{7F}one".to_string(), "probe\u{FFFD}one"),
        ("a C0 control character", "probe\u{8}one".to_string(), "probe\u{FFFD}one"),
        // Text the member's own class does not admit is quoted as itself.
        ("a space, which the class does not admit", "probe one".to_string(), "probe one"),
    ];

    for (case, session_name, quoted) in rows {
        let (status, body) = call(
            &router,
            LONG_TERM_KEY,
            "AssumeRole",
            &[
                ("RoleArn", role_arn.clone()),
                ("RoleSessionName", session_name),
            ],
        )
        .await;
        assert_eq!(
            (status, element(&body, "Code").as_deref()),
            (400, Some(VALIDATION_ERROR)),
            "case {case:?}: expected a 400 {VALIDATION_ERROR}, got {status} {body}"
        );
        let message = member(case, &body, "Message");
        assert_eq!(
            message,
            format!(
                "1 validation error detected: Value '{quoted}' at 'roleSessionName' failed to \
                 satisfy constraint: Member must satisfy regular expression pattern: [\\w+=,.@-]*"
            ),
            "case {case:?}: expected the clause to quote {quoted:?}, got {message:?}"
        );
    }
}
