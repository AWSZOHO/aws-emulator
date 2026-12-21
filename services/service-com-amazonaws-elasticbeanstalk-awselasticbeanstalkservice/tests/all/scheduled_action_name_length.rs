// SPDX-License-Identifier: CC0-1.0

//! The LENGTH limit the name a configuration option setting is set on is held
//! to, driven end to end over this service's awsQuery surface.
//!
//! RULE under test: `ConfigurationOptionSetting$ResourceName` names ONE
//! time-based scaling action ("a unique resource name for the option setting.
//! Use it for a time-based scaling configuration option"), and Elastic Beanstalk
//! accepts such a name up to 255 characters; a request that writes a setting
//! carrying a longer one is refused with HTTP 400 `InvalidParameterValue` and
//! the sentence naming the action it sent, and writes nothing. The limit is one
//! BELOW the member's modelled `@length` maximum of 256, so a name of exactly
//! 256 characters is one the request validator admits and the service itself
//! does not.
//!
//! The rows span the length class — inside the limit, at it, one past it and
//! past the modelled maximum as well — and the second test spans the operations
//! the limit reaches: every one that WRITES option settings reads the same
//! verdict, so a name one of them refuses is not one another can store.
//!
//! A refused create stores no template, which the second half of the first test
//! reads back: `DescribeConfigurationSettings` for the pair the refused request
//! named answers that no such configuration template exists, rather than
//! reporting a settings list for a template nobody created.
//!
//! The HTTP harness (`Emulator`, `Answer`) is the one `all/lifecycle.rs` owns
//! and the option-setting encoder is `all/configuration_templates.rs`'s, so no
//! second copy of either can drift.

use crate::configuration_templates::{as_params, option_params, overridden_options, published_stack};
use crate::lifecycle::{Answer, Emulator};

/// The application every configuration below is written under.
const APPLICATION: &str = "scheduled-action-app";

/// The namespace whose options a configuration sets on a NAMED time-based
/// scaling action, from Elastic Beanstalk's published configuration-option
/// reference (`smithy_query(query="doc",shape="ConfigurationOptionSetting",
/// member="ResourceName")` is what says the member names one).
const SCHEDULED: &str = "aws:autoscaling:scheduledaction";

/// An option of that namespace, from the same published reference.
const SCHEDULED_OPTION: &str = "MinSize";

/// How long a scheduled action name the service accepts may be.
///
/// OBSERVED: the limit the service names in the sentence it refuses a longer one
/// with. Written here rather than read from the crate, so this suite holds the
/// implementation to the published number instead of to itself.
const SERVICE_LIMIT: usize = 255;

/// The member's modelled maximum, from
/// `smithy_query(query="shape",shape="ConfigurationOptionSetting")`:
/// `ResourceName` carries `@length min 1 max 256`. A name past THIS is refused
/// by the request validator, before any handler sees it.
const MODELLED_MAXIMUM: usize = 256;

/// The sentence a request writing an over-long scheduled action name is refused
/// with: fixed text around the name the request sent and the limit it exceeded.
fn too_long_message(resource_name: &str) -> String {
    format!("The scheduled action name {resource_name} exceeds maximum allowed length of 255.")
}

/// The sentence a read of a configuration template that was never created is
/// refused with.
fn no_such_template_message(template_name: &str) -> String {
    format!("No Configuration Template named '{APPLICATION}/{template_name}' found.")
}

/// What the service does with a request whose setting is set on a name of a
/// given length.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// The name is one the service accepts: the configuration is written with it.
    Accepted,
    /// The name is past the service's own limit: refused with
    /// `InvalidParameterValue` and the sentence above.
    RefusedByTheServiceLimit,
    /// The name is past the MODELLED maximum as well, so the request validator
    /// refuses it before the handler runs — a 400 whose code is the
    /// request-validation one rather than this service's own.
    RefusedByTheModelledBound,
}

/// A scheduled action name of `length` characters, distinguishable per row so a
/// refusal echoing the wrong one fails.
fn action_name(length: usize) -> String {
    let marker = format!("action-{length}-");
    let mut name = marker.clone();
    name.push_str(&"x".repeat(length - marker.chars().count()));
    assert_eq!(
        name.chars().count(),
        length,
        "case {length:?}: the fixture name must be {length} characters, got {}",
        name.chars().count()
    );
    name
}

/// One row: the case, how long the name is, and what the service does with it.
const ROWS: &[(&str, usize, Expected)] = &[
    ("a short name", 12, Expected::Accepted),
    ("well inside the limit", 128, Expected::Accepted),
    ("one below the limit", SERVICE_LIMIT - 1, Expected::Accepted),
    ("at the limit", SERVICE_LIMIT, Expected::Accepted),
    (
        "one past the limit, inside the modelled maximum",
        SERVICE_LIMIT + 1,
        Expected::RefusedByTheServiceLimit,
    ),
    (
        "past the modelled maximum",
        MODELLED_MAXIMUM + 1,
        Expected::RefusedByTheModelledBound,
    ),
];

/// `CreateConfigurationTemplate` holds the name every one of its option settings
/// is set on to the service's limit, stores nothing when one is past it, and
/// keeps the names it accepted — read back through
/// `DescribeConfigurationSettings`.
#[tokio::test]
async fn create_configuration_template_holds_a_scheduled_action_name_to_the_service_limit() {
    let emulator = Emulator::new();
    let stack_name = published_stack(0).name();
    let created = emulator
        .call("CreateApplication", &[("ApplicationName", APPLICATION)])
        .await;
    assert_eq!(
        created.status, 200,
        "the fixture application must be created, got {} and body {}",
        created.status, created.body
    );

    for (case, length, expected) in ROWS {
        let name = action_name(*length);
        let template = format!("template-{length}");
        let mut params: Vec<(String, String)> = vec![
            ("ApplicationName".to_string(), APPLICATION.to_string()),
            ("TemplateName".to_string(), template.clone()),
            ("SolutionStackName".to_string(), stack_name.clone()),
        ];
        params.extend(option_params(&[(
            SCHEDULED,
            SCHEDULED_OPTION,
            "1",
            name.as_str(),
        )]));
        let answer = emulator
            .call("CreateConfigurationTemplate", &as_params(&params))
            .await;

        match expected {
            Expected::Accepted => {
                assert_eq!(
                    (answer.status, answer.error_code()),
                    (200, ""),
                    "case {case:?}: expected the create to be accepted, got {}",
                    answer.body
                );
                // The name is stored, so a read of the template reports the
                // setting on exactly the action the request named.
                let described = read_back(&emulator, case, &template).await;
                let reported = overridden_options(&settings_of(&described, case));
                assert_eq!(
                    reported,
                    vec![(
                        SCHEDULED.to_string(),
                        SCHEDULED_OPTION.to_string(),
                        "1".to_string(),
                        name.clone(),
                    )],
                    "case {case:?}: expected the setting on {name:?}, got {reported:?}"
                );
            }
            Expected::RefusedByTheServiceLimit => {
                assert_eq!(
                    (answer.status, answer.error_code(), answer.error_message()),
                    (400, "InvalidParameterValue", too_long_message(&name)),
                    "case {case:?}: expected the service's own refusal, got {}",
                    answer.body
                );
                assert_refused_template_is_absent(&emulator, case, &template).await;
            }
            Expected::RefusedByTheModelledBound => {
                assert_eq!(
                    answer.status, 400,
                    "case {case:?}: expected a 400 from the request validator, got {} and body {}",
                    answer.status, answer.body
                );
                assert_refused_template_is_absent(&emulator, case, &template).await;
            }
        }
    }
}

/// Every operation that WRITES option settings refuses the same over-long
/// scheduled action name with the same sentence, so a name one of them will not
/// store is not one another accepts.
#[tokio::test]
async fn every_operation_that_writes_option_settings_refuses_an_over_long_name() {
    let emulator = Emulator::new();
    let stack_name = published_stack(0).name();
    let name = action_name(SERVICE_LIMIT + 1);
    let expected = too_long_message(&name);
    let settings = option_params(&[(SCHEDULED, SCHEDULED_OPTION, "1", name.as_str())]);

    let created = emulator
        .call("CreateApplication", &[("ApplicationName", APPLICATION)])
        .await;
    assert_eq!(
        created.status, 200,
        "the fixture application must be created, got {} and body {}",
        created.status, created.body
    );
    // A template for the update to change, and an environment for the
    // environment update to change: both carry a name the service accepts.
    let accepted = action_name(SERVICE_LIMIT);
    let mut template_params: Vec<(String, String)> = vec![
        ("ApplicationName".to_string(), APPLICATION.to_string()),
        ("TemplateName".to_string(), "base".to_string()),
        ("SolutionStackName".to_string(), stack_name.clone()),
    ];
    template_params.extend(option_params(&[(
        SCHEDULED,
        SCHEDULED_OPTION,
        "1",
        accepted.as_str(),
    )]));
    let base = emulator
        .call("CreateConfigurationTemplate", &as_params(&template_params))
        .await;
    assert_eq!(
        base.status, 200,
        "the fixture template must be created, got {} and body {}",
        base.status, base.body
    );
    let launched = emulator
        .call(
            "CreateEnvironment",
            &[
                ("ApplicationName", APPLICATION),
                ("EnvironmentName", "scheduled-env"),
                ("SolutionStackName", stack_name.as_str()),
            ],
        )
        .await;
    assert_eq!(
        launched.status, 200,
        "the fixture environment must be launched, got {} and body {}",
        launched.status, launched.body
    );

    // Each row is one operation that takes `OptionSettings`, with the members it
    // needs beside the offending list. The name is a statement about the
    // REQUEST, so each is refused for it whatever the rest of the request
    // resolves to.
    let rows: Vec<(&str, Vec<(String, String)>)> = vec![
        (
            "CreateConfigurationTemplate",
            with_settings(
                &[
                    ("ApplicationName", APPLICATION),
                    ("TemplateName", "refused-template"),
                    ("SolutionStackName", stack_name.as_str()),
                ],
                &settings,
            ),
        ),
        (
            "UpdateConfigurationTemplate",
            with_settings(
                &[("ApplicationName", APPLICATION), ("TemplateName", "base")],
                &settings,
            ),
        ),
        (
            "ValidateConfigurationSettings",
            with_settings(
                &[("ApplicationName", APPLICATION), ("TemplateName", "base")],
                &settings,
            ),
        ),
        (
            "UpdateEnvironment",
            with_settings(
                &[
                    ("ApplicationName", APPLICATION),
                    ("EnvironmentName", "scheduled-env"),
                ],
                &settings,
            ),
        ),
        (
            "CreateEnvironment",
            with_settings(
                &[
                    ("ApplicationName", APPLICATION),
                    ("EnvironmentName", "refused-env"),
                    ("SolutionStackName", stack_name.as_str()),
                ],
                &settings,
            ),
        ),
    ];

    for (action, params) in rows {
        let answer = emulator.call(action, &as_params(&params)).await;
        assert_eq!(
            (answer.status, answer.error_code(), answer.error_message()),
            (400, "InvalidParameterValue", expected.clone()),
            "case {action:?}: expected the over-long name to be refused, got {}",
            answer.body
        );
    }

    // Nothing any of those refusals named was written: the template the create
    // row asked for is absent, and so is the environment its row asked for.
    let applications = emulator
        .call(
            "DescribeApplications",
            &[("ApplicationNames.member.1", APPLICATION)],
        )
        .await;
    let mut templates = applications.values_at("ConfigurationTemplates/member");
    templates.sort_unstable();
    assert_eq!(
        templates,
        vec!["base"],
        "case \"refused writes\": only the fixture template may exist, got {}",
        applications.body
    );
    let environments = emulator
        .call(
            "DescribeEnvironments",
            &[("ApplicationName", APPLICATION), ("EnvironmentNames.member.1", "refused-env")],
        )
        .await;
    assert!(
        environments.values_at("Environments/member/EnvironmentName").is_empty(),
        "case \"refused writes\": the refused launch must have created no environment, got {}",
        environments.body
    );
    // The template the update row tried to change still carries the name it was
    // created with, so the refusal changed nothing either.
    let described = read_back(&emulator, "UpdateConfigurationTemplate", "base").await;
    let reported = overridden_options(&settings_of(&described, "UpdateConfigurationTemplate"));
    assert_eq!(
        reported,
        vec![(
            SCHEDULED.to_string(),
            SCHEDULED_OPTION.to_string(),
            "1".to_string(),
            accepted.clone(),
        )],
        "case \"refused update\": the stored setting must be unchanged, got {reported:?}"
    );
}

/// `params` with the already-encoded option settings `settings` appended.
fn with_settings(params: &[(&str, &str)], settings: &[(String, String)]) -> Vec<(String, String)> {
    let mut all: Vec<(String, String)> = params
        .iter()
        .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
        .collect();
    all.extend(settings.iter().cloned());
    all
}

/// `DescribeConfigurationSettings` for `template`, required to answer.
async fn read_back(emulator: &Emulator, case: &str, template: &str) -> Answer {
    let answer = emulator
        .call(
            "DescribeConfigurationSettings",
            &[("ApplicationName", APPLICATION), ("TemplateName", template)],
        )
        .await;
    assert_eq!(
        (answer.status, answer.error_code()),
        (200, ""),
        "case {case:?}: expected the stored template to be readable, got {}",
        answer.body
    );
    answer
}

/// The one configuration-settings description `described` reports.
fn settings_of(described: &Answer, case: &str) -> Answer {
    let members = described.elements_at("ConfigurationSettings/member");
    assert_eq!(
        members.len(),
        1,
        "case {case:?}: expected one configuration-settings description, got {}",
        described.body
    );
    members.into_iter().next().expect("one description")
}

/// A refused create wrote nothing, so the template it named does not exist: the
/// read of it is refused as a missing configuration template rather than
/// answered with a settings list.
async fn assert_refused_template_is_absent(emulator: &Emulator, case: &str, template: &str) {
    let answer = emulator
        .call(
            "DescribeConfigurationSettings",
            &[("ApplicationName", APPLICATION), ("TemplateName", template)],
        )
        .await;
    assert_eq!(
        (answer.status, answer.error_code(), answer.error_message()),
        (
            400,
            "InvalidParameterValue",
            no_such_template_message(template)
        ),
        "case {case:?}: expected the read of a template nobody created to be refused, got {}",
        answer.body
    );
}
