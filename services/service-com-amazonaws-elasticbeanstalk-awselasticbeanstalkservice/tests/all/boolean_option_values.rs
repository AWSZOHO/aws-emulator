// SPDX-License-Identifier: CC0-1.0

//! The refusal a BOOLEAN-typed configuration option earns for a value that is
//! not a boolean, driven end to end over the service's awsQuery HTTP surface.
//!
//! RULE: for an option whose values are "either true or false"
//! (`ConfigurationOptionDescription$ValueType`'s `Boolean`), a value outside
//! that pair is refused 400 `ConfigurationValidationException` and the message
//! states that the value is not a Boolean — the defect is the value's TYPE, not
//! its membership of a list of allowed values, which is how an option drawing
//! from a value set of its own is refused.
//!
//! The test is a TABLE over that class: the boolean options the catalogue
//! publishes in several namespaces, the non-boolean values a caller sends, and
//! the enum-valued option beside them whose refusal states its own value set.
//!
//! The harness is the one `lifecycle.rs` owns.

use crate::configuration_templates::{as_params, option_params};
use crate::harness::{Emulator, SOLUTION_STACK};

/// The application the configurations below belong to.
const APPLICATION: &str = "boolean-option-app";

/// The code Elastic Beanstalk refuses a configuration it cannot accept with.
const VALIDATION_CODE: &str = "ConfigurationValidationException";

/// An emulator holding [`APPLICATION`].
async fn emulator_with_an_application() -> Emulator {
    let emulator = Emulator::new();
    let created = emulator
        .call("CreateApplication", &[("ApplicationName", APPLICATION)])
        .await;
    assert_eq!(
        created.status, 200,
        "fixture: expected 200 from CreateApplication, got {} and body {}",
        created.status, created.body
    );
    emulator
}

/// RULE: a non-boolean value for a boolean option is refused as not being a
/// Boolean, whichever namespace the option lives in and whatever the value is.
#[tokio::test]
async fn a_non_boolean_value_for_a_boolean_option_is_refused_as_not_a_boolean() {
    // The rows span what the rule generalises over: the namespace the option
    // lives in, the shape of the value sent (a word, a number, a capitalised
    // boolean, the empty-looking `null`), and — as the contrast — an option
    // whose values are a value set of its own, whose refusal states that set.
    //
    // Source for which options are boolean: the published option reference's
    // "general options for all environments", the same table this service's
    // catalogue publishes (`state::configuration_option_catalog`).
    let cases: &[(&str, &str, &str, &str)] = &[
        (
            "aws:elasticbeanstalk:cloudwatch:logs",
            "DeleteOnTerminate",
            "maybe",
            "Not a Boolean: 'maybe'",
        ),
        (
            "aws:elasticbeanstalk:cloudwatch:logs",
            "StreamLogs",
            "1",
            "Not a Boolean: '1'",
        ),
        (
            "aws:elasticbeanstalk:cloudwatch:logs",
            "StreamLogs",
            "True",
            "Not a Boolean: 'True'",
        ),
        (
            "aws:autoscaling:asg",
            "EnableCapacityRebalancing",
            "null",
            "Not a Boolean: 'null'",
        ),
        (
            "aws:ec2:instances",
            "EnableSpot",
            "yes",
            "Not a Boolean: 'yes'",
        ),
        (
            "aws:autoscaling:launchconfiguration",
            "LaunchTemplateTagPropagationEnabled",
            "enabled",
            "Not a Boolean: 'enabled'",
        ),
        (
            "aws:elasticbeanstalk:managedactions",
            "ManagedActionsEnabled",
            "on",
            "Not a Boolean: 'on'",
        ),
        // The contrast: an option whose values are a selection from a published
        // set is refused with that set, not with the boolean wording.
        (
            "aws:autoscaling:updatepolicy:rollingupdate",
            "RollingUpdateType",
            "Rolling",
            "Value is not one of the allowed values: [Health, Immutable, Time]",
        ),
    ];
    let emulator = emulator_with_an_application().await;
    for (index, (namespace, option_name, value, requirement)) in cases.iter().enumerate() {
        let mut params = vec![
            ("ApplicationName".to_string(), APPLICATION.to_string()),
            ("TemplateName".to_string(), format!("boolean-{index}")),
            ("SolutionStackName".to_string(), SOLUTION_STACK.to_string()),
        ];
        params.extend(option_params(&[(namespace, option_name, value, "")]));
        let answer = emulator
            .call("CreateConfigurationTemplate", &as_params(&params))
            .await;
        let expected = format!(
            "Configuration validation exception: Invalid option value: '{value}' (Namespace: \
             '{namespace}', OptionName: '{option_name}'): {requirement}"
        );
        assert_eq!(
            (answer.status, answer.error_code(), answer.error_message()),
            (400, VALIDATION_CODE, expected.clone()),
            "case {:?}: expected the refusal {expected:?}, got {} and body {}",
            format!("{namespace} / {option_name} = {value}"),
            answer.status,
            answer.body
        );
    }
}

/// RULE: the two values a boolean option DOES take are accepted, so the refusal
/// above is about the value's type rather than about the option.
#[tokio::test]
async fn the_two_boolean_values_are_accepted() {
    let emulator = emulator_with_an_application().await;
    let cases: &[(&str, &str, &str)] = &[
        (
            "aws:elasticbeanstalk:cloudwatch:logs",
            "DeleteOnTerminate",
            "true",
        ),
        (
            "aws:elasticbeanstalk:cloudwatch:logs",
            "DeleteOnTerminate",
            "false",
        ),
        (
            "aws:autoscaling:launchconfiguration",
            "LaunchTemplateTagPropagationEnabled",
            "true",
        ),
        (
            "aws:autoscaling:launchconfiguration",
            "LaunchTemplateTagPropagationEnabled",
            "false",
        ),
    ];
    for (index, (namespace, option_name, value)) in cases.iter().enumerate() {
        let mut params = vec![
            ("ApplicationName".to_string(), APPLICATION.to_string()),
            ("TemplateName".to_string(), format!("accepted-{index}")),
            ("SolutionStackName".to_string(), SOLUTION_STACK.to_string()),
        ];
        params.extend(option_params(&[(namespace, option_name, value, "")]));
        let answer = emulator
            .call("CreateConfigurationTemplate", &as_params(&params))
            .await;
        assert_eq!(
            answer.status, 200,
            "case {:?}: expected the value to be accepted, got {} and body {}",
            format!("{namespace} / {option_name} = {value}"),
            answer.status,
            answer.body
        );
    }
}
