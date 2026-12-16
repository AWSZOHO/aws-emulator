// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the attributes a rule-based matching rule may be built from.
//!
//! The rule under test: a `MatchingRule` is a list of the profile attributes that must
//! agree, and the attributes one can be built from are the published set — "You can choose
//! from the following attributes to build the matching Rule"
//! (`smithy_query(query="doc", shape="MatchingRule")`), which lists `AccountNumber`, the
//! members of `Address`, `BirthDate`, `BusinessName`, `EmailAddress`, `FirstName`,
//! `Gender`, `LastName`, `MiddleName`, `PhoneNumber` and "[a]ny customized profile
//! attributes that start with the `Attributes`". An attribute outside that set names
//! nothing the matching could compare, so every operation that takes a
//! `RuleBasedMatchingRequest` refuses the configuration with `BadRequestException` (400)
//! and writes nothing: the domain is not created, and an existing domain keeps the
//! configuration it already had.
//!
//! Every case goes through the real router, so what is asserted is the wire behaviour a
//! client sees. The HTTP plumbing and the create helpers are this crate's one test
//! harness, in `tests/all/domain_profile_lifecycle.rs`.

use serde_json::{json, Value};

use service_com_amazonaws_customerprofiles_customerprofiles_20200815::state::MATCHING_ATTRIBUTES;

use crate::domain_profile_lifecycle::{error_code, error_message, Emulator};

/// The sentence an unsupported attribute is refused with: the service's fixed text, whose
/// one variable part is the attribute the request named, as the request wrote it.
fn invalid_rule_message(attribute: &str) -> String {
    format!("Invalid Rule: ({attribute}) is not a valid rule based matching attribute")
}

/// `CreateDomain` over the wire: `POST /domains/{DomainName}`, with the rule-based matching
/// configuration under test.
async fn create_domain(emulator: &Emulator, domain: &str, rule_based: Value) -> (u16, Value) {
    emulator
        .post(
            &format!("/domains/{domain}"),
            json!({ "DefaultExpirationDays": 90, "RuleBasedMatching": rule_based }),
        )
        .await
}

/// `UpdateDomain` over the wire: `PUT /domains/{DomainName}`.
async fn update_domain(emulator: &Emulator, domain: &str, rule_based: Value) -> (u16, Value) {
    emulator
        .send(
            "PUT",
            &format!("/domains/{domain}"),
            Some(json!({ "RuleBasedMatching": rule_based })),
        )
        .await
}

/// `GetDomain` over the wire: `GET /domains/{DomainName}`.
async fn get_domain(emulator: &Emulator, domain: &str) -> (u16, Value) {
    emulator.send("GET", &format!("/domains/{domain}"), None).await
}

/// A rule-based matching configuration whose rules are the given attribute lists.
fn rule_based(rules: &[&[&str]]) -> Value {
    let matching_rules: Vec<Value> = rules.iter().map(|rule| json!({ "Rule": rule })).collect();
    json!({ "Enabled": true, "MatchingRules": matching_rules })
}

/// RULE: every attribute of the published set is accepted, and the configuration reads back
/// as the request stated it.
#[tokio::test]
async fn every_published_matching_attribute_is_accepted() {
    let emulator = Emulator::new();

    // Each catalogued attribute on its own, plus a custom profile attribute and a rule
    // naming several attributes at once — the forms the published list admits.
    let mut rows: Vec<(String, Vec<Vec<String>>)> = MATCHING_ATTRIBUTES
        .iter()
        .map(|attribute| {
            (
                (*attribute).to_string(),
                vec![vec![(*attribute).to_string()]],
            )
        })
        .collect();
    rows.push((
        "a custom profile attribute".to_string(),
        vec![vec!["Attributes.loyalty_tier".to_string()]],
    ));
    rows.push((
        "several rule levels over several attributes".to_string(),
        vec![
            vec!["EmailAddress".to_string()],
            vec!["FirstName".to_string(), "LastName".to_string()],
            vec![
                "Address.City".to_string(),
                "Attributes.loyalty_tier".to_string(),
            ],
        ],
    ));

    for (index, (case, rules)) in rows.into_iter().enumerate() {
        let matching_rules: Vec<Value> = rules
            .iter()
            .map(|rule| json!({ "Rule": rule.clone() }))
            .collect();
        let configuration = json!({ "Enabled": true, "MatchingRules": matching_rules.clone() });
        let domain = format!("validdom{index}");
        let (status, created) = create_domain(&emulator, &domain, configuration).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateDomain 200, got {status} {created:?}"
        );
        assert_eq!(
            created.pointer("/RuleBasedMatching/MatchingRules"),
            Some(&json!(matching_rules)),
            "case {case:?}: expected the configuration to read back as stated, \
             got {created:?}"
        );
        let (status, read) = get_domain(&emulator, &domain).await;
        assert_eq!(
            (status, read.pointer("/RuleBasedMatching/MatchingRules")),
            (200, Some(&json!(matching_rules))),
            "case {case:?}: expected GetDomain to report the stored rules, got {read:?}"
        );
    }
}

/// RULE: an attribute outside the published set is refused with 400 and the service's
/// sentence, and nothing is created.
#[tokio::test]
async fn an_unsupported_matching_attribute_is_refused_and_creates_nothing() {
    let emulator = Emulator::new();

    // The rows differ along HOW the attribute falls outside the set: a sub-type of a
    // published type that the rule may not name (the selector is where those are chosen),
    // a member spelled as the profile declares it rather than as the rule names it, a
    // misspelling, a name that is only a prefix of the custom-attribute form, an empty
    // custom-attribute name, and a published attribute whose case differs.
    let rows: Vec<(&str, Vec<&[&str]>, &str)> = vec![
        (
            "a sub-type of a published attribute type",
            vec![&["EmailAddress.Personal"]],
            "EmailAddress.Personal",
        ),
        (
            "a profile member that is not a rule attribute",
            vec![&["BusinessEmailAddress"]],
            "BusinessEmailAddress",
        ),
        (
            "an address member the list does not name",
            vec![&["Address.Address1"]],
            "Address.Address1",
        ),
        (
            "a misspelled published attribute",
            vec![&["LastNam"]],
            "LastNam",
        ),
        (
            "the custom-attribute prefix with no attribute named",
            vec![&["Attributes."]],
            "Attributes.",
        ),
        (
            "the custom-attribute prefix without its separator",
            vec![&["Attributes"]],
            "Attributes",
        ),
        (
            "a published attribute in another case",
            vec![&["lastname"]],
            "lastname",
        ),
        (
            "the unsupported attribute in a later rule level",
            vec![&["EmailAddress"], &["FirstName", "Gender.Identity"]],
            "Gender.Identity",
        ),
        (
            "the FIRST unsupported attribute of several",
            vec![&["PhoneNumber", "Phone.Mobile"], &["Nickname"]],
            "Phone.Mobile",
        ),
    ];

    for (index, (case, rules, offending)) in rows.into_iter().enumerate() {
        let domain = format!("invaliddom{index}");
        let (status, refused) = create_domain(&emulator, &domain, rule_based(&rules)).await;
        assert_eq!(
            (status, error_code(&refused)),
            (400, "BadRequestException"),
            "case {case:?}: expected CreateDomain 400 BadRequestException, \
             got {status} {refused:?}"
        );
        let expected = invalid_rule_message(offending);
        assert_eq!(
            error_message(&refused),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            error_message(&refused)
        );

        // Nothing was written: the domain the refused create named does not exist.
        let (status, read) = get_domain(&emulator, &domain).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected the refused create to store no domain, \
             got {status} {read:?}"
        );
    }
}

/// RULE: the same set decides an UPDATE, which leaves the stored configuration alone when
/// it refuses.
#[tokio::test]
async fn an_update_is_refused_for_the_same_attributes_and_writes_nothing() {
    let emulator = Emulator::new();
    let accepted = rule_based(&[&["EmailAddress"], &["Attributes.loyalty_tier"]]);
    let (status, created) = create_domain(&emulator, "updatedom", accepted.clone()).await;
    assert_eq!(
        status, 200,
        "setup: expected CreateDomain 200, got {status} {created:?}"
    );
    let stored = created
        .pointer("/RuleBasedMatching/MatchingRules")
        .cloned()
        .unwrap_or(Value::Null);

    for (case, rules, offending) in [
        (
            "a sub-type of a published attribute type",
            vec![&["EmailAddress.Personal"] as &[&str]],
            "EmailAddress.Personal",
        ),
        (
            "an attribute no profile member carries",
            vec![&["Nickname"] as &[&str]],
            "Nickname",
        ),
    ] {
        let (status, refused) = update_domain(&emulator, "updatedom", rule_based(&rules)).await;
        assert_eq!(
            (status, error_code(&refused)),
            (400, "BadRequestException"),
            "case {case:?}: expected UpdateDomain 400 BadRequestException, \
             got {status} {refused:?}"
        );
        let expected = invalid_rule_message(offending);
        assert_eq!(
            error_message(&refused),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            error_message(&refused)
        );

        // The domain kept the configuration it already had.
        let (status, read) = get_domain(&emulator, "updatedom").await;
        assert_eq!(
            (status, read.pointer("/RuleBasedMatching/MatchingRules")),
            (200, Some(&stored)),
            "case {case:?}: expected the stored rules to be untouched, got {read:?}"
        );
    }

    // An update whose attributes are all published replaces the configuration.
    let replacement = rule_based(&[&["AccountNumber", "BirthDate"]]);
    let (status, updated) = update_domain(&emulator, "updatedom", replacement).await;
    assert_eq!(
        status, 200,
        "case \"a published replacement\": expected UpdateDomain 200, got {status} {updated:?}"
    );
    assert_eq!(
        updated.pointer("/RuleBasedMatching/MatchingRules"),
        Some(&json!([{ "Rule": ["AccountNumber", "BirthDate"] }])),
        "case \"a published replacement\": expected the new rules to be stored, \
         got {updated:?}"
    );
}
