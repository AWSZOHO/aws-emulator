// SPDX-License-Identifier: CC0-1.0

//! WHICH refusal a `CreateEnvironment` that names no platform at all earns, when
//! the same request also carries an `OperationsRole` that names no role IAM
//! holds — driven end to end over this service's awsQuery surface with the IAM
//! service mounted beside it on one shared engine, so a role nobody holds is
//! really absent.
//!
//! RULE under test: an operation that needs ONE of a set of parameters answers a
//! request supplying NONE of them for that absence — `MissingParameter` (400)
//! with the service's wholly fixed sentence — before it reads or resolves the
//! value of any other member, because a request that says nothing about what to
//! launch identifies no launch at all and so sends the caller to no other member
//! to repair. For this launch the set is the three places an environment's
//! configuration may come from (`TemplateName`, `SolutionStackName`,
//! `PlatformArn`), and the member whose value must NOT decide the answer is the
//! `OperationsRole` the launch may carry, whose existence is a question about
//! this account's IAM records.
//!
//! The rows span what the rule generalises over: the FORM of the operations-role
//! value (none at all, a value that is no IAM role ARN — a one-character value,
//! which the member's own `len 1..256` admits, and a bare role name — a
//! well-formed ARN IAM holds no role under, such a name under a path, one padded
//! to the longest the member admits, and a role IAM DOES hold) crossed with
//! whether the account holds the application the request names.
//!
//! The second test pins the other half of the order: once the request DOES name
//! a platform, the operations role is still resolved and a value naming no role
//! is still refused in the role's own wording — so this is an ORDER and not a
//! dropped check — and a value naming a role IAM holds is launched and read back.
//!
//! The sentences are written out HERE rather than imported from the service, so a
//! change to the handler's wording fails this suite instead of moving with it.

use crate::harness::{Emulator, SOLUTION_STACK};
use crate::lifecycle::account;
use crate::operations_role_validation::{given_role, trust, ELASTIC_BEANSTALK_PRINCIPAL};

/// The application the account DOES hold.
const APPLICATION: &str = "absent-selector-app";
/// An application name the account holds nothing under.
const ABSENT_APPLICATION: &str = "absent-selector-ghost-app";

/// The sentence this service answers a launch naming none of the three platform
/// members with: wholly fixed text, with nothing of the request in it.
const MISSING_SELECTOR_SENTENCE: &str =
    "You must specify either Configuration Template name or Solution Stack name.";

/// The modelled maximum length of `OperationsRole` (`@length 1..256`), from the
/// member's own constraint in this service's Smithy model
/// (`smithy_query(query="operation", operation="CreateEnvironment")`).
const OPERATIONS_ROLE_MAX: usize = 256;

/// How this service refuses an operations role naming no existing IAM role: the
/// ARN the request supplied, in the service's fixed sentence.
fn invalid_operations_role(operations_role: &str) -> String {
    format!("Operations role ARN '{operations_role}' isn't valid. Specify an existing IAM role.")
}

/// A well-formed IAM role ARN of this account that IAM holds no role under,
/// padded with a role PATH to exactly `length` characters — the widest value the
/// member's own bound admits.
fn absent_role_of_length(length: usize) -> String {
    let prefix = format!("arn:aws:iam::{}:role/", account());
    let suffix = "/eb-absent-selector-long";
    let padding = length
        .checked_sub(prefix.len() + suffix.len())
        .expect("the bound leaves room for a role path");
    let role = format!("{prefix}{}{suffix}", "p".repeat(padding));
    assert_eq!(
        role.len(),
        length,
        "the padded role ARN must be exactly {length} characters, got {}",
        role.len()
    );
    role
}

/// Create the application the rows name, as the account.
async fn given_application(emulator: &Emulator, case: &str) {
    let created = emulator
        .call("CreateApplication", &[("ApplicationName", APPLICATION)])
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected 200 from CreateApplication, got {} and body {}",
        created.status, created.body
    );
}

/// The operations-role values a row may carry, each a different way of naming a
/// role this account does not hold — plus one it does.
fn operations_role_values(emulator: &Emulator) -> Vec<(&'static str, Option<String>)> {
    let held = given_role(
        emulator,
        "eb-absent-selector-held",
        Some(trust(ELASTIC_BEANSTALK_PRINCIPAL)),
    );
    vec![
        ("no operations role at all", None),
        ("a one-character value", Some("r".to_string())),
        (
            "a bare role name",
            Some("eb-absent-selector-not-an-arn".to_string()),
        ),
        (
            "a well-formed name IAM holds no role under",
            Some(format!(
                "arn:aws:iam::{}:role/eb-absent-selector-absent",
                account()
            )),
        ),
        (
            "a name under a path IAM holds no role under",
            Some(format!(
                "arn:aws:iam::{}:role/team/eb-absent-selector-absent",
                account()
            )),
        ),
        (
            "a role ARN padded to the longest the member admits",
            Some(absent_role_of_length(OPERATIONS_ROLE_MAX)),
        ),
        ("a role IAM DOES hold", Some(held)),
    ]
}

/// Launch `environment_name` under `application_name`, carrying `operations_role`
/// and the `platform` members the row names.
async fn launch(
    emulator: &Emulator,
    application_name: &str,
    environment_name: &str,
    operations_role: Option<&str>,
    platform: Option<(&str, &str)>,
) -> crate::harness::Answer {
    let mut params: Vec<(&str, &str)> = vec![
        ("ApplicationName", application_name),
        ("EnvironmentName", environment_name),
    ];
    if let Some(operations_role) = operations_role {
        params.push(("OperationsRole", operations_role));
    }
    if let Some(platform) = platform {
        params.push(platform);
    }
    emulator.call("CreateEnvironment", &params).await
}

#[tokio::test]
async fn a_launch_naming_no_platform_is_refused_for_that_before_its_operations_role() {
    let emulator = Emulator::with_identity_services();
    given_application(&emulator, "setup").await;

    for (index, (role_case, operations_role)) in operations_role_values(&emulator)
        .into_iter()
        .enumerate()
    {
        // The same request under an application the account HOLDS and under one
        // it does not: the refusal is the absent platform either way.
        for (held, application_name) in [(true, APPLICATION), (false, ABSENT_APPLICATION)] {
            let case = format!(
                "{role_case} with an application the account {}",
                if held { "holds" } else { "does not hold" }
            );
            let environment_name = format!("sel-env-{index}-{}", u8::from(held));
            let refused = launch(
                &emulator,
                application_name,
                &environment_name,
                operations_role.as_deref(),
                None,
            )
            .await;
            assert_eq!(
                refused.status, 400,
                "case {case:?}: expected HTTP 400, got {} and body {}",
                refused.status, refused.body
            );
            assert_eq!(
                refused.error_code(),
                "MissingParameter",
                "case {case:?}: expected MissingParameter, got body {}",
                refused.body
            );
            assert_eq!(
                refused.error_message(),
                MISSING_SELECTOR_SENTENCE,
                "case {case:?}: expected {MISSING_SELECTOR_SENTENCE:?}, got {:?}",
                refused.error_message()
            );
            // Wholly fixed text: the equality above holds for every row, so
            // nothing the request carried is interpolated — and in particular the
            // answer never words itself as the operations-role refusal does, which
            // is the member whose value must not decide it.
            let message = refused.error_message();
            assert!(
                !message.contains("Operations role") && !message.contains(application_name),
                "case {case:?}: the fixed sentence must quote nothing of the request, got \
                 {message:?}"
            );
        }
    }

    // Nothing the refusals named was launched.
    let described = emulator
        .call(
            "DescribeEnvironments",
            &[("ApplicationName", APPLICATION), ("IncludeDeleted", "true")],
        )
        .await;
    assert_eq!(
        described.values_at("Environments/member/EnvironmentName"),
        Vec::<&str>::new(),
        "case \"nothing launched\": a refused launch must record no environment, got body {}",
        described.body
    );
}

#[tokio::test]
async fn a_platform_named_launch_still_resolves_its_operations_role() {
    let emulator = Emulator::with_identity_services();
    given_application(&emulator, "setup").await;
    let platform = Some(("SolutionStackName", SOLUTION_STACK.as_str()));

    for (index, (role_case, operations_role)) in operations_role_values(&emulator)
        .into_iter()
        .enumerate()
    {
        let Some(operations_role) = operations_role else {
            continue;
        };
        // The role IAM holds is the one row this launch is SERVED for, and the
        // environment reports the role it was given.
        let served = role_case == "a role IAM DOES hold";
        let environment_name = format!("sel-role-env-{index}");
        let answered = launch(
            &emulator,
            APPLICATION,
            &environment_name,
            Some(operations_role.as_str()),
            platform,
        )
        .await;
        if served {
            assert_eq!(
                answered.status, 200,
                "case {role_case:?}: expected the launch to be served, got {} and body {}",
                answered.status, answered.body
            );
            let described = emulator
                .call(
                    "DescribeEnvironments",
                    &[("EnvironmentNames.member.1", environment_name.as_str())],
                )
                .await;
            assert_eq!(
                described.value("Environments/member/OperationsRole"),
                Some(operations_role.as_str()),
                "case {role_case:?}: the environment must report the role it was given, got body \
                 {}",
                described.body
            );
            continue;
        }
        assert_eq!(
            answered.status, 400,
            "case {role_case:?}: expected HTTP 400, got {} and body {}",
            answered.status, answered.body
        );
        assert_eq!(
            answered.error_code(),
            "InvalidParameterValue",
            "case {role_case:?}: expected InvalidParameterValue, got body {}",
            answered.body
        );
        let expected = invalid_operations_role(&operations_role);
        assert_eq!(
            answered.error_message(),
            expected,
            "case {role_case:?}: expected {expected:?}, got {:?}",
            answered.error_message()
        );
        // And the refused launch recorded no environment.
        let described = emulator
            .call(
                "DescribeEnvironments",
                &[
                    ("EnvironmentNames.member.1", environment_name.as_str()),
                    ("IncludeDeleted", "true"),
                ],
            )
            .await;
        assert!(
            described
                .values_at("Environments/member/EnvironmentName")
                .is_empty(),
            "case {role_case:?}: a refused launch must record no environment, got body {}",
            described.body
        );
    }
}
