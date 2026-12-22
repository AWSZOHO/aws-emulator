// SPDX-License-Identifier: CC0-1.0

//! READ-AFTER-WRITE on a running environment's configuration: the option
//! settings a `CreateEnvironment` request supplied, read back once the
//! environment is running, driven end to end over this service's awsQuery
//! surface.
//!
//! RULE under test: an option setting a request supplies for an environment is
//! held by that environment, so the configuration set a read of the environment
//! reports carries that option under the `Namespace` and `OptionName` the
//! request named, at the value it set, on the stack resource the option
//! configures — and attributed to the API, the layer the request wrote it
//! through — whether or not the platform version's own catalogue defines the
//! option. The options the platform version supplies for the environment it
//! provisions (the parameters of its stack) are reported beside them, attributed
//! to the service, rather than in place of them.
//!
//! So a client that sets an environment property or a container option and then
//! reads the environment's configuration back finds its own value there and can
//! tell it from a service default — which is what a deploy-then-verify pipeline
//! and a configuration-drift check are built on.
//!
//! RECORDED BEHAVIOUR, not modelled: neither `OptionSettingDetails` nor
//! `OptionSource` is in the Smithy model (`ConfigurationSettingsDescription`
//! models `OptionSettings`, a list of `ConfigurationOptionSetting{ResourceName,
//! Namespace, OptionName, Value}`), so the attribution asserted here comes from
//! the `DescribeConfigurationSettings` answers in this project's recorded corpus,
//! which report a setting the caller supplied as the API's and a value the
//! platform version put in force as the service's.
//!
//! The rows span what the rule generalises over: an environment property the
//! published catalogue does NOT define, a runtime option it defines a default for
//! (so the write has to displace that default), and an option bound to a named
//! resource of the environment's stack (so the read has to report the resource).
//! The environment is driven to its running status before the read, because the
//! rule is about the configuration a RUNNING environment holds.
//!
//! The HTTP harness (`Emulator`) and the status poll are `all/lifecycle.rs`'s,
//! the option encoders and the settings reader are
//! `all/configuration_templates.rs`'s and the detail reader is
//! `all/effective_configuration_option_set.rs`'s, so nothing here reaches into
//! the store and no second copy of any of them can drift.

use crate::configuration_templates::{
    as_params, bound_resource, created, option_params, published_stack_of_category,
    reported_options as reported_settings,
};
use crate::effective_configuration_option_set::{only_set, reported_details, ReportedSource};
use crate::lifecycle::{wait_for_status, Emulator};
use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The application the environment below belongs to.
const APPLICATION: &str = "read-back-app";
/// The environment the settings are written onto.
const ENVIRONMENT: &str = "read-back-env";

/// The namespace of the environment properties an application reads: options the
/// CALLER names, which the published catalogue therefore defines none of.
const APP_ENV: &str = "aws:elasticbeanstalk:application:environment";
/// The namespace of the Python runtime's own options, which the catalogue defines
/// defaults for.
const PYTHON: &str = "aws:elasticbeanstalk:container:python";
/// The Auto Scaling group's namespace, whose options are reported on the group.
const ASG: &str = "aws:autoscaling:asg";

/// The settings the request supplies: `(Namespace, OptionName, Value)`.
const SUPPLIED: &[(&str, &str, &str)] = &[
    // A property the catalogue does not define at all.
    (APP_ENV, "SPRING_PROFILES_ACTIVE", "prod"),
    // A runtime option the catalogue defines a default for.
    (PYTHON, "NumThreads", "40"),
    // An option bound to a named resource of the environment's stack.
    (ASG, "MinSize", "2"),
];

/// An option of the same runtime the request does NOT supply, for the contrast
/// the rule turns on: it stays at the value the platform version puts in force
/// and stays attributed to the service.
const UNTOUCHED: (&str, &str) = (PYTHON, "NumProcesses");

#[tokio::test]
async fn a_setting_supplied_on_create_is_read_back_under_its_own_namespace() {
    let emulator = Emulator::new();
    created(
        &emulator,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;

    let stack = published_stack_of_category("Python").name();
    let written: Vec<(&str, &str, &str, &str)> = SUPPLIED
        .iter()
        .map(|(namespace, option_name, value)| (*namespace, *option_name, *value, ""))
        .collect();
    let mut params: Vec<(String, String)> = vec![
        ("ApplicationName".to_string(), APPLICATION.to_string()),
        ("EnvironmentName".to_string(), ENVIRONMENT.to_string()),
        ("SolutionStackName".to_string(), stack),
    ];
    params.extend(option_params(&written));
    created(&emulator, "CreateEnvironment", &as_params(&params)).await;
    // The rule is about the configuration a RUNNING environment holds, so the
    // read waits for the launch the create started to be through.
    wait_for_status(&emulator, "read back", ENVIRONMENT, "Ready").await;

    let described = created(
        &emulator,
        "DescribeConfigurationSettings",
        &[
            ("ApplicationName", APPLICATION),
            ("EnvironmentName", ENVIRONMENT),
        ],
    )
    .await;
    let set = only_set(&described, "read back");
    let settings = reported_settings(&set);
    let details = reported_details(&set);
    let by_the_api = ReportedSource::Named(
        eb::state::OPTION_SOURCE_API.to_string(),
        eb::state::OPTION_SOURCE_API.to_string(),
    );
    let by_the_service = ReportedSource::Named(
        eb::state::OPTION_SOURCE_SERVICE.to_string(),
        eb::state::OPTION_SOURCE_SERVICE.to_string(),
    );

    for (namespace, option_name, value) in SUPPLIED {
        let case = format!("{namespace}/{option_name}");
        // The resource the option configures is the SERVICE's own answer for it:
        // the request named none, so the read is what names it.
        let on = bound_resource(
            namespace,
            option_name,
            eb::state::ConfigurationSetStack::Environment,
        );
        let reported: Vec<&(String, String, String, String)> = settings
            .iter()
            .filter(|(reported_namespace, reported_name, _, _)| {
                (reported_namespace.as_str(), reported_name.as_str()) == (*namespace, *option_name)
            })
            .collect();
        assert_eq!(
            reported.len(),
            1,
            "case {case:?}: expected the supplied option once in the described set, got \
             {reported:?}"
        );
        assert_eq!(
            (reported[0].2.as_str(), reported[0].3.as_str()),
            (*value, on.as_str()),
            "case {case:?}: expected the value the request set, on {on:?}, got {:?}",
            reported[0]
        );
        let source = details
            .iter()
            .find(|((detail_namespace, detail_name, _), _)| {
                (detail_namespace.as_str(), detail_name.as_str()) == (*namespace, *option_name)
            })
            .map(|(_, source)| source.clone());
        assert_eq!(
            source.as_ref(),
            Some(&by_the_api),
            "case {case:?}: a setting the request supplied is the API's, got {source:?}"
        );
    }

    // An option of the same runtime nobody supplied is still the platform
    // version's own: the write did not turn the rest of the set into the
    // caller's.
    let (namespace, option_name) = UNTOUCHED;
    let case = format!("{namespace}/{option_name}");
    let untouched = details
        .iter()
        .find(|((detail_namespace, detail_name, _), _)| {
            (detail_namespace.as_str(), detail_name.as_str()) == (namespace, option_name)
        })
        .map(|(_, source)| source.clone());
    assert_eq!(
        untouched.as_ref(),
        Some(&by_the_service),
        "case {case:?}: an option nobody supplied is the platform version's own, got \
         {untouched:?}"
    );

    // The parameters the platform version SUPPLIES for the stack it builds are
    // reported beside the caller's settings and attributed to the service, so
    // none of them stands where a supplied setting belongs.
    for (namespace, option_name) in eb::state::platform_supplied_options(None) {
        let case = format!("{namespace}/{option_name}");
        let supplied_here = SUPPLIED
            .iter()
            .any(|(written_namespace, written_name, _)| {
                (*written_namespace, *written_name) == (namespace, option_name)
            });
        if supplied_here {
            continue;
        }
        let source = details
            .iter()
            .find(|((detail_namespace, detail_name, _), _)| {
                (detail_namespace.as_str(), detail_name.as_str()) == (namespace, option_name)
            })
            .map(|(_, source)| source.clone());
        assert!(
            source.is_some() && source.as_ref() != Some(&by_the_api),
            "case {case:?}: a parameter the platform version fills is not a setting the request \
             supplied, got {source:?}"
        );
    }
}
