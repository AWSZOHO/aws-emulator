// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the MATCH GROUPS of a domain: `GetSimilarProfiles` and the listing
//! of the rule-based matches beside it.
//!
//! The rule under test: a match group is the set of the domain's profiles the matching it is
//! configured with holds to be one customer — for rule-based matching, the profiles that
//! agree on every attribute of one of the domain's `MatchingRules`, reported with the lowest
//! rule level that put them together — and `GetSimilarProfiles` answers with the group the
//! `ProfileId` or `MatchId` the request names belongs to, computed from the profiles the
//! domain holds at that instant. A `SearchKey` that is not exactly one of those two keys is
//! refused, including one differing from a key only in case.
//!
//! Each rule is asserted over a SET of inputs — which attributes a rule names, how many
//! levels it has, how a value is written, which sub-types are compared, whether the rule is
//! configured at all — rather than for one recorded request. Every case goes through the real
//! router, so what is asserted is the wire behaviour a client sees. The HTTP plumbing and the
//! create helpers are this crate's one test harness, in `tests/all/domain_profile_lifecycle.rs`.

use serde_json::{json, Value};

use crate::domain_profile_lifecycle::{error_code, error_message, Emulator};

/// The match type whose groups the domain's own `MatchingRules` describe.
const RULE_BASED: &str = "RULE_BASED_MATCHING";

/// How long a poll for a group the clock still owes waits between two reads. The rule the
/// group comes from is built after a span the service measures, so the test looks again
/// rather than sleeping that span out.
const POLL_EVERY: std::time::Duration = std::time::Duration::from_millis(25);

/// The longest such a poll waits: far longer than any span this service measures a
/// clock-owed transition in, so a loaded or slow host has generous room, while a poll that
/// never settles still ends.
const POLL_BUDGET: std::time::Duration = std::time::Duration::from_secs(120);

/// `CreateDomain` with a rule-based matching configuration, asserting it succeeded.
async fn create_matching_domain(emulator: &Emulator, domain: &str, rule_based: Value) {
    let (status, body) = emulator
        .post(
            &format!("/domains/{domain}"),
            json!({ "DefaultExpirationDays": 90, "RuleBasedMatching": rule_based }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {domain:?}: expected CreateDomain 200, got {status} {body:?}"
    );
}

/// `GetSimilarProfiles` over the wire: `POST /domains/{DomainName}/matches`.
async fn similar(emulator: &Emulator, domain: &str, body: Value, query: &str) -> (u16, Value) {
    emulator
        .post(&format!("/domains/{domain}/matches{query}"), body)
        .await
}

/// The group `search_value` names under `search_key`, asserting the read succeeded.
async fn group_of(emulator: &Emulator, domain: &str, search_key: &str, search_value: &str) -> Value {
    let (status, body) = similar(
        emulator,
        domain,
        json!({
            "MatchType": RULE_BASED,
            "SearchKey": search_key,
            "SearchValue": search_value,
        }),
        "",
    )
    .await;
    assert_eq!(
        status, 200,
        "case {search_key}={search_value}: expected 200, got {status} {body:?}"
    );
    body
}

/// The `ProfileIds` a group answer carries, ascending.
fn members(body: &Value) -> Vec<String> {
    let mut ids: Vec<String> = body
        .get("ProfileIds")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|id| id.as_str().unwrap_or_default().to_string())
        .collect();
    ids.sort();
    ids
}

/// The `MatchId` a group answer names, or the empty string when it names none.
fn match_id(body: &Value) -> String {
    body.get("MatchId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// `ListRuleBasedMatches` over the wire:
/// `GET /domains/{DomainName}/profiles/ruleBasedMatches`.
async fn rule_based_matches(emulator: &Emulator, domain: &str, query: &str) -> (u16, Value) {
    emulator
        .send(
            "GET",
            &format!("/domains/{domain}/profiles/ruleBasedMatches{query}"),
            None,
        )
        .await
}

/// The `MatchIds` a listing reports, ascending.
fn listed_match_ids(body: &Value) -> Vec<String> {
    let mut ids: Vec<String> = body
        .get("MatchIds")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|id| id.as_str().unwrap_or_default().to_string())
        .collect();
    ids.sort();
    ids
}

/// Two profile ids, sorted — the form a group's membership is compared in.
fn pair(first: &str, second: &str) -> Vec<String> {
    let mut ids = vec![first.to_string(), second.to_string()];
    ids.sort();
    ids
}

/// A group is the profiles that agree on every attribute of one of the domain's rules, and
/// it reports the lowest rule level that put them together — over a table spanning a rule on
/// one attribute, a rule on two name attributes, a rule on an address member and a date, and
/// a profile nothing matches.
#[tokio::test]
async fn a_group_is_the_profiles_that_agree_on_every_attribute_of_a_rule() {
    let emulator = Emulator::new();
    // The attributes a rule may be built from are the ones `MatchingRule` documents
    // (`smithy_query(query="doc", shape="MatchingRule")`): the rules below span an email
    // address, two name members, and an address member beside a birth date.
    create_matching_domain(
        &emulator,
        "rbmdom",
        json!({
            "Enabled": true,
            "MatchingRules": [
                { "Rule": ["EmailAddress"] },
                { "Rule": ["FirstName", "LastName"] },
                { "Rule": ["Address.City", "BirthDate"] },
            ],
        }),
    )
    .await;

    let ada = emulator
        .create_profile(
            "rbmdom",
            json!({
                "EmailAddress": "ada@example.com",
                "FirstName": "Ada",
                "LastName": "Lovelace",
            }),
        )
        .await;
    let augusta = emulator
        .create_profile(
            "rbmdom",
            json!({ "EmailAddress": "ada@example.com", "FirstName": "Augusta" }),
        )
        .await;
    let grace = emulator
        .create_profile(
            "rbmdom",
            json!({
                "EmailAddress": "grace@example.com",
                "FirstName": "Grace",
                "LastName": "Hopper",
            }),
        )
        .await;
    let hopper = emulator
        .create_profile(
            "rbmdom",
            json!({
                "EmailAddress": "ghopper@example.com",
                "FirstName": "Grace",
                "LastName": "Hopper",
            }),
        )
        .await;
    let katherine = emulator
        .create_profile(
            "rbmdom",
            json!({ "BirthDate": "1918-08-26", "Address": { "City": "Hampton" } }),
        )
        .await;
    let johnson = emulator
        .create_profile(
            "rbmdom",
            json!({
                "BirthDate": "1918-08-26",
                "Address": { "City": "Hampton" },
                "FirstName": "Katherine",
            }),
        )
        .await;
    let alone = emulator
        .create_profile(
            "rbmdom",
            json!({
                "EmailAddress": "solo@example.com",
                "FirstName": "Solo",
                "LastName": "Only",
                "BirthDate": "2000-01-01",
                "Address": { "City": "Nowhere" },
            }),
        )
        .await;

    // (case, the profile the group is read by, its members, the rule level it matched on)
    let rows: Vec<(&str, &str, Vec<String>, Option<i64>)> = vec![
        (
            "two profiles sharing the email address of the first rule",
            &ada,
            pair(&ada, &augusta),
            Some(1),
        ),
        (
            "the same group read by its other member",
            &augusta,
            pair(&ada, &augusta),
            Some(1),
        ),
        (
            "two profiles sharing both name attributes of the second rule",
            &grace,
            pair(&grace, &hopper),
            Some(2),
        ),
        (
            "two profiles sharing the city and birth date of the third rule",
            &katherine,
            pair(&johnson, &katherine),
            Some(3),
        ),
        (
            "a profile that agrees with nobody on any rule",
            &alone,
            Vec::new(),
            None,
        ),
    ];

    for (case, profile_id, expected, level) in rows {
        let body = group_of(&emulator, "rbmdom", "ProfileId", profile_id).await;
        assert_eq!(
            members(&body),
            expected,
            "case {case:?}: expected the group {expected:?}, got {:?}",
            members(&body)
        );
        assert_eq!(
            body.get("RuleLevel").and_then(Value::as_i64),
            level,
            "case {case:?}: expected RuleLevel {level:?}, got {body:?}"
        );
        assert_eq!(
            body.get("MatchType").and_then(Value::as_str),
            Some(RULE_BASED),
            "case {case:?}: the answer must report the match type it was read for, got {body:?}"
        );
        assert!(
            body.get("ConfidenceScore").is_none(),
            "case {case:?}: a rule-based group reports no confidence score, got {body:?}"
        );
        assert_eq!(
            match_id(&body).is_empty(),
            expected.is_empty(),
            "case {case:?}: a group names a MatchId and a non-group names none, got {body:?}"
        );
    }

    // The id a group is named by addresses that same group, and a second read of it reports
    // the same id: the group is derived from the profiles the domain holds, so reading it
    // changes nothing a later caller sees.
    let by_profile = group_of(&emulator, "rbmdom", "ProfileId", &ada).await;
    let by_match = group_of(&emulator, "rbmdom", "MatchId", &match_id(&by_profile)).await;
    assert_eq!(
        (members(&by_match), match_id(&by_match)),
        (members(&by_profile), match_id(&by_profile)),
        "the group read by its MatchId must be the group read by a member's ProfileId, got \
         {by_match:?} against {by_profile:?}"
    );

    // Every group of the domain is listed, and nothing else: the three pairs above.
    let (status, body) = rule_based_matches(&emulator, "rbmdom", "").await;
    assert_eq!(status, 200, "ListRuleBasedMatches: got {status} {body:?}");
    let mut expected = vec![
        match_id(&by_profile),
        match_id(&group_of(&emulator, "rbmdom", "ProfileId", &grace).await),
        match_id(&group_of(&emulator, "rbmdom", "ProfileId", &katherine).await),
    ];
    expected.sort();
    assert_eq!(
        listed_match_ids(&body),
        expected,
        "expected the listing to report every group of the domain once, got {:?}",
        listed_match_ids(&body)
    );
}

/// A group is addressed by `ProfileId` or `MatchId`, spelled exactly as the members an
/// answer reports them under, and by nothing else — over a table spanning both keys, the
/// profile search key of the same name, and names differing from a key only in case,
/// including the lower-camel form the operation's prose names them in.
#[tokio::test]
async fn only_a_documented_search_key_addresses_a_group() {
    let emulator = Emulator::new();
    create_matching_domain(
        &emulator,
        "keydom",
        json!({ "Enabled": true, "MatchingRules": [{ "Rule": ["EmailAddress"] }] }),
    )
    .await;
    let first = emulator
        .create_profile("keydom", json!({ "EmailAddress": "pair@example.com" }))
        .await;
    let second = emulator
        .create_profile("keydom", json!({ "EmailAddress": "pair@example.com" }))
        .await;
    let group = group_of(&emulator, "keydom", "ProfileId", &first).await;
    let group_id = match_id(&group);

    // (case, the key, the value it is written with)
    let accepted: Vec<(&str, &str, &str)> = vec![
        ("the profile key on one member of the group", "ProfileId", &first),
        ("the profile key on the other member", "ProfileId", &second),
        ("the match key on the group's own id", "MatchId", &group_id),
    ];
    for (case, key, value) in accepted {
        let body = group_of(&emulator, "keydom", key, value).await;
        assert_eq!(
            members(&body),
            pair(&first, &second),
            "case {case:?} ({key}): expected the group {:?}, got {:?}",
            pair(&first, &second),
            members(&body)
        );
    }

    let refused: Vec<(&str, &str, &str)> = vec![
        ("the profile search key of the same name", "_profileId", &first),
        ("the profile key in lower camel case", "profileId", &first),
        ("the profile key in lower case", "profileid", &first),
        ("the profile key in upper case", "PROFILEID", &first),
        ("the profile key with its id capitalised", "ProfileID", &first),
        ("the match key in lower camel case", "matchId", &group_id),
        ("the match key in lower case", "matchid", &group_id),
        ("the match key in upper case", "MATCHID", &group_id),
        ("the match key with an underscore", "_matchId", &group_id),
        ("a profile attribute name", "EmailAddress", "pair@example.com"),
        ("a predefined profile search key", "_email", "pair@example.com"),
        ("a key with trailing whitespace", "ProfileId ", &first),
    ];
    for (case, key, value) in refused {
        let (status, body) = similar(
            &emulator,
            "keydom",
            json!({ "MatchType": RULE_BASED, "SearchKey": key, "SearchValue": value }),
            "",
        )
        .await;
        assert_eq!(
            (status, error_code(&body)),
            (400, "BadRequestException"),
            "case {case:?} ({key}): expected 400 BadRequestException, got {status} {body:?}"
        );
        assert_eq!(
            error_message(&body),
            "GetSimilarProfiles failed due to invalid input",
            "case {case:?} ({key}): expected the service's wording, got {:?}",
            error_message(&body)
        );
    }

    // The refusals wrote nothing: the group is exactly what it was.
    let after = group_of(&emulator, "keydom", "ProfileId", &first).await;
    assert_eq!(
        (members(&after), match_id(&after)),
        (members(&group), group_id.clone()),
        "after the refusals: expected the group to read as before, got {after:?}"
    );
}

/// The search key is read the same way whatever matching the request asks for: under either
/// `MatchType` the exact key is answered and a key differing from it only in case is refused,
/// so no match type turns the key into something the read ignores.
#[tokio::test]
async fn the_search_key_is_read_the_same_way_under_either_match_type() {
    let emulator = Emulator::new();
    create_matching_domain(
        &emulator,
        "bothdom",
        json!({ "Enabled": true, "MatchingRules": [{ "Rule": ["EmailAddress"] }] }),
    )
    .await;
    let profile_id = emulator
        .create_profile("bothdom", json!({ "EmailAddress": "both@example.com" }))
        .await;

    // Both modelled match types (`smithy_query(query="shape", shape="MatchType")`), each with
    // the key as the API spells it and the same key differing only in case.
    for match_type in [RULE_BASED, "ML_BASED_MATCHING"] {
        for (case, key, expected) in [
            ("the key as the API spells it", "ProfileId", 200),
            ("the key in lower camel case", "profileId", 400),
            ("the key in upper case", "PROFILEID", 400),
        ] {
            let (status, body) = similar(
                &emulator,
                "bothdom",
                json!({
                    "MatchType": match_type,
                    "SearchKey": key,
                    "SearchValue": profile_id.clone(),
                }),
                "",
            )
            .await;
            assert_eq!(
                status, expected,
                "case {case:?} ({match_type}, {key}): expected {expected}, got {status} {body:?}"
            );
            if expected == 400 {
                assert_eq!(
                    (error_code(&body), error_message(&body)),
                    (
                        "BadRequestException",
                        "GetSimilarProfiles failed due to invalid input"
                    ),
                    "case {case:?} ({match_type}, {key}): expected the service's refusal, got \
                     {body:?}"
                );
            }
        }
    }
}

/// What a rule compares is the value as the matching reads it, and the sub-types the domain's
/// `AttributeTypesSelector` selects: a telephone number is compared without the punctuation a
/// number is grouped with, and one attribute type is compared ACROSS its sub-types only under
/// `MANY_TO_MANY`.
#[tokio::test]
async fn a_rule_compares_the_values_the_configuration_says_it_compares() {
    let emulator = Emulator::new();
    create_matching_domain(
        &emulator,
        "phonedom",
        json!({ "Enabled": true, "MatchingRules": [{ "Rule": ["PhoneNumber"] }] }),
    )
    .await;
    let written = emulator
        .create_profile("phonedom", json!({ "PhoneNumber": "+1 (555) 0100" }))
        .await;
    let digits = emulator
        .create_profile("phonedom", json!({ "PhoneNumber": "15550100" }))
        .await;
    let other = emulator
        .create_profile("phonedom", json!({ "PhoneNumber": "+1 (555) 0199" }))
        .await;
    let body = group_of(&emulator, "phonedom", "ProfileId", &written).await;
    assert_eq!(
        members(&body),
        pair(&written, &digits),
        "two writings of one number are one number: expected {:?}, got {:?}",
        pair(&written, &digits),
        members(&body)
    );
    let body = group_of(&emulator, "phonedom", "ProfileId", &other).await;
    assert!(
        members(&body).is_empty(),
        "another number is another customer: expected no group, got {:?}",
        members(&body)
    );

    // The same two profiles, one carrying its address in the standard email member and the
    // other in the business one, under each attribute matching model.
    for (case, model, grouped) in [
        ("sub-types compared to each other", "MANY_TO_MANY", true),
        ("sub-types compared only to themselves", "ONE_TO_ONE", false),
    ] {
        let domain = format!("email{}", model.to_lowercase().replace('_', ""));
        create_matching_domain(
            &emulator,
            &domain,
            json!({
                "Enabled": true,
                "MatchingRules": [{ "Rule": ["EmailAddress"] }],
                "AttributeTypesSelector": {
                    "AttributeMatchingModel": model,
                    "EmailAddress": ["EmailAddress", "BusinessEmailAddress"],
                },
            }),
        )
        .await;
        let standard = emulator
            .create_profile(&domain, json!({ "EmailAddress": "both@example.com" }))
            .await;
        let business = emulator
            .create_profile(&domain, json!({ "BusinessEmailAddress": "both@example.com" }))
            .await;
        let body = group_of(&emulator, &domain, "ProfileId", &standard).await;
        let expected = if grouped {
            pair(&standard, &business)
        } else {
            Vec::new()
        };
        assert_eq!(
            members(&body),
            expected,
            "case {case:?}: expected the group {expected:?}, got {:?}",
            members(&body)
        );
    }
}

/// The groups of one match type are not the groups of the other: an ML-based read answers
/// from what the domain's `Matching` configures — "a list of matching criteria"
/// (`Consolidation$MatchingAttributesList`) — and reports a confidence score rather than a
/// rule level, while the rule-based read of the same domain, which configures no rules,
/// answers no group.
#[tokio::test]
async fn an_ml_based_group_comes_from_the_criteria_the_domains_matching_configures() {
    let emulator = Emulator::new();
    let (status, body) = emulator
        .post(
            "/domains/mldom",
            json!({
                "DefaultExpirationDays": 90,
                "Matching": {
                    "Enabled": true,
                    "AutoMerging": {
                        "Enabled": true,
                        "Consolidation": {
                            "MatchingAttributesList": [["EmailAddress"], ["AccountNumber"]],
                        },
                    },
                },
            }),
        )
        .await;
    assert_eq!(status, 200, "CreateDomain: got {status} {body:?}");
    let first = emulator
        .create_profile(
            "mldom",
            json!({ "EmailAddress": "ml@example.com", "FirstName": "Ada" }),
        )
        .await;
    let second = emulator
        .create_profile(
            "mldom",
            json!({ "EmailAddress": "ml@example.com", "FirstName": "Ada" }),
        )
        .await;
    emulator
        .create_profile("mldom", json!({ "EmailAddress": "other@example.com" }))
        .await;

    let (status, body) = similar(
        &emulator,
        "mldom",
        json!({
            "MatchType": "ML_BASED_MATCHING",
            "SearchKey": "ProfileId",
            "SearchValue": first,
        }),
        "",
    )
    .await;
    assert_eq!(status, 200, "the ML-based read: got {status} {body:?}");
    assert_eq!(
        members(&body),
        pair(&first, &second),
        "the ML-based read: expected the criterion's group {:?}, got {:?}",
        pair(&first, &second),
        members(&body)
    );
    assert_eq!(
        body.get("MatchType").and_then(Value::as_str),
        Some("ML_BASED_MATCHING"),
        "the ML-based read: the answer must report the match type it was read for, got {body:?}"
    );
    assert!(
        body.get("RuleLevel").is_none(),
        "the ML-based read: ML-based matching has no rule levels, got {body:?}"
    );
    let score = body
        .get("ConfidenceScore")
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("the ML-based read must report a confidence score, got {body:?}"));
    assert!(
        (0.0..=1.0).contains(&score),
        "the ML-based read: expected a score between 0 and 1, got {score}"
    );

    // The same domain configures no matching rules, so it has no rule-based group — one
    // match type's groups say nothing about the other's.
    let body = group_of(&emulator, "mldom", "ProfileId", &first).await;
    assert!(
        members(&body).is_empty(),
        "the rule-based read of the same domain: expected no group, got {:?}",
        members(&body)
    );
}

/// `MaxAllowedRuleLevelForMatching` stops the comparison: a rule beyond the level it allows
/// groups nobody, while the levels at or below it still do.
#[tokio::test]
async fn a_rule_past_the_allowed_level_groups_nobody() {
    let emulator = Emulator::new();
    // (case, the highest level the configuration allows, whether the second rule matches)
    for (case, allowed, second_matches) in [
        ("both levels allowed", 2, true),
        ("only the first level allowed", 1, false),
    ] {
        let domain = format!("leveldom{allowed}");
        create_matching_domain(
            &emulator,
            &domain,
            json!({
                "Enabled": true,
                "MaxAllowedRuleLevelForMatching": allowed,
                "MatchingRules": [
                    { "Rule": ["EmailAddress"] },
                    { "Rule": ["AccountNumber"] },
                ],
            }),
        )
        .await;
        let by_email = emulator
            .create_profile(&domain, json!({ "EmailAddress": "level@example.com" }))
            .await;
        let by_email_too = emulator
            .create_profile(&domain, json!({ "EmailAddress": "level@example.com" }))
            .await;
        let by_account = emulator
            .create_profile(&domain, json!({ "AccountNumber": "ACCT-7" }))
            .await;
        let by_account_too = emulator
            .create_profile(&domain, json!({ "AccountNumber": "ACCT-7" }))
            .await;

        let body = group_of(&emulator, &domain, "ProfileId", &by_email).await;
        assert_eq!(
            members(&body),
            pair(&by_email, &by_email_too),
            "case {case:?}: the first level must group its profiles, got {:?}",
            members(&body)
        );
        let body = group_of(&emulator, &domain, "ProfileId", &by_account).await;
        let expected = if second_matches {
            pair(&by_account, &by_account_too)
        } else {
            Vec::new()
        };
        assert_eq!(
            members(&body),
            expected,
            "case {case:?}: expected the second level's group {expected:?}, got {:?}",
            members(&body)
        );
    }
}

/// A domain that configures no rule-based matching has no rule-based group: the read answers
/// no group rather than a guessed one, and the listing of its matches is refused. Enabling
/// the matching builds the rule, and the group appears once it is built.
#[tokio::test]
async fn a_group_appears_only_once_the_domain_configures_the_matching() {
    let emulator = Emulator::new();
    emulator.create_domain("laterdom", 90).await;
    let first = emulator
        .create_profile("laterdom", json!({ "EmailAddress": "later@example.com" }))
        .await;
    let second = emulator
        .create_profile("laterdom", json!({ "EmailAddress": "later@example.com" }))
        .await;

    let body = group_of(&emulator, "laterdom", "ProfileId", &first).await;
    assert!(
        members(&body).is_empty() && match_id(&body).is_empty(),
        "with no matching configured: expected no group, got {body:?}"
    );
    let (status, body) = rule_based_matches(&emulator, "laterdom", "").await;
    assert_eq!(
        (status, error_code(&body)),
        (400, "BadRequestException"),
        "with no matching configured: expected ListRuleBasedMatches to be refused, got \
         {status} {body:?}"
    );
    assert_eq!(
        error_message(&body),
        "ListRuleBasedMatches failed due to Rule Based Matching not enabled",
        "with no matching configured: expected the service's wording, got {:?}",
        error_message(&body)
    );

    let (status, body) = emulator
        .send(
            "PUT",
            "/domains/laterdom",
            Some(json!({
                "DefaultExpirationDays": 90,
                "RuleBasedMatching": {
                    "Enabled": true,
                    "MatchingRules": [{ "Rule": ["EmailAddress"] }],
                },
            })),
        )
        .await;
    assert_eq!(status, 200, "UpdateDomain: got {status} {body:?}");

    // The rule is built after a span the service measures, so the test waits for the
    // CONDITION — the group holding both profiles — rather than for that span.
    let deadline = std::time::Instant::now() + POLL_BUDGET;
    let expected = pair(&first, &second);
    loop {
        let body = group_of(&emulator, "laterdom", "ProfileId", &first).await;
        if members(&body) == expected {
            // The listing reports the group the read just named, which is what makes the
            // two halves one answer.
            let (status, listing) = rule_based_matches(&emulator, "laterdom", "").await;
            assert_eq!(status, 200, "ListRuleBasedMatches: got {status} {listing:?}");
            assert_eq!(
                listed_match_ids(&listing),
                vec![match_id(&body)],
                "expected the listing to report the group just read, got {:?}",
                listed_match_ids(&listing)
            );
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the group never became {expected:?}; last answer {body:?}"
        );
        tokio::time::sleep(POLL_EVERY).await;
    }
}

/// A group is paged like any other listing: `MaxResults` bounds the page, the `NextToken` it
/// hands back resumes exactly where it stopped, and a token this read never issued is
/// refused.
#[tokio::test]
async fn a_page_of_a_group_resumes_where_the_last_one_stopped() {
    let emulator = Emulator::new();
    create_matching_domain(
        &emulator,
        "pagedom",
        json!({ "Enabled": true, "MatchingRules": [{ "Rule": ["EmailAddress"] }] }),
    )
    .await;
    let first = emulator
        .create_profile("pagedom", json!({ "EmailAddress": "page@example.com" }))
        .await;
    let second = emulator
        .create_profile("pagedom", json!({ "EmailAddress": "page@example.com" }))
        .await;
    let whole = pair(&first, &second);

    let request = json!({
        "MatchType": RULE_BASED,
        "SearchKey": "ProfileId",
        "SearchValue": first,
    });
    let (status, page) = similar(&emulator, "pagedom", request.clone(), "?max-results=1").await;
    assert_eq!(status, 200, "the first page: got {status} {page:?}");
    assert_eq!(
        members(&page),
        whole[..1].to_vec(),
        "the first page: expected one profile, got {:?}",
        members(&page)
    );
    let token = page
        .get("NextToken")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the first page must hand back a NextToken, got {page:?}"))
        .to_string();

    let (status, rest) = similar(
        &emulator,
        "pagedom",
        request.clone(),
        &format!("?max-results=1&next-token={token}"),
    )
    .await;
    assert_eq!(status, 200, "the second page: got {status} {rest:?}");
    assert_eq!(
        members(&rest),
        whole[1..].to_vec(),
        "the second page: expected the profile the first page stopped at, got {:?}",
        members(&rest)
    );
    assert!(
        rest.get("NextToken").is_none(),
        "the last page hands back no token, got {rest:?}"
    );

    for (case, token) in [
        ("a token of the right shape this read never issued", "00ff00ff"),
        ("a token that is not even hexadecimal", "not-a-token"),
    ] {
        let (status, body) = similar(
            &emulator,
            "pagedom",
            request.clone(),
            &format!("?next-token={token}"),
        )
        .await;
        assert_eq!(
            (status, error_code(&body)),
            (400, "BadRequestException"),
            "case {case:?}: expected 400 BadRequestException, got {status} {body:?}"
        );
        assert_eq!(
            error_message(&body),
            "GetSimilarProfiles failed due to the nextToken or the maxResults is invalid",
            "case {case:?}: expected the service's wording, got {:?}",
            error_message(&body)
        );
    }

    // A domain this Region holds none of is reported absent, whatever else the request
    // carried: the resource is resolved before the page it asked for.
    for (case, query) in [
        ("with no pagination argument", ""),
        ("with a token no read ever issued", "?next-token=00ff00ff"),
    ] {
        let (status, body) = similar(&emulator, "nosuchdom", request.clone(), query).await;
        assert_eq!(
            (status, error_code(&body)),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected 404 ResourceNotFoundException, got {status} {body:?}"
        );
        assert_eq!(
            error_message(&body),
            "Domain nosuchdom is not found",
            "case {case:?}: expected the service's wording, got {:?}",
            error_message(&body)
        );
    }
}
