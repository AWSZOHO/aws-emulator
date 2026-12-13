// SPDX-License-Identifier: CC0-1.0

//! A constraint one of a LIST member's ELEMENTS broke is stated at the LIST MEMBER.
//!
//! RULE: an AWS constraint refusal states `1 validation error detected: Value '<value>' at
//! '<member path>' failed to satisfy constraint: <requirement>`, and when the constraint was
//! broken by the ELEMENTS of a list member, the member path is the LIST member's — no element
//! position and no `member` step — the value is the list the request carried (`[<element>, …]`,
//! in position order, echoed in full), and the requirement is the ELEMENT shape's WHOLE
//! declared constraint set nested inside `Member must satisfy constraint: [ … ]`. So two
//! offending elements of one list, and one element breaking two of its constraints, are ONE
//! validation error about one member.
//!
//! The rows differ along what the rule generalises over: which constraint class the element
//! broke (a length ceiling, a length floor, a character class), which element of the list
//! offends, how many of them do, how long the list is, which constraints the element shape
//! declares at all (the audience member declares lengths and no pattern), and which operation
//! and member carries the list. Every call goes over the awsQuery wire through the same
//! `MultiServiceRouter` the emulator serves with.

use super::sts_sessions::{call, element, emulator, member, seed_demo_role, LONG_TERM_KEY};

/// The error code STS answers a constraint violation with, and the status it carries.
const VALIDATION_ERROR: &str = "ValidationError";
const CLIENT_ERROR_STATUS: u16 = 400;

/// What `tagKeyListType`'s element shape declares, as this service's model writes it:
/// `tagKeyType` is `@length` 1..128 with `@pattern ^[\p{L}\p{Z}\p{N}_.:/=+\-@]+$`
/// (`smithy_query(query="shape", shape="tagKeyListType,tagKeyType")`). The bounds and the
/// expression are the model's; the `@pattern` is quoted without the anchor pair a whole-value
/// expression wraps it in, which is this service's own rendering of that requirement.
const TAG_KEY_MIN: usize = 1;
const TAG_KEY_MAX: usize = 128;
const TAG_KEY_CLASS: &str = r"[\p{L}\p{Z}\p{N}_.:/=+\-@]+";

/// What `webIdentityTokenAudienceListType`'s element shape declares:
/// `webIdentityTokenAudienceStringType` is `@length` 1..1000 and carries NO `@pattern`
/// (`smithy_query(query="shape", shape="webIdentityTokenAudienceListType")`), so the nested
/// set a clause about that member states has two requirements and not three.
const AUDIENCE_MIN: usize = 1;
const AUDIENCE_MAX: usize = 1000;

/// A five-character `SigningAlgorithm`, which `jwtAlgorithmType` is `@length` 5..5 — carried by
/// every `GetWebIdentityToken` row so the refusal a row earns is its audience's alone.
const SIGNING_ALGORITHM: &str = "RS256";

/// The nested requirement a clause states at a list member: the element shape's whole declared
/// set, in the order a clause states it — the length ceiling, the length floor, then the
/// character class, as the service's refusals word it.
fn element_set(requirements: &[String]) -> String {
    format!(
        "Member must satisfy constraint: [{}]",
        requirements.join(", ")
    )
}

/// The requirement sentences `tagKeyType` earns.
fn tag_key_requirements() -> String {
    element_set(&[
        format!("Member must have length less than or equal to {TAG_KEY_MAX}"),
        format!("Member must have length greater than or equal to {TAG_KEY_MIN}"),
        format!("Member must satisfy regular expression pattern: {TAG_KEY_CLASS}"),
    ])
}

/// The requirement sentences `webIdentityTokenAudienceStringType` earns.
fn audience_requirements() -> String {
    element_set(&[
        format!("Member must have length less than or equal to {AUDIENCE_MAX}"),
        format!("Member must have length greater than or equal to {AUDIENCE_MIN}"),
    ])
}

/// The whole message a clause stated at `member_path` over `submitted` with `requirement`
/// reads, built here rather than read off the implementation: the wording IS the requirement.
fn stated(submitted: &[String], member_path: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '[{}]' at '{member_path}' failed to satisfy \
         constraint: {requirement}",
        submitted.join(", ")
    )
}

/// The `TransitiveTagKeys.member.<n>` form fields naming `keys`, each field name owned.
fn tag_key_fields(keys: &[String]) -> Vec<(String, String)> {
    keys.iter()
        .enumerate()
        .map(|(position, key)| {
            (
                format!("TransitiveTagKeys.member.{}", position + 1),
                key.clone(),
            )
        })
        .collect()
}

/// The `Audience.member.<n>` form fields naming `audiences`, each field name owned.
fn audience_fields(audiences: &[String]) -> Vec<(String, String)> {
    audiences
        .iter()
        .enumerate()
        .map(|(position, audience)| {
            (format!("Audience.member.{}", position + 1), audience.clone())
        })
        .collect()
}

/// `fields` as the wire helper takes them.
fn borrowed(fields: &[(String, String)]) -> Vec<(&str, String)> {
    fields
        .iter()
        .map(|(name, value)| (name.as_str(), value.clone()))
        .collect()
}

/// Assert that `body` is the constraint refusal `expected`, naming the case and the body.
fn refused_with(case: &str, status: u16, body: &str, expected: &str) {
    assert_eq!(
        (status, element(body, "Code").as_deref()),
        (CLIENT_ERROR_STATUS, Some(VALIDATION_ERROR)),
        "case {case:?}: expected a constraint refusal, got {status} {body}"
    );
    let message = super::malformed_session_policy::decode_xml_text(&member(case, body, "Message"));
    assert_eq!(
        message, expected,
        "case {case:?}: expected the clause stated at the list member, got {message:?}"
    );
    assert!(
        !message.contains("bytes]"),
        "case {case:?}: the rejected value must be echoed in full, got {message:?}"
    );
    assert!(
        element(body, "Credentials").is_none(),
        "case {case:?}: a refused request must vend no credential, got {body}"
    );
}

/// RULE: a constraint `TransitiveTagKeys`'s elements broke is stated once at
/// `transitiveTagKeys`, quoting the list the request carried and nesting `tagKeyType`'s whole
/// declared set.
#[tokio::test]
async fn an_element_constraint_of_a_scalar_list_is_stated_at_the_list_member() {
    let (router, engine) = emulator();
    let (role_arn, _role_id) = seed_demo_role(&engine);
    let requirement = tag_key_requirements();

    // (case, the transitive tag keys the request carries)
    let rows: Vec<(&str, Vec<String>)> = vec![
        (
            "one key a character past the element's ceiling",
            vec!["k".repeat(TAG_KEY_MAX + 1)],
        ),
        (
            "one key far past the element's ceiling",
            vec!["k".repeat(TAG_KEY_MAX * 4)],
        ),
        (
            "one key below the element's floor, which breaks its class too",
            vec![String::new()],
        ),
        (
            // A character outside `tagKeyType`'s class: `!` is in none of its unicode
            // categories.
            "one key carrying a character the element's class excludes",
            vec!["team!".to_string()],
        ),
        (
            // Outside the class in a non-ASCII way: an emoji is a symbol, which the class
            // (letters, separators, numbers and the listed punctuation) does not admit.
            "one key carrying a character outside the class beyond ASCII",
            vec!["team\u{1F600}".to_string()],
        ),
        (
            "the SECOND element of the list offending, the first compliant",
            vec!["team".to_string(), "owner!".to_string()],
        ),
        (
            "two offending elements beside a compliant one, which is ONE validation error",
            vec![
                "team".to_string(),
                "owner!".to_string(),
                "k".repeat(TAG_KEY_MAX + 1),
            ],
        ),
    ];

    for (case, keys) in rows {
        let fields = tag_key_fields(&keys);
        let mut params = borrowed(&fields);
        params.push(("RoleArn", role_arn.clone()));
        params.push(("RoleSessionName", "elements".to_string()));

        let (status, body) = call(&router, LONG_TERM_KEY, "AssumeRole", &params).await;
        refused_with(
            case,
            status,
            &body,
            &stated(&keys, "transitiveTagKeys", &requirement),
        );
        // The clause names the LIST member: neither an element position nor the `member`
        // step the framework's own walk reports a violating element at.
        let message = super::malformed_session_policy::decode_xml_text(&member(
            case, &body, "Message",
        ));
        assert!(
            !message.contains("transitiveTagKeys.1.member"),
            "case {case:?}: the clause must not name an element position, got {message:?}"
        );
    }
}

/// RULE: the bound itself is admitted — a list whose elements satisfy the element shape's set
/// is served, so the refusal above is about the constraint and not about carrying the member.
#[tokio::test]
async fn a_list_whose_elements_satisfy_the_element_set_is_served() {
    let (router, engine) = emulator();
    let (role_arn, _role_id) = seed_demo_role(&engine);

    // (case, the transitive tag keys the request carries) — at each published bound, and a
    // key spelled with the punctuation the class lists.
    let rows: Vec<(&str, Vec<String>)> = vec![
        ("a key at the element's floor", vec!["k".repeat(TAG_KEY_MIN)]),
        (
            "a key at the element's ceiling",
            vec!["k".repeat(TAG_KEY_MAX)],
        ),
        (
            "keys at both bounds, spelled with the class's own punctuation",
            vec![
                "k".repeat(TAG_KEY_MIN),
                "k".repeat(TAG_KEY_MAX),
                "cost.centre:eu/west=1+2-3@x_y".to_string(),
            ],
        ),
    ];

    for (case, keys) in rows {
        let fields = tag_key_fields(&keys);
        let mut params = borrowed(&fields);
        params.push(("RoleArn", role_arn.clone()));
        params.push(("RoleSessionName", "elements".to_string()));
        // Every key a session carries forward has to be set on the session too, so each one
        // travels as a tag as well.
        let tags: Vec<(String, String)> = keys
            .iter()
            .enumerate()
            .flat_map(|(position, key)| {
                [
                    (format!("Tags.member.{}.Key", position + 1), key.clone()),
                    (
                        format!("Tags.member.{}.Value", position + 1),
                        format!("v{position}"),
                    ),
                ]
            })
            .collect();
        params.extend(borrowed(&tags));

        let (status, body) = call(&router, LONG_TERM_KEY, "AssumeRole", &params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the mint to be served, got {status} {body}"
        );
        let recorded = engine
            .state::<service_com_amazonaws_sts_awssecuritytokenservicev20110615::ComAmazonawsStsAwssecuritytokenservicev20110615State>()
            .lock()
            .session(&member(case, &body, "AccessKeyId"))
            .map(|session| session.transitive_tag_keys.clone());
        assert_eq!(
            recorded.as_deref(),
            Some(keys.as_slice()),
            "case {case:?}: expected the served session to carry the keys it was minted with, \
             got {recorded:?}"
        );
    }
}

/// RULE (the boundary of the one above): the grouping is about a constraint the list's OWN
/// elements broke. A constraint broken by a MEMBER INSIDE a structure element is a clause about
/// that member, so it keeps the member path the walk reports it at — the element's position,
/// the `member` step and the member's own name — with the one requirement the value broke and
/// the value echoed as submitted.
#[tokio::test]
async fn a_constraint_inside_a_structure_element_keeps_its_own_clause() {
    let (router, engine) = emulator();
    let (role_arn, _role_id) = seed_demo_role(&engine);

    // The bounds of `arnType`, which both members below target: `@length` 20..2048
    // (`smithy_query(query="shape", shape="arnType")`).
    const ARN_MIN: usize = 20;
    const ARN_MAX: usize = 2048;
    let at_most = |bound: usize| format!("Member must have length less than or equal to {bound}");
    let at_least =
        |bound: usize| format!("Member must have length greater than or equal to {bound}");

    // (case, the form fields the request carries beyond the role, the member path the clause
    //  names, the value it quotes, the requirement it states)
    type Row = (&'static str, Vec<(String, String)>, &'static str, String, String);
    let rows: Vec<Row> = vec![
        (
            "a policy ARN a character below its member's floor",
            vec![(
                "PolicyArns.member.1.arn".to_string(),
                "a".repeat(ARN_MIN - 1),
            )],
            "policyArns.1.member.arn",
            "a".repeat(ARN_MIN - 1),
            at_least(ARN_MIN),
        ),
        (
            "a policy ARN a character past its member's ceiling",
            vec![(
                "PolicyArns.member.1.arn".to_string(),
                "a".repeat(ARN_MAX + 1),
            )],
            "policyArns.1.member.arn",
            "a".repeat(ARN_MAX + 1),
            at_most(ARN_MAX),
        ),
        (
            "the SECOND policy ARN of the list offending",
            vec![
                (
                    "PolicyArns.member.1.arn".to_string(),
                    "arn:aws:iam::aws:policy/ReadOnlyAccess".to_string(),
                ),
                (
                    "PolicyArns.member.2.arn".to_string(),
                    "a".repeat(ARN_MIN - 1),
                ),
            ],
            "policyArns.2.member.arn",
            "a".repeat(ARN_MIN - 1),
            at_least(ARN_MIN),
        ),
        (
            "another operation member's structure element: a provided context's provider ARN",
            vec![
                (
                    "ProvidedContexts.member.1.ProviderArn".to_string(),
                    "a".repeat(ARN_MIN - 1),
                ),
                (
                    "ProvidedContexts.member.1.ContextAssertion".to_string(),
                    "trusted-assertion".to_string(),
                ),
            ],
            "providedContexts.1.member.providerArn",
            "a".repeat(ARN_MIN - 1),
            at_least(ARN_MIN),
        ),
    ];

    for (case, fields, member_path, quoted, requirement) in rows {
        let mut params = borrowed(&fields);
        params.push(("RoleArn", role_arn.clone()));
        params.push(("RoleSessionName", "elements".to_string()));

        let expected = format!(
            "1 validation error detected: Value '{quoted}' at '{member_path}' failed to satisfy \
             constraint: {requirement}"
        );
        let (status, body) = call(&router, LONG_TERM_KEY, "AssumeRole", &params).await;
        refused_with(case, status, &body, &expected);
    }
}

/// RULE: the same grouping holds for ANOTHER operation's list member, with the set that
/// member's own element shape declares — two requirements where `tagKeyType` has three,
/// because the audience element carries no `@pattern`.
#[tokio::test]
async fn an_element_constraint_of_another_operation_s_list_is_stated_at_its_member() {
    let (router, engine) = emulator();
    let (_role_arn, _role_id) = seed_demo_role(&engine);
    let requirement = audience_requirements();

    // (case, the audiences the request carries)
    let rows: Vec<(&str, Vec<String>)> = vec![
        (
            "one audience a character past the element's ceiling",
            vec!["a".repeat(AUDIENCE_MAX + 1)],
        ),
        (
            "one audience below the element's floor",
            vec![String::new()],
        ),
        (
            "the second audience offending, the first compliant",
            vec![
                "https://relying.example".to_string(),
                "a".repeat(AUDIENCE_MAX + 1),
            ],
        ),
    ];

    for (case, audiences) in rows {
        let fields = audience_fields(&audiences);
        let mut params = borrowed(&fields);
        params.push(("SigningAlgorithm", SIGNING_ALGORITHM.to_string()));

        let (status, body) = call(&router, LONG_TERM_KEY, "GetWebIdentityToken", &params).await;
        refused_with(
            case,
            status,
            &body,
            &stated(&audiences, "audience", &requirement),
        );
    }
}
