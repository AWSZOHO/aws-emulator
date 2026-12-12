// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `DescribeOptionGroupOptions`: the options each DB engine
//! publishes, and the settings each of those options publishes.
//!
//! Every call goes over the wire: the service is mounted on a `MultiServiceRouter`
//! exactly as the production router mounts it (through `db_instances::emulator`, the one
//! mounting helper this test target has), and each request is a real awsQuery form POST
//! carrying the SigV4 credential scope the router keys on. The assertions read the XML
//! the emulator answers with, so a handler that computed nothing could not pass them.
//!
//! The rules under test:
//!
//! * the report holds one entry per (option, major engine version) pair of the engine the
//!   request named — every option that engine publishes, once for each major engine
//!   version this front door publishes a build of that engine for — and nothing for an
//!   engine that publishes no option;
//! * each entry carries the option's published facts (description, permanence,
//!   persistence, the port it requires) and EVERY setting the option publishes, each with
//!   its published default, apply type, allowed-value list and modifiability;
//! * the defaults the report publishes are the values a group's option actually takes: an
//!   option added to a group with no setting value reports, through
//!   `DescribeOptionGroups`, exactly the defaults and the port this report published for
//!   it;
//! * `MajorEngineVersion` narrows the report to one version, and a request whose
//!   `EngineName`, `Filters`, `MaxRecords` or `Marker` the operation cannot serve is
//!   refused.
//!
//! The tables below span what those rules generalise over: EVERY entry of the option
//! catalogue on every engine that publishes it (the first two tests walk the catalogue
//! itself, so an entry added to it is covered without touching this file), every engine an
//! option group can be created for — including the four that publish no option at all —
//! options with and without settings, with and without a port, permanent and not,
//! settings of both published data types, allowed-value lists that are a value
//! enumeration, a `low-high` range and absent, and each published bound of `MaxRecords`
//! plus one value past each.

use service_com_amazonaws_rds_amazonrdsv19::state::option_catalog::{OptionFacts, OPTIONS};
use service_com_amazonaws_rds_amazonrdsv19::state::OPTION_GROUP_ENGINE_NAMES;
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, emulator, expect_error, expect_ok, optional_text, subtrees, text};
use crate::option_group_options::{create_group, describe, modify, the_option};

/// The query parameters of one call, owned so a table row can hold them.
type Params = Vec<(&'static str, String)>;

/// `DescribeOptionGroupOptions` with `params`, returning the raw status and body so a
/// refusal row can read them.
async fn options_call(router: &MultiServiceRouter, params: &Params) -> (u16, String) {
    call(router, "DescribeOptionGroupOptions", params).await
}

/// The whole report for `engine_name`, asserting the 200.
async fn report(router: &MultiServiceRouter, case: &str, engine_name: &str) -> String {
    let params: Params = vec![("EngineName", engine_name.to_string())];
    expect_ok(case, options_call(router, &params).await)
}

/// The `(Name, MajorEngineVersion)` of every entry a report holds, in the order reported.
fn reported_pairs(xml: &str) -> Vec<(String, String)> {
    subtrees(xml, "OptionGroupOption")
        .iter()
        .map(|entry| (text(entry, "Name"), text(entry, "MajorEngineVersion")))
        .collect()
}

/// The entries of a report that are about the option `name`, in the order reported.
fn entries_for(xml: &str, name: &str) -> Vec<String> {
    subtrees(xml, "OptionGroupOption")
        .into_iter()
        .filter(|entry| text(entry, "Name") == name)
        .collect()
}

/// Every major engine version this front door publishes for `engine`, each once, in the
/// order reported.
///
/// Read from `DescribeDBEngineVersions` itself rather than from a second list kept here,
/// so this expectation follows the one engine-version catalogue the emulator publishes.
/// `IncludeAll` is set so a line whose every build is deprecated counts too, and the
/// report is paged to the end, because the versions of one engine can outrun a page.
async fn published_major_versions(
    router: &MultiServiceRouter,
    case: &str,
    engine: &str,
) -> Vec<String> {
    let mut majors: Vec<String> = Vec::new();
    let mut marker: Option<String> = None;
    loop {
        let mut params: Params = vec![
            ("Engine", engine.to_string()),
            ("IncludeAll", "true".to_string()),
        ];
        if let Some(marker) = &marker {
            params.push(("Marker", marker.clone()));
        }
        let xml = expect_ok(case, call(router, "DescribeDBEngineVersions", &params).await);
        for version in subtrees(&xml, "DBEngineVersion") {
            let major = text(&version, "MajorEngineVersion");
            if !majors.contains(&major) {
                majors.push(major);
            }
        }
        marker = optional_text(&xml, "Marker");
        if marker.is_none() {
            return majors;
        }
    }
}

/// The catalogue options `engine` publishes, in catalogue order — the expectation side of
/// the report, read from the catalogue the emulator itself reads.
fn published_options(engine: &str) -> Vec<&'static OptionFacts> {
    OPTIONS
        .iter()
        .filter(|facts| facts.engines.contains(&engine))
        .collect()
}

/// Assert `<tag>` inside `xml` carries `expected`.
fn assert_member(case: &str, xml: &str, tag: &str, expected: &str) {
    let actual = optional_text(xml, tag);
    assert!(
        actual.as_deref() == Some(expected),
        "case {case:?}: expected <{tag}> {expected:?}, got {actual:?} in {xml}"
    );
}

/// Assert `xml` reports no `<tag>` at all.
fn assert_no_member(case: &str, xml: &str, tag: &str) {
    let actual = optional_text(xml, tag);
    assert!(
        actual.is_none(),
        "case {case:?}: expected no <{tag}>, got {actual:?} in {xml}"
    );
}

/// The one `<OptionGroupOptionSetting>` subtree named `name`.
fn the_setting(case: &str, entry: &str, name: &str) -> String {
    let found: Vec<String> = subtrees(entry, "OptionGroupOptionSetting")
        .into_iter()
        .filter(|setting| text(setting, "SettingName") == name)
        .collect();
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: expected exactly one setting named {name}, got {} in {entry}",
        found.len()
    );
    found.into_iter().next().expect("checked just above")
}

#[tokio::test]
async fn an_engine_reports_every_option_it_publishes_once_per_major_engine_version() {
    let router = emulator();
    // Every engine an option group can be created for, which includes the four that
    // publish no option at all (the Db2 editions and PostgreSQL).
    for engine in OPTION_GROUP_ENGINE_NAMES {
        let case = format!("engine {engine}");
        let majors = published_major_versions(&router, &case, engine).await;
        assert!(
            !majors.is_empty(),
            "case {case:?}: an engine an option group can be created for must publish at \
             least one engine version, got none"
        );

        let xml = report(&router, &case, engine).await;
        let mut expected: Vec<(String, String)> = Vec::new();
        for facts in published_options(engine) {
            for major in &majors {
                expected.push((facts.name.to_string(), major.clone()));
            }
        }
        let mut reported = reported_pairs(&xml);
        reported.sort();
        let mut sorted_expected = expected.clone();
        sorted_expected.sort();
        assert_eq!(
            reported, sorted_expected,
            "case {case:?}: expected the (option, major engine version) pairs \
             {sorted_expected:?}, got {reported:?} in {xml}"
        );
        // Every entry names the engine the request asked about, and the whole report fits
        // one page, so no marker is handed out.
        for entry in subtrees(&xml, "OptionGroupOption") {
            assert_member(&case, &entry, "EngineName", engine);
        }
        assert_no_member(&case, &xml, "Marker");
    }
}

#[tokio::test]
async fn an_option_is_reported_with_the_facts_and_settings_its_engine_publishes() {
    let router = emulator();
    // The whole catalogue, each option on each engine that publishes it.
    for facts in OPTIONS {
        for engine in facts.engines {
            let case = format!("{engine}/{}", facts.name);
            let majors = published_major_versions(&router, &case, engine).await;
            let xml = report(&router, &case, engine).await;
            let entries = entries_for(&xml, facts.name);
            assert_eq!(
                entries.len(),
                majors.len(),
                "case {case:?}: expected one entry per major engine version \
                 ({majors:?}), got {} in {xml}",
                entries.len()
            );

            for entry in &entries {
                let case = format!("{case} at {}", text(entry, "MajorEngineVersion"));
                assert_member(&case, entry, "Description", facts.description);
                assert_member(&case, entry, "Permanent", &facts.permanent.to_string());
                assert_member(&case, entry, "Persistent", &facts.persistent.to_string());
                // No catalogue option asks for auto minor version upgrade or is
                // restricted to one network type.
                assert_member(&case, entry, "VpcOnly", "false");
                assert_member(&case, entry, "RequiresAutoMinorEngineVersionUpgrade", "false");
                // "If required, the port configured for this option to use": an option
                // that publishes a port requires one and reports it as the default port;
                // one that publishes none requires none and reports no default port.
                match facts.port {
                    Some(port) => {
                        assert_member(&case, entry, "PortRequired", "true");
                        assert_member(&case, entry, "DefaultPort", &port.to_string());
                    }
                    None => {
                        assert_member(&case, entry, "PortRequired", "false");
                        assert_no_member(&case, entry, "DefaultPort");
                    }
                }
                // "The minimum required engine version for the option to be applied" is a
                // build of the line the entry is reported for, not an invented version:
                // the engine-version report has to publish `<major>.<minor>`.
                let major = text(entry, "MajorEngineVersion");
                let minor = text(entry, "MinimumRequiredMinorEngineVersion");
                let build = format!("{major}.{minor}");
                let versions = expect_ok(
                    &case,
                    call(
                        &router,
                        "DescribeDBEngineVersions",
                        &[
                            ("Engine", engine.to_string()),
                            ("EngineVersion", build.clone()),
                            ("IncludeAll", "true".to_string()),
                        ],
                    )
                    .await,
                );
                let published: Vec<String> = subtrees(&versions, "DBEngineVersion")
                    .iter()
                    .map(|version| text(version, "EngineVersion"))
                    .collect();
                assert_eq!(
                    published,
                    vec![build.clone()],
                    "case {case:?}: the minimum required version {build} must be a build \
                     this service publishes, got {published:?}"
                );

                // Every setting the option publishes, in the order it publishes them,
                // each with its published definition.
                let reported: Vec<String> = subtrees(entry, "OptionGroupOptionSetting")
                    .iter()
                    .map(|setting| text(setting, "SettingName"))
                    .collect();
                let expected: Vec<String> = facts
                    .settings
                    .iter()
                    .map(|setting| setting.name.to_string())
                    .collect();
                assert_eq!(
                    reported, expected,
                    "case {case:?}: expected the published settings {expected:?}, got \
                     {reported:?} in {entry}"
                );
                for published in facts.settings {
                    let case = format!("{case} setting {}", published.name);
                    let setting = the_setting(&case, entry, published.name);
                    assert_member(&case, &setting, "SettingDescription", published.description);
                    assert_member(&case, &setting, "ApplyType", published.apply_type);
                    assert_member(
                        &case,
                        &setting,
                        "IsModifiable",
                        &published.is_modifiable.to_string(),
                    );
                    // A published empty default is reported as an empty element, and a
                    // setting the catalogue publishes no value list for reports no
                    // `AllowedValues` member at all.
                    let default = optional_text(&setting, "DefaultValue").unwrap_or_default();
                    assert_eq!(
                        default, published.default_value,
                        "case {case:?}: expected <DefaultValue> {:?}, got {default:?} in \
                         {setting}",
                        published.default_value
                    );
                    if published.allowed_values.is_empty() {
                        assert_no_member(&case, &setting, "AllowedValues");
                    } else {
                        assert_member(&case, &setting, "AllowedValues", published.allowed_values);
                    }
                }
            }
        }
    }
}

#[tokio::test]
async fn a_groups_option_takes_the_defaults_and_port_this_report_publishes() {
    // One option of the catalogue per row, on the first engine that publishes it: the
    // report's defaults are compared with what the group's own option reports.
    for facts in OPTIONS {
        let engine = facts.engines[0];
        let case = format!("{engine}/{}", facts.name);
        // A fresh emulator per row, so one engine's group never competes with another's
        // for the per-region option-group quota.
        let router = emulator();
        let xml = report(&router, &case, engine).await;
        let entry = entries_for(&xml, facts.name)
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("case {case:?}: the engine must publish {} in {xml}", facts.name));
        let published_defaults: Vec<(String, String)> = subtrees(&entry, "OptionGroupOptionSetting")
            .iter()
            .map(|setting| {
                // "Indicates whether a value must be specified for this option setting":
                // what the report claims here is what the call below exercises, since it
                // adds the option setting NOTHING.
                assert_member(
                    &format!("{case} setting {}", text(setting, "SettingName")),
                    setting,
                    "IsRequired",
                    "false",
                );
                (
                    text(setting, "SettingName"),
                    optional_text(setting, "DefaultValue").unwrap_or_default(),
                )
            })
            .collect();
        let published_port = optional_text(&entry, "DefaultPort");

        // Add the option to a group, setting NO value, and read the group back.
        let group = format!(
            "defaults-{}",
            facts.name.to_ascii_lowercase().replace(['_', '.'], "-")
        );
        create_group(&router, &case, &group, engine).await;
        expect_ok(&case, modify(&router, &group, &[(facts.name, &[])], &[]).await);
        let described = describe(&router, &case, &group).await;
        let option = the_option(&case, &described, facts.name);

        // Every setting the group reports is the published setting, carrying the
        // published default both as its `DefaultValue` and — nothing having set one — as
        // its `Value`.
        for (name, default) in &published_defaults {
            let case = format!("{case} setting {name}");
            let found: Vec<String> = subtrees(&option, "OptionSetting")
                .into_iter()
                .filter(|setting| text(setting, "Name") == *name)
                .collect();
            assert_eq!(
                found.len(),
                1,
                "case {case:?}: expected exactly one <OptionSetting> named {name}, got {} \
                 in {option}",
                found.len()
            );
            let setting = found.into_iter().next().expect("checked just above");
            for tag in ["DefaultValue", "Value"] {
                let actual = optional_text(&setting, tag).unwrap_or_default();
                assert_eq!(
                    actual, *default,
                    "case {case:?}: expected <{tag}> {default:?}, the default this report \
                     publishes, got {actual:?} in {setting}"
                );
            }
        }
        let reported_settings: Vec<String> = subtrees(&option, "OptionSetting")
            .iter()
            .map(|setting| text(setting, "Name"))
            .collect();
        let mut sorted_reported = reported_settings.clone();
        sorted_reported.sort();
        let mut sorted_published: Vec<String> =
            published_defaults.iter().map(|(name, _)| name.clone()).collect();
        sorted_published.sort();
        assert_eq!(
            sorted_reported, sorted_published,
            "case {case:?}: expected the settings this report publishes \
             {sorted_published:?}, got {reported_settings:?} in {option}"
        );
        // The port the group's option listens on is the default port this report
        // published, and an option this report gives no default port reports none.
        let actual_port = optional_text(&option, "Port");
        assert_eq!(
            actual_port, published_port,
            "case {case:?}: expected <Port> {published_port:?}, the default port this \
             report publishes, got {actual_port:?} in {option}"
        );
    }
}

#[tokio::test]
async fn the_major_engine_version_filter_narrows_the_report_to_one_version() {
    let router = emulator();
    // An engine that publishes two options, so the filter is seen to narrow versions and
    // not options.
    let engine = "mysql";
    let majors = published_major_versions(&router, "mysql versions", engine).await;
    let expected: Vec<String> = published_options(engine)
        .into_iter()
        .map(|facts| facts.name.to_string())
        .collect();
    assert!(
        majors.len() > 1 && expected.len() > 1,
        "the engine under test must publish several versions and several options, got \
         {majors:?} and {expected:?}"
    );

    for major in &majors {
        let case = format!("{engine} at {major}");
        let params: Params = vec![
            ("EngineName", engine.to_string()),
            ("MajorEngineVersion", major.clone()),
        ];
        let xml = expect_ok(&case, options_call(&router, &params).await);
        let reported = reported_pairs(&xml);
        let mut names: Vec<String> = reported.iter().map(|(name, _)| name.clone()).collect();
        names.sort();
        let mut sorted_expected = expected.clone();
        sorted_expected.sort();
        assert_eq!(
            names, sorted_expected,
            "case {case:?}: expected every option of the engine, got {names:?} in {xml}"
        );
        for (name, version) in &reported {
            assert_eq!(
                version, major,
                "case {case:?}: entry {name} must be reported for the version the filter \
                 named, got {version:?}"
            );
        }
    }

    // A major engine version this engine publishes no build of selects no option: the
    // engine exists and offers nothing at that version.
    let case = format!("{engine} at a version it does not publish");
    let params: Params = vec![
        ("EngineName", engine.to_string()),
        ("MajorEngineVersion", "0.1".to_string()),
    ];
    let xml = expect_ok(&case, options_call(&router, &params).await);
    let reported = reported_pairs(&xml);
    assert!(
        reported.is_empty(),
        "case {case:?}: expected no entry, got {reported:?} in {xml}"
    );
}

#[tokio::test]
async fn a_request_this_report_cannot_serve_is_refused() {
    let router = emulator();
    // Each row: the case, the parameters, and the Query API code the refusal carries.
    let rows: Vec<(&str, Params, u16, &str)> = vec![
        (
            // "EngineName ... Valid Values: db2-ae db2-ce db2-se mariadb mysql oracle-ee
            // oracle-ee-cdb oracle-se2 oracle-se2-cdb postgres sqlserver-ee sqlserver-se
            // sqlserver-ex sqlserver-web" — a value outside that list names no engine
            // whose options could be reported.
            "an engine outside the published value list",
            vec![("EngineName", "not-an-engine".to_string())],
            400,
            "InvalidParameterValue",
        ),
        (
            // An engine this front door serves DB instances of, but which an option group
            // cannot be created for.
            "an engine no option group can be created for",
            vec![("EngineName", "aurora-mysql".to_string())],
            400,
            "InvalidParameterValue",
        ),
        (
            // The published names are lower case, so another casing names none of them.
            "a published engine name in the wrong case",
            vec![("EngineName", "MySQL".to_string())],
            400,
            "InvalidParameterValue",
        ),
        (
            // "Filters ... This parameter isn't currently supported."
            "a filter, which the member says is unsupported",
            vec![
                ("EngineName", "mysql".to_string()),
                ("Filters.Filter.1.Name", "engine-name".to_string()),
                ("Filters.Filter.1.Values.Value.1", "mysql".to_string()),
            ],
            400,
            "InvalidParameterValue",
        ),
        (
            // "MaxRecords ... Constraints: Minimum 20, maximum 100" — one value past each
            // published bound.
            "MaxRecords one below the documented minimum",
            vec![
                ("EngineName", "mysql".to_string()),
                ("MaxRecords", "19".to_string()),
            ],
            400,
            "InvalidParameterValue",
        ),
        (
            "MaxRecords one above the documented maximum",
            vec![
                ("EngineName", "mysql".to_string()),
                ("MaxRecords", "101".to_string()),
            ],
            400,
            "InvalidParameterValue",
        ),
        (
            // A `Marker` this front door's codec could not have produced names no
            // position in the report.
            "a marker no prior request handed out",
            vec![
                ("EngineName", "mysql".to_string()),
                ("Marker", "not-a-marker-this-service-issued".to_string()),
            ],
            400,
            "InvalidParameterValue",
        ),
    ];
    for (case, params, status, code) in rows {
        expect_error(case, options_call(&router, &params).await, status, code);
    }

    // Each published bound of `MaxRecords` is itself served.
    for max_records in ["20", "100"] {
        let case = format!("MaxRecords at the documented bound {max_records}");
        let params: Params = vec![
            ("EngineName", "mysql".to_string()),
            ("MaxRecords", max_records.to_string()),
        ];
        expect_ok(&case, options_call(&router, &params).await);
    }
}
