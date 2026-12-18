// SPDX-License-Identifier: CC0-1.0

//! The character sets an Oracle DB instance is created with, end to end: what the
//! engine-version catalogue publishes for the engine, what a create may name out of it, and
//! what a later read reports.
//!
//! The rules under test:
//!
//! 1. `DescribeDBEngineVersions` publishes, in `SupportedCharacterSets` and
//!    `SupportedNcharCharacterSets`, the WHOLE character-set domain Amazon RDS publishes for
//!    the engine — not a sample of it — with the engine's own default first in
//!    `DefaultCharacterSet`.
//! 2. `CreateDBInstance` admits a `CharacterSetName` / `NcharCharacterSetName` out of that
//!    published list, and the instance reports the value back on `DBInstance` ("if present,
//!    specifies the name of the character set that this instance is associated with"), so a
//!    client can verify what it provisioned.
//! 3. A value OUTSIDE the published list names a character set the engine does not have: the
//!    create is refused with `InvalidParameterValue`, the sentence names the value, the major
//!    version and the engine, and NO instance is left behind.
//!
//! Each rule is asserted over a TABLE spanning what it generalises over — several Oracle
//! editions and both architectures, both members, sets drawn from several scripts and both
//! national sets, and an engine whose published list is a sample rather than a closed domain
//! (Microsoft SQL Server), which nothing may be refused against.
//!
//! Every call goes over the wire through `db_instances::emulator`, as a real awsQuery form
//! POST, so every assertion reads the XML the emulator itself answered with.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, emulator, expect_error, expect_ok, subtrees, text, texts};

/// The engines whose published character-set list is their whole domain: the four Amazon RDS
/// for Oracle engines, two editions in each of the two architectures.
const ORACLE_ENGINES: [&str; 4] = ["oracle-ee", "oracle-ee-cdb", "oracle-se2", "oracle-se2-cdb"];

/// The engine's own default database character set, which is the first entry of the published
/// list and what `DefaultCharacterSet` reports.
const DEFAULT_CHARACTER_SET: &str = "AL32UTF8";

/// Database character sets the published list carries, one per script family, each read from
/// the Amazon RDS User Guide's Oracle character-set appendix rather than from one recorded
/// create: the Unicode default, a West European single-byte set, a Greek code page, a
/// Vietnamese code page, a Japanese EUC set whose tilde mapping differs from its sibling's, a
/// simplified-Chinese set and the 7-bit American set.
const PUBLISHED_CHARACTER_SETS: [&str; 7] = [
    DEFAULT_CHARACTER_SET,
    "WE8ISO8859P15",
    "EL8MSWIN1253",
    "VN8MSWIN1258",
    "JA16EUCTILDE",
    "ZHS16GBK",
    "US7ASCII",
];

/// The national character sets the published list carries: the national character set of an
/// Oracle database is one of these two, `AL16UTF16` being the default.
const PUBLISHED_NCHAR_CHARACTER_SETS: [&str; 2] = ["AL16UTF16", "UTF8"];

/// The character sets the published Oracle list does NOT carry, so a create naming one is
/// refused: a West European set of Oracle's own that Amazon RDS does not offer, and a value
/// that is no character set at all.
const UNPUBLISHED_CHARACTER_SETS: [&str; 2] = ["WE8DEC", "NOT_A_CHARACTER_SET"];

/// The engine versions report for `engine`, with the character-set lists asked for.
async fn published_versions(router: &MultiServiceRouter, engine: &str) -> String {
    expect_ok(
        engine,
        call(
            router,
            "DescribeDBEngineVersions",
            &[
                ("Engine", engine),
                ("DefaultOnly", "true"),
                ("ListSupportedCharacterSets", "true"),
            ],
        )
        .await,
    )
}

/// The `<CharacterSetName>` values inside each `<SupportedCharacterSets>`-style list of
/// `body`, read from the subtree `member` names.
fn listed(body: &str, member: &str) -> Vec<String> {
    subtrees(body, member)
        .iter()
        .flat_map(|subtree| texts(subtree, "CharacterSetName"))
        .collect()
}

/// `CreateDBInstance` for an Oracle instance of `engine`, carrying `extra` beside the three
/// members every create needs.
async fn create(
    router: &MultiServiceRouter,
    identifier: &str,
    engine: &str,
    extra: &[(&str, &str)],
) -> (u16, String) {
    let mut params: Vec<(&str, &str)> = vec![
        ("DBInstanceIdentifier", identifier),
        ("Engine", engine),
        ("DBInstanceClass", "db.t3.small"),
    ];
    params.extend_from_slice(extra);
    call(router, "CreateDBInstance", &params).await
}

/// Rule 1: each Oracle engine publishes the whole character-set domain, default first.
#[tokio::test]
async fn an_oracle_engine_publishes_its_whole_character_set_domain() {
    let router = emulator();
    for engine in ORACLE_ENGINES {
        let body = published_versions(&router, engine).await;
        let character_sets = listed(&body, "SupportedCharacterSets");
        for published in PUBLISHED_CHARACTER_SETS {
            assert!(
                character_sets.iter().any(|name| name == published),
                "case {engine:?}: SupportedCharacterSets must offer {published}; offers \
                 {character_sets:?}"
            );
        }
        for unpublished in UNPUBLISHED_CHARACTER_SETS {
            assert!(
                !character_sets.iter().any(|name| name == unpublished),
                "case {engine:?}: SupportedCharacterSets must not offer {unpublished}; offers \
                 {character_sets:?}"
            );
        }
        let nchar = listed(&body, "SupportedNcharCharacterSets");
        assert_eq!(
            nchar, PUBLISHED_NCHAR_CHARACTER_SETS,
            "case {engine:?}: expected the two published national character sets, got {nchar:?}"
        );
        let default = text(&body, "DefaultCharacterSet");
        assert!(
            default.contains(DEFAULT_CHARACTER_SET),
            "case {engine:?}: expected {DEFAULT_CHARACTER_SET} as the engine's default \
             character set, got {default:?}"
        );
    }
}

/// Rule 2: a create naming a published set is admitted and the instance reports it back.
#[tokio::test]
async fn an_instance_reports_the_character_sets_it_was_created_with() {
    let router = emulator();
    for (index, character_set) in PUBLISHED_CHARACTER_SETS.iter().enumerate() {
        // The national set is varied along with the database set, so each row carries a
        // different pair rather than one fixed NCHAR value.
        let nchar = PUBLISHED_NCHAR_CHARACTER_SETS[index % PUBLISHED_NCHAR_CHARACTER_SETS.len()];
        let engine = ORACLE_ENGINES[index % ORACLE_ENGINES.len()];
        let case = format!("{engine} on {character_set} with the NCHAR set {nchar}");
        let identifier = format!("emu-charset-{index}");
        let created = expect_ok(
            &case,
            create(
                &router,
                &identifier,
                engine,
                &[
                    ("CharacterSetName", character_set),
                    ("NcharCharacterSetName", nchar),
                    ("MasterUsername", "oraadmin"),
                    ("MasterUserPassword", "a-password-1"),
                ],
            )
            .await,
        );
        assert_eq!(
            text(&created, "CharacterSetName"),
            *character_set,
            "case {case:?}: the create must echo the character set it was given, got {created}"
        );
        let read = expect_ok(
            &case,
            call(
                &router,
                "DescribeDBInstances",
                &[("DBInstanceIdentifier", identifier.as_str())],
            )
            .await,
        );
        assert_eq!(
            text(&read, "CharacterSetName"),
            *character_set,
            "case {case:?}: DescribeDBInstances must report the character set the database \
             runs, got {read}"
        );
        assert_eq!(
            text(&read, "NcharCharacterSetName"),
            nchar,
            "case {case:?}: DescribeDBInstances must report the national character set the \
             database runs, got {read}"
        );
    }
}

/// Rule 2, continued: a create that names NO character set runs the engine's published
/// defaults, which is what the instance then reports — a database runs a character set
/// whether or not the request named one.
#[tokio::test]
async fn an_instance_created_with_no_character_set_runs_the_published_defaults() {
    let router = emulator();
    for (index, engine) in ORACLE_ENGINES.iter().enumerate() {
        let case = format!("{engine} created with no character set named");
        let identifier = format!("emu-charset-default-{index}");
        expect_ok(
            &case,
            create(
                &router,
                &identifier,
                engine,
                &[
                    ("MasterUsername", "oraadmin"),
                    ("MasterUserPassword", "a-password-1"),
                ],
            )
            .await,
        );
        let read = expect_ok(
            &case,
            call(
                &router,
                "DescribeDBInstances",
                &[("DBInstanceIdentifier", identifier.as_str())],
            )
            .await,
        );
        let published = published_versions(&router, engine).await;
        let default_character_set = listed(&published, "DefaultCharacterSet");
        assert_eq!(
            vec![text(&read, "CharacterSetName")],
            default_character_set,
            "case {case:?}: expected the engine's published default character set, got {read}"
        );
        assert_eq!(
            text(&read, "NcharCharacterSetName"),
            PUBLISHED_NCHAR_CHARACTER_SETS[0],
            "case {case:?}: expected the engine's default national character set, got {read}"
        );
    }
}

/// Rule 3: a create naming a set the engine does not publish is refused, and leaves nothing.
#[tokio::test]
async fn a_character_set_the_engine_does_not_publish_is_refused() {
    /// `(case, the member, the value, the words the sentence names the set with)`.
    const CASES: &[(&str, &str, &str, &str)] = &[
        (
            "a database character set RDS does not offer",
            "CharacterSetName",
            UNPUBLISHED_CHARACTER_SETS[0],
            "character set",
        ),
        (
            "a value that is no character set at all",
            "CharacterSetName",
            UNPUBLISHED_CHARACTER_SETS[1],
            "character set",
        ),
        (
            "a database character set named as the national one",
            "NcharCharacterSetName",
            "AL32UTF8",
            "NCHAR character set",
        ),
        (
            "a national character set nothing publishes",
            "NcharCharacterSetName",
            "WE8DEC",
            "NCHAR character set",
        ),
    ];

    let router = emulator();
    for (index, (case, member, value, named)) in CASES.iter().enumerate() {
        let engine = ORACLE_ENGINES[index % ORACLE_ENGINES.len()];
        let identifier = format!("emu-bad-charset-{index}");
        let body = expect_error(
            case,
            create(
                &router,
                &identifier,
                engine,
                &[
                    (member, value),
                    ("EngineVersion", "19.0.0.0.ru-2024-10.rur-2024-10.r1"),
                    ("MasterUsername", "oraadmin"),
                    ("MasterUserPassword", "a-password-1"),
                ],
            )
            .await,
            400,
            "InvalidParameterValue",
        );
        let message = text(&body, "Message");
        let expected = format!(
            "You tried to modify the {named} to {value}, which isn't supported when \
             creating an instance using version 19 of {engine}."
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        // And the refused create left no instance behind.
        let (status, read) = call(
            &router,
            "DescribeDBInstances",
            &[("DBInstanceIdentifier", identifier.as_str())],
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: the refused create must leave no instance behind, got {read}"
        );
    }
}

/// The contrast row: an engine whose published collation list is a representative sample of a
/// far larger published domain refuses nothing for being outside it.
#[tokio::test]
async fn a_sampled_collation_list_refuses_nothing() {
    let router = emulator();
    let created = expect_ok(
        "a SQL Server collation outside the sampled list",
        create(
            &router,
            "emu-sqlserver-collation",
            "sqlserver-se",
            &[
                ("CharacterSetName", "Japanese_CI_AS"),
                ("MasterUsername", "sqladmin"),
                ("MasterUserPassword", "a-password-1"),
            ],
        )
        .await,
    );
    assert_eq!(
        text(&created, "CharacterSetName"),
        "Japanese_CI_AS",
        "case \"a SQL Server collation outside the sampled list\": expected the collation \
         echoed, got {created}"
    );
}
