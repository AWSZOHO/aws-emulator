// SPDX-License-Identifier: CC0-1.0

//! Two rules about what a workload read answers.
//!
//! 1. Every modelled `Timestamp` this service reports in the protocol's default
//!    epoch-seconds form — every member the model leaves without a `@timestampFormat`
//!    (`smithy_query(query="shape", shape="Workload")`) — is the whole epoch SECOND the
//!    stored instant falls in, so a response never carries a fraction of a second.
//! 2. An update applies the members its request carries and leaves the ones it omits
//!    alone, at every level of the record it writes: a nested configuration structure is
//!    merged MEMBER BY MEMBER, exactly as `UpdateGlobalSettings` merges the account's own
//!    nested Jira configuration.

use serde_json::{json, Value};

use super::workload_harness::{
    created_id, minimal_create, minimal_profile, review_template, Answer, Client,
};

use service_com_amazonaws_wellarchitected_wellarchitectedapiservicelambda::state;

/// The lens every workload under test reviews, by the alias AWS publishes it under.
const FRAMEWORK_LENS: &str = "wellarchitected";

/// The members this service answers an instant in, in the epoch-seconds form: the
/// `Timestamp` members of the workload, lens, lens review, milestone, profile, profile
/// template, review template and consolidated-report shapes, none of which the model gives
/// a `@timestampFormat` (`smithy_query(query="shape",
/// shape="Workload,LensSummary,LensReview,Milestone,Profile,ProfileTemplate,ReviewTemplateSummary,JiraConfiguration")`).
const EPOCH_SECOND_MEMBERS: [&str; 5] = [
    "CreatedAt",
    "UpdatedAt",
    "RecordedAt",
    "LastSyncedTime",
    "ReviewRestrictionDate",
];

/// Every instant `body` reports, as `(the JSON path that reaches it, the value as sent)`:
/// every member [`EPOCH_SECOND_MEMBERS`] names, at any depth, including inside a list.
fn reported_instants(body: &Value) -> Vec<(String, Value)> {
    let mut found: Vec<(String, Value)> = Vec::new();
    collect_instants(body, "$", &mut found);
    found
}

fn collect_instants(node: &Value, path: &str, found: &mut Vec<(String, Value)>) {
    match node {
        Value::Object(members) => {
            for (name, value) in members {
                let child = format!("{path}.{name}");
                if EPOCH_SECOND_MEMBERS.contains(&name.as_str()) {
                    found.push((child.clone(), value.clone()));
                }
                collect_instants(value, &child, found);
            }
        }
        Value::Array(entries) => {
            for (index, entry) in entries.iter().enumerate() {
                collect_instants(entry, &format!("{path}[{index}]"), found);
            }
        }
        _ => {}
    }
}

/// Rule 1 over every read that reports an instant. The rows are the operations that
/// project a stored instant — the workload and its lens reviews, its milestones, the lens
/// catalog, a profile and the template it is built from, a review template, and the
/// consolidated report over the account — so the rule is asserted on every shape that
/// carries one rather than on the workload alone.
#[tokio::test]
async fn every_reported_instant_is_a_whole_epoch_second() {
    let client = Client::new();

    let workload_id = created_id(
        &client
            .create(minimal_create("instants", "tok-instants"))
            .await,
        "instants",
    );
    // A sync with the integrated service records the instant a question was last synced,
    // which `GetAnswer` reports as `JiraConfiguration$LastSyncedTime`. The account's own
    // Jira settings are what give that sync its effect.
    let settings = client
        .send(
            "PATCH",
            "/global-settings",
            Some(json!({
                "JiraConfiguration": {
                    "IssueManagementStatus": "ENABLED",
                    "IssueManagementType": "AUTO",
                    "JiraProjectKey": "WA",
                },
            })),
        )
        .await;
    assert_eq!(
        settings.status, 200,
        "the account's Jira settings must be recorded, got {settings:?}"
    );
    let sync = client
        .send(
            "POST",
            &format!("/workloads/{workload_id}/updateIntegration"),
            Some(json!({ "IntegratingService": "JIRA", "ClientRequestToken": "tok-sync" })),
        )
        .await;
    assert_eq!(
        sync.status, 200,
        "the workload must be synced for the read under test, got {sync:?}"
    );
    let milestone = client
        .send(
            "POST",
            &format!("/workloads/{workload_id}/milestones"),
            Some(json!({
                "MilestoneName": "the first milestone",
                "ClientRequestToken": "tok-mile",
            })),
        )
        .await;
    assert_eq!(
        milestone.status, 200,
        "a milestone must be recorded for the reads under test, got {milestone:?}"
    );
    let profile_arn = client
        .create_profile(minimal_profile("instants-profile"))
        .await
        .body
        .get("ProfileArn")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let template_arn = review_template(&client, "instants-template", &[FRAMEWORK_LENS]).await;
    let question_id = state::lens_questions(FRAMEWORK_LENS)
        .first()
        .expect("the framework lens asks questions")
        .question_id;

    let reads: Vec<(&str, Answer)> = vec![
        ("GetWorkload", client.get(&workload_id).await),
        (
            "UpdateWorkload",
            client
                .update(&workload_id, json!({ "Notes": "touched" }))
                .await,
        ),
        ("ListWorkloads", client.list(json!({})).await),
        (
            "GetMilestone",
            client
                .send("GET", &format!("/workloads/{workload_id}/milestones/1"), None)
                .await,
        ),
        (
            "ListMilestones",
            client
                .send(
                    "POST",
                    &format!("/workloads/{workload_id}/milestonesSummaries"),
                    Some(json!({})),
                )
                .await,
        ),
        (
            "GetLensReview",
            client
                .send(
                    "GET",
                    &format!("/workloads/{workload_id}/lensReviews/{FRAMEWORK_LENS}"),
                    None,
                )
                .await,
        ),
        (
            "ListLensReviews",
            client
                .send(
                    "GET",
                    &format!("/workloads/{workload_id}/lensReviews"),
                    None,
                )
                .await,
        ),
        (
            "GetAnswer",
            client
                .send(
                    "GET",
                    &format!(
                        "/workloads/{workload_id}/lensReviews/{FRAMEWORK_LENS}/answers/{question_id}"
                    ),
                    None,
                )
                .await,
        ),
        ("ListLenses", client.send("GET", "/lenses", None).await),
        ("GetProfile", client.get_profile(&profile_arn, None).await),
        ("ListProfiles", client.list_profiles("").await),
        ("GetProfileTemplate", client.get_profile_template().await),
        (
            "GetReviewTemplate",
            client.get_review_template(&template_arn).await,
        ),
        ("ListReviewTemplates", client.list_review_templates("").await),
        (
            "GetConsolidatedReport",
            client
                .send("GET", "/consolidatedReport?Format=JSON", None)
                .await,
        ),
    ];

    for (reader, answer) in reads {
        assert_eq!(
            answer.status, 200,
            "case {reader:?}: the read must be served for the rule to hold of it, got \
             {answer:?}"
        );
        let instants = reported_instants(&answer.body);
        assert!(
            !instants.is_empty(),
            "case {reader:?}: the read must report an instant for the rule to hold of, \
             got {answer:?}"
        );
        for (path, value) in instants {
            let seconds = value.as_f64().unwrap_or_else(|| {
                panic!("case {reader:?}: {path} must travel as epoch seconds, got {value:?}")
            });
            assert_eq!(
                seconds.fract(),
                0.0,
                "case {reader:?}: {path} must be a whole epoch second, got {value:?}"
            );
        }
    }
}

/// Rule 1 where the instant MOVES: a write refreshes the instant the resource reports, and
/// what it refreshes it to is still a whole second — and never earlier than the one the
/// resource carried. Rows differ along which write moves it.
#[tokio::test]
async fn an_instant_a_write_moves_stays_a_whole_second() {
    for (case, patch) in [
        ("notes", json!({ "Notes": "touched" })),
        ("description", json!({ "Description": "a new description" })),
        (
            "improvement-status",
            json!({ "ImprovementStatus": "IN_PROGRESS" }),
        ),
        (
            "regions",
            json!({ "AwsRegions": ["us-east-1", "eu-west-1"] }),
        ),
    ] {
        let client = Client::new();
        let workload_id = created_id(
            &client
                .create(minimal_create(
                    &format!("moved-{case}"),
                    &format!("tok-moved-{case}"),
                ))
                .await,
            case,
        );
        let before = workload_instant(&client.get(&workload_id).await.body, case, "the create");
        let updated = client.update(&workload_id, patch).await;
        let after = workload_instant(&updated.body, case, "the update");
        assert_eq!(
            after.fract(),
            0.0,
            "case {case:?}: the refreshed UpdatedAt must be a whole epoch second, got {after}"
        );
        assert!(
            after >= before,
            "case {case:?}: an update never moves UpdatedAt backwards, got {after} after \
             {before}"
        );
        let read_back = workload_instant(&client.get(&workload_id).await.body, case, "the read");
        assert_eq!(
            read_back, after,
            "case {case:?}: the read reports the instant the update recorded, got \
             {read_back} after {after}"
        );
    }
}

/// `$.Workload.UpdatedAt` of one answer, as epoch seconds.
fn workload_instant(body: &Value, case: &str, label: &str) -> f64 {
    body.get("Workload")
        .and_then(|workload| workload.get("UpdatedAt"))
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("case {case:?}: {label} must report UpdatedAt, got {body:?}"))
}

/// Rule 2 for `DiscoveryConfig`. Each row updates a workload created with a configuration
/// and expects the stored one with only the members the request named replaced; the
/// configuration values come from `smithy_query(query="shape",
/// shape="WorkloadDiscoveryConfig")` — `TrustedAdvisorIntegrationStatus` and the
/// `DefinitionType` entries `WorkloadResourceDefinition` is a list of.
#[tokio::test]
async fn an_update_merges_the_discovery_configuration_member_by_member() {
    let cases: Vec<(&str, Option<Value>, Value, Value)> = vec![
        // The mode alone, over a workload that named none: the status keeps the value the
        // service defaults.
        (
            "definition-over-nothing",
            None,
            json!({ "WorkloadResourceDefinition": ["WORKLOAD_METADATA"] }),
            json!({
                "TrustedAdvisorIntegrationStatus": "DISABLED",
                "WorkloadResourceDefinition": ["WORKLOAD_METADATA"],
            }),
        ),
        // The status alone, over a workload that named a mode: the mode is KEPT — the
        // row names the mode that is NOT the service's default, so keeping it is
        // distinguishable from defaulting it.
        (
            "status-over-a-definition",
            Some(json!({ "WorkloadResourceDefinition": ["APP_REGISTRY"] })),
            json!({ "TrustedAdvisorIntegrationStatus": "ENABLED" }),
            json!({
                "TrustedAdvisorIntegrationStatus": "ENABLED",
                "WorkloadResourceDefinition": ["APP_REGISTRY"],
            }),
        ),
        // The mode alone, over a workload that named a status: the status is KEPT.
        (
            "definition-over-a-status",
            Some(json!({ "TrustedAdvisorIntegrationStatus": "ENABLED" })),
            json!({ "WorkloadResourceDefinition": ["APP_REGISTRY"] }),
            json!({
                "TrustedAdvisorIntegrationStatus": "ENABLED",
                "WorkloadResourceDefinition": ["APP_REGISTRY"],
            }),
        ),
        // A member the request names replaces what was stored, however long the list is.
        (
            "both-modes-over-one",
            Some(json!({
                "TrustedAdvisorIntegrationStatus": "ENABLED",
                "WorkloadResourceDefinition": ["WORKLOAD_METADATA"],
            })),
            json!({ "WorkloadResourceDefinition": ["WORKLOAD_METADATA", "APP_REGISTRY"] }),
            json!({
                "TrustedAdvisorIntegrationStatus": "ENABLED",
                "WorkloadResourceDefinition": ["WORKLOAD_METADATA", "APP_REGISTRY"],
            }),
        ),
        (
            "both-members-at-once",
            Some(json!({ "WorkloadResourceDefinition": ["APP_REGISTRY"] })),
            json!({
                "TrustedAdvisorIntegrationStatus": "DISABLED",
                "WorkloadResourceDefinition": ["WORKLOAD_METADATA"],
            }),
            json!({
                "TrustedAdvisorIntegrationStatus": "DISABLED",
                "WorkloadResourceDefinition": ["WORKLOAD_METADATA"],
            }),
        ),
        // An update that names no configuration at all leaves the stored one whole.
        (
            "untouched",
            Some(json!({
                "TrustedAdvisorIntegrationStatus": "ENABLED",
                "WorkloadResourceDefinition": ["WORKLOAD_METADATA", "APP_REGISTRY"],
            })),
            json!({}),
            json!({
                "TrustedAdvisorIntegrationStatus": "ENABLED",
                "WorkloadResourceDefinition": ["WORKLOAD_METADATA", "APP_REGISTRY"],
            }),
        ),
    ];

    for (case, created_with, update, expected) in cases {
        let client = Client::new();
        let mut request = minimal_create(&format!("merge-{case}"), &format!("tok-merge-{case}"));
        if let Some(created_with) = created_with {
            request["DiscoveryConfig"] = created_with;
        }
        let workload_id = created_id(&client.create(request).await, case);

        let mut patch = json!({ "Notes": format!("merging {case}") });
        if update != json!({}) {
            patch["DiscoveryConfig"] = update;
        }
        let updated = client.update(&workload_id, patch).await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: the update must be served, got {updated:?}"
        );

        for (reader, body) in [
            ("UpdateWorkload", updated.body.clone()),
            ("GetWorkload", client.get(&workload_id).await.body),
        ] {
            let reported = body
                .get("Workload")
                .and_then(|workload| workload.get("DiscoveryConfig"))
                .cloned()
                .unwrap_or(Value::Null);
            assert_eq!(
                reported, expected,
                "case {case:?}: {reader} must report DiscoveryConfig {expected:?}, got \
                 {reported:?}"
            );
        }
    }
}

/// Rule 2 for `JiraConfiguration`, the workload's other nested configuration: the same
/// member-by-member merge, over the members `smithy_query(query="shape",
/// shape="WorkloadJiraConfigurationInput")` declares.
#[tokio::test]
async fn an_update_merges_the_jira_configuration_member_by_member() {
    let cases: Vec<(&str, Option<Value>, Value, Value)> = vec![
        (
            "project-key-over-nothing",
            None,
            json!({ "JiraProjectKey": "WA" }),
            json!({ "JiraProjectKey": "WA" }),
        ),
        (
            "status-over-a-project-key",
            Some(json!({ "JiraProjectKey": "WA" })),
            json!({ "IssueManagementStatus": "ENABLED" }),
            json!({ "IssueManagementStatus": "ENABLED", "JiraProjectKey": "WA" }),
        ),
        (
            "type-alone",
            Some(json!({
                "IssueManagementStatus": "ENABLED",
                "IssueManagementType": "AUTO",
                "JiraProjectKey": "WA",
            })),
            json!({ "IssueManagementType": "MANUAL" }),
            json!({
                "IssueManagementStatus": "ENABLED",
                "IssueManagementType": "MANUAL",
                "JiraProjectKey": "WA",
            }),
        ),
        (
            "untouched",
            Some(json!({ "IssueManagementStatus": "ENABLED", "JiraProjectKey": "WA" })),
            json!({}),
            json!({ "IssueManagementStatus": "ENABLED", "JiraProjectKey": "WA" }),
        ),
    ];

    for (case, created_with, update, expected) in cases {
        let client = Client::new();
        let mut request = minimal_create(&format!("jira-{case}"), &format!("tok-jira-{case}"));
        if let Some(created_with) = created_with {
            request["JiraConfiguration"] = created_with;
        }
        let workload_id = created_id(&client.create(request).await, case);

        let mut patch = json!({ "Notes": format!("merging {case}") });
        if update != json!({}) {
            patch["JiraConfiguration"] = update;
        }
        let updated = client.update(&workload_id, patch).await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: the update must be served, got {updated:?}"
        );

        for (reader, body) in [
            ("UpdateWorkload", updated.body.clone()),
            ("GetWorkload", client.get(&workload_id).await.body),
        ] {
            let reported = body
                .get("Workload")
                .and_then(|workload| workload.get("JiraConfiguration"))
                .cloned()
                .unwrap_or(Value::Null);
            assert_eq!(
                reported, expected,
                "case {case:?}: {reader} must report JiraConfiguration {expected:?}, got \
                 {reported:?}"
            );
        }
    }
}
