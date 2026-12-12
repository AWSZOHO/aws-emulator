// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the UNIT the modelled bound on a refusal's `Message` is counted
//! in.
//!
//! The rule: a modelled `@length` measures a string in CHARACTERS, so the bound every
//! `Message` member of this model declares (`@length(max: 1000)`,
//! `smithy_query(query="shape",shape="ValidationException,AccessDeniedException")`) is held
//! against the message's character count and never against its byte length — a refusal of
//! at most that many characters reaches the caller whole however wide those characters
//! encode, and a longer one is cut to exactly that many characters. It is the same unit
//! every other length bound of this service is read in (the ARN grammars in
//! `state::addressed_arn`, and the constraint boundary that admits a request's members in
//! the first place), so a value a request may carry cannot be quoted back into a sentence
//! this service shortens for a reason the model does not state.
//!
//! The rows span the class the rule generalises over, not one shape of request:
//!
//! * what the quoted value is made of — one-, two-, three- and four-byte characters and a
//!   mix of widths, at the same length in the unit the model measures, so a row whose
//!   message is far past 1000 BYTES sits beside the ASCII row whose message is the same
//!   number of characters;
//! * how long the message it builds is — well inside the bound, exactly ON it, one
//!   character past it, and as far past it as the quoted member's own maximum allows;
//! * which operation answers and which refusal family carries the message —
//!   `CreateIdentitySource`'s `ValidationException` (400) quoting `IamIdentityCenter$Region`
//!   (`@length(max: 1000)`, no `@pattern`, so any UTF-8 of that length is a conforming
//!   value) and `GetApprovalTeam`'s `AccessDeniedException` (403) quoting an
//!   `ApprovalTeamArn` (`@length(20..2048)`, whose pattern puts `aws(-[^:]+)?` in the
//!   partition position and so admits characters outside ASCII).
//!
//! Every request goes over the wire through the `MultiServiceRouter` the harness in
//! `approval_team_lifecycle.rs` mounts, so the route, the URI bindings, the error envelope
//! and the HTTP status are all exercised.

use serde_json::{json, Value};
use service_com_amazonaws_mpa_awsfluffycoreservice::state;

use crate::approval_team_lifecycle::{encode_label, error_code, text, Harness, REGION};

/// Every `Message` member of every error this model declares is `@length(max: 1000)`.
const MAX_MESSAGE: usize = 1000;

/// `IamIdentityCenter$Region` is `@length(max: 1000)` with no `@pattern`, so this is the
/// longest value a conforming request may carry there, in characters.
const MAX_REGION: usize = 1000;

/// `ApprovalTeamArn` is `@length(min: 20, max: 2048)`, in characters.
const MAX_TEAM_ARN: usize = 2048;

/// An account that is not the caller's, so an ARN naming it crosses the account boundary.
const FOREIGN_ACCOUNT: &str = "999999999999";

/// The character widths the rows span: a label and a filler whose characters are that
/// many bytes each in UTF-8.
const FILLERS: [(&str, &str); 5] = [
    ("one-byte characters", "a"),
    ("two-byte characters", "é"),
    ("three-byte characters", "✓"),
    ("four-byte characters", "𝄞"),
    ("a mix of widths", "aé✓𝄞"),
];

/// `filler` repeated until it is `characters` characters long.
fn filled(filler: &str, characters: usize) -> String {
    let value: String = filler.chars().cycle().take(characters).collect();
    assert_eq!(
        value.chars().count(),
        characters,
        "the filler {filler:?} built {} characters rather than {characters}",
        value.chars().count()
    );
    value
}

/// The sentence the Region rule words before the bound is applied. The wording is part of
/// the contract, so it is written out here rather than read back from the service.
fn invalid_region_sentence(region: &str) -> String {
    format!("Region {region:?} is not an Amazon Web Services Region.")
}

/// The clause of that sentence that names the RULE the request broke — the part a cut
/// taken off the tail drops.
const INVALID_REGION_CLAUSE: &str = " is not an Amazon Web Services Region.";

/// The sentence the account boundary words before the bound is applied, for an
/// `ApprovalTeamArn` outside the caller's account.
fn cross_account_sentence(action: &str, arn: &str) -> String {
    format!(
        "User: {} is not authorized to perform: mpa:{action} on resource: {arn} because no \
         resource-based policy allows the mpa:{action} action",
        state::caller_identity_arn()
    )
}

/// `full` as the bound leaves it: the whole sentence when it is inside the bound in
/// CHARACTERS, and its first [`MAX_MESSAGE`] characters when it is not.
fn bounded(full: &str) -> String {
    full.chars().take(MAX_MESSAGE).collect()
}

/// `POST /identity-sources` with `region` as the IAM Identity Center instance's Region.
/// The instance ARN is the one `IdcInstanceArn`'s pattern admits, so the only thing a row
/// varies is the Region.
async fn create_identity_source(harness: &Harness, region: &str) -> (u16, Value) {
    harness
        .call(
            "POST",
            "/identity-sources",
            Some(json!({
                "IdentitySourceParameters": {
                    "IamIdentityCenter": {
                        "InstanceArn": "arn:aws:sso:::instance/ssoins-1234567890abcdef",
                        "Region": region,
                    }
                }
            })),
        )
        .await
}

/// An approval-team ARN of exactly `characters` characters in `account`, its partition
/// padded with `filler`: `ApprovalTeamArn`'s pattern puts `aws(-[^:]+)?` there, so after
/// `aws-` any run of non-colon characters is one the member admits.
fn team_arn_of(account: &str, filler: &str, characters: usize) -> String {
    let prefix = "arn:aws-";
    let suffix = format!(":mpa:{REGION}:{account}:approval-team/t");
    let fixed = prefix.chars().count() + suffix.chars().count();
    let arn = format!("{prefix}{}{suffix}", filled(filler, characters - fixed));
    assert_eq!(
        arn.chars().count(),
        characters,
        "the ARN built for {characters} characters holds {}",
        arn.chars().count()
    );
    arn
}

/// One row of the Region table: the value the request carries as the Region, and whether
/// the sentence it builds is inside the bound.
struct RegionRow {
    case: String,
    region: String,
}

/// The Region table: each width at a length well inside the bound, at the length that
/// lands the sentence exactly ON the bound, one character past it, and at the member's own
/// published maximum.
fn region_rows() -> Vec<RegionRow> {
    // How many characters of the sentence are not the value, derived from the wording
    // rather than written out, so the rows either side of the bound cannot drift from it.
    let overhead = invalid_region_sentence("").chars().count();
    let on_the_bound = MAX_MESSAGE - overhead;
    assert!(
        on_the_bound < MAX_REGION,
        "a value landing the refusal on the bound ({on_the_bound} characters) must itself fit \
         Region's maximum of {MAX_REGION}"
    );

    let mut rows = Vec::new();
    for (width, filler) in FILLERS {
        for (length_case, characters) in [
            ("well inside the bound", 500),
            ("landing the refusal exactly on the bound", on_the_bound),
            ("landing the refusal one character past the bound", on_the_bound + 1),
            ("at Region's own maximum", MAX_REGION),
        ] {
            rows.push(RegionRow {
                case: format!("a Region of {width} {length_case}"),
                region: filled(filler, characters),
            });
        }
    }
    rows
}

/// A Region that names no Amazon Web Services Region is refused with the whole sentence —
/// the value AND the clause naming the rule it broke — whenever that sentence is inside
/// `ValidationException$Message`'s bound in CHARACTERS, however many bytes those
/// characters take; a sentence past the bound is cut to exactly the bound's many
/// characters.
#[tokio::test]
async fn a_region_refusal_is_held_to_its_message_bound_in_characters() {
    let mut cut = 0_usize;
    let mut uncut_past_the_bound_in_bytes = 0_usize;

    for RegionRow { case, region } in region_rows() {
        // A store of its own per row, so what one row does cannot carry into the next.
        let harness = Harness::new();
        let (status, body) = create_identity_source(&harness, &region).await;

        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for a Region of {} character(s), got {status} \
             with {body:?}",
            region.chars().count()
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected error code ValidationException, got {body:?}"
        );

        let message = text(&body, "Message");
        let full = invalid_region_sentence(&region);
        let expected = bounded(&full);
        assert_eq!(
            message, expected,
            "case {case:?}: expected the refusal {expected:?}, got {message:?}"
        );
        assert!(
            message.chars().count() <= MAX_MESSAGE,
            "case {case:?}: the refusal is {} characters, past the modelled bound of \
             {MAX_MESSAGE}",
            message.chars().count()
        );

        if full.chars().count() <= MAX_MESSAGE {
            // Inside the bound the whole sentence reaches the caller, including the clause
            // that states what was wrong with the request.
            assert_eq!(
                message, full,
                "case {case:?}: a sentence of {} characters, inside the bound, was cut to \
                 {message:?}",
                full.chars().count()
            );
            assert!(
                message.ends_with(INVALID_REGION_CLAUSE),
                "case {case:?}: the clause naming the rule did not reach the caller: \
                 {message:?}"
            );
            if full.len() > MAX_MESSAGE {
                uncut_past_the_bound_in_bytes += 1;
            }
        } else {
            cut += 1;
            assert_eq!(
                message.chars().count(),
                MAX_MESSAGE,
                "case {case:?}: the cut gave up more than the bound asks: {} characters for a \
                 bound of {MAX_MESSAGE}",
                message.chars().count()
            );
        }
    }

    // The table says something about the UNIT only if some row's message is inside the
    // bound in characters while past it in bytes, which is what the wider fillers are for.
    assert!(
        uncut_past_the_bound_in_bytes > 0,
        "no row carried a refusal inside the bound in characters and past it in bytes, so \
         the table says nothing about the unit"
    );
    assert!(
        cut > 0,
        "no row carried a refusal past the bound, so the table does not test the cut"
    );
}

/// Two requests the model measures as the same length are answered with messages of the
/// same length: whatever a conforming value is made of, the sentence quoting it is held to
/// the same number of characters, so one caller is never told less than another for
/// spelling the same-length value outside ASCII.
#[tokio::test]
async fn refusals_quoting_values_of_equal_character_length_carry_messages_of_equal_length() {
    for characters in [500, MAX_REGION] {
        let mut lengths = Vec::new();
        for (width, filler) in FILLERS {
            let harness = Harness::new();
            let region = filled(filler, characters);
            let (status, body) = create_identity_source(&harness, &region).await;
            let case = format!("a Region of {characters} {width}");
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with {body:?}"
            );
            lengths.push((case, text(&body, "Message").chars().count()));
        }
        let (first_case, first) = lengths[0].clone();
        for (case, length) in &lengths {
            assert_eq!(
                *length, first,
                "case {case:?}: the refusal is {length} characters while {first_case:?} is \
                 {first}, although both values are {characters} characters"
            );
        }
    }
}

/// The same rule on another refusal family, from another operation: the account boundary's
/// 403 quotes the `ApprovalTeamArn` the request carried, and an ARN inside its own
/// `@length(max: 2048)` in characters is quoted into a message held to 1000 CHARACTERS —
/// not to 1000 bytes, which would leave a caller quoting a multibyte ARN a quarter of the
/// sentence.
#[tokio::test]
async fn the_account_boundary_refusal_is_held_to_the_same_bound_in_characters() {
    let harness = Harness::new();

    for (width, filler) in FILLERS {
        for (length_case, characters) in [("at its own maximum", MAX_TEAM_ARN), ("of 1200", 1200)] {
            let case = format!("a team ARN of {width} {length_case} in another account");
            let arn = team_arn_of(FOREIGN_ACCOUNT, filler, characters);
            let (status, body) = harness
                .call("GET", &format!("/approval-teams/{}", encode_label(&arn)), None)
                .await;

            assert_eq!(
                status, 403,
                "case {case:?}: expected the boundary's HTTP 403, got {status} with {body:?}"
            );
            assert_eq!(
                error_code(&body),
                "AccessDeniedException",
                "case {case:?}: expected error code AccessDeniedException, got {body:?}"
            );

            let message = text(&body, "Message");
            let full = cross_account_sentence("GetApprovalTeam", &arn);
            assert_eq!(
                message,
                bounded(&full),
                "case {case:?}: expected the sentence cut to {MAX_MESSAGE} characters, got \
                 {message:?}"
            );
            assert_eq!(
                message.chars().count(),
                MAX_MESSAGE,
                "case {case:?}: a sentence quoting a {characters}-character ARN must fill the \
                 {MAX_MESSAGE}-character bound, got {} characters",
                message.chars().count()
            );
        }
    }
}
