// SPDX-License-Identifier: CC0-1.0

//! ONE envelope blames the single input member a HANDLER of this service names.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is
//! what a signed AWS SDK request observes.
//!
//! The rule under test: a modelled `ValidationException` (HTTP 400) a handler of this
//! service raises about a value no modelled constraint covers blames exactly the one input
//! member that value arrived through — it carries the field `reason` and a `fieldList` of
//! exactly ONE entry, whose `name` is that member — whichever operation raised it and
//! whether or not its body sentence and its entry's sentence are the same words.
//!
//! The rows span the two operations that raise such a refusal: `ActivateEmailContact` for a
//! well-formed code that disagrees with the token its contact holds (whose two sentences are
//! one sentence), and `ListEmailContacts` for a continuation value this listing never issued
//! (whose body sentence names the member in front of the entry's own sentence). Both reach
//! the same envelope, so a row of either kind pins the same three decisions: the `@required`
//! `reason`, that exactly one member is blamed, and WHICH member that is.
//!
//! Each expectation is TRANSCRIBED — the sentences are written out here, not rendered by the
//! code under test — so the cases state this service's wording independently of what
//! produces it.
//!
//! A child module of `refusal_wording` rather than a suite of its own: it is the same rule
//! about the same answers, and it drives that suite's harness and reads its readers rather
//! than growing a second copy of either.

use serde_json::Value;

use super::{blamed_members, message, reason, FIELD_VALIDATION_FAILED};
use crate::email_contacts::{
    activate, create_ok, emulator, error_code, issued_code, list, send_code, Emulator,
};

/// The modelled `Token` length (`len 7..7`,
/// `smithy_query(query="shape",shape="Token")`), so every code a row submits is one the
/// constraint walk admits and only the stored token can refuse.
const CODE_LEN: usize = 7;

/// The member an activation code arrives through
/// (`ActivateEmailContactRequest$code`).
const CODE_MEMBER: &str = "code";

/// The member a continuation value arrives through
/// (`ListEmailContactsRequest$nextToken`).
const PAGE_TOKEN_MEMBER: &str = "nextToken";

/// How this service names the activation-token resource in the sentence that states the
/// comparison which failed.
const ACTIVATION_TOKEN_TITLE: &str = "Activation Token";

/// What the listing states about a continuation value it did not cut.
const UNISSUED_TOKEN_REQUIREMENT: &str = "is not a pagination token issued by ListEmailContacts";

/// How many contacts a page-token row stocks, so the listing has a walk to resume and the
/// refusal is about the value rather than about an empty store.
const STOCKED_CONTACTS: usize = 3;

/// How one refused request reaches the service: one variant per handler of this service that
/// raises a 400 about a value no modelled constraint covers.
enum Raised {
    /// `ActivateEmailContact` with this well-formed code, against a contact holding an
    /// outstanding token that does not hold it.
    DisagreeingCode(&'static str),
    /// `ListEmailContacts` resuming from this value, which the listing never cut.
    UnissuedPageToken(&'static str),
}

/// One request whose answer must be the single-member envelope: what it varies, and the
/// request itself.
struct Case {
    /// What this row varies, named in every assertion.
    what: &'static str,
    raised: Raised,
}

/// What one row's answer owes: the one member it blames, the sentence its body states, and
/// the sentence the blamed entry states.
struct Expected {
    member: &'static str,
    body: String,
    field: String,
}

/// The rows differ along what the rule generalises over: WHICH operation raised the refusal,
/// which member its answer therefore blames, whether the body sentence repeats the entry's
/// sentence or names the member in front of it, and which value earned it (a code of the
/// modelled length that is not the stored one, and a continuation value that is hex of the
/// wrong length, hex of a plausible length, or no hex at all).
fn table() -> Vec<Case> {
    vec![
        Case {
            what: "an all-digit code of the modelled length that the stored token does not hold",
            raised: Raised::DisagreeingCode("0000000"),
        },
        Case {
            what: "an all-letter code of the modelled length that the stored token does not hold",
            raised: Raised::DisagreeingCode("zzzzzzz"),
        },
        Case {
            what: "a mixed code of the modelled length that the stored token does not hold",
            raised: Raised::DisagreeingCode("abc1234"),
        },
        Case {
            what: "a continuation value that is hex but far too short to be a token",
            raised: Raised::UnissuedPageToken("00"),
        },
        Case {
            what: "a continuation value that is hex of a plausible token's length",
            raised: Raised::UnissuedPageToken(
                "deadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeef",
            ),
        },
        Case {
            what: "a continuation value that is not hex at all",
            raised: Raised::UnissuedPageToken("nottoken"),
        },
    ]
}

/// Drive one row and answer its status, its body, and what that answer owes.
async fn drive(em: &Emulator, index: usize, raised: &Raised) -> (u16, Value, Expected) {
    match raised {
        Raised::DisagreeingCode(code) => {
            assert_eq!(
                code.len(),
                CODE_LEN,
                "a row must submit a code of the modelled length, got {code:?}"
            );
            let name = format!("mismatch-{index}");
            let arn = create_ok(em, &name, &format!("{name}@example.com")).await;
            let (status, body) = send_code(em, &arn).await;
            assert_eq!(
                status, 200,
                "case {code:?}: the send must mint an activation token, got {status} / {body:?}"
            );
            let issued = issued_code(em, &arn).unwrap_or_else(|| {
                panic!("case {code:?}: the send must leave a token outstanding")
            });
            assert_ne!(
                *code, issued,
                "case {code:?}: the row needs a code the store did not issue"
            );

            let stated = format!(
                "Input token did not match stored {ACTIVATION_TOKEN_TITLE} for arn {arn}"
            );
            let (status, body) = activate(em, &arn, code).await;
            (
                status,
                body,
                Expected {
                    member: CODE_MEMBER,
                    // This refusal states the comparison that failed, and what is wrong with
                    // the member is that same fact.
                    body: stated.clone(),
                    field: stated,
                },
            )
        }
        Raised::UnissuedPageToken(token) => {
            for n in 0..STOCKED_CONTACTS {
                let name = format!("listed-{index}-{n}");
                create_ok(em, &name, &format!("{name}@example.com")).await;
            }
            let (status, body) = list(em, &format!("{PAGE_TOKEN_MEMBER}={token}")).await;
            (
                status,
                body,
                Expected {
                    member: PAGE_TOKEN_MEMBER,
                    // This refusal states what is wrong with the member, and its body names
                    // the member in front of it.
                    body: format!("{PAGE_TOKEN_MEMBER} {UNISSUED_TOKEN_REQUIREMENT}"),
                    field: UNISSUED_TOKEN_REQUIREMENT.to_string(),
                },
            )
        }
    }
}

#[tokio::test]
async fn every_handler_raised_400_blames_its_one_member_through_one_envelope() {
    let table = table();
    assert!(
        table.len() >= 6,
        "the table must span both raising operations, got {} rows",
        table.len()
    );

    for (index, case) in table.iter().enumerate() {
        // One account per row: the published per-account email-contact quota bounds how many
        // contacts one account may hold, and these rows are about the answer's shape.
        let em = emulator();
        let (status, body, expected) = drive(&em, index, &case.raised).await;

        assert_eq!(
            status, 400,
            "case {:?}: expected 400, got {status} / {body:?}",
            case.what
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {:?}: expected ValidationException, got {body:?}",
            case.what
        );
        assert_eq!(
            reason(&body),
            FIELD_VALIDATION_FAILED,
            "case {:?}: expected the reason {FIELD_VALIDATION_FAILED:?}, got {body:?}",
            case.what
        );

        let stated = message(&body);
        assert_eq!(
            stated, expected.body,
            "case {:?}: expected {:?}, got {stated:?}",
            case.what, expected.body
        );

        // Exactly ONE member is blamed, it is the member the value arrived through, and the
        // entry states what is wrong with it.
        let blamed = blamed_members(&body);
        let owed = vec![(expected.member.to_string(), expected.field.clone())];
        assert_eq!(
            blamed, owed,
            "case {:?}: expected the blamed members {owed:?}, got {blamed:?}",
            case.what
        );
    }
}
