// SPDX-License-Identifier: CC0-1.0

//! The configuration options a platform version defines that a configuration
//! sets on a NAMED resource of the environment — the time-based scaling actions
//! of its Auto Scaling group — driven end to end over this service's awsQuery
//! surface.
//!
//! RULE under test: a platform version's published option catalogue describes
//! every option the PLATFORM names in each namespace that version defines,
//! including the options of a namespace whose settings are each addressed to a
//! resource the configuration names, so `DescribeConfigurationOptions` reports
//! one typed `ConfigurationOptionDescription` per such option — its `Namespace`,
//! `Name`, `ValueType`, `UserDefined`, `ChangeSeverity`, `Description` and the
//! restrictions that option carries — and an `Options` specification naming one
//! of them selects it: `ResourceName` names the resource the option is SET on
//! rather than an option the version defines, so it narrows the catalogue no
//! further than the `(Namespace, OptionName)` beside it.
//!
//! Such an option belongs to the resource the configuration names rather than to
//! the configuration set as a whole, which is the other half of the rule: a read
//! of a set that names no such resource reports no setting of it, and a set that
//! names one reports the whole option set of that resource on it — the settings
//! the configuration holds for it beside the published default of every other
//! option of the same resource.
//!
//! The resource a specification names is resolved against what a resource of the
//! environment's stack can be CALLED: a `ResourceName` longer than a stack
//! resource's logical id can be names no resource, and so no option set on one,
//! which is answered with no descriptions rather than refused — the member's
//! modelled length admits it (`all/constraint_clause_rules.rs` owns the refusal
//! past that modelled length).
//!
//! The option table below is written by hand from Elastic Beanstalk's published
//! configuration-option reference (its `aws:autoscaling:scheduledaction` entry);
//! the sentence and the bounds of the minimum instance count are the ones the
//! recorded wire responses carry. The catalogue is what the emulator publishes,
//! so the list it is checked against cannot be read from it.
//!
//! The HTTP harness (`Emulator`, `Answer`) is `all/lifecycle.rs`'s and the
//! option-setting encoder and reader are `all/configuration_templates.rs`'s, so
//! this suite keeps no second copy of either and reaches into no store.

use crate::configuration_templates::{
    as_params, created, option_params, published_stack, published_stack_of_category,
    reported_options as reported_settings,
};
use crate::harness::{Answer, Emulator};
use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The namespace holding the options of ONE time-based scaling action of the
/// environment's Auto Scaling group, as the option reference names it.
const SCHEDULED: &str = "aws:autoscaling:scheduledaction";

/// The namespace of the group those actions scale, which defines sizes of its
/// own under the same two names — the pair that makes an option name alone
/// select an option in both namespaces.
const ASG: &str = "aws:autoscaling:asg";

/// The two `ValueType`s the model's `ConfigurationOptionValueType` declares,
/// spelled as the wire carries them.
const SCALAR: &str = "Scalar";

/// The change severity every option of a scheduled action carries: adding or
/// changing one schedules work on the group rather than replacing the
/// environment.
const NO_INTERRUPTION: &str = "NoInterruption";

/// The two values a boolean-valued option takes, as its `ValueOptions`.
const BOOLEAN_VALUES: &[&str] = &["false", "true"];

/// The upper bound the reference states for an Auto Scaling group size, which
/// each instance count of a scheduled action is held to; the recorded
/// description of the minimum carries this `MaxValue` and `MinValue` 0.
const MAX_GROUP_SIZE: &str = "10000";

/// One option of the namespace as the reference defines it: its name, the value
/// type it publishes, the bounds it carries (`None` where it carries none), the
/// value set it draws from, and the default it publishes (`None` where it
/// publishes none — an action a configuration has not scheduled has no time, no
/// recurrence and no size of its own).
struct ScheduledOption {
    name: &'static str,
    value_type: &'static str,
    min_value: Option<&'static str>,
    max_value: Option<&'static str>,
    value_options: &'static [&'static str],
    default_value: Option<&'static str>,
}

/// Every option the reference defines in that namespace, in the order the
/// catalogue reports them (by option name). Source: the published
/// configuration-option reference named in the module note.
const SCHEDULED_OPTIONS: &[ScheduledOption] = &[
    ScheduledOption {
        name: "DesiredCapacity",
        value_type: SCALAR,
        min_value: Some("0"),
        max_value: Some(MAX_GROUP_SIZE),
        value_options: &[],
        default_value: None,
    },
    ScheduledOption {
        name: "EndTime",
        value_type: SCALAR,
        min_value: None,
        max_value: None,
        value_options: &[],
        default_value: None,
    },
    ScheduledOption {
        name: "MaxSize",
        value_type: SCALAR,
        min_value: Some("0"),
        max_value: Some(MAX_GROUP_SIZE),
        value_options: &[],
        default_value: None,
    },
    ScheduledOption {
        name: "MinSize",
        value_type: SCALAR,
        min_value: Some("0"),
        max_value: Some(MAX_GROUP_SIZE),
        value_options: &[],
        default_value: None,
    },
    ScheduledOption {
        name: "Recurrence",
        value_type: SCALAR,
        min_value: None,
        max_value: None,
        value_options: &[],
        default_value: None,
    },
    ScheduledOption {
        name: "StartTime",
        value_type: SCALAR,
        min_value: None,
        max_value: None,
        value_options: &[],
        default_value: None,
    },
    ScheduledOption {
        name: "Suspend",
        value_type: SCALAR,
        min_value: None,
        max_value: None,
        value_options: BOOLEAN_VALUES,
        default_value: Some("false"),
    },
];

/// One described option as the answer carries it, read member by member off ONE
/// element so an answer that attaches a restriction to the wrong option fails
/// rather than matching independent flat lists.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Described {
    namespace: String,
    name: String,
    value_type: String,
    user_defined: Option<String>,
    change_severity: String,
    description: Option<String>,
    value_options: Vec<String>,
    min_value: Option<String>,
    max_value: Option<String>,
    default_value: Option<String>,
}

/// Every option description `answer` carries, in document order.
fn described(answer: &Answer) -> Vec<Described> {
    answer
        .elements_at("Options/member")
        .iter()
        .map(|member| Described {
            namespace: member.value("Namespace").unwrap_or_default().to_string(),
            name: member.value("Name").unwrap_or_default().to_string(),
            value_type: member.value("ValueType").unwrap_or_default().to_string(),
            user_defined: member.value("UserDefined").map(str::to_string),
            change_severity: member
                .value("ChangeSeverity")
                .unwrap_or_default()
                .to_string(),
            description: member.value("Description").map(str::to_string),
            value_options: member
                .values_at("ValueOptions/member")
                .iter()
                .map(|value| (*value).to_string())
                .collect(),
            min_value: member.value("MinValue").map(str::to_string),
            max_value: member.value("MaxValue").map(str::to_string),
            default_value: member.value("DefaultValue").map(str::to_string),
        })
        .collect()
}

/// The descriptions `answer` carries for the namespace `namespace`.
fn described_in(answer: &Answer, namespace: &str) -> Vec<Described> {
    described(answer)
        .into_iter()
        .filter(|option| option.namespace == namespace)
        .collect()
}

/// The `(Namespace, Name)` pairs `answer` describes.
fn keys(answer: &Answer) -> Vec<(String, String)> {
    described(answer)
        .into_iter()
        .map(|option| (option.namespace, option.name))
        .collect()
}

/// `DescribeConfigurationOptions` with `params`, required to answer 200.
async fn options(emulator: &Emulator, params: &[(&str, &str)]) -> Answer {
    created(emulator, "DescribeConfigurationOptions", params).await
}

/// RULE: every option the platform names in the namespace is described, typed as
/// the reference states it.
///
/// The rows differ along the platform version the request names — a runtime that
/// adds container options of its own, one that adds none, and the catalogue's
/// first published version, whichever runtime that is — because the options of a
/// named resource belong to the Auto Scaling group EVERY platform version's
/// environment runs rather than to one runtime.
#[tokio::test]
async fn every_option_of_a_named_resource_is_described_for_every_platform_version() {
    let emulator = Emulator::new();
    let versions = [
        ("a runtime with container options", published_stack_of_category("Python").name()),
        ("a runtime with none", published_stack_of_category("Go").name()),
        ("the catalogue's first version", published_stack(0).name()),
    ];

    for (case, stack) in versions {
        let answer = options(&emulator, &[("SolutionStackName", &stack)]).await;
        let reported = described_in(&answer, SCHEDULED);
        let names: Vec<&str> = reported.iter().map(|option| option.name.as_str()).collect();
        let expected: Vec<&str> = SCHEDULED_OPTIONS.iter().map(|option| option.name).collect();
        assert_eq!(
            names, expected,
            "case {case:?}: expected every option of {SCHEDULED} described once, in the \
             catalogue's order, got {names:?}"
        );

        for (option, expected) in reported.iter().zip(SCHEDULED_OPTIONS) {
            let case = format!("{case}: {SCHEDULED} / {}", expected.name);
            assert_eq!(
                option.value_type, expected.value_type,
                "case {case:?}: expected ValueType {:?}, got {option:?}",
                expected.value_type
            );
            assert_eq!(
                option.user_defined.as_deref(),
                Some("false"),
                "case {case:?}: an option the PLATFORM defines is not user defined, got \
                 {option:?}"
            );
            assert_eq!(
                option.change_severity, NO_INTERRUPTION,
                "case {case:?}: expected ChangeSeverity {NO_INTERRUPTION:?}, got {option:?}"
            );
            assert_eq!(
                option.min_value.as_deref(),
                expected.min_value,
                "case {case:?}: expected MinValue {:?}, got {option:?}",
                expected.min_value
            );
            assert_eq!(
                option.max_value.as_deref(),
                expected.max_value,
                "case {case:?}: expected MaxValue {:?}, got {option:?}",
                expected.max_value
            );
            assert_eq!(
                option.value_options, expected.value_options,
                "case {case:?}: expected ValueOptions {:?}, got {option:?}",
                expected.value_options
            );
            assert_eq!(
                option.default_value.as_deref(),
                expected.default_value,
                "case {case:?}: expected DefaultValue {:?}, got {option:?}",
                expected.default_value
            );
            let description = option.description.clone().unwrap_or_default();
            assert!(
                !description.trim().is_empty(),
                "case {case:?}: every described option states what it does, got {option:?}"
            );
        }
    }
}

/// One narrowing row: the specification members the request sends, and the
/// `(Namespace, Name)` pairs the answer must then describe.
struct NarrowingCase {
    case: &'static str,
    specification: Vec<(&'static str, &'static str)>,
    expected: Vec<(&'static str, &'static str)>,
}

/// RULE: a specification naming an option of a named resource selects that
/// option, and the `ResourceName` beside it narrows nothing.
///
/// The rows differ along what the specification states — a resource name with a
/// namespace and an option name (the request a client writing a scheduled action
/// makes), the same without the resource name, a resource name with the
/// namespace alone, an option name alone that two namespaces define, and a
/// resource name with an option name that namespace does not hold — rather than
/// along which option happens to be named: three different option names are
/// used, one of each shape the table above carries.
#[tokio::test]
async fn a_specification_naming_an_option_of_a_named_resource_selects_it() {
    let emulator = Emulator::new();
    let stack = published_stack_of_category("Python").name();
    let whole_catalogue = keys(&options(&emulator, &[("SolutionStackName", &stack)]).await);
    assert!(
        whole_catalogue.len() > SCHEDULED_OPTIONS.len(),
        "case \"the whole catalogue\": a platform version defines more than one namespace, got \
         {whole_catalogue:?}"
    );

    let every_scheduled: Vec<(&str, &str)> = SCHEDULED_OPTIONS
        .iter()
        .map(|option| (SCHEDULED, option.name))
        .collect();
    let cases = vec![
        NarrowingCase {
            case: "a resource name beside a namespace and an option name",
            specification: vec![
                ("Options.member.1.ResourceName", "nightly-scale-down"),
                ("Options.member.1.Namespace", SCHEDULED),
                ("Options.member.1.OptionName", "MinSize"),
            ],
            expected: vec![(SCHEDULED, "MinSize")],
        },
        NarrowingCase {
            case: "the same option named without a resource name",
            specification: vec![
                ("Options.member.1.Namespace", SCHEDULED),
                ("Options.member.1.OptionName", "MinSize"),
            ],
            expected: vec![(SCHEDULED, "MinSize")],
        },
        NarrowingCase {
            case: "a resource name beside an option that publishes a value set",
            specification: vec![
                ("Options.member.1.ResourceName", "weekend-window"),
                ("Options.member.1.Namespace", SCHEDULED),
                ("Options.member.1.OptionName", "Suspend"),
            ],
            expected: vec![(SCHEDULED, "Suspend")],
        },
        NarrowingCase {
            case: "a resource name beside the namespace alone selects that whole namespace",
            specification: vec![
                ("Options.member.1.ResourceName", "weekend-window"),
                ("Options.member.1.Namespace", SCHEDULED),
            ],
            expected: every_scheduled.clone(),
        },
        NarrowingCase {
            // An option name without a namespace selects it wherever it is
            // defined, and the group and its scheduled actions both define a
            // maximum size.
            case: "an option name alone selects it in both namespaces that define it",
            specification: vec![("Options.member.1.OptionName", "MaxSize")],
            expected: vec![(ASG, "MaxSize"), (SCHEDULED, "MaxSize")],
        },
        NarrowingCase {
            case: "a resource name with an option name that namespace does not hold",
            specification: vec![
                ("Options.member.1.ResourceName", "nightly-scale-down"),
                ("Options.member.1.Namespace", SCHEDULED),
                ("Options.member.1.OptionName", "NotAnOptionOfThisNamespace"),
            ],
            expected: Vec::new(),
        },
    ];

    for NarrowingCase {
        case,
        specification,
        expected,
    } in cases
    {
        let mut params: Vec<(&str, &str)> = vec![("SolutionStackName", stack.as_str())];
        params.extend(specification.iter().copied());
        let answer = options(&emulator, &params).await;
        let reported = keys(&answer);
        let expected: Vec<(String, String)> = expected
            .iter()
            .map(|(namespace, name)| ((*namespace).to_string(), (*name).to_string()))
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the specification to select {expected:?}, got {reported:?}"
        );
    }
}

/// One row of the resource-name table: the name the specification states, and
/// whether a resource can be called that — so whether the specification names a
/// resource at all.
struct ResourceNameCase {
    case: &'static str,
    resource_name: String,
    names_a_resource: bool,
}

/// RULE: a `ResourceName` no resource of the environment's stack could carry
/// names no resource, so the specification carrying it selects no option — while
/// a name a resource can carry narrows nothing beyond the `(Namespace,
/// OptionName)` beside it.
///
/// The rows differ along the length of the name: the shortest a resource can
/// carry, a plain one, the longest logical id a stack resource can be addressed
/// by, and one character past that — which the member's modelled length still
/// admits, so the request is ANSWERED (with no descriptions) rather than refused.
/// The refusal past that modelled length is `all/constraint_clause_rules.rs`'s.
#[tokio::test]
async fn a_resource_name_no_stack_resource_could_carry_selects_no_option() {
    let emulator = Emulator::new();
    let stack = published_stack_of_category("Python").name();
    // The bound is the service's own, read from it rather than written here.
    let bound = eb::state::MAX_STACK_RESOURCE_NAME;

    let cases = [
        ResourceNameCase {
            case: "the shortest name a resource can carry",
            resource_name: "a".to_string(),
            names_a_resource: true,
        },
        ResourceNameCase {
            case: "a plain resource name",
            resource_name: "nightly-scale-down".to_string(),
            names_a_resource: true,
        },
        ResourceNameCase {
            case: "the longest logical id a stack resource can be addressed by",
            resource_name: "r".repeat(bound),
            names_a_resource: true,
        },
        ResourceNameCase {
            case: "one character past that length",
            resource_name: "r".repeat(bound + 1),
            names_a_resource: false,
        },
    ];

    for ResourceNameCase {
        case,
        resource_name,
        names_a_resource,
    } in &cases
    {
        let answer = options(
            &emulator,
            &[
                ("SolutionStackName", stack.as_str()),
                ("Options.member.1.ResourceName", resource_name.as_str()),
                ("Options.member.1.Namespace", SCHEDULED),
                ("Options.member.1.OptionName", "MinSize"),
            ],
        )
        .await;
        let reported = keys(&answer);
        let expected: Vec<(String, String)> = if *names_a_resource {
            vec![(SCHEDULED.to_string(), "MinSize".to_string())]
        } else {
            Vec::new()
        };
        assert_eq!(
            reported,
            expected,
            "case {case:?} (a {}-character name): expected the specification to select \
             {expected:?}, got {reported:?}",
            resource_name.chars().count()
        );
    }
}

/// The application the configuration sets below belong to.
const APPLICATION: &str = "scheduled-action-app";

/// One row of the configuration table: which scheduled actions the set
/// schedules, as `(Namespace, OptionName, Value, ResourceName)` settings.
struct ConfigurationCase {
    case: &'static str,
    /// The configuration template the row creates.
    template: &'static str,
    written: Vec<(&'static str, &'static str, &'static str, &'static str)>,
}

/// RULE: an option of a named resource is in a configuration only where that
/// configuration names the resource — the catalogue describes it either way.
///
/// The rows differ along what the configuration holds: nothing of that
/// namespace, one action's size, and two actions' sizes under different resource
/// names, which is what the resource name addresses.
#[tokio::test]
async fn an_option_of_a_named_resource_is_in_a_configuration_only_where_it_names_the_resource() {
    let emulator = Emulator::new();
    let stack = published_stack_of_category("Python").name();
    created(
        &emulator,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;

    let cases = vec![
        ConfigurationCase {
            case: "a set that names no scheduled action",
            template: "bare",
            written: Vec::new(),
        },
        ConfigurationCase {
            case: "a set that schedules one action",
            template: "one-action",
            written: vec![(SCHEDULED, "MinSize", "3", "nightly-scale-down")],
        },
        ConfigurationCase {
            case: "a set that schedules two actions",
            template: "two-actions",
            written: vec![
                (SCHEDULED, "MinSize", "3", "nightly-scale-down"),
                (SCHEDULED, "MinSize", "6", "weekend-window"),
            ],
        },
    ];

    for ConfigurationCase {
        case,
        template,
        written,
    } in cases
    {
        let mut params: Vec<(String, String)> = vec![
            ("ApplicationName".to_string(), APPLICATION.to_string()),
            ("TemplateName".to_string(), template.to_string()),
            ("SolutionStackName".to_string(), stack.clone()),
        ];
        params.extend(option_params(&written));
        created(
            &emulator,
            "CreateConfigurationTemplate",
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
        let mut reported: Vec<(String, String, String, String)> = reported_settings(&read)
            .into_iter()
            .filter(|(namespace, _, _, _)| namespace == SCHEDULED)
            .collect();
        reported.sort();
        // A configuration that NAMES one of those resources holds the WHOLE
        // option set of it: the settings the configuration was written with, and
        // the published default behind every other option of that resource.
        let mut named: Vec<&str> = Vec::new();
        for (_, _, _, resource_name) in &written {
            if !named.contains(resource_name) {
                named.push(resource_name);
            }
        }
        let mut expected: Vec<(String, String, String, String)> = Vec::new();
        for resource_name in &named {
            for option in SCHEDULED_OPTIONS {
                let value = written
                    .iter()
                    .find(|(_, option_name, _, named_resource)| {
                        (*option_name, *named_resource) == (option.name, *resource_name)
                    })
                    .map(|(_, _, value, _)| (*value).to_string())
                    .or_else(|| option.default_value.map(str::to_string))
                    .unwrap_or_default();
                expected.push((
                    SCHEDULED.to_string(),
                    option.name.to_string(),
                    value,
                    (*resource_name).to_string(),
                ));
            }
        }
        expected.sort();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the set to hold the whole option set of every action it \
             schedules and nothing of an action it names none of, got {reported:?}"
        );

        // The catalogue describes the namespace's options whatever the set
        // holds: the describe call is the discovery a client makes BEFORE it
        // writes one of these settings.
        let catalogue = options(
            &emulator,
            &[
                ("ApplicationName", APPLICATION),
                ("TemplateName", template),
            ],
        )
        .await;
        let names: Vec<String> = described_in(&catalogue, SCHEDULED)
            .into_iter()
            .map(|option| option.name)
            .collect();
        let expected_names: Vec<String> = SCHEDULED_OPTIONS
            .iter()
            .map(|option| option.name.to_string())
            .collect();
        assert_eq!(
            names, expected_names,
            "case {case:?}: the catalogue of the set's platform version describes every option \
             of {SCHEDULED}, got {names:?}"
        );
    }
}
