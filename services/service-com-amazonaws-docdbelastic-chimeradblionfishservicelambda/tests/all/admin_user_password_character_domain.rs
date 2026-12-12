// SPDX-License-Identifier: CC0-1.0

//! The character DOMAIN `adminUserPassword` is documented to be drawn from, end to end
//! over HTTP and over the whole character range.
//!
//! RULE: an administrator password this service accepts is made up only of PRINTABLE
//! ASCII characters — the space through the tilde — other than the three the member
//! excepts, so a password carrying a character that prints nothing (a C0 control such as
//! NUL, TAB, LF or BEL, or DEL) or a character that is not ASCII at all is refused with
//! HTTP 400 `ValidationException` and changes nothing, whichever operation carries it.
//!
//! Source: `UpdateClusterInput$adminUserPassword` states the domain in one sentence —
//! "This password can contain any printable ASCII character except forward slash (/),
//! double quote (\"), or the \"at\" symbol (@)" — and
//! `CreateClusterInput$adminUserPassword` as "The password can contain any printable ASCII
//! characters" plus the same three exceptions and the 8-to-100 length bound
//! (`smithy_query(query="doc", shape="UpdateClusterInput", member="adminUserPassword")`).
//!
//! The rows span what the rule generalises over: WHICH character is outside the domain (a
//! control character from either end of the C0 block, DEL, a Latin-1 letter, a
//! combining-free accented letter, a non-Latin script, a character outside the basic
//! plane, a zero-width one), WHERE in the password it sits, and WHICH operation carries
//! the password (`CreateCluster` and `UpdateCluster` share one validator). One test walks
//! the whole single-byte code-point range plus a set of wider ones against an independent
//! oracle, so every character is judged, not only the cited one; another pins that the
//! three constraints the member documents are three distinct refusal sentences; and a
//! last one goes over the cluster's own endpoint, because the password an accepted request
//! records is what that endpoint authenticates a session against.

use ::serde_json::{json, Value};
use ::service_com_amazonaws_docdbelastic_chimeradblionfishservicelambda::state;

use crate::cluster_mongo_data_plane::{
    code, member, ok, Emulator, Session, ADMIN_PASSWORD, ADMIN_USER, SCRAM_SHA_1,
};
use crate::error_type_header_form::{answer, emulator, error_code, label, minimal_create};

/// The sentence this service states for a password carrying a character outside the
/// documented domain. `adminUserPassword` is `@sensitive`, so the subject of the refusal
/// is the member rather than the value.
const OUTSIDE_THE_DOMAIN: &str =
    "Invalid Input - 'adminUserPassword'. AdminUserPassword must contain only printable ASCII \
     characters.";

/// The sentence for a password carrying one of the three excepted characters.
const EXCEPTED_CHARACTER: &str =
    "Invalid Input - 'adminUserPassword'. AdminUserPassword must not contain a forward slash (/), \
     double quote (\") or the at symbol (@).";

/// The sentence for a password outside the documented length bound.
const OUTSIDE_THE_LENGTH: &str =
    "Invalid Input - 'adminUserPassword'. AdminUserPassword must contain from 8 to 100 characters.";

/// This suite's own oracle for the documented domain, written out rather than taken from
/// the crate: the printable ASCII characters are the space (U+0020) through the tilde
/// (U+007E), and of those the member excepts `/`, `"` and `@`.
fn inside_the_documented_domain(character: char) -> bool {
    (' '..='~').contains(&character) && !matches!(character, '/' | '"' | '@')
}

/// Passwords that carry a character outside the domain, each inside the documented length
/// bound and carrying none of the three excepted characters, so the only rule each one
/// breaks is the character domain.
fn outside_the_domain() -> Vec<(String, String)> {
    vec![
        ("a NUL at the end".to_string(), "Secret1\u{0}".to_string()),
        ("a BEL at the end".to_string(), "Secret1\u{7}".to_string()),
        ("a TAB in the middle".to_string(), "Secret\t12".to_string()),
        (
            "a line feed in the middle".to_string(),
            "Secret\n12".to_string(),
        ),
        (
            "a carriage return in the middle".to_string(),
            "Secret\r12".to_string(),
        ),
        (
            "an ESC at the start".to_string(),
            "\u{1b}Secret12".to_string(),
        ),
        (
            "a unit separator, the last C0 control".to_string(),
            "Sec\u{1f}ret12".to_string(),
        ),
        (
            "a DEL, just past the printable range".to_string(),
            "Secret12\u{7f}".to_string(),
        ),
        (
            "a Latin-1 letter in the middle".to_string(),
            "Contraseña1".to_string(),
        ),
        (
            "an accented letter at the end".to_string(),
            "Passwordé".to_string(),
        ),
        (
            "a no-break space, which prints as a space but is not ASCII".to_string(),
            "Pass\u{a0}word".to_string(),
        ),
        (
            "a non-Latin script throughout".to_string(),
            "Парольный1".to_string(),
        ),
        (
            "characters outside the basic plane".to_string(),
            "Secret1\u{1f512}".to_string(),
        ),
        (
            "a full-width Latin letter".to_string(),
            "\u{ff30}assword1".to_string(),
        ),
        (
            "a zero-width character that prints nothing".to_string(),
            "Secret1\u{feff}".to_string(),
        ),
    ]
}

/// Passwords made up only of printable ASCII characters, including both ends of the range
/// and both ends of the length bound.
fn inside_the_domain() -> Vec<(String, String)> {
    vec![
        (
            "the space, the first printable character".to_string(),
            "Pw 12345".to_string(),
        ),
        (
            "the tilde, the last printable character".to_string(),
            "Pw~12345".to_string(),
        ),
        (
            "punctuation and symbols".to_string(),
            "Pw!#$%^&*()".to_string(),
        ),
        (
            "a backslash and a single quote".to_string(),
            "Pw\\'1234".to_string(),
        ),
        (
            "the shortest password the length bound allows".to_string(),
            "12345678".to_string(),
        ),
        (
            "the longest password the length bound allows".to_string(),
            "Pw".to_string() + &"x".repeat(98),
        ),
    ]
}

/// Assert a response is HTTP 400 `ValidationException` and answer its `message`.
fn refusal_message(case: &str, status: u16, body: &Value) -> String {
    assert_eq!(
        status, 400,
        "case {case:?}: a password outside the documented domain is refused with HTTP 400, got \
         {status} with {body}"
    );
    assert_eq!(
        error_code(body),
        "ValidationException",
        "case {case:?}: expected a ValidationException, got {body}"
    );
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: the refusal must carry `message`, got {body}"))
        .to_string()
}

/// Every cluster name `ListClusters` reports.
async fn listed_cluster_names(
    router: &::smithy_server_runtime::MultiServiceRouter,
    case: &str,
) -> Vec<String> {
    let (status, _, body) = answer(router, "GET", "/clusters", None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListClusters must answer 200, got {status} with {body}"
    );
    body["clusters"]
        .as_array()
        .map(|clusters| {
            clusters
                .iter()
                .filter_map(|cluster| cluster["clusterName"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// RULE, on the operation that mints the password: a `CreateCluster` whose
/// `adminUserPassword` carries a character outside the printable ASCII domain is refused
/// with the service's sentence and stores no cluster.
#[::tokio::test]
async fn a_create_whose_password_leaves_the_printable_ascii_domain_is_refused() {
    let router = emulator();
    for (row, (case, password)) in outside_the_domain().iter().enumerate() {
        // Each row breaks the character rule and nothing else.
        assert!(
            (8..=100).contains(&password.chars().count())
                && password.chars().all(|c| !matches!(c, '/' | '"' | '@')),
            "case {case:?}: the row must break only the character domain, got {password:?}"
        );
        let mut body = minimal_create(&format!("refused{row}"));
        body["adminUserPassword"] = json!(password);
        let (status, _, response) = answer(&router, "POST", "/cluster", Some(body)).await;
        let message = refusal_message(case, status, &response);
        assert_eq!(
            message, OUTSIDE_THE_DOMAIN,
            "case {case:?}: expected the service's character-domain sentence, got {message:?}"
        );
    }
    let listed = listed_cluster_names(&router, "after the refused creates").await;
    assert!(
        listed.is_empty(),
        "a refused create must store no cluster, got {listed:?}"
    );
}

/// RULE, on the operation whose own sentence states the domain: an `UpdateCluster`
/// carrying such a password is refused and leaves the cluster as it was — no modification
/// is reported in flight.
#[::tokio::test]
async fn an_update_whose_password_leaves_the_printable_ascii_domain_is_refused() {
    let router = emulator();
    let (status, _, created) =
        answer(&router, "POST", "/cluster", Some(minimal_create("domain"))).await;
    assert_eq!(
        status, 200,
        "the fixture cluster must be created, got {status} with {created}"
    );
    let cluster_arn = created["cluster"]["clusterArn"]
        .as_str()
        .expect("the created cluster carries its ARN")
        .to_string();
    let path = format!("/cluster/{}", label(&cluster_arn));

    for (case, password) in outside_the_domain() {
        let (status, _, response) = answer(
            &router,
            "PUT",
            &path,
            Some(json!({"adminUserPassword": password})),
        )
        .await;
        let message = refusal_message(&case, status, &response);
        assert_eq!(
            message, OUTSIDE_THE_DOMAIN,
            "case {case:?}: expected the service's character-domain sentence, got {message:?}"
        );

        // A refused update applies nothing, so the cluster is still the one the create
        // made and is not reported as modifying.
        let (status, _, read) = answer(&router, "GET", &path, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetCluster must answer 200, got {status} with {read}"
        );
        assert_eq!(
            read["cluster"]["status"].as_str(),
            Some("ACTIVE"),
            "case {case:?}: a refused update starts no modification, got {read}"
        );
    }
}

/// RULE, the accepting half: a password made up only of printable ASCII characters is
/// accepted by both operations, whichever printable characters it uses and wherever it
/// sits inside the length bound — and the cluster it produces reads back.
#[::tokio::test]
async fn a_printable_ascii_password_is_accepted_by_both_operations() {
    let router = emulator();
    for (row, (case, password)) in inside_the_domain().iter().enumerate() {
        assert!(
            password.chars().all(inside_the_documented_domain),
            "case {case:?}: the row must be inside the documented domain, got {password:?}"
        );
        // The create carries the password itself.
        let name = format!("created{row}");
        let mut body = minimal_create(&name);
        body["adminUserPassword"] = json!(password);
        let (status, _, created) = answer(&router, "POST", "/cluster", Some(body)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a printable ASCII password is accepted, got {status} with {created}"
        );
        let cluster_arn = created["cluster"]["clusterArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the created cluster carries its ARN"))
            .to_string();
        let (status, _, read) =
            answer(&router, "GET", &format!("/cluster/{}", label(&cluster_arn)), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetCluster must answer 200, got {status} with {read}"
        );
        assert_eq!(
            read["cluster"]["clusterName"].as_str(),
            Some(name.as_str()),
            "case {case:?}: the created cluster must read back, got {read}"
        );

        // And a fresh cluster takes the same password through the update.
        let fixture = create_arn_with_default_password(&router, &format!("updated{row}")).await;
        let (status, _, updated) = answer(
            &router,
            "PUT",
            &format!("/cluster/{}", label(&fixture)),
            Some(json!({"adminUserPassword": password})),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: UpdateCluster accepts a printable ASCII password, got {status} with \
             {updated}"
        );
        assert_eq!(
            updated["cluster"]["status"].as_str(),
            Some("UPDATING"),
            "case {case:?}: the accepted modification is reported in flight, got {updated}"
        );
    }
}

/// Create a cluster with the fixture password and answer its ARN.
async fn create_arn_with_default_password(
    router: &::smithy_server_runtime::MultiServiceRouter,
    name: &str,
) -> String {
    let (status, _, created) = answer(router, "POST", "/cluster", Some(minimal_create(name))).await;
    assert_eq!(
        status, 200,
        "the fixture cluster {name:?} must be created, got {status} with {created}"
    );
    created["cluster"]["clusterArn"]
        .as_str()
        .expect("the created cluster carries its ARN")
        .to_string()
}

/// RULE over the WHOLE character range, judged against this suite's own oracle: the
/// validator both operations share accepts a password exactly when every character in it
/// is a printable ASCII character the member does not except.
///
/// The rows are every code point of the single-byte range — which covers the C0 controls,
/// the printable range and its two neighbours DEL and the Latin-1 supplement — plus a set
/// of wider ones, each placed in an otherwise valid password of the shortest allowed
/// length.
#[test]
fn the_validator_admits_exactly_the_printable_ascii_characters() {
    let wider: Vec<u32> = vec![
        0x0100, // Latin Extended-A
        0x0391, // Greek
        0x05D0, // Hebrew
        0x0416, // Cyrillic
        0x4E2D, // CJK
        0xFEFF, // zero-width no-break space
        0xFF30, // full-width Latin
        0x1F512, // outside the basic plane
    ];
    let code_points = (0x0u32..=0xFFu32).chain(wider);
    let mut admitted = 0usize;
    for code_point in code_points {
        let character = match char::from_u32(code_point) {
            Some(character) => character,
            None => continue,
        };
        // Seven fixed printable characters plus the one under test: eight characters, the
        // shortest the length bound allows, so only the character rule can refuse it.
        let password = format!("Pw1{character}2345");
        let case = format!("U+{code_point:04X} in a password");
        let outcome = state::validate_admin_user_password("adminUserPassword", &password);
        match (inside_the_documented_domain(character), outcome) {
            (true, Ok(())) => admitted += 1,
            (true, Err(refusal)) => panic!(
                "case {case}: U+{code_point:04X} is a printable ASCII character the member does \
                 not except, so {password:?} must be accepted, got {:?}",
                refusal.message
            ),
            (false, Err(refusal)) => {
                let expected = match matches!(character, '/' | '"' | '@') {
                    true => EXCEPTED_CHARACTER,
                    false => OUTSIDE_THE_DOMAIN,
                };
                assert_eq!(
                    refusal.message, expected,
                    "case {case}: expected the sentence for the rule it breaks, got {:?}",
                    refusal.message
                );
            }
            (false, Ok(())) => panic!(
                "case {case}: U+{code_point:04X} is outside the documented domain, so \
                 {password:?} must be refused, got an accepted password"
            ),
        }
    }
    // The printable range less the three excepted characters: 0x20..=0x7E is 95
    // characters, so 92 of the rows are admitted.
    assert_eq!(
        admitted, 92,
        "every printable ASCII character but the three excepted ones must be admitted, got \
         {admitted}"
    );
}

/// RULE, the three constraints apart: the length bound, the three excepted characters and
/// the character domain are three different refusals, each with its own sentence.
#[test]
fn each_documented_password_constraint_has_its_own_sentence() {
    let rows: Vec<(&str, String, &str)> = vec![
        ("one character short", "Short12".to_string(), OUTSIDE_THE_LENGTH),
        ("one character long", "P".repeat(101), OUTSIDE_THE_LENGTH),
        (
            "one character short, and that character a control one",
            "Short1\u{7}".to_string(),
            OUTSIDE_THE_LENGTH,
        ),
        ("a forward slash", "has/slash1".to_string(), EXCEPTED_CHARACTER),
        ("a double quote", "has\"quote1".to_string(), EXCEPTED_CHARACTER),
        ("an at symbol", "has@symbol1".to_string(), EXCEPTED_CHARACTER),
        ("a control character", "Secret1\u{7}".to_string(), OUTSIDE_THE_DOMAIN),
        ("a non-ASCII character", "Contraseña1".to_string(), OUTSIDE_THE_DOMAIN),
    ];
    for (case, password, expected) in rows {
        let refusal = state::validate_admin_user_password("adminUserPassword", &password)
            .expect_err(&format!("case {case:?}: {password:?} must be refused"));
        assert_eq!(
            refusal.message, expected,
            "case {case:?}: each constraint has its own sentence, got {:?}",
            refusal.message
        );
    }
}

/// RULE, where the password ends up: the credential the cluster's own endpoint
/// authenticates a session against is built from the password an ACCEPTED request
/// recorded, so a refused one never becomes that credential — the password in force
/// before the refusal still admits a session and the refused value does not.
#[::tokio::test(flavor = "multi_thread")]
async fn a_refused_password_never_becomes_the_clusters_credential() {
    let emulator = Emulator::new();
    let case = "a password outside the printable ASCII domain";
    let created = emulator
        .create_cluster(case, "domain-elastic", ADMIN_USER, ADMIN_PASSWORD)
        .await;
    let cluster_arn = member(case, &created, "clusterArn");
    let endpoint = member(case, &created, "clusterEndpoint");

    let refused_password = "Secret1\u{7}";
    let (status, body) = emulator
        .call(
            "PUT",
            &format!("/cluster/{}", label(&cluster_arn)),
            Some(json!({"adminUserPassword": refused_password})),
        )
        .await;
    assert_eq!(
        status, 400,
        "case {case}: the update must be refused with HTTP 400, got {status} with {body}"
    );

    // The password the cluster was created with is still the one in force.
    let mut session = Session::open(&emulator, case, &endpoint).await;
    let admitted = session
        .authenticate(case, SCRAM_SHA_1, ADMIN_USER, ADMIN_PASSWORD)
        .await;
    assert_eq!(
        ok(&admitted),
        1.0,
        "case {case}: expected the password in force before the refusal to still admit a session, \
         got {admitted:?}"
    );

    // And the refused value is not a credential of this cluster.
    let mut rejected = Session::open(&emulator, case, &endpoint).await;
    let reply = rejected
        .authenticate(case, SCRAM_SHA_1, ADMIN_USER, refused_password)
        .await;
    assert_eq!(
        ok(&reply),
        0.0,
        "case {case}: expected the refused password to authenticate nobody, got {reply:?}"
    );
    assert_eq!(
        code(&reply),
        18,
        "case {case}: expected the authentication refusal's code, got {reply:?}"
    );
}
