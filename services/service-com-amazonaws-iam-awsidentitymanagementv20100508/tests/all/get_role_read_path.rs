// SPDX-License-Identifier: CC0-1.0

//! The `GetRole` READ PATH, end to end over the awsQuery wire: what a client that asks the
//! account about ONE role by name learns, for a name the account holds a role under and for
//! a name it does not.
//!
//! RULE: `GetRole` answers per NAME, out of the account's own role set — a name the account
//! holds a role under is reported with that role's own members, the `Description` that role
//! carries included and the member omitted only where the record holds none, and a name the
//! account holds no role under is refused with the modelled `NoSuchEntityException` (HTTP
//! 404, sender-classified, awsQuery `Code` `NoSuchEntity`,
//! `smithy_query(query="operation", operation="GetRole")`), worded `The role with name
//! <RoleName> cannot be found.` — fixed text around the name the REQUEST supplied. The read
//! writes nothing, so the same name answers the same way however many times it is read, and
//! which answer a name gets follows the account's state alone: the name refused before a
//! create is reported after it.
//!
//! Why both halves belong to one suite: a client reads a role to learn whether it exists AND
//! what it holds, so the two answers come out of the same lookup. A read that reported a
//! role for a name nothing was created under would make a ghost role look real, and one that
//! dropped the description a client wrote would make that client re-write it on every pass.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: for a held
//! role, its name's alphabet, length and case, its path's depth, and what its record holds
//! for the description (no member at all, the empty string, a sentence, the longest text the
//! member admits); for an unheld name, the form by which it misses every held one (an
//! unrelated name, a prefix of a held name, a held name with a character appended, a held
//! name differing only by a separator, and a name at the longest length `roleNameType`
//! admits). The rows are read in ONE account holding every fixture role, so each answer is
//! the one that name resolves to rather than the only answer the account could give.
//!
//! The awsQuery harness (`router`, `call`, `element`, `error_code`) is the one
//! `tests/all/user_lifecycle.rs` owns and every suite in this crate shares; `optional` (a
//! member asserted ABSENT) is `tests/all/role_lifecycle.rs`'s. The description's own lengths
//! and alphabets have their own suite (`tests/all/role_description.rs`); what is asserted
//! here is which role's description a read of a NAME reports.

use smithy_server_runtime::MultiServiceRouter;

use crate::role_lifecycle::optional;
use crate::user_lifecycle::{call, element, error_code, router};

/// The trust policy every role this suite creates carries: an IAM policy document, which is
/// all `CreateRole` asks of one. Nothing here is an assertion about it.
const TRUST_POLICY: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"dlm.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;

/// The longest description `roleDescriptionType` admits: its published length is 0..1000
/// (`smithy_query(query="shape", shape="com.amazonaws.iam#roleDescriptionType")`).
const MAX_DESCRIPTION_CHARACTERS: usize = 1000;

/// The longest name `roleNameType` admits: its published length is 1..64
/// (`smithy_query(query="operation", operation="GetRole")`).
const MAX_NAME_CHARACTERS: usize = 64;

/// One role the fixture account holds: the name and path it was created under, the spelling
/// a later read names it by (IAM entity names "are not distinguished by case", so a spelling
/// that differs from the created one still names the same role), and what its record holds
/// for the description — `None` being a create that carried no `Description` member at all.
struct HeldRole {
    case: &'static str,
    role_name: &'static str,
    path: &'static str,
    read_as: &'static str,
    description: Option<&'static str>,
}

/// Rows spanning the role-name alphabet `^[\w+=,.@-]+$` and the root, one-segment and nested
/// paths `pathType` admits, each holding a different description — no member, the empty
/// string (text a replaceable description holds), and a sentence. The longest name and the
/// longest description are rows of their own, built in [`held_roles`].
const HELD_ROLES: &[HeldRole] = &[
    HeldRole {
        case: "the account root, described by a sentence, read as created",
        role_name: "IngestRole",
        path: "/",
        read_as: "IngestRole",
        description: Some("Assumed by the ingest pipeline to read the landing bucket."),
    },
    HeldRole {
        case: "a one-segment path, no Description member at all, read in upper case",
        role_name: "build_role+2",
        path: "/service-role/",
        read_as: "BUILD_ROLE+2",
        description: None,
    },
    HeldRole {
        case: "a nested path, the empty description, read in lower case",
        role_name: "Team.Role=A@x-1",
        path: "/application/eu/team-1/",
        read_as: "team.role=a@x-1",
        description: Some(""),
    },
    HeldRole {
        case: "a one-character name, described by one character",
        role_name: "q",
        path: "/",
        read_as: "q",
        description: Some("x"),
    },
];

/// One fixture row as the suites drive it: [`HeldRole`] with the generated rows' texts owned,
/// so every value a row is created and asserted with comes from the row itself.
struct Fixture {
    case: String,
    role_name: String,
    path: String,
    read_as: String,
    description: Option<String>,
}

/// The fixture roles: [`HELD_ROLES`] plus the row at the published ceilings — the longest
/// name `roleNameType` admits, holding the longest description `roleDescriptionType` admits.
fn held_roles() -> Vec<Fixture> {
    let mut rows: Vec<Fixture> = HELD_ROLES
        .iter()
        .map(|row| Fixture {
            case: row.case.to_string(),
            role_name: row.role_name.to_string(),
            path: row.path.to_string(),
            read_as: row.read_as.to_string(),
            description: row.description.map(ToString::to_string),
        })
        .collect();
    let longest_name = "n".repeat(MAX_NAME_CHARACTERS);
    rows.push(Fixture {
        case: "the longest name and the longest description the published lengths admit"
            .to_string(),
        role_name: longest_name.clone(),
        path: "/".to_string(),
        read_as: longest_name,
        description: Some("d".repeat(MAX_DESCRIPTION_CHARACTERS)),
    });
    rows
}

/// Names the account holds NO role under, each missing every held name by a different form:
/// an unrelated name, a prefix of a held one, a held one with a character appended, a held
/// one differing only by a separator the held name does not carry, and a name at the longest
/// length `roleNameType` admits.
fn unheld_names() -> Vec<(String, String)> {
    vec![
        ("an unrelated name".to_string(), "nobody-at-all".to_string()),
        (
            "a prefix of a held name".to_string(),
            "IngestRol".to_string(),
        ),
        (
            "a held name with a character appended".to_string(),
            "IngestRole1".to_string(),
        ),
        (
            "a held name differing only by a separator".to_string(),
            "build-role+2".to_string(),
        ),
        (
            "a name at the longest published length".to_string(),
            "z".repeat(MAX_NAME_CHARACTERS),
        ),
    ]
}

/// The whole refusal a read of a name the account holds no role under must answer, as AWS
/// words it: the fixed text `The role with name ` and ` cannot be found.` around the name the
/// REQUEST supplied.
fn absent_role_message(requested: &str) -> String {
    format!("The role with name {requested} cannot be found.")
}

/// Create one fixture role, asserting the create succeeded.
async fn create_role(router: &MultiServiceRouter, fixture: &Fixture) {
    let mut params = vec![
        ("RoleName", fixture.role_name.as_str()),
        ("Path", fixture.path.as_str()),
        ("AssumeRolePolicyDocument", TRUST_POLICY),
    ];
    if let Some(description) = fixture.description.as_deref() {
        params.push(("Description", description));
    }
    let (status, body) = call(router, "CreateRole", &params).await;
    assert_eq!(
        status, 200,
        "case {:?}: the fixture CreateRole must succeed, got {status}: {body}",
        fixture.case
    );
}

/// Assert `GetRole` reports the role the account holds under the row's read spelling: that
/// role's own name and path, and the `Description` its record holds — the member absent exactly
/// where the record holds none. Answers the reported `RoleId`, so a second read can be compared
/// with the first. (The ARN's own form is `tests/all/held_role_arns.rs`'s.)
async fn assert_read_reports_the_held_role(
    router: &MultiServiceRouter,
    case: &str,
    fixture: &Fixture,
) -> String {
    let requested = fixture.read_as.as_str();
    let (status, body) = call(router, "GetRole", &[("RoleName", requested)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetRole 200 for a role the account holds, got {status}: {body}"
    );
    assert_eq!(
        element(&body, "RoleName"),
        fixture.role_name,
        "case {case:?}: expected the role the account holds under {requested:?}, got {:?}",
        element(&body, "RoleName")
    );
    assert_eq!(
        element(&body, "Path"),
        fixture.path,
        "case {case:?}: expected the held path {:?}, got {:?}",
        fixture.path,
        element(&body, "Path")
    );
    assert_eq!(
        optional(&body, "Description").as_deref(),
        fixture.description.as_deref(),
        "case {case:?}: expected the read to report the description {:?}, got {:?}",
        fixture.description,
        optional(&body, "Description")
    );
    element(&body, "RoleId")
}

/// Assert `GetRole` reports no role under `requested`: the modelled `NoSuchEntity` envelope,
/// classified `Sender`, worded as AWS words it around the requested name.
async fn assert_read_is_refused(router: &MultiServiceRouter, case: &str, requested: &str) {
    let (status, body) = call(router, "GetRole", &[("RoleName", requested)]).await;
    assert_eq!(
        status, 404,
        "case {case:?}: expected GetRole 404 for a name the account holds no role under, got \
         {status}: {body}"
    );
    assert_eq!(
        error_code(&body),
        "NoSuchEntity",
        "case {case:?}: expected the modelled awsQuery code NoSuchEntity, got {:?}: {body}",
        error_code(&body)
    );
    assert_eq!(
        element(&body, "Type"),
        "Sender",
        "case {case:?}: expected the refusal classified Sender, got {:?}: {body}",
        element(&body, "Type")
    );
    let expected = absent_role_message(requested);
    assert_eq!(
        element(&body, "Message"),
        expected,
        "case {case:?}: expected {expected:?}, got {:?}",
        element(&body, "Message")
    );
}

/// RULE: in one account holding several roles, each `GetRole` is answered from that account's
/// own role set per name — a held name reports THAT role with the description its record
/// holds, an unheld name is refused with the modelled `NoSuchEntity` naming the requested
/// name, and reading one name says nothing about any other.
#[tokio::test]
async fn each_name_is_answered_from_the_account_s_own_role_set() {
    let router = router();
    let fixtures = held_roles();
    for fixture in &fixtures {
        create_role(&router, fixture).await;
    }

    // The reads are interleaved — a held name, then an unheld one, round the longer of the
    // two tables — so a refusal is never the only answer the account has just given, and a
    // report is never the only one either.
    let unheld = unheld_names();
    let rounds = fixtures.len().max(unheld.len());
    let mut minted: Vec<(String, String)> = Vec::new();
    for round in 0..rounds {
        if let Some(fixture) = fixtures.get(round) {
            let role_id =
                assert_read_reports_the_held_role(&router, &fixture.case, fixture).await;
            minted.push((fixture.role_name.clone(), role_id));
        }
        if let Some((case, requested)) = unheld.get(round) {
            assert_read_is_refused(&router, case, requested).await;
        }
    }

    // The read path wrote nothing: every held role reads back a second time with the id its
    // create minted and the description its record holds, and every unheld name is still
    // refused.
    for fixture in &fixtures {
        let case = fixture.case.as_str();
        let (_, role_id) = minted
            .iter()
            .find(|(held, _)| held == &fixture.role_name)
            .unwrap_or_else(|| panic!("case {case:?}: the first read reported no RoleId"));
        assert_eq!(
            &assert_read_reports_the_held_role(&router, case, fixture).await,
            role_id,
            "case {case:?}: a second read of {:?} reported a different role",
            fixture.read_as
        );
    }
    for (case, requested) in &unheld {
        assert_read_is_refused(&router, &format!("{case} read again"), requested).await;
    }
}

/// RULE (the same lookup, driven from the other side): which answer a name gets follows the
/// account's state and nothing else — a name is refused before a role is created under it and
/// reports that role, description included, from the moment it is.
///
/// The rows are the fixture roles, created one after another into the same account, so each
/// create is taken against a different held set and the name's answer flips exactly when its
/// own role appears.
#[tokio::test]
async fn a_refused_name_is_reported_once_a_role_is_created_under_it() {
    let router = router();
    let fixtures = held_roles();

    for (index, fixture) in fixtures.iter().enumerate() {
        let case = fixture.case.as_str();
        // Before the create, the name resolves nowhere.
        assert_read_is_refused(
            &router,
            &format!("{case}, before the create"),
            &fixture.read_as,
        )
        .await;

        create_role(&router, fixture).await;

        // From the create on, the same name reports that role and the description it holds.
        assert_read_reports_the_held_role(&router, &format!("{case}, after the create"), fixture)
            .await;

        // The create answered one name: every name whose role is still to come is refused.
        for later in fixtures.iter().skip(index + 1) {
            assert!(
                later.role_name != fixture.role_name,
                "case {:?}: the fixture must not repeat a name",
                later.case
            );
            assert_read_is_refused(
                &router,
                &format!("{}, still to be created", later.case),
                &later.read_as,
            )
            .await;
        }
    }
}
