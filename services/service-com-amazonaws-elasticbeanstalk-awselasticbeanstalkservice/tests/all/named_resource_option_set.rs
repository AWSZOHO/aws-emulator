// SPDX-License-Identifier: CC0-1.0

//! The option set a read of a configuration reports for the RESOURCES that
//! configuration names, and for the classic load balancer it is served through,
//! driven end to end over this service's awsQuery surface.
//!
//! RULE under test, one rule in two halves:
//!
//! * the set a read reports is the platform version's whole published option
//!   inventory for that configuration — every option the configuration-option
//!   reference defines in a namespace the version describes is in it, at the
//!   value in force, including the namespaces of the classic load balancer an
//!   environment is created behind (the LISTENER it serves on and the policies
//!   its connections are handled under) and the namespaces that configure the
//!   environment as a whole rather than one resource of it;
//! * an option the platform defines for a resource the configuration NAMES
//!   belongs to the set exactly where the configuration names that resource,
//!   and then the WHOLE option set of that resource is in it, scoped to that
//!   name: the options the configuration wrote at their values, the rest at the
//!   published default. Removing one of them puts that option back at the
//!   default rather than taking the resource out of the set.
//!
//! So a client reading a configuration back finds every option the platform
//! exposes for it — the listener and SSL namespace it must write to included —
//! and finds a scheduled scaling action it scheduled as the whole action rather
//! than as the two or three settings its request happened to carry.
//!
//! RECORDED BEHAVIOUR, not modelled: `OptionSettingDetails` and `OptionSource`
//! are not in the Smithy model, and neither is which resource an option binds
//! to; both come from the `DescribeConfigurationSettings` answers in this
//! project's recorded corpus, which report the balancer's own options on the
//! balancer and every option of a named scheduled action as the service's — the
//! action is a resource the service creates in the environment's Auto Scaling
//! group, so whatever value stands behind one of its options, the service is the
//! layer that put it there. The option NAMES and the defaults are the published
//! reference's, and every row below is checked against the catalogue this
//! service publishes for the same platform version rather than restating it, so
//! a row naming an option no platform version defines fails rather than passing
//! unnoticed.
//!
//! The rows span what the rule generalises over: two named resources of the same
//! kind in one configuration, options of such a resource that the configuration
//! wrote and options of it that nobody wrote, both kinds of configuration set (a
//! saved template and a running environment's configuration), a namespace whose
//! options bind to the balancer and namespaces whose options bind to no single
//! resource at all.
//!
//! The HTTP harness (`Emulator`, `Answer`) is `all/lifecycle.rs`'s, the option
//! encoders are `all/configuration_templates.rs`'s, the detail reader is
//! `all/effective_configuration_option_set.rs`'s, the catalogue reader is
//! `all/configuration_options.rs`'s and the two kinds of configuration set are
//! created and read through `all/option_setting_resource_binding.rs`'s
//! `SetKind`/`configuration_set`, so nothing here reaches into the store and no
//! second copy of any of them can drift.

use crate::configuration_options::reported_options as option_descriptions;
use crate::configuration_templates::{
    as_params, created, published_stack_of_category, remove_params,
    reported_options as reported_settings,
};
use crate::effective_configuration_option_set::{only_set, reported_details, ReportedSource};
use crate::lifecycle::{Answer, Emulator};
use crate::option_setting_resource_binding::{configuration_set, SetKind};
use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The application every configuration set below belongs to.
const APPLICATION: &str = "named-resource-app";

/// The namespace whose options configure one named scheduled scaling action of
/// the environment's Auto Scaling group.
const SCHEDULED_ACTION: &str = "aws:autoscaling:scheduledaction";

/// The two actions the configurations below schedule, named as a caller names
/// them: `ResourceName` is "a unique resource name for a time-based scaling
/// configuration option", so the two are two resources of the same kind.
const WEEKEND_ACTION: &str = "weekend-scale-out";
/// See [`WEEKEND_ACTION`].
const NIGHTLY_ACTION: &str = "nightly-scale-in";

/// The logical id Elastic Beanstalk's environment stack gives the load balancer
/// an environment is served through.
const BALANCER: &str = "AWSEBLoadBalancer";

/// The platform version every configuration set below is for, read from the
/// catalogue this service publishes.
fn stack() -> String {
    published_stack_of_category("Python").name()
}

/// Every option the platform version publishes in `namespace`, as
/// `(OptionName, DefaultValue)` — read over the wire from the operation that
/// owns the catalogue, so nothing here restates an option name or a default.
async fn published_in(emulator: &Emulator, namespace: &str) -> Vec<(String, Option<String>)> {
    let catalogue = created(
        emulator,
        "DescribeConfigurationOptions",
        &[("SolutionStackName", &stack())],
    )
    .await;
    option_descriptions(&catalogue)
        .into_iter()
        .filter(|option| option.namespace == namespace)
        .map(|option| (option.name, option.default_value))
        .collect()
}

/// The value the read reports as in force for `(namespace, option_name)` on
/// `resource`, and `None` where the set carries no such setting at all. Asserts
/// the setting is reported ONCE: an option of a named resource is one setting,
/// not one per layer that touched it.
fn in_force(
    set: &Answer,
    namespace: &str,
    option_name: &str,
    resource: &str,
    case: &str,
) -> Option<String> {
    let reported: Vec<(String, String, String, String)> = reported_settings(set)
        .into_iter()
        .filter(|(reported_namespace, reported_name, _, reported_resource)| {
            (
                reported_namespace.as_str(),
                reported_name.as_str(),
                reported_resource.as_str(),
            ) == (namespace, option_name, resource)
        })
        .collect();
    assert!(
        reported.len() <= 1,
        "case {case:?}: expected {namespace}/{option_name} on {resource:?} reported at most \
         once, got {reported:?}"
    );
    reported.into_iter().next().map(|(_, _, value, _)| value)
}

/// What the read says put that option's value there.
fn attributed(
    set: &Answer,
    namespace: &str,
    option_name: &str,
    resource: &str,
) -> Option<ReportedSource> {
    reported_details(set)
        .into_iter()
        .find(|((detail_namespace, detail_name, detail_resource), _)| {
            (
                detail_namespace.as_str(),
                detail_name.as_str(),
                detail_resource.as_str(),
            ) == (namespace, option_name, resource)
        })
        .map(|(_, source)| source)
}

/// The source a value the SERVICE put in force is reported with.
fn service() -> ReportedSource {
    ReportedSource::Named(
        eb::state::OPTION_SOURCE_SERVICE.to_string(),
        eb::state::OPTION_SOURCE_SERVICE.to_string(),
    )
}

/// RULE, second half: a configuration that names a resource reports the WHOLE
/// option set of that resource, scoped to the name it gave it — the options it
/// wrote at their values, the rest at the published default — and the options of
/// one named resource do not leak into another's.
#[tokio::test]
async fn a_configuration_that_names_a_resource_reports_that_resources_whole_option_set() {
    let emulator = Emulator::new();
    created(
        &emulator,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;
    let published = published_in(&emulator, SCHEDULED_ACTION).await;
    assert!(
        published.len() > 1,
        "expected the platform version to publish the options of a scheduled action, got \
         {published:?}"
    );

    // What each configuration writes: three options of one action and one of
    // another, so a row covers an option of a named resource the configuration
    // wrote, one it did not, and a second resource of the same kind.
    let written: &[(&str, &str, &str, &str)] = &[
        (SCHEDULED_ACTION, "MinSize", "2", WEEKEND_ACTION),
        (SCHEDULED_ACTION, "MaxSize", "6", WEEKEND_ACTION),
        (SCHEDULED_ACTION, "Recurrence", "0 9 * * 6", WEEKEND_ACTION),
        (SCHEDULED_ACTION, "DesiredCapacity", "1", NIGHTLY_ACTION),
    ];

    for (kind, name, case) in [
        (
            SetKind::Template,
            "scheduled-template",
            "a saved configuration that schedules two actions",
        ),
        (
            SetKind::Environment,
            "scheduled-env",
            "a running environment whose configuration schedules two actions",
        ),
    ] {
        let set = configuration_set(&emulator, APPLICATION, kind, name, written, case).await;

        for resource in [WEEKEND_ACTION, NIGHTLY_ACTION] {
            for (option_name, default_value) in &published {
                let wrote = written
                    .iter()
                    .find(|(_, name, _, named)| (*name, *named) == (option_name.as_str(), resource))
                    .map(|(_, _, value, _)| (*value).to_string());
                // The value in force: the one this configuration wrote for THIS
                // resource, else the default the catalogue publishes, else none.
                let expected = wrote
                    .clone()
                    .or_else(|| default_value.clone())
                    .unwrap_or_default();
                let reported = in_force(&set, SCHEDULED_ACTION, option_name, resource, case);
                assert_eq!(
                    reported.as_deref(),
                    Some(expected.as_str()),
                    "case {case:?}: expected {SCHEDULED_ACTION}/{option_name} on {resource:?} in \
                     force at {expected:?}, got {reported:?}"
                );

                // Every option of a resource the service creates for the
                // environment is owed to the service once a value stands behind
                // it, and to no layer at all while none does.
                let expected_source = if expected.is_empty() {
                    ReportedSource::NamesNothing
                } else {
                    service()
                };
                let source = attributed(&set, SCHEDULED_ACTION, option_name, resource);
                assert_eq!(
                    source.as_ref(),
                    Some(&expected_source),
                    "case {case:?}: expected {SCHEDULED_ACTION}/{option_name} on {resource:?} \
                     attributed to {expected_source:?}, got {source:?}"
                );
            }
        }

        // A configuration that names no third action holds no option of one.
        let stranger = in_force(&set, SCHEDULED_ACTION, "MinSize", "no-such-action", case);
        assert_eq!(
            stranger, None,
            "case {case:?}: an action this configuration never named is not in the set, got \
             {stranger:?}"
        );
    }
}

/// RULE: taking one of a named resource's options out of the configuration puts
/// that option back at the platform's published default — the resource stays in
/// the set, with its other options untouched.
#[tokio::test]
async fn removing_one_option_of_a_named_resource_leaves_the_resource_in_the_set() {
    let emulator = Emulator::new();
    created(
        &emulator,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;
    let case = "a saved configuration one scheduled option was removed from";
    let template = "scheduled-removal-template";
    let written: &[(&str, &str, &str, &str)] = &[
        (SCHEDULED_ACTION, "MinSize", "3", WEEKEND_ACTION),
        (SCHEDULED_ACTION, "Recurrence", "0 9 * * 6", WEEKEND_ACTION),
    ];
    configuration_set(
        &emulator,
        APPLICATION,
        SetKind::Template,
        template,
        written,
        case,
    )
    .await;

    // "A list of configuration options to remove from the configuration set",
    // naming the option ON the resource it is set on.
    let mut params: Vec<(String, String)> = vec![
        ("ApplicationName".to_string(), APPLICATION.to_string()),
        ("TemplateName".to_string(), template.to_string()),
    ];
    params.extend(remove_params(&[(
        SCHEDULED_ACTION,
        "MinSize",
        WEEKEND_ACTION,
    )]));
    created(
        &emulator,
        "UpdateConfigurationTemplate",
        &as_params(&params),
    )
    .await;

    let read = created(
        &emulator,
        "DescribeConfigurationSettings",
        &[
            ("ApplicationName", APPLICATION),
            ("TemplateName", template),
        ],
    )
    .await;
    let set = only_set(&read, case);

    // The published default of the option that was removed, read from the
    // catalogue: the scheduled action's own minimum has none, so nothing stands
    // behind it once the configuration stops stating it.
    let published = published_in(&emulator, SCHEDULED_ACTION).await;
    let default_minimum = published
        .iter()
        .find(|(option_name, _)| option_name == "MinSize")
        .map(|(_, default_value)| default_value.clone().unwrap_or_default())
        .unwrap_or_else(|| panic!("case {case:?}: expected the catalogue to publish MinSize"));

    let minimum = in_force(&set, SCHEDULED_ACTION, "MinSize", WEEKEND_ACTION, case);
    assert_eq!(
        minimum.as_deref(),
        Some(default_minimum.as_str()),
        "case {case:?}: expected the removed option back at the published default \
         {default_minimum:?}, got {minimum:?}"
    );
    let recurrence = in_force(&set, SCHEDULED_ACTION, "Recurrence", WEEKEND_ACTION, case);
    assert_eq!(
        recurrence.as_deref(),
        Some("0 9 * * 6"),
        "case {case:?}: expected the option that was not removed still in force, got \
         {recurrence:?}"
    );
}

/// RULE, first half: the inventory a read reports carries every option the
/// platform version publishes in the namespaces of the load balancer an
/// environment is created behind and in the namespaces that configure the
/// environment as a whole, each at the published default and on the resource it
/// configures.
#[tokio::test]
async fn the_inventory_carries_the_balancers_listener_and_the_environment_wide_namespaces() {
    let emulator = Emulator::new();
    created(
        &emulator,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;

    // Rows: two namespaces whose every option configures the balancer, and
    // three whose options configure the environment, its launch or its
    // deployment rather than one resource of the stack.
    let rows: &[(&str, &str)] = &[
        ("aws:elb:listener:80", BALANCER),
        ("aws:elb:policies", BALANCER),
        ("aws:elasticbeanstalk:control", ""),
        ("aws:elasticbeanstalk:environment:process:default", ""),
        ("aws:elasticbeanstalk:trafficsplitting", ""),
    ];

    for (kind, name, case) in [
        (
            SetKind::Template,
            "inventory-template",
            "a saved configuration that writes nothing",
        ),
        (
            SetKind::Environment,
            "inventory-env",
            "a running environment that was launched writing nothing",
        ),
    ] {
        let set = configuration_set(&emulator, APPLICATION, kind, name, &[], case).await;
        for (namespace, resource) in rows {
            let published = published_in(&emulator, namespace).await;
            assert!(
                !published.is_empty(),
                "case {case:?}: expected the platform version to publish the options of \
                 {namespace}"
            );
            for (option_name, default_value) in &published {
                let expected = default_value.clone().unwrap_or_default();
                let reported = in_force(&set, namespace, option_name, resource, case);
                assert_eq!(
                    reported.as_deref(),
                    Some(expected.as_str()),
                    "case {case:?}: expected {namespace}/{option_name} on {resource:?} in force \
                     at the published default {expected:?}, got {reported:?}"
                );
                let expected_source = if expected.is_empty() {
                    ReportedSource::NamesNothing
                } else {
                    service()
                };
                let source = attributed(&set, namespace, option_name, resource);
                assert_eq!(
                    source.as_ref(),
                    Some(&expected_source),
                    "case {case:?}: expected {namespace}/{option_name} attributed to \
                     {expected_source:?}, got {source:?}"
                );
            }
        }
    }
}
