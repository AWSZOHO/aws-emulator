// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the Amazon Inspector CODE SECURITY surface: the scan
//! configuration slice — `CreateCodeSecurityScanConfiguration`,
//! `GetCodeSecurityScanConfiguration`, `ListCodeSecurityScanConfigurations` and
//! `DeleteCodeSecurityScanConfiguration` — and, in the second half of this file, the
//! repository-provider INTEGRATION slice: `CreateCodeSecurityIntegration`,
//! `GetCodeSecurityIntegration` and `ListCodeSecurityIntegrations`.
//!
//! The rule under test: a code security scan configuration is a stored resource — the
//! create mints its `ScanConfigurationArn` and records the name, level, scan configuration,
//! scope settings and tags it was sent; the get reports exactly that record (with the tag
//! set as a map and the periodic schedule the service chose, both covered by
//! `code_security_periodic_schedule`) plus the instants it was created and last updated at;
//! the list reports one summary per stored record, with the scan settings flattened onto
//! the summary's own members, and pages at `maxResults`; and the delete removes the record,
//! so a later get or delete of the same ARN is refused as a missing resource. A create the
//! request boundary refuses stores nothing at all, so the list never reports it — and
//! neither does a create whose `configuration` enables neither scan mode, which is refused
//! as invalid input because a configuration that enables none could never scan anything.
//!
//! Every request goes through the real `MultiServiceRouter` — routing, restJson1
//! deserialization, modelled-constraint validation, the handler, and restJson1
//! serialization — so what is asserted here is the wire behaviour a client sees.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The signed-request harness this crate's suites share: `router()` builds a router over
// its own engine, `post_in` sends one restJson1 POST signed for a region.
use crate::filters_and_enablement::{post_in, router};

/// The single account id every generated emulator presents
/// (`engine::emulator_account_id`).
const ACCOUNT: &str = "000000000000";

/// A well-formed `ScanConfigurationArn` this emulator never minted — for the not-found
/// paths, which need an ARN that passes the member's modelled `@pattern` and names no
/// stored configuration.
/// Source: `smithy_query(query="shape", shape="ScanConfigurationArn")`.
const UNMINTED_ARN: &str = "arn:aws:inspector2:us-east-1:000000000000:owner/000000000000/\
                            codesecurity-configuration/aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";

/// The refusal text both reads answer for an ARN that names no stored configuration:
/// Amazon Inspector's own wording for a scan configuration that does not exist.
const NOT_FOUND_MESSAGE: &str = "Scan configuration not found";

/// `CreateCodeSecurityScanConfiguration` — `POST /codesecurity/scan-configuration/create`.
async fn create_in(
    router: &MultiServiceRouter,
    region: &str,
    body: &Value,
) -> (u16, Option<String>, Value) {
    post_in(router, region, "/codesecurity/scan-configuration/create", body).await
}

/// `GetCodeSecurityScanConfiguration` — `POST /codesecurity/scan-configuration/get`.
async fn get(router: &MultiServiceRouter, arn: &str) -> (u16, Option<String>, Value) {
    post_in(
        router,
        "us-east-1",
        "/codesecurity/scan-configuration/get",
        &json!({ "scanConfigurationArn": arn }),
    )
    .await
}

/// `DeleteCodeSecurityScanConfiguration` — `POST /codesecurity/scan-configuration/delete`.
async fn delete(router: &MultiServiceRouter, arn: &str) -> (u16, Option<String>, Value) {
    post_in(
        router,
        "us-east-1",
        "/codesecurity/scan-configuration/delete",
        &json!({ "scanConfigurationArn": arn }),
    )
    .await
}

/// `ListCodeSecurityScanConfigurations` — `POST /codesecurity/scan-configuration/list`.
///
/// Both input members are bound to the QUERY STRING, so `query` is sent there and the body
/// carries nothing.
/// Source: `smithy_query(query="operation", operation="ListCodeSecurityScanConfigurations")`
/// — `nextToken` and `maxResults` are `httpQuery` members.
async fn list(router: &MultiServiceRouter, query: &str) -> (u16, Option<String>, Value) {
    let uri = if query.is_empty() {
        "/codesecurity/scan-configuration/list".to_string()
    } else {
        format!("/codesecurity/scan-configuration/list?{query}")
    };
    post_in(router, "us-east-1", &uri, &json!({})).await
}

/// Assert `arn` is a `ScanConfigurationArn` of `region` owned by `owner`, with the
/// hyphenated 36-character UUID id segment the real service mints.
///
/// Source: `smithy_query(query="shape", shape="ScanConfigurationArn")` — pattern
/// `^arn:(aws[a-zA-Z-]*)?:inspector2:[a-z]{2}(-gov)?-[a-z]+-\d{1}:\d{12}:owner/(\d{12}|o-[a-z0-9]{10,32})/codesecurity-configuration/[a-f0-9-]{36}$`.
fn assert_scan_configuration_arn(case: &str, arn: &str, region: &str, owner: &str) {
    let prefix =
        format!("arn:aws:inspector2:{region}:{owner}:owner/{owner}/codesecurity-configuration/");
    let id = arn.strip_prefix(&prefix).unwrap_or_else(|| {
        panic!("case {case:?}: expected an ARN starting {prefix:?}, got {arn:?}")
    });
    assert_eq!(
        id.len(),
        36,
        "case {case:?}: expected a 36-character id segment, got {id:?}"
    );
    assert!(
        id.chars()
            .all(|char| char.is_ascii_hexdigit() && !char.is_ascii_uppercase() || char == '-'),
        "case {case:?}: id segment outside [a-f0-9-], got {id:?}"
    );
    let groups: Vec<usize> = id.split('-').map(str::len).collect();
    assert_eq!(
        groups,
        vec![8, 4, 4, 4, 12],
        "case {case:?}: expected the hyphenated UUID grouping, got {id:?}"
    );
}

/// One create request: a row of the table below.
struct Row {
    case: &'static str,
    region: &'static str,
    name: String,
    /// A `ConfigurationLevel` token.
    level: &'static str,
    /// The `CodeSecurityScanConfiguration` as sent.
    configuration: Value,
    /// The `PeriodicScanFrequency` a schedule expression is owed for — set for a row whose
    /// periodic settings name a frequency without one, so the service chooses the schedule
    /// itself (see `code_security_periodic_schedule`).
    chosen_schedule_for: Option<&'static str>,
    /// The `ScopeSettings` as sent, absent for a general scan configuration.
    scope_settings: Option<Value>,
    tags: Option<Value>,
}

/// The create requests the round-trip test drives, spanning what the rule generalises
/// over: both `ConfigurationLevel` tokens, every `RuleSetCategory` token and the modelled
/// `ruleSetCategories` length bounds (1 and 3), the periodic settings with a cron expression
/// of their own / frequency only / absent and every `PeriodicScanFrequency` token, the
/// continuous-integration settings absent / one event / both events (the modelled maximum),
/// scope settings absent (a general configuration) and present (a default one), tags
/// absent / empty / present, the `ScanConfigurationName` length bounds (1 and 60), and
/// four regions.
///
/// Every row enables at least one scan mode, which is what a stored configuration must do
/// (`a_configuration_that_enables_no_scan_mode_is_refused`), so the rows span the WAYS of
/// enabling one: periodic settings alone, continuous-integration settings alone, and both
/// together.
///
/// Sources: `smithy_query(query="shape", shape="ConfigurationLevel,RuleSetCategory,RuleSetCategories,PeriodicScanFrequency,ContinuousIntegrationScanEvent,ContinuousIntegrationScanSupportedEvents,ProjectSelectionScope,ScanConfigurationName")`.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "account level, one rule set category, weekly periodic scan with its own expression",
            region: "us-east-1",
            // The shortest name the member's modelled length admits.
            name: "a".to_string(),
            level: "ACCOUNT",
            configuration: json!({
                "ruleSetCategories": ["SAST"],
                "periodicScanConfiguration": {
                    "frequency": "WEEKLY",
                    "frequencyExpression": "cron(0 0 ? * MON *)",
                },
            }),
            // The create named its own schedule, so that is the one stored.
            chosen_schedule_for: None,
            scope_settings: None,
            tags: None,
        },
        Row {
            case: "organization level, every rule set category, weekly periodic scan, default scope",
            region: "eu-west-2",
            name: "org-wide.scan_config:v1$".to_string(),
            level: "ORGANIZATION",
            configuration: json!({
                "ruleSetCategories": ["SAST", "IAC", "SCA"],
                "periodicScanConfiguration": { "frequency": "WEEKLY" },
            }),
            // The create named the frequency and no expression, so the service chooses the
            // weekly schedule itself.
            chosen_schedule_for: Some("WEEKLY"),
            scope_settings: Some(json!({ "projectSelectionScope": "ALL" })),
            tags: Some(json!({ "owner": "security-team", "costCenter": "4711" })),
        },
        Row {
            case: "monthly periodic scan with a cron expression, one CI event, empty tags",
            region: "ap-southeast-1",
            name: "monthly-with-expression".to_string(),
            level: "ACCOUNT",
            configuration: json!({
                "ruleSetCategories": ["IAC", "SCA"],
                "periodicScanConfiguration": {
                    "frequency": "MONTHLY",
                    "frequencyExpression": "cron(0 0 15 * ? *)",
                },
                "continuousIntegrationScanConfiguration": {
                    "supportedEvents": ["PULL_REQUEST"],
                },
            }),
            // The create named its own schedule, so that is the one stored.
            chosen_schedule_for: None,
            scope_settings: None,
            tags: Some(json!({})),
        },
        Row {
            case: "periodic scanning off, both CI events, longest name",
            region: "us-west-2",
            // The longest name the member's modelled length admits (60 characters).
            name: "n".repeat(60),
            level: "ACCOUNT",
            configuration: json!({
                "ruleSetCategories": ["SCA"],
                "periodicScanConfiguration": { "frequency": "NEVER" },
                "continuousIntegrationScanConfiguration": {
                    "supportedEvents": ["PULL_REQUEST", "PUSH"],
                },
            }),
            // `NEVER` names no schedule, so there is no expression to choose.
            chosen_schedule_for: None,
            scope_settings: Some(json!({ "projectSelectionScope": "ALL" })),
            tags: Some(json!({ "purpose": "code-security" })),
        },
        Row {
            case: "organization level, CI scans only, no scope settings",
            region: "eu-west-2",
            name: "ci-only".to_string(),
            level: "ORGANIZATION",
            configuration: json!({
                "ruleSetCategories": ["SAST", "SCA"],
                "continuousIntegrationScanConfiguration": { "supportedEvents": ["PUSH"] },
            }),
            chosen_schedule_for: None,
            scope_settings: None,
            tags: None,
        },
    ]
}

/// The create body of one row.
fn create_body(row: &Row) -> Value {
    let mut body = json!({
        "name": row.name,
        "level": row.level,
        "configuration": row.configuration,
    });
    if let Some(scope_settings) = &row.scope_settings {
        body["scopeSettings"] = scope_settings.clone();
    }
    if let Some(tags) = &row.tags {
        body["tags"] = tags.clone();
    }
    body
}

/// RULE: a created code security scan configuration is a stored record — the get reports
/// exactly the name, level, scan configuration, scope settings and tags the create was
/// sent, plus the instants it was created and last updated at; and the delete removes it,
/// so a later get or delete of its ARN is a 404.
#[tokio::test]
async fn a_created_configuration_is_read_back_as_stored_and_gone_after_delete() {
    for row in rows() {
        let case = row.case;
        let router = router();

        let (status, error_type, created) =
            create_in(&router, row.region, &create_body(&row)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateCodeSecurityScanConfiguration: expected 200, got {status} / \
             {created} ({error_type:?})"
        );
        let arn = created["scanConfigurationArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no scanConfigurationArn in {created}"))
            .to_string();
        assert_scan_configuration_arn(case, &arn, row.region, ACCOUNT);

        // The get reports the stored record, member by member.
        let (status, error_type, read) = get(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetCodeSecurityScanConfiguration: expected 200, got {status} / {read} \
             ({error_type:?})"
        );
        assert_eq!(
            read["scanConfigurationArn"],
            json!(arn),
            "case {case:?}: expected the created ARN, got {read}"
        );
        assert_eq!(
            read["name"],
            json!(row.name),
            "case {case:?}: expected the name as sent, got {read}"
        );
        assert_eq!(
            read["level"],
            json!(row.level),
            "case {case:?}: expected the level as sent, got {read}"
        );
        // The configuration as sent, with the schedule the service chose for a row that
        // named a frequency without one taken out — that schedule is asserted against its
        // own rule, not against a value this test carries.
        let mut reported = read["configuration"].clone();
        if let Some(frequency) = row.chosen_schedule_for {
            let periodic = reported["periodicScanConfiguration"]
                .as_object_mut()
                .unwrap_or_else(|| panic!("case {case:?}: no periodicScanConfiguration in {read}"));
            let expression = periodic
                .remove("frequencyExpression")
                .unwrap_or(Value::Null);
            let expression = expression.as_str().unwrap_or_else(|| {
                panic!("case {case:?}: expected a chosen frequencyExpression in {read}")
            });
            crate::code_security_periodic_schedule::assert_schedule_matches(
                case,
                frequency,
                expression,
            );
        }
        assert_eq!(
            reported, row.configuration,
            "case {case:?}: expected the configuration as sent, got {read}"
        );
        match &row.scope_settings {
            // Absent for a general scan configuration, and as sent for a default one.
            None => assert_eq!(
                read["scopeSettings"],
                Value::Null,
                "case {case:?}: expected no scopeSettings member, got {read}"
            ),
            Some(scope_settings) => assert_eq!(
                read["scopeSettings"], *scope_settings,
                "case {case:?}: expected the scope settings as sent, got {read}"
            ),
        }
        // The tag map is always reported: the map the create carried, and an empty one for
        // a create that carried no `tags` member at all.
        let expected_tags = row.tags.clone().unwrap_or_else(|| json!({}));
        assert_eq!(
            read["tags"], expected_tags,
            "case {case:?}: expected tags {expected_tags}, got {read}"
        );
        let created_at = crate::code_security_periodic_schedule::created_at(case, &read);
        let last_updated_at = read["lastUpdatedAt"]
            .as_f64()
            .unwrap_or_else(|| panic!("case {case:?}: no lastUpdatedAt timestamp in {read}"));
        assert_eq!(
            created_at, last_updated_at,
            "case {case:?}: a configuration that was never updated reports its creation \
             instant as its last update, got {read}"
        );
        assert!(
            created_at > 0.0,
            "case {case:?}: expected an epoch timestamp, got {created_at}"
        );

        // A get is a pure read: a second one answers exactly the same thing.
        let (status, _, again) = get(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a repeated get: expected 200, got {status} / {again}"
        );
        assert_eq!(
            again, read,
            "case {case:?}: a get must not change what a later caller sees, got {again}"
        );

        // The delete reports the ARN it removed.
        let (status, error_type, deleted) = delete(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteCodeSecurityScanConfiguration: expected 200, got {status} / \
             {deleted} ({error_type:?})"
        );
        assert_eq!(
            deleted["scanConfigurationArn"],
            json!(arn),
            "case {case:?}: expected the deleted ARN, got {deleted}"
        );

        // And the record is gone: both reads of it are a missing resource, whether the ARN
        // was deleted or never minted at all.
        for (attempt, candidate) in [("already deleted", arn.as_str()), ("never minted", UNMINTED_ARN)]
        {
            for (operation, answered) in [
                ("get", get(&router, candidate).await),
                ("delete", delete(&router, candidate).await),
            ] {
                let (status, error_type, body) = answered;
                assert_eq!(
                    status, 404,
                    "case {case:?}/{attempt}/{operation}: expected 404, got {status} / {body}"
                );
                assert_eq!(
                    error_type.as_deref(),
                    Some("ResourceNotFoundException"),
                    "case {case:?}/{attempt}/{operation}: expected ResourceNotFoundException, got \
                     {error_type:?} / {body}"
                );
                assert_eq!(
                    body["message"],
                    json!(NOT_FOUND_MESSAGE),
                    "case {case:?}/{attempt}/{operation}: unexpected refusal message, got {body}"
                );
            }
        }
    }
}

/// RULE: every create mints a NEW configuration with an ARN of its own — the ARN
/// identifies the record, so two configurations never share one, not even under the same
/// name, and deleting one leaves the others readable.
#[tokio::test]
async fn every_create_mints_a_distinct_configuration() {
    let router = router();
    // Rows differ along how many creates carry the SAME name: a repeated name is a second
    // configuration, not a second write to the first.
    let names = ["same", "same", "other", "same"];
    let mut created: Vec<(usize, String)> = Vec::new();
    for (index, name) in names.iter().enumerate() {
        let body = json!({
            "name": name,
            "level": "ACCOUNT",
            "configuration": {
                "ruleSetCategories": ["SAST"],
                "periodicScanConfiguration": { "frequency": "WEEKLY" },
            },
            // One tag per create, so each record carries something only it carries.
            "tags": { "index": index.to_string() },
        });
        let (status, error_type, response) = create_in(&router, "us-east-1", &body).await;
        assert_eq!(
            status, 200,
            "case {name:?}/{index}: CreateCodeSecurityScanConfiguration: expected 200, got \
             {status} / {response} ({error_type:?})"
        );
        let arn = response["scanConfigurationArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {name:?}/{index}: no scanConfigurationArn in {response}"))
            .to_string();
        created.push((index, arn));
    }

    let arns: BTreeSet<&str> = created.iter().map(|(_, arn)| arn.as_str()).collect();
    assert_eq!(
        arns.len(),
        created.len(),
        "expected one ARN per create, got {created:?}"
    );

    // Each ARN reads back its OWN record.
    for (index, arn) in &created {
        let (status, _, read) = get(&router, arn).await;
        assert_eq!(
            status, 200,
            "case {index}: expected 200 for {arn:?}, got {status} / {read}"
        );
        assert_eq!(
            read["name"],
            json!(names[*index]),
            "case {index}: expected the name this ARN was created with, got {read}"
        );
        assert_eq!(
            read["tags"],
            json!({ "index": index.to_string() }),
            "case {index}: expected the tags this ARN was created with, got {read}"
        );
    }

    // Deleting one record leaves every other one readable.
    let (deleted_index, deleted_arn) = created.remove(1);
    let (status, _, deleted) = delete(&router, &deleted_arn).await;
    assert_eq!(
        status, 200,
        "case {deleted_index}: expected 200 deleting {deleted_arn:?}, got {status} / {deleted}"
    );
    for (index, arn) in &created {
        let (status, _, read) = get(&router, arn).await;
        assert_eq!(
            status, 200,
            "case {index}: expected 200 after deleting another configuration, got {status} / \
             {read}"
        );
    }
}

/// The summary `ListCodeSecurityScanConfigurations` owes for the configuration `row` was
/// created as, under `arn`: the record's identity, plus the scan settings FLATTENED onto
/// the summary's own members. The periodic members are read off what the get reports
/// nested, because a row that named a frequency without an expression runs on the schedule
/// the SERVICE chose (asserted against its own rule in `code_security_periodic_schedule`),
/// not on one this table carries.
///
/// Source: `smithy_query(query="shape", shape="CodeSecurityScanConfigurationSummary")` —
/// `scanConfigurationArn`, `name`, `ownerAccountId` and `ruleSetCategories` are required,
/// and `periodicScanFrequency`, `frequencyExpression`,
/// `continuousIntegrationScanSupportedEvents` and `scopeSettings` are each reported only
/// when the configuration holds that setting.
fn expected_summary(row: &Row, arn: &str, read: &Value) -> Value {
    let mut summary = json!({
        "scanConfigurationArn": arn,
        "name": row.name,
        "ownerAccountId": ACCOUNT,
        "ruleSetCategories": row.configuration["ruleSetCategories"].clone(),
    });
    let periodic = &read["configuration"]["periodicScanConfiguration"];
    for (flattened, nested) in [
        ("periodicScanFrequency", "frequency"),
        ("frequencyExpression", "frequencyExpression"),
    ] {
        if !periodic[nested].is_null() {
            summary[flattened] = periodic[nested].clone();
        }
    }
    let events = &row.configuration["continuousIntegrationScanConfiguration"]["supportedEvents"];
    if !events.is_null() {
        summary["continuousIntegrationScanSupportedEvents"] = events.clone();
    }
    if let Some(scope_settings) = &row.scope_settings {
        summary["scopeSettings"] = scope_settings.clone();
    }
    summary
}

/// The summaries of `listed`, ordered by ARN so two answers over the same records compare
/// equal whatever order they were reported in.
fn summaries(case: &str, listed: &Value) -> Vec<Value> {
    let mut reported = listed["configurations"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no configurations list in {listed}"))
        .clone();
    reported.sort_by_key(|summary| {
        summary["scanConfigurationArn"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    });
    reported
}

/// RULE: the list reports one summary per STORED configuration — the identity the create
/// minted it under and the scan settings flattened onto the summary's members — and nothing
/// for an account that holds none.
///
/// Every row is created in one region, so what is asserted here is the flattening and not
/// which regions a list spans.
#[tokio::test]
async fn list_reports_a_flattened_summary_of_every_stored_configuration() {
    let router = router();

    // An account that has created nothing lists an empty set rather than an absent member.
    let (status, error_type, listed) = list(&router, "").await;
    assert_eq!(
        status, 200,
        "case \"no configurations\": expected 200, got {status} / {listed} ({error_type:?})"
    );
    assert_eq!(
        listed["configurations"],
        json!([]),
        "case \"no configurations\": expected an empty list, got {listed}"
    );
    assert_eq!(
        listed["nextToken"],
        Value::Null,
        "case \"no configurations\": expected no cursor, got {listed}"
    );

    let mut expected: Vec<Value> = Vec::new();
    for row in rows() {
        let case = row.case;
        let (status, error_type, created) =
            create_in(&router, "us-east-1", &create_body(&row)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateCodeSecurityScanConfiguration: expected 200, got {status} / \
             {created} ({error_type:?})"
        );
        let arn = created["scanConfigurationArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no scanConfigurationArn in {created}"))
            .to_string();
        let (status, _, read) = get(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetCodeSecurityScanConfiguration: expected 200, got {status} / {read}"
        );
        expected.push(expected_summary(&row, &arn, &read));
    }
    expected.sort_by_key(|summary| {
        summary["scanConfigurationArn"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    });

    let (status, error_type, listed) = list(&router, "").await;
    assert_eq!(
        status, 200,
        "case \"every configuration\": expected 200, got {status} / {listed} ({error_type:?})"
    );
    assert_eq!(
        summaries("every configuration", &listed),
        expected,
        "case \"every configuration\": expected one flattened summary per stored \
         configuration, got {listed}"
    );
    assert_eq!(
        listed["nextToken"],
        Value::Null,
        "case \"every configuration\": every record fits one page, so no cursor is owed, got \
         {listed}"
    );

    // A list is a pure read: a second one answers exactly the same thing.
    let (status, _, again) = list(&router, "").await;
    assert_eq!(
        status, 200,
        "case \"repeated list\": expected 200, got {status} / {again}"
    );
    assert_eq!(
        again, listed,
        "case \"repeated list\": a list must not change what a later caller sees, got {again}"
    );

    // A deleted record leaves the list, and the others stay in it.
    let removed = expected.remove(0);
    let arn = removed["scanConfigurationArn"].as_str().expect("an ARN");
    let (status, _, deleted) = delete(&router, arn).await;
    assert_eq!(
        status, 200,
        "case \"after a delete\": expected 200 deleting {arn:?}, got {status} / {deleted}"
    );
    let (status, _, listed) = list(&router, "").await;
    assert_eq!(
        status, 200,
        "case \"after a delete\": expected 200, got {status} / {listed}"
    );
    assert_eq!(
        summaries("after a delete", &listed),
        expected,
        "case \"after a delete\": a deleted configuration leaves the list, got {listed}"
    );
}

/// RULE: `maxResults` truncates the page and the `nextToken` it returns fetches exactly the
/// remainder, so paging yields every stored configuration exactly once.
///
/// Rows differ along how many configurations are stored and how large a page is asked for,
/// including both published bounds of the modelled 1..100 range and a page larger than the
/// result set.
/// Source: `smithy_query(query="operation", operation="ListCodeSecurityScanConfigurations")`
/// — `maxResults` range 1..100.
#[tokio::test]
async fn list_pages_at_max_results_and_yields_every_configuration_once() {
    for (total, page_size) in [(1usize, 1i64), (4, 1), (4, 2), (4, 3), (4, 4), (3, 100)] {
        let case = format!("total={total} maxResults={page_size}");
        let router = router();
        let mut created: Vec<String> = Vec::new();
        for index in 0..total {
            let body = json!({
                "name": format!("configuration-{index}"),
                "level": "ACCOUNT",
                "configuration": {
                    "ruleSetCategories": ["SAST"],
                    "periodicScanConfiguration": { "frequency": "WEEKLY" },
                },
            });
            let (status, error_type, response) = create_in(&router, "us-east-1", &body).await;
            assert_eq!(
                status, 200,
                "case {case:?}: CreateCodeSecurityScanConfiguration: expected 200, got {status} \
                 / {response} ({error_type:?})"
            );
            created.push(
                response["scanConfigurationArn"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {case:?}: no scanConfigurationArn in {response}"))
                    .to_string(),
            );
        }
        created.sort();

        let mut seen: Vec<String> = Vec::new();
        let mut next_token: Option<String> = None;
        let mut pages = 0usize;
        loop {
            let query = match &next_token {
                Some(token) => format!("maxResults={page_size}&nextToken={token}"),
                None => format!("maxResults={page_size}"),
            };
            let (status, error_type, listed) = list(&router, &query).await;
            assert_eq!(
                status, 200,
                "case {case:?}: ListCodeSecurityScanConfigurations: expected 200, got {status} / \
                 {listed} ({error_type:?})"
            );
            let page = listed["configurations"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: no configurations list in {listed}"));
            assert!(
                page.len() as i64 <= page_size,
                "case {case:?}: a page carried {} summaries",
                page.len()
            );
            for summary in page {
                seen.push(
                    summary["scanConfigurationArn"]
                        .as_str()
                        .unwrap_or_else(|| panic!("case {case:?}: no ARN in {summary}"))
                        .to_string(),
                );
            }
            pages += 1;
            assert!(
                pages <= total + 1,
                "case {case:?}: paging did not terminate after {pages} pages"
            );
            next_token = listed["nextToken"].as_str().map(str::to_string);
            if next_token.is_none() {
                break;
            }
        }

        let mut paged = seen.clone();
        paged.sort();
        paged.dedup();
        assert_eq!(
            paged.len(),
            seen.len(),
            "case {case:?}: paging reported a configuration twice, got {seen:?}"
        );
        assert_eq!(
            paged, created,
            "case {case:?}: paging must yield every stored configuration exactly once, got \
             {seen:?}"
        );
    }
}

/// RULE: a `nextToken` this service did not mint names no position, so the request is
/// refused as invalid input rather than answered from the start of the list.
#[tokio::test]
async fn list_refuses_a_next_token_it_did_not_mint() {
    let router = router();
    // Rows differ along the FORM of the token: not hex at all, hex of bytes that are no ARN
    // of this service, hex of an ARN of another service, and an odd-length hex string.
    let tokens = [
        "zzzz",
        &::hex::encode("nonsense"),
        &::hex::encode("arn:aws:s3:::bucket"),
        "abc",
    ];
    for token in tokens {
        let (status, error_type, answer) = list(&router, &format!("nextToken={token}")).await;
        assert_eq!(
            status, 400,
            "case {token:?}: expected 400, got {status} / {answer}"
        );
        assert_eq!(
            error_type.as_deref(),
            Some("ValidationException"),
            "case {token:?}: expected ValidationException, got {error_type:?} / {answer}"
        );
    }
}

/// RULE: a create the request boundary refuses stores NOTHING — no configuration is minted
/// for it, so the list reports none; and the same call with values the model admits
/// succeeds and is listed.
///
/// Rows differ along WHICH modelled constraint the request broke: an unmodelled token in a
/// list of enums, a list under its own `@length` minimum, an unmodelled scalar enum token, a
/// name outside its `@pattern`, and an unmodelled nested enum token.
/// Sources: `smithy_query(query="shape", shape="RuleSetCategory,RuleSetCategories,ConfigurationLevel,ScanConfigurationName,PeriodicScanFrequency")`.
#[tokio::test]
async fn a_refused_create_stores_no_configuration() {
    // Every row carries the SAME name, so what the list shows is whether the refused call
    // created anything under it.
    const NAME: &str = "refused-configuration";
    let rejected: [(&str, Value); 5] = [
        (
            "an unmodelled rule set category",
            json!({
                "name": NAME,
                "level": "ACCOUNT",
                "configuration": {
                    "ruleSetCategories": ["NOT_A_REAL_RULE_SET_CATEGORY"],
                    "periodicScanConfiguration": { "frequency": "WEEKLY" },
                },
            }),
        ),
        (
            "a rule set category list under its minimum",
            json!({
                "name": NAME,
                "level": "ACCOUNT",
                "configuration": { "ruleSetCategories": [] },
            }),
        ),
        (
            "an unmodelled configuration level",
            json!({
                "name": NAME,
                "level": "ACCOUNTS",
                "configuration": { "ruleSetCategories": ["SAST"] },
            }),
        ),
        (
            "a name outside its pattern",
            json!({
                "name": "a name with spaces",
                "level": "ACCOUNT",
                "configuration": { "ruleSetCategories": ["SAST"] },
            }),
        ),
        (
            "an unmodelled periodic scan frequency",
            json!({
                "name": NAME,
                "level": "ACCOUNT",
                "configuration": {
                    "ruleSetCategories": ["SAST"],
                    "periodicScanConfiguration": { "frequency": "FORTNIGHTLY" },
                },
            }),
        ),
    ];

    let router = router();
    for (case, body) in rejected {
        let (status, error_type, answer) = create_in(&router, "us-east-1", &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} / {answer}"
        );
        assert_eq!(
            error_type.as_deref(),
            Some("ValidationException"),
            "case {case:?}: expected ValidationException, got {error_type:?} / {answer}"
        );
        let (status, _, listed) = list(&router, "").await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListCodeSecurityScanConfigurations: expected 200, got {status} / \
             {listed}"
        );
        assert_eq!(
            listed["configurations"],
            json!([]),
            "case {case:?}: a refused create must store nothing, got {listed}"
        );
    }

    // The same call with values the model admits is served, and the list reports exactly it.
    let body = json!({
        "name": NAME,
        "level": "ACCOUNT",
        "configuration": {
            "ruleSetCategories": ["SAST"],
            "periodicScanConfiguration": { "frequency": "WEEKLY" },
        },
    });
    let (status, error_type, created) = create_in(&router, "us-east-1", &body).await;
    assert_eq!(
        status, 200,
        "case \"admitted values\": expected 200, got {status} / {created} ({error_type:?})"
    );
    let arn = created["scanConfigurationArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case \"admitted values\": no scanConfigurationArn in {created}"));
    let (status, _, listed) = list(&router, "").await;
    assert_eq!(
        status, 200,
        "case \"admitted values\": expected 200, got {status} / {listed}"
    );
    let reported = summaries("admitted values", &listed);
    assert_eq!(
        reported.len(),
        1,
        "case \"admitted values\": expected exactly the created configuration, got {listed}"
    );
    assert_eq!(
        reported[0]["scanConfigurationArn"],
        json!(arn),
        "case \"admitted values\": expected the created ARN, got {listed}"
    );
    assert_eq!(
        reported[0]["name"],
        json!(NAME),
        "case \"admitted values\": expected the name as sent, got {listed}"
    );
    assert_eq!(
        reported[0]["ruleSetCategories"],
        json!(["SAST"]),
        "case \"admitted values\": expected the rule set categories as sent, got {listed}"
    );
    assert_eq!(
        reported[0]["periodicScanFrequency"],
        json!("WEEKLY"),
        "case \"admitted values\": expected the periodic frequency as sent, got {listed}"
    );
}

/// The sentence a configuration enabling NEITHER scan mode is refused with: fixed text
/// naming the two scan modes, with nothing taken from the request or from state.
const NO_SCAN_MODE_MESSAGE: &str =
    "Either periodic scanning or continuous integration scanning must be enabled";

/// The `ValidationExceptionReason` tokens a refusal can state.
/// Source: `smithy_query(query="shape", shape="ValidationExceptionReason")` —
/// `CANNOT_PARSE | FIELD_VALIDATION_FAILED | OTHER`.
const VALIDATION_REASONS: [&str; 3] = ["CANNOT_PARSE", "FIELD_VALIDATION_FAILED", "OTHER"];

/// The `configuration` values that enable NO scan mode: no periodic schedule and no
/// continuous-integration settings. Rows span the FORMS that leave periodic scanning off —
/// the member absent, present but naming no frequency, and naming the frequency that turns
/// periodic scanning off — crossed with what the requirement does NOT depend on: how many
/// rule set categories are named, which ones, and their modelled `@length` bounds (1 and 3).
/// Sources: `smithy_query(query="shape", shape="RuleSetCategory,RuleSetCategories,PeriodicScanFrequency,PeriodicScanConfiguration")`
/// — `SAST | IAC | SCA`, list length 1..3; `WEEKLY | MONTHLY | NEVER`, with both members of
/// `PeriodicScanConfiguration` optional.
fn configurations_enabling_no_scan_mode() -> Vec<(&'static str, Value)> {
    vec![
        (
            "no periodic settings at all, one rule set category",
            json!({ "ruleSetCategories": ["SAST"] }),
        ),
        (
            "no periodic settings at all, another single rule set category",
            json!({ "ruleSetCategories": ["IAC"] }),
        ),
        (
            "no periodic settings at all, every rule set category",
            json!({ "ruleSetCategories": ["SAST", "IAC", "SCA"] }),
        ),
        (
            "periodic scanning turned off",
            json!({
                "ruleSetCategories": ["SCA", "SAST"],
                "periodicScanConfiguration": { "frequency": "NEVER" },
            }),
        ),
        (
            "periodic scanning turned off, with an expression of its own",
            json!({
                "ruleSetCategories": ["IAC"],
                "periodicScanConfiguration": {
                    "frequency": "NEVER",
                    "frequencyExpression": "cron(0 0 1 1 ? 2030)",
                },
            }),
        ),
        (
            "periodic settings naming no frequency at all",
            json!({
                "ruleSetCategories": ["SAST"],
                "periodicScanConfiguration": {},
            }),
        ),
    ]
}

/// Everything a create carries BESIDE its `configuration`: one row of the table below.
struct Envelope {
    case: &'static str,
    region: &'static str,
    name: String,
    /// A `ConfigurationLevel` token.
    level: &'static str,
    /// The `ScopeSettings` as sent, absent for a general scan configuration.
    scope_settings: Option<Value>,
    tags: Option<Value>,
}

/// The requests that surround a scan-mode-less `configuration` with everything else a create
/// can carry, so the refusal is shown to be about the configuration and nothing else: both
/// `ConfigurationLevel` tokens, the `ScanConfigurationName` length bounds, scope settings
/// absent (a general configuration) and present (a default one), tags absent / empty /
/// present, and several regions.
/// Sources: `smithy_query(query="shape", shape="ConfigurationLevel,ScanConfigurationName,ScopeSettings,ProjectSelectionScope,TagMap")`.
fn envelopes() -> Vec<Envelope> {
    vec![
        Envelope {
            case: "account level, shortest name, no scope settings, no tags",
            region: "us-east-1",
            name: "a".to_string(),
            level: "ACCOUNT",
            scope_settings: None,
            tags: None,
        },
        Envelope {
            case: "organization level, default scope, tags",
            region: "eu-west-2",
            name: "org-wide.scan_config:v1$".to_string(),
            level: "ORGANIZATION",
            scope_settings: Some(json!({ "projectSelectionScope": "ALL" })),
            tags: Some(json!({ "owner": "security-team" })),
        },
        Envelope {
            case: "account level, longest name, empty tags",
            region: "ap-southeast-1",
            name: "n".repeat(60),
            level: "ACCOUNT",
            scope_settings: None,
            tags: Some(json!({})),
        },
        Envelope {
            case: "organization level, default scope, no tags",
            region: "us-west-2",
            name: "no-scan-mode".to_string(),
            level: "ORGANIZATION",
            scope_settings: Some(json!({ "projectSelectionScope": "ALL" })),
            tags: None,
        },
    ]
}

/// RULE: a code security scan configuration decides when code is scanned, so one that
/// switches NEITHER scan mode on — no periodic settings and no continuous-integration
/// settings — is refused as invalid input (HTTP 400 `ValidationException`, with the fixed
/// sentence naming the two scan modes and a `ValidationExceptionReason`), and nothing is
/// stored for it; a configuration that switches either one on is created.
///
/// The refused rows cross every scan-mode-less `configuration`
/// (`configurations_enabling_no_scan_mode`) with every surrounding request
/// (`envelopes`), so the refusal is shown to depend on the configuration alone and the
/// sentence to interpolate nothing from the request.
#[tokio::test]
async fn a_configuration_that_enables_no_scan_mode_is_refused() {
    for (configuration_case, configuration) in configurations_enabling_no_scan_mode() {
        for envelope in envelopes() {
            let case = format!("{configuration_case} / {}", envelope.case);
            let region = envelope.region;
            let router = router();
            let mut body = json!({
                "name": envelope.name,
                "level": envelope.level,
                "configuration": configuration,
            });
            if let Some(scope_settings) = &envelope.scope_settings {
                body["scopeSettings"] = scope_settings.clone();
            }
            if let Some(tags) = &envelope.tags {
                body["tags"] = tags.clone();
            }

            let (status, error_type, answer) = create_in(&router, region, &body).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400, got {status} / {answer} ({error_type:?})"
            );
            assert_eq!(
                error_type.as_deref(),
                Some("ValidationException"),
                "case {case:?}: expected the ValidationException error type, got \
                 {error_type:?} / {answer}"
            );
            assert_eq!(
                answer["message"].as_str(),
                Some(NO_SCAN_MODE_MESSAGE),
                "case {case:?}: expected the scan-mode sentence, got {answer}"
            );
            let reason = answer["reason"].as_str().unwrap_or_default();
            assert!(
                VALIDATION_REASONS.contains(&reason),
                "case {case:?}: expected a modelled ValidationExceptionReason, got {answer}"
            );
            assert!(
                answer["scanConfigurationArn"].is_null(),
                "case {case:?}: a refused create mints no ARN, got {answer}"
            );

            // Nothing was stored for the refused call, in the region it was sent to or in
            // any other: the list reports no configuration at all.
            for listing_region in ["us-east-1", region] {
                let (status, _, listed) = post_in(
                    &router,
                    listing_region,
                    "/codesecurity/scan-configuration/list",
                    &json!({}),
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: ListCodeSecurityScanConfigurations in \
                     {listing_region:?}: expected 200, got {status} / {listed}"
                );
                assert_eq!(
                    listed["configurations"],
                    json!([]),
                    "case {case:?}: a refused create must store nothing, got {listed}"
                );
            }
        }
    }
}

/// RULE (the other side of it): a configuration that switches EITHER scan mode on is
/// created, so the refusal above is about enabling no scan mode and not about the members
/// themselves.
///
/// Rows span the ways of enabling one: the periodic settings scheduling scans, over every
/// `PeriodicScanFrequency` token that recurs and with and without an expression of their own;
/// the continuous-integration settings alone, over one event and both (the modelled maximum);
/// and both together, including periodic scanning turned off beside continuous-integration
/// scanning on.
/// Sources: `smithy_query(query="shape", shape="PeriodicScanFrequency,ContinuousIntegrationScanEvent,ContinuousIntegrationScanSupportedEvents")`.
#[tokio::test]
async fn a_configuration_that_enables_either_scan_mode_is_created() {
    let accepted: [(&str, Value); 6] = [
        (
            "weekly periodic scanning only",
            json!({
                "ruleSetCategories": ["SAST"],
                "periodicScanConfiguration": { "frequency": "WEEKLY" },
            }),
        ),
        (
            "monthly periodic scanning only",
            json!({
                "ruleSetCategories": ["IAC"],
                "periodicScanConfiguration": { "frequency": "MONTHLY" },
            }),
        ),
        (
            "periodic settings naming their own expression",
            json!({
                "ruleSetCategories": ["SCA"],
                "periodicScanConfiguration": {
                    "frequency": "MONTHLY",
                    "frequencyExpression": "cron(0 0 15 * ? *)",
                },
            }),
        ),
        (
            "continuous integration scanning on one event only",
            json!({
                "ruleSetCategories": ["SAST"],
                "continuousIntegrationScanConfiguration": { "supportedEvents": ["PUSH"] },
            }),
        ),
        (
            "continuous integration scanning on both events",
            json!({
                "ruleSetCategories": ["SAST", "IAC", "SCA"],
                "continuousIntegrationScanConfiguration": {
                    "supportedEvents": ["PULL_REQUEST", "PUSH"],
                },
            }),
        ),
        (
            "periodic scanning off, continuous integration scanning on",
            json!({
                "ruleSetCategories": ["SCA"],
                "periodicScanConfiguration": { "frequency": "NEVER" },
                "continuousIntegrationScanConfiguration": {
                    "supportedEvents": ["PULL_REQUEST"],
                },
            }),
        ),
    ];

    for (case, configuration) in accepted {
        let router = router();
        let body = json!({
            "name": "enabled-scan-mode",
            "level": "ACCOUNT",
            "configuration": configuration,
        });
        let (status, error_type, created) = create_in(&router, "us-east-1", &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} / {created} ({error_type:?})"
        );
        let arn = created["scanConfigurationArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no scanConfigurationArn in {created}"));

        // The configuration was really stored: the get reads back exactly the scan settings
        // the create was sent.
        let (status, error_type, read) = get(&router, arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetCodeSecurityScanConfiguration: expected 200, got {status} / \
             {read} ({error_type:?})"
        );
        for member in ["periodicScanConfiguration", "continuousIntegrationScanConfiguration"] {
            let sent = &configuration[member];
            let reported = &read["configuration"][member];
            assert_eq!(
                reported.is_null(),
                sent.is_null(),
                "case {case:?}: expected {member} to be reported exactly when it was sent, \
                 got {read}"
            );
        }
        assert_eq!(
            read["configuration"]["continuousIntegrationScanConfiguration"],
            configuration["continuousIntegrationScanConfiguration"],
            "case {case:?}: expected the continuous integration settings as sent, got {read}"
        );
    }
}

// ---------------------------------------------------------------------------
// The CODE SECURITY INTEGRATIONS with a source code repository provider:
// `CreateCodeSecurityIntegration`, `GetCodeSecurityIntegration` and
// `ListCodeSecurityIntegrations` — the other half of this service's code security
// surface, and the slice these suites reach through the same signed-request harness.
//
// The rule under test: an integration is a stored resource of the calling account —
// the create mints its `CodeSecurityIntegrationArn` and records the name, provider
// type, provider instance details and tags it was sent, pending the authorization the
// caller still owes its provider; both reads report that record and nothing else, the
// list reports one summary per stored record and pages at `maxResults`, and an ARN no
// create minted names no integration. A create from an account that has not switched
// Amazon Inspector code repository scanning on is refused and records nothing.
// ---------------------------------------------------------------------------

/// The refusal text both reads answer for an integration ARN that names no stored
/// integration: Amazon Inspector's own wording for an integration that does not exist.
const INTEGRATION_NOT_FOUND_MESSAGE: &str = "The specified integration does not exist.";

/// The refusal text a create answers an account that has not switched Amazon Inspector
/// code repository scanning on.
const NOT_CODE_SECURITY_ENABLED_MESSAGE: &str = "Invoking account is not Code Security enabled.";

/// `CreateCodeSecurityIntegration` — `POST /codesecurity/integration/create`.
async fn create_integration_in(
    router: &MultiServiceRouter,
    region: &str,
    body: &Value,
) -> (u16, Option<String>, Value) {
    post_in(router, region, "/codesecurity/integration/create", body).await
}

/// `GetCodeSecurityIntegration` — `POST /codesecurity/integration/get`.
async fn get_integration_in(
    router: &MultiServiceRouter,
    region: &str,
    arn: &str,
) -> (u16, Option<String>, Value) {
    post_in(
        router,
        region,
        "/codesecurity/integration/get",
        &json!({ "integrationArn": arn }),
    )
    .await
}

/// `ListCodeSecurityIntegrations` — `POST /codesecurity/integration/list`.
///
/// Both input members are bound to the QUERY STRING, so `query` is sent there and the body
/// carries nothing.
/// Source: `smithy_query(query="operation", operation="ListCodeSecurityIntegrations")` —
/// `nextToken` and `maxResults` are `httpQuery` members.
async fn list_integrations_in(
    router: &MultiServiceRouter,
    region: &str,
    query: &str,
) -> (u16, Option<String>, Value) {
    let uri = if query.is_empty() {
        "/codesecurity/integration/list".to_string()
    } else {
        format!("/codesecurity/integration/list?{query}")
    };
    post_in(router, region, &uri, &json!({})).await
}

/// Switch the named `ResourceScanType`s on for the calling account — `Enable`, which is how
/// an account activates Amazon Inspector code repository scanning.
async fn enable_scanning(router: &MultiServiceRouter, region: &str, resource_types: &[&str]) {
    let (status, error_type, body) = post_in(
        router,
        region,
        "/enable",
        &json!({ "resourceTypes": resource_types }),
    )
    .await;
    assert_eq!(
        status, 200,
        "Enable {resource_types:?}: expected 200, got {status} / {body} ({error_type:?})"
    );
}

/// Assert `arn` is a `CodeSecurityIntegrationArn` of `region` owned by this emulator's
/// account, with the hyphenated 36-character UUID id segment the real service mints.
///
/// Source: `smithy_query(query="shape", shape="CodeSecurityIntegrationArn")` — pattern
/// `^arn:(aws[a-zA-Z-]*)?:inspector2:[a-z]{2}(-gov)?-[a-z]+-\d{1}:\d{12}:codesecurity-integration/[a-f0-9-]{36}$`.
fn assert_integration_arn(case: &str, arn: &str, region: &str) {
    let prefix = format!("arn:aws:inspector2:{region}:{ACCOUNT}:codesecurity-integration/");
    let id = arn.strip_prefix(&prefix).unwrap_or_else(|| {
        panic!("case {case:?}: expected an ARN starting {prefix:?}, got {arn:?}")
    });
    assert_eq!(
        id.len(),
        36,
        "case {case:?}: expected a 36-character id segment, got {id:?}"
    );
    assert!(
        id.bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase() || byte == b'-'),
        "case {case:?}: expected the id segment to be lower-case hex and hyphens, got {id:?}"
    );
}

/// The `instanceUrl` the create's `details` named, which a read of the integration reports
/// back — and `Value::Null` for a create whose details name none.
/// Source: `smithy_query(query="shape", shape="CreateIntegrationDetail")` — the union's
/// `gitlabSelfManaged` and `githubEnterprise` members each carry an `instanceUrl`.
fn sent_instance_url(body: &Value) -> Value {
    for member in ["gitlabSelfManaged", "githubEnterprise"] {
        let sent = &body["details"][member]["instanceUrl"];
        if !sent.is_null() {
            return sent.clone();
        }
    }
    Value::Null
}

/// The `vpcConfiguration` a read of the integration reports: the one the create's `details`
/// carried WITHOUT the TLS certificate it supplied to trust the provider instance, which is
/// connection material no read reports back. `Value::Null` for details that carried no VPC
/// configuration at all.
fn reported_vpc_configuration(body: &Value) -> Value {
    for member in ["gitlabSelfManaged", "githubEnterprise"] {
        let sent = &body["details"][member]["vpcConfiguration"];
        if let Some(settings) = sent.as_object() {
            let mut reported = settings.clone();
            reported.remove("tlsCertificate");
            return Value::Object(reported);
        }
    }
    Value::Null
}

/// The creates this slice is tested over: rows differ along the provider type, whether the
/// create carries provider `details` at all, whether those details carry a VPC
/// configuration, the tags, the shape of the name (the modelled 1- and 60-character bounds
/// and the punctuation its pattern admits) and the Region the call is signed for.
/// Sources: `smithy_query(query="shape", shape="IntegrationType,IntegrationName,CreateIntegrationDetail,CodeSecurityIntegrationVpcConfiguration")`.
fn integration_rows() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "github, no details, no tags",
            "us-east-1",
            json!({ "name": "github-integration", "type": "GITHUB" }),
        ),
        (
            "gitlab self managed in a VPC, one tag, shortest name",
            "eu-west-2",
            json!({
                "name": "g",
                "type": "GITLAB_SELF_MANAGED",
                "details": {
                    "gitlabSelfManaged": {
                        "instanceUrl": "https://gitlab.example.internal",
                        "accessToken": "glpat-example-access-token",
                        "vpcConfiguration": {
                            "vpcId": "vpc-0123456789abcdef0",
                            "vpcEndpointId": "vpce-0123456789abcdef0",
                            "tlsCertificate": "-----BEGIN CERTIFICATE-----example-----END CERTIFICATE-----",
                        },
                    },
                },
                "tags": { "env": "prod" },
            }),
        ),
        (
            "github enterprise server reached without a VPC, two tags",
            "ap-southeast-2",
            json!({
                "name": "ghes.integration-1$:_",
                "type": "GITHUB_ENTERPRISE_SERVER",
                "details": {
                    "githubEnterprise": { "instanceUrl": "https://ghes.example.internal" },
                },
                "tags": { "team": "appsec", "env": "staging" },
            }),
        ),
        (
            "longest name the model admits",
            "us-west-2",
            json!({
                "name": "a123456789-123456789_123456789$123456789:123456789.123456789",
                "type": "GITHUB",
                "tags": {},
            }),
        ),
    ]
}

/// RULE: a created code security integration is a stored resource — the create mints its
/// ARN in the Region the call is signed for and records what it was sent, and both reads
/// report that record: the get every member of it, the list one summary of it.
#[tokio::test]
async fn a_created_integration_is_read_back_and_listed() {
    for (case, region, body) in integration_rows() {
        let router = router();
        enable_scanning(&router, region, &["CODE_REPOSITORY"]).await;

        let (status, error_type, created) = create_integration_in(&router, region, &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateCodeSecurityIntegration: expected 200, got {status} / \
             {created} ({error_type:?})"
        );
        let arn = created["integrationArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no integrationArn in {created}"))
            .to_string();
        assert_integration_arn(case, &arn, region);
        // The setup is a two-call flow, so a created integration is pending the
        // authorization the caller completes with its provider.
        assert_eq!(
            created["status"], "PENDING",
            "case {case:?}: expected a created integration to report PENDING, got {created}"
        );

        let (status, error_type, read) = get_integration_in(&router, region, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetCodeSecurityIntegration: expected 200, got {status} / {read} \
             ({error_type:?})"
        );
        assert_eq!(
            read["integrationArn"], arn,
            "case {case:?}: expected the ARN the create minted, got {read}"
        );
        assert_eq!(
            read["name"], body["name"],
            "case {case:?}: expected the name the create sent, got {read}"
        );
        assert_eq!(
            read["type"], body["type"],
            "case {case:?}: expected the provider type the create sent, got {read}"
        );
        assert_eq!(
            read["status"], created["status"],
            "case {case:?}: expected the status the create reported, got {read}"
        );
        assert!(
            read["statusReason"].as_str().is_some_and(|reason| !reason.is_empty()),
            "case {case:?}: expected a statusReason beside the status, got {read}"
        );
        assert_eq!(
            read["instanceUrl"],
            sent_instance_url(&body),
            "case {case:?}: expected the provider instance the create's details named, got \
             {read}"
        );
        assert_eq!(
            read["vpcConfiguration"],
            reported_vpc_configuration(&body),
            "case {case:?}: expected the network path the create's details carried, without \
             the TLS certificate it supplied, got {read}"
        );
        // Nothing the caller handed over to authenticate the connection comes back out of
        // the service: not the provider access token, and not the certificate.
        let serialized = read.to_string();
        for secret in ["glpat-example-access-token", "BEGIN CERTIFICATE"] {
            assert!(
                !serialized.contains(secret),
                "case {case:?}: expected no connection credential in the read, got {read}"
            );
        }
        assert_eq!(
            read["tags"],
            body["tags"].as_object().cloned().map_or_else(
                || json!({}),
                Value::Object
            ),
            "case {case:?}: expected the tags the create carried, got {read}"
        );
        // Nothing has updated the integration, so it reports the instant it was created as
        // the instant it was last updated.
        assert!(
            read["createdOn"].is_number() && read["createdOn"] == read["lastUpdateOn"],
            "case {case:?}: expected createdOn to equal lastUpdateOn on a never-updated \
             integration, got {read}"
        );

        let (status, error_type, listed) = list_integrations_in(&router, region, "").await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListCodeSecurityIntegrations: expected 200, got {status} / \
             {listed} ({error_type:?})"
        );
        let summaries = listed["integrations"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: no integrations array in {listed}"));
        assert_eq!(
            summaries.len(),
            1,
            "case {case:?}: expected exactly the one stored integration, got {listed}"
        );
        // Every member of the summary is one the get reports for the same integration, so
        // the two reads cannot disagree about one record.
        for member in [
            "integrationArn",
            "name",
            "type",
            "status",
            "statusReason",
            "createdOn",
            "lastUpdateOn",
        ] {
            assert_eq!(
                summaries[0][member], read[member],
                "case {case:?}: expected the list's {member} to agree with the get, got \
                 {listed}"
            );
        }
        assert!(
            listed["nextToken"].is_null(),
            "case {case:?}: expected no page cursor for a single-page list, got {listed}"
        );
    }
}

/// RULE: every create mints a distinct integration, and the list reports each stored one
/// exactly once, at most `maxResults` per page, walking the whole set through the cursors it
/// hands out.
///
/// Rows differ along the page size, from one record per page to every record at once and
/// one past that.
#[tokio::test]
async fn list_pages_at_max_results_and_yields_every_integration_once() {
    const NAMES: [&str; 5] = ["alpha", "bravo", "charlie", "delta", "echo"];

    for page_size in [1usize, 2, 5, 6] {
        let case = format!("maxResults={page_size}");
        let router = router();
        enable_scanning(&router, "us-east-1", &["CODE_REPOSITORY"]).await;

        let mut minted = BTreeSet::new();
        for name in NAMES {
            let (status, error_type, created) = create_integration_in(
                &router,
                "us-east-1",
                &json!({ "name": name, "type": "GITHUB" }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: create {name:?}: expected 200, got {status} / {created} \
                 ({error_type:?})"
            );
            let arn = created["integrationArn"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no integrationArn in {created}"))
                .to_string();
            assert!(
                minted.insert(arn.clone()),
                "case {case:?}: expected every create to mint a distinct ARN, {arn:?} repeated"
            );
        }

        let mut walked: Vec<String> = Vec::new();
        let mut query = format!("maxResults={page_size}");
        loop {
            let (status, error_type, page) =
                list_integrations_in(&router, "us-east-1", &query).await;
            assert_eq!(
                status, 200,
                "case {case:?}: list: expected 200, got {status} / {page} ({error_type:?})"
            );
            let listed = page["integrations"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: no integrations array in {page}"));
            assert!(
                listed.len() <= page_size,
                "case {case:?}: expected at most {page_size} per page, got {page}"
            );
            for summary in listed {
                walked.push(
                    summary["integrationArn"]
                        .as_str()
                        .unwrap_or_else(|| panic!("case {case:?}: no ARN in {summary}"))
                        .to_string(),
                );
            }
            match page["nextToken"].as_str() {
                Some(token) => query = format!("maxResults={page_size}&nextToken={token}"),
                None => break,
            }
        }

        assert_eq!(
            walked.len(),
            NAMES.len(),
            "case {case:?}: expected each stored integration once, got {walked:?}"
        );
        assert_eq!(
            walked.iter().cloned().collect::<BTreeSet<String>>(),
            minted,
            "case {case:?}: expected the pages to walk exactly the created integrations, got \
             {walked:?}"
        );
    }
}

/// RULE: a `nextToken` this service did not mint names no position in the list, so it is
/// refused as invalid input rather than answered from the start of the list.
///
/// Rows differ along the shape of the token: empty, not hex at all, hex of a value that is
/// no ARN of this service, and hex of another service's ARN.
#[tokio::test]
async fn list_integrations_refuses_a_next_token_it_did_not_mint() {
    // Each non-empty row is the hex coding the cursors of this service use, over bytes that
    // are not one of its ARNs.
    let tokens: [(&str, &str); 4] = [
        ("empty", ""),
        ("not hex at all", "nope-not-hex"),
        // hex of "not-an-arn"
        ("hex of a value that is no ARN", "6e6f742d616e2d61726e"),
        // hex of "arn:aws:s3:::bucket"
        (
            "hex of another service's ARN",
            "61726e3a6177733a73333a3a3a6275636b6574",
        ),
    ];

    let router = router();
    enable_scanning(&router, "us-east-1", &["CODE_REPOSITORY"]).await;
    let (status, _, created) = create_integration_in(
        &router,
        "us-east-1",
        &json!({ "name": "token-probe", "type": "GITHUB" }),
    )
    .await;
    assert_eq!(status, 200, "a create for the token probe: got {created}");

    for (case, token) in tokens {
        let (status, error_type, refused) =
            list_integrations_in(&router, "us-east-1", &format!("nextToken={token}")).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400 for a token this service did not mint, got {status} / \
             {refused}"
        );
        assert_eq!(
            error_type.as_deref().map(|value| value
                .rsplit('#')
                .next()
                .unwrap_or(value)
                .to_string()),
            Some("ValidationException".to_string()),
            "case {case:?}: expected ValidationException, got {error_type:?} / {refused}"
        );
    }
}

/// RULE: a code security integration belongs to an account that has Amazon Inspector code
/// repository scanning switched on, so a create from an account that has not switched it on
/// is refused and records nothing.
///
/// Rows differ along what the account did switch on: nothing at all, and other scan types
/// but not code repository scanning — and, on the other side of the rule, code repository
/// scanning alone and beside another type.
#[tokio::test]
async fn create_integration_is_gated_on_code_repository_scanning() {
    let refused: [(&str, &[&str]); 3] = [
        ("Amazon Inspector never enabled", &[]),
        ("EC2 scanning only", &["EC2"]),
        (
            "every scan type but code repository scanning",
            &["EC2", "ECR", "LAMBDA", "LAMBDA_CODE"],
        ),
    ];

    for (case, enabled) in refused {
        let router = router();
        if !enabled.is_empty() {
            enable_scanning(&router, "us-east-1", enabled).await;
        }

        let (status, error_type, body) = create_integration_in(
            &router,
            "us-east-1",
            &json!({ "name": "gated", "type": "GITHUB" }),
        )
        .await;
        assert_eq!(
            status, 403,
            "case {case:?}: expected 403 for an account without code repository scanning, got \
             {status} / {body}"
        );
        assert_eq!(
            body["message"], NOT_CODE_SECURITY_ENABLED_MESSAGE,
            "case {case:?}: expected the access refusal wording, got {body} ({error_type:?})"
        );

        // Nothing was recorded for the refused create, so the list reports no integration.
        let (status, _, listed) = list_integrations_in(&router, "us-east-1", "").await;
        assert_eq!(
            status, 200,
            "case {case:?}: list after a refused create: expected 200, got {listed}"
        );
        assert_eq!(
            listed["integrations"],
            json!([]),
            "case {case:?}: expected a refused create to store nothing, got {listed}"
        );
    }

    let accepted: [(&str, &[&str]); 2] = [
        ("code repository scanning alone", &["CODE_REPOSITORY"]),
        (
            "code repository scanning beside another type",
            &["EC2", "CODE_REPOSITORY"],
        ),
    ];
    for (case, enabled) in accepted {
        let router = router();
        enable_scanning(&router, "us-east-1", enabled).await;
        let (status, error_type, created) = create_integration_in(
            &router,
            "us-east-1",
            &json!({ "name": "gated", "type": "GITHUB" }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 once code repository scanning is on, got {status} / \
             {created} ({error_type:?})"
        );
    }
}

/// RULE: an ARN no create minted names no integration, so a read of one is refused as a
/// missing resource — whatever Region or id it is well formed for.
#[tokio::test]
async fn get_integration_refuses_an_arn_it_never_minted() {
    let unminted: [(&str, &str); 3] = [
        (
            "all-zero id",
            "arn:aws:inspector2:us-east-1:000000000000:codesecurity-integration/\
             00000000-0000-0000-0000-000000000000",
        ),
        (
            "another Region",
            "arn:aws:inspector2:eu-west-2:000000000000:codesecurity-integration/\
             aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
        ),
        (
            "another account",
            "arn:aws:inspector2:us-east-1:123456789012:codesecurity-integration/\
             1a2b3c4d-5e6f-7a8b-9c0d-1e2f3a4b5c6d",
        ),
    ];

    let router = router();
    enable_scanning(&router, "us-east-1", &["CODE_REPOSITORY"]).await;
    // One integration really is stored, so what the reads below report is "not this ARN"
    // rather than "no integrations at all".
    let (status, _, created) = create_integration_in(
        &router,
        "us-east-1",
        &json!({ "name": "stored", "type": "GITHUB" }),
    )
    .await;
    assert_eq!(status, 200, "a stored integration to read past: got {created}");

    for (case, arn) in unminted {
        let (status, error_type, refused) = get_integration_in(&router, "us-east-1", arn).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected 404 for an ARN this emulator never minted, got {status} / \
             {refused}"
        );
        assert_eq!(
            error_type.as_deref().map(|value| value
                .rsplit('#')
                .next()
                .unwrap_or(value)
                .to_string()),
            Some("ResourceNotFoundException".to_string()),
            "case {case:?}: expected ResourceNotFoundException, got {error_type:?} / {refused}"
        );
        assert_eq!(
            refused["message"], INTEGRATION_NOT_FOUND_MESSAGE,
            "case {case:?}: expected the not-found wording, got {refused}"
        );
    }
}
