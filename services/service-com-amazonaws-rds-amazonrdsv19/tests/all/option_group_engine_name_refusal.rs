// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the sentence this front door refuses an option group's `EngineName`
//! with.
//!
//! RULE: an `EngineName` outside the value list its member publishes names no database engine
//! the service serves, and the service refuses a value that names no engine with ONE fixed
//! sentence, whichever member carried it — `Invalid DB engine`, HTTP 400, the Query API's
//! `InvalidParameterValue`. The sentence carries nothing from the request: neither the value it
//! rejected nor the engines it would have taken.
//!
//! The rows span what the rule generalises over: every operation of this service that resolves
//! an option group's `EngineName` (the option CATALOGUE read, the option-group report's filter
//! and the create), each over the ways a value names no engine — a name of no engine at all, a
//! published name in another case (the list is case-sensitive), an engine this service serves
//! that no option group can name, and a published name with trailing text. The complement is
//! asserted too: each operation takes a published engine name.

use service_com_amazonaws_rds_amazonrdsv19::state::{
    INVALID_DB_ENGINE_MESSAGE, OPTION_GROUP_ENGINE_NAMES,
};

use crate::db_instances::{call, emulator, expect_error, expect_ok, text};

/// The error code the Query API answers a value its member does not admit with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The engine the complement is read with, and a major version its engine-version catalogue
/// publishes for it: a pair the create can be associated with, so the only thing left to refuse
/// would be the engine. The test asserts the engine really is one the member's value list
/// carries.
const PUBLISHED_ENGINE: &str = "mysql";

/// The major engine version the complement names; see [`PUBLISHED_ENGINE`].
const PUBLISHED_MAJOR_VERSION: &str = "8.0";

/// The request members each operation carries beside `EngineName`, so the only reason to refuse
/// is the engine.
fn members(action: &str, engine: &str) -> Vec<(&'static str, String)> {
    match action {
        "CreateOptionGroup" => vec![
            (
                "OptionGroupName",
                format!("emu-engine-sentence-{}", engine.to_ascii_lowercase())
                    .replace(|c: char| !c.is_ascii_alphanumeric(), "-"),
            ),
            ("EngineName", engine.to_string()),
            ("MajorEngineVersion", PUBLISHED_MAJOR_VERSION.to_string()),
            ("OptionGroupDescription", "a group under test".to_string()),
        ],
        _ => vec![("EngineName", engine.to_string())],
    }
}

/// Rule: every operation that resolves an option group's `EngineName` refuses a value naming no
/// engine with the service's one fixed engine sentence.
#[tokio::test]
async fn an_engine_name_that_names_no_engine_is_refused_in_one_fixed_sentence() {
    let router = emulator();

    // The ways a value names no engine the option-group members publish.
    let values: [(&str, &str); 4] = [
        ("a name of no engine at all", "not-an-engine"),
        // The published list is case-sensitive.
        ("a published name in another case", "MySQL"),
        // An engine this service serves that no option group can name: Aurora MySQL is a DB
        // engine, and `CreateOptionGroupMessage$EngineName` does not list it.
        ("an engine no option group can name", "aurora-mysql"),
        ("a published name with trailing text", "mysql8"),
    ];

    for action in [
        "DescribeOptionGroupOptions",
        "DescribeOptionGroups",
        "CreateOptionGroup",
    ] {
        for (case, engine) in values {
            let case = format!("{action}: {case} ({engine})");
            let params = members(action, engine);
            let body = expect_error(
                &case,
                call(
                    &router,
                    action,
                    &params
                        .iter()
                        .map(|(name, value)| (*name, value.as_str()))
                        .collect::<Vec<(&str, &str)>>(),
                )
                .await,
                400,
                INVALID_PARAMETER_VALUE,
            );
            let message = text(&body, "Message");
            assert_eq!(
                message, INVALID_DB_ENGINE_MESSAGE,
                "case {case:?}: expected the sentence {INVALID_DB_ENGINE_MESSAGE:?}, got \
                 {message:?}"
            );
            assert!(
                !message.contains(engine),
                "case {case:?}: the sentence carries nothing from the request, got {message:?}"
            );
        }
    }
}

/// The complement, so the rule is not read as "every call is refused": a published engine name
/// is served by each of the same operations.
#[tokio::test]
async fn a_published_engine_name_is_served_by_every_operation_that_resolves_one() {
    let router = emulator();
    let engine = PUBLISHED_ENGINE;
    assert!(
        OPTION_GROUP_ENGINE_NAMES.contains(&engine),
        "the complement must name an engine the member's own value list carries, got {engine:?}"
    );

    for action in [
        "DescribeOptionGroupOptions",
        "DescribeOptionGroups",
        "CreateOptionGroup",
    ] {
        let case = format!("{action}: the published engine {engine}");
        let params = members(action, engine);
        expect_ok(
            &case,
            call(
                &router,
                action,
                &params
                    .iter()
                    .map(|(name, value)| (*name, value.as_str()))
                    .collect::<Vec<(&str, &str)>>(),
            )
            .await,
        );
    }
}
