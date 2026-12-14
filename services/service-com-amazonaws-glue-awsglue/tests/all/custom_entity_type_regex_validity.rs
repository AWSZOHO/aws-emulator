// SPDX-License-Identifier: CC0-1.0

//! `CreateCustomEntityType` over the one thing a custom pattern IS: its `RegexString`.
//!
//! RULE: the member is "a regular expression string that is used for detecting sensitive data
//! in a custom pattern" (`CustomEntityType$RegexString`), so a value that is no regular
//! expression is refused with 400 `InvalidInputException` ("RegexString is not valid") and
//! nothing is stored for it — which a `GetCustomEntityType` for that name, answering the
//! absent-entity refusal, is what proves. A value that IS one is stored exactly as sent and
//! read back.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rows differ along what the rule generalises over: which construct makes a value no
//! expression (an unclosed class, an unclosed group, a quantifier with nothing to repeat, an
//! unbalanced brace quantifier, a dangling escape) and which constructs a value that IS one
//! carries — classes, groups, alternation, anchors, quantifiers, escapes, and the lookaround
//! Glue's own patterns are written with.

use serde_json::json;

use crate::wire::{call, emulator, error_code, error_message, ok};

/// The whole `Message` a `RegexString` that is no regular expression earns.
const REGEX_NOT_VALID: &str = "RegexString is not valid";

/// The `Message` `GetCustomEntityType` answers for a name this account holds no pattern
/// under, which is what a refused create leaves behind: the fixed sentence with the name the
/// read asked for and the account whose namespace holds none under it.
fn not_found(name: &str) -> String {
    format!("An existing Custom Entity Type: {name} cannot be found for Account Id {}", crate::wire::ACCOUNT_ID)
}

/// Values that are no regular expression at all, each for a different reason.
///
/// Every one is within the member's modelled `NameString` (length 1..255, pattern over the
/// printable range), so what refuses it is the rule and not a bound.
const NOT_EXPRESSIONS: [(&str, &str); 6] = [
    ("an unclosed character class", "[0-9"),
    ("an unclosed group", "(abc"),
    ("a group closed but never opened", "abc)"),
    ("a quantifier with nothing to repeat", "*digits"),
    ("a reversed character-class range", "[z-a]"),
    ("a dangling escape", r"\"),
];

/// Values that ARE regular expressions, spanning the constructs a Glue custom pattern is
/// written with — including the lookaround Java's flavour carries, which such patterns use to
/// require context around a match without consuming it.
const EXPRESSIONS: [(&str, &str); 7] = [
    ("a literal", "EMPLOYEE"),
    ("classes and a quantifier", "[0-9]{3}-[0-9]{2}-[0-9]{4}"),
    ("a group and alternation", "(VISA|AMEX)-[0-9]+"),
    ("anchors around the whole value", "^ID-[A-Z]{2}[0-9]{6}$"),
    ("escaped punctuation", r"ACCT\.[0-9]+\-[0-9]+"),
    ("a lookahead", "(?=[0-9]{4})[0-9A-Z]+"),
    ("a negative lookbehind", "(?<!X)[0-9]{9}"),
];

/// A `RegexString` that is no regular expression is refused, and nothing is stored under the
/// name the create asked for.
#[tokio::test]
async fn a_regex_string_that_is_no_expression_is_refused() {
    let router = emulator();
    for (index, (case, regex_string)) in NOT_EXPRESSIONS.iter().enumerate() {
        let name = format!("pattern-{index}");
        let (status, refused) = call(
            &router,
            "CreateCustomEntityType",
            &json!({ "Name": name, "RegexString": regex_string }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: expected 400, got {status} with {refused}"
        );
        assert!(
            error_code(&refused).ends_with("InvalidInputException"),
            "case {case}: expected InvalidInputException, got {} in {refused}",
            error_code(&refused)
        );
        assert_eq!(
            error_message(&refused),
            REGEX_NOT_VALID,
            "case {case}: expected {REGEX_NOT_VALID:?}, got {:?}",
            error_message(&refused)
        );

        // The refused create stored nothing: the read of that name finds no pattern.
        let (status, read) = call(
            &router,
            "GetCustomEntityType",
            &json!({ "Name": name.clone() }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: the refused create must have stored nothing, got {status} with \
             {read}"
        );
        assert!(
            error_code(&read).ends_with("EntityNotFoundException"),
            "case {case}: expected EntityNotFoundException, got {} in {read}",
            error_code(&read)
        );
        assert_eq!(
            error_message(&read),
            not_found(&name),
            "case {case}: expected the absent-pattern wording, got {:?}",
            error_message(&read)
        );
    }
}

/// A `RegexString` that IS a regular expression is stored exactly as sent, whichever
/// constructs it carries, and read back by `GetCustomEntityType`.
#[tokio::test]
async fn a_regex_string_that_is_an_expression_is_stored_as_sent() {
    let router = emulator();
    for (index, (case, regex_string)) in EXPRESSIONS.iter().enumerate() {
        let name = format!("valid-pattern-{index}");
        let created = ok(
            &router,
            "CreateCustomEntityType",
            &json!({
                "Name": name,
                "RegexString": regex_string,
                "ContextWords": ["ssn", "identifier"],
            }),
        )
        .await;
        assert_eq!(
            created["Name"].as_str().unwrap_or_default(),
            name,
            "case {case}: the create must answer the name it stored, got {created}"
        );

        let read = ok(&router, "GetCustomEntityType", &json!({ "Name": name })).await;
        assert_eq!(
            read["RegexString"].as_str().unwrap_or_default(),
            *regex_string,
            "case {case}: the read must report the expression as sent, got {read}"
        );
        assert_eq!(
            read["ContextWords"],
            json!(["ssn", "identifier"]),
            "case {case}: the read must report the context words as sent, got {read}"
        );
    }
}
