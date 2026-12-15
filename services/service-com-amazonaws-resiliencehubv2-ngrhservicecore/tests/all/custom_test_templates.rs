// SPDX-License-Identifier: CC0-1.0

//! Custom test templates, end to end over HTTP: `CreateTestTemplate` ->
//! `CreateTestTemplateVersion` -> `GetTestTemplate` / `ListTestTemplateVersions` /
//! `ListTestTemplates` -> `UpdateTestTemplate` -> `DeleteTestTemplate`, and the tests pinned
//! to one of those versions.
//!
//! The rules under test:
//!
//! * a custom test template is stored as the caller declared it — its name, description, test
//!   boundary and tags belong to the template, while the evaluation criteria and the fault
//!   actions belong to a VERSION of it — and every reader answers from that one record, so a
//!   create, a read, a listing and an update cannot drift;
//! * the resource type an action targets is a fact about the AWS Fault Injection Service
//!   action its `actionId` names, not a value the caller sent, and the maximum duration of a
//!   test run is the longest chain of actions the template declares, up to the documented
//!   720-minute ceiling;
//! * a request that declares actions no run could carry out — an action id the service runs
//!   no action for, two actions under one name, an order naming an action the template does
//!   not declare or an order that loops — is refused and stores nothing, as are a name that
//!   starts with the prefix AWS reserves and a blank description;
//! * every request creates a NEW version which becomes the latest, fields the request leaves
//!   out keep the previous latest version's values, and a test pinned to an earlier version
//!   keeps running that version until it is re-pinned;
//! * the templates AWS publishes are not a caller's to version, update or delete, and they
//!   report source `AWS` beside the account's own source `SELF` rows.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over — the
//! boundary and criteria declared, how the actions are ordered, how long each of them runs,
//! which optional members are stated — rather than one recorded request. Every suite drives
//! the real wire path (`MultiServiceRouter::dispatch`), so the modelled constraints, the
//! restJson1 (de)serializers and the HTTP status codes are exercised as a client exercises
//! them.

use serde_json::{json, Value};
use service_com_amazonaws_resiliencehubv2_ngrhservicecore::state::{
    ACTION_LOOP_MESSAGE, BLANK_DESCRIPTION_MESSAGE, MAX_TEST_RUN_DURATION_MINUTES,
    NOTHING_TO_VERSION_MESSAGE, NO_PARAMETERS_ACCEPTED_MESSAGE, NO_TARGET_RESOURCE_TYPE,
    RECOMMENDED_TEST_VERSION_MESSAGE, RESERVED_NAME_MESSAGE, TEST_TEMPLATE_SOURCE_AWS,
    TEST_TEMPLATE_SOURCE_SELF,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::test_configuration::{
    assert_refusal, call, create_policy, create_service, create_test, emulator, error_code,
    get_test, template_arn, test_of, AZ_RECOVERY_TEMPLATE, DEPENDENCY_VALIDATION_TEMPLATE,
};
use crate::test_parameter_contract::{get_test_template, update_test};

/// The modelled routes this suite drives beside the ones `test_configuration` names.
const CREATE_TEST_TEMPLATE: &str = "/v2/create-test-template";
const CREATE_TEST_TEMPLATE_VERSION: &str = "/v2/create-test-template-version";
const UPDATE_TEST_TEMPLATE: &str = "/v2/update-test-template";
const DELETE_TEST_TEMPLATE: &str = "/v2/delete-test-template";
const LIST_TEST_TEMPLATE_VERSIONS: &str = "/v2/list-test-template-versions";
const LIST_TEST_TEMPLATES: &str = "/v2/list-test-templates";

/// An FIS action that stops EC2 instances, and the resource type it targets.
///
/// SOURCE: the AWS Fault Injection Service action reference, which is what the service
/// resolves `TestAction$resourceType` from — the caller declares no resource type.
const STOP_INSTANCES: &str = "aws:ec2:stop-instances";
/// See [`STOP_INSTANCES`].
const STOP_INSTANCES_RESOURCE_TYPE: &str = "AWS::EC2::Instance";
/// The FIS wait action, which targets no resource at all. See [`STOP_INSTANCES`].
const WAIT: &str = "aws:fis:wait";
/// An FIS action that disrupts connectivity between Regions. See [`STOP_INSTANCES`].
const DISRUPT_CROSS_REGION: &str = "aws:network:route-table-disrupt-cross-region-connectivity";
/// See [`DISRUPT_CROSS_REGION`].
const DISRUPT_CROSS_REGION_RESOURCE_TYPE: &str = "AWS::EC2::Subnet";

/// Create a custom test template from `body` and answer the reply.
async fn create_template(router: &MultiServiceRouter, body: Value) -> (u16, Value) {
    call(router, "POST", CREATE_TEST_TEMPLATE, Some(body)).await
}

/// Append a version to a custom test template.
async fn create_version(router: &MultiServiceRouter, body: Value) -> (u16, Value) {
    call(router, "POST", CREATE_TEST_TEMPLATE_VERSION, Some(body)).await
}

/// Read one template at `version` (the latest when `version` is `None`).
async fn get_template_version(
    router: &MultiServiceRouter,
    arn: &str,
    version: Option<&str>,
) -> (u16, Value) {
    match version {
        None => get_test_template(router, arn).await,
        Some(version) => {
            call(
                router,
                "GET",
                &format!("/v2/get-test-template?testTemplateArn={arn}&testTemplateVersion={version}"),
                None,
            )
            .await
        }
    }
}

/// The `testTemplateVersions` array `ListTestTemplateVersions` reports for `arn`.
async fn list_versions(router: &MultiServiceRouter, case: &str, arn: &str) -> Vec<Value> {
    let (status, body) = call(
        router,
        "GET",
        &format!("{LIST_TEST_TEMPLATE_VERSIONS}?testTemplateArn={arn}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: listing the versions expected HTTP 200, got {status} {body:?}"
    );
    body["testTemplateVersions"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the @required testTemplateVersions member is absent from {body:?}")
        })
        .clone()
}

/// The `testTemplates` array `ListTestTemplates` reports, filtered by `source` when stated.
async fn list_templates(router: &MultiServiceRouter, case: &str, source: Option<&str>) -> Vec<Value> {
    let target = match source {
        None => LIST_TEST_TEMPLATES.to_string(),
        Some(source) => format!("{LIST_TEST_TEMPLATES}?source={source}"),
    };
    let (status, body) = call(router, "GET", &target, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: listing the templates expected HTTP 200, got {status} {body:?}"
    );
    body["testTemplates"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the @required testTemplates member is absent from {body:?}")
        })
        .clone()
}

/// The `testTemplate` member of a successful create, read or update.
fn template_of(case: &str, status: u16, body: &Value) -> Value {
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} {body:?}"
    );
    let template = &body["testTemplate"];
    assert!(
        template.is_object(),
        "case {case:?}: the @required testTemplate member is absent from {body:?}"
    );
    template.clone()
}

/// A create request for a template named `name` declaring `actions`.
fn create_body(name: &str, boundary: &str, criteria: &str, actions: Value) -> Value {
    json!({
        "name": name,
        "description": format!("Validate {name}."),
        "testBoundary": boundary,
        "evaluationCriteria": criteria,
        "actions": actions,
    })
}

/// One action declaration: its name, the FIS action it runs, its parameters and the actions
/// it starts after.
fn action(name: &str, action_id: &str, parameters: Value, start_after: &[&str]) -> Value {
    json!({
        "actionName": name,
        "actionId": action_id,
        "parameters": parameters,
        "startAfter": start_after,
    })
}

/// One row of the stored-template table: the case, the boundary and criteria declared, the
/// actions, and the maximum run duration the declared actions add up to.
type StoredRow = (&'static str, &'static str, &'static str, Value, i64);

/// RULE: a created custom test template is stored as declared and read back through every
/// reader of one — the boundary and criteria it states, the actions in the order it declared
/// them with the resource type each action's FIS action targets, and the longest chain of
/// those actions as the maximum duration of a run, capped at the documented ceiling.
#[tokio::test]
async fn a_created_template_reports_what_it_declares_at_version_one() {
    let router = emulator();

    let rows: Vec<StoredRow> = vec![
        (
            "one action with a duration",
            "REGION",
            "SUSTAINED_HEALTH",
            json!([action("stop", STOP_INSTANCES, json!({"duration": "PT10M"}), &[])]),
            10,
        ),
        (
            "a chain of two actions adds up",
            "AVAILABILITY_ZONE",
            "RTO",
            json!([
                action("wait", WAIT, json!({"duration": "PT10M"}), &[]),
                action("stop", STOP_INSTANCES, json!({"duration": "PT5M"}), &["wait"]),
            ]),
            15,
        ),
        (
            "parallel actions take the longest of them",
            "MULTI_REGION",
            "RTO",
            json!([
                action("disrupt", DISRUPT_CROSS_REGION, json!({"duration": "PT30M"}), &[]),
                action("stop", STOP_INSTANCES, json!({"duration": "PT5M"}), &[]),
            ]),
            30,
        ),
        (
            "an action with no duration adds nothing",
            "REGION",
            "RTO",
            json!([action("stop", STOP_INSTANCES, json!({}), &[])]),
            0,
        ),
        (
            "a chain past the ceiling is reported at the ceiling",
            "REGION",
            "SUSTAINED_HEALTH",
            json!([
                action("wait", WAIT, json!({"duration": "PT700M"}), &[]),
                action("stop", STOP_INSTANCES, json!({"duration": "PT100M"}), &["wait"]),
            ]),
            i64::from(MAX_TEST_RUN_DURATION_MINUTES),
        ),
    ];

    for (index, (case, boundary, criteria, actions, max_duration)) in rows.into_iter().enumerate() {
        let name = format!("Template{index}");
        let (status, body) =
            create_template(&router, create_body(&name, boundary, criteria, actions.clone())).await;
        let created = template_of(case, status, &body);

        assert_eq!(
            created["name"].as_str(),
            Some(name.as_str()),
            "case {case:?}: expected the declared name, got {:?}",
            created["name"]
        );
        assert_eq!(
            created["testBoundary"].as_str(),
            Some(boundary),
            "case {case:?}: expected the declared test boundary, got {:?}",
            created["testBoundary"]
        );
        assert_eq!(
            created["evaluationCriteria"].as_str(),
            Some(criteria),
            "case {case:?}: expected the declared evaluation criteria, got {:?}",
            created["evaluationCriteria"]
        );
        assert_eq!(
            created["version"].as_str(),
            Some("1"),
            "case {case:?}: a new template starts at version 1, got {:?}",
            created["version"]
        );
        assert_eq!(
            created["maxDurationInMinutes"].as_i64(),
            Some(max_duration),
            "case {case:?}: expected the longest chain of actions to be {max_duration} minutes, \
             got {:?}",
            created["maxDurationInMinutes"]
        );
        assert!(
            created["versionCreatedAt"].is_null(),
            "case {case:?}: versionCreatedAt is absent for version 1, got {:?}",
            created["versionCreatedAt"]
        );

        // Every declared action reads back in the order it was declared, carrying the name,
        // parameters and order the caller stated and the resource type the FIS action it names
        // targets.
        let declared = actions.as_array().expect("the actions are a list").clone();
        let reported = created["actions"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: no actions in {created:?}"))
            .clone();
        assert_eq!(
            reported.len(),
            declared.len(),
            "case {case:?}: expected {} actions, got {reported:?}",
            declared.len()
        );
        for (declared, reported) in declared.iter().zip(reported.iter()) {
            let action_id = declared["actionId"].as_str().expect("a declared action id");
            let expected_type = match action_id {
                WAIT => NO_TARGET_RESOURCE_TYPE,
                DISRUPT_CROSS_REGION => DISRUPT_CROSS_REGION_RESOURCE_TYPE,
                _ => STOP_INSTANCES_RESOURCE_TYPE,
            };
            assert_eq!(
                reported["actionName"], declared["actionName"],
                "case {case:?}: expected the declared action name, got {reported:?}"
            );
            assert_eq!(
                reported["actionId"], declared["actionId"],
                "case {case:?}: expected the declared action id, got {reported:?}"
            );
            assert_eq!(
                reported["parameters"], declared["parameters"],
                "case {case:?}: expected the declared parameters, got {reported:?}"
            );
            assert_eq!(
                reported["startAfter"], declared["startAfter"],
                "case {case:?}: expected the declared order, got {reported:?}"
            );
            assert_eq!(
                reported["resourceType"].as_str(),
                Some(expected_type),
                "case {case:?}: expected the resource type {action_id} targets, got {reported:?}"
            );
        }

        // Read back through `GetTestTemplate`: the create and the read answer from one record.
        let arn = created["testTemplateArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no testTemplateArn in {created:?}"))
            .to_string();
        let (status, body) = get_test_template(&router, &arn).await;
        let read = template_of(case, status, &body);
        assert_eq!(
            read, created,
            "case {case:?}: GetTestTemplate must answer the created template unchanged"
        );
    }
}

/// One row of the refusal table: the case, the request body, and the message it is refused
/// with.
type RefusalRow = (&'static str, Value, String);

/// RULE: a template this service could not run is not stored — an action id it runs no action
/// for, two actions under one name, an order naming an action the template does not declare or
/// one that loops, a name reserved for the templates AWS publishes, and a blank description
/// are each refused `ValidationException` (HTTP 400), and nothing is left behind.
#[tokio::test]
async fn a_template_no_run_could_carry_out_is_refused_and_stores_nothing() {
    let router = emulator();

    let rows: Vec<RefusalRow> = vec![
        (
            "an action id the service runs no action for",
            create_body(
                "Unknown",
                "REGION",
                "RTO",
                json!([action("stop", "aws:ec2:not-an-action", json!({}), &[])]),
            ),
            "The action ID 'aws:ec2:not-an-action' isn't an AWS Fault Injection Service action. \
             Specify a valid FIS action ID and try again."
                .to_string(),
        ),
        (
            "two actions under one name",
            create_body(
                "Duplicate",
                "REGION",
                "RTO",
                json!([
                    action("stop", STOP_INSTANCES, json!({}), &[]),
                    action("stop", WAIT, json!({"duration": "PT1M"}), &[]),
                ]),
            ),
            "The action name 'stop' is used more than once. Give each action in the test \
             template a unique name and try again."
                .to_string(),
        ),
        (
            "an order naming an action the template does not declare",
            create_body(
                "Dangling",
                "REGION",
                "RTO",
                json!([action("stop", STOP_INSTANCES, json!({}), &["absent"])]),
            ),
            "The action 'absent' named in startAfter isn't an action of this test template. \
             Name an action of the same test template and try again."
                .to_string(),
        ),
        (
            "an order naming one action twice",
            create_body(
                "Repeated",
                "REGION",
                "RTO",
                json!([
                    action("wait", WAIT, json!({"duration": "PT1M"}), &[]),
                    action("stop", STOP_INSTANCES, json!({}), &["wait", "wait"]),
                ]),
            ),
            "The action 'wait' is named more than once in startAfter. Name each action at most \
             once and try again."
                .to_string(),
        ),
        (
            "an order that loops",
            create_body(
                "Loop",
                "REGION",
                "RTO",
                json!([
                    action("first", WAIT, json!({"duration": "PT1M"}), &["second"]),
                    action("second", STOP_INSTANCES, json!({}), &["first"]),
                ]),
            ),
            ACTION_LOOP_MESSAGE.to_string(),
        ),
        (
            "an action that waits for itself",
            create_body(
                "SelfLoop",
                "REGION",
                "RTO",
                json!([action("only", WAIT, json!({"duration": "PT1M"}), &["only"])]),
            ),
            ACTION_LOOP_MESSAGE.to_string(),
        ),
        (
            "a name reserved for the templates AWS publishes",
            create_body(
                "AWSRecovery",
                "REGION",
                "RTO",
                json!([action("stop", STOP_INSTANCES, json!({}), &[])]),
            ),
            RESERVED_NAME_MESSAGE.to_string(),
        ),
        (
            "a name reserved whatever its case",
            create_body(
                "awsRecovery",
                "REGION",
                "RTO",
                json!([action("stop", STOP_INSTANCES, json!({}), &[])]),
            ),
            RESERVED_NAME_MESSAGE.to_string(),
        ),
        (
            "a blank description",
            json!({
                "name": "Blank",
                "description": "   ",
                "testBoundary": "REGION",
                "evaluationCriteria": "RTO",
                "actions": [action("stop", STOP_INSTANCES, json!({}), &[])],
            }),
            BLANK_DESCRIPTION_MESSAGE.to_string(),
        ),
    ];

    for (case, body, message) in rows {
        let (status, answered) = create_template(&router, body).await;
        assert_refusal(
            case,
            status,
            &answered,
            400,
            "ValidationException",
            &message,
        );
        let stored = list_templates(&router, case, Some(TEST_TEMPLATE_SOURCE_SELF)).await;
        assert!(
            stored.is_empty(),
            "case {case:?}: a refused create must store nothing, got {stored:?}"
        );
    }
}

/// RULE: a name identifies one template in an account and Region, so a second create under a
/// name already taken is refused `ConflictException` (HTTP 409) — and a repeat of the SAME
/// create under one `clientToken` answers the template the first call created rather than a
/// second one.
#[tokio::test]
async fn one_name_and_one_token_each_name_one_template() {
    let router = emulator();
    let body = |token: Option<&str>, description: &str| {
        let mut body = create_body(
            "Pinned",
            "REGION",
            "RTO",
            json!([action("stop", STOP_INSTANCES, json!({}), &[])]),
        );
        body["description"] = json!(description);
        if let Some(token) = token {
            body["clientToken"] = json!(token);
        }
        body
    };

    let (status, answered) = create_template(&router, body(Some("token-1"), "First.")).await;
    let created = template_of("first create", status, &answered);

    // The same token and the same parameters: the first template, not a second one.
    let (status, answered) = create_template(&router, body(Some("token-1"), "First.")).await;
    let replayed = template_of("replayed create", status, &answered);
    assert_eq!(
        replayed, created,
        "a replayed clientToken must answer the template the first call created"
    );
    assert_eq!(
        list_templates(&router, "replayed create", Some(TEST_TEMPLATE_SOURCE_SELF))
            .await
            .len(),
        1,
        "a replayed clientToken must not create a second template"
    );

    // The same token for DIFFERENT parameters is not a retry.
    let (status, answered) = create_template(&router, body(Some("token-1"), "Second.")).await;
    assert_eq!(
        status, 409,
        "a token offered for different parameters is a conflict, got {status} {answered:?}"
    );
    assert_eq!(
        error_code(&answered),
        "ConflictException",
        "expected a ConflictException, got {answered:?}"
    );

    // A fresh token under a name already taken is a conflict too.
    let (status, answered) = create_template(&router, body(Some("token-2"), "First.")).await;
    assert_eq!(
        status, 409,
        "a second template under one name is a conflict, got {status} {answered:?}"
    );
    assert_eq!(
        error_code(&answered),
        "ConflictException",
        "expected a ConflictException, got {answered:?}"
    );
}

/// RULE: every `CreateTestTemplateVersion` request appends a version that becomes the latest,
/// carrying over the fields it does not state, while the earlier versions stay readable
/// exactly as they were; a request that states none of the three members a version is made of
/// is refused.
#[tokio::test]
async fn each_version_is_appended_and_inherits_what_it_does_not_state() {
    let router = emulator();
    let case = "versioned template";
    let (status, answered) = create_template(
        &router,
        create_body(
            "Versioned",
            "REGION",
            "RTO",
            json!([action("stop", STOP_INSTANCES, json!({"duration": "PT5M"}), &[])]),
        ),
    )
    .await;
    let first = template_of(case, status, &answered);
    let arn = first["testTemplateArn"]
        .as_str()
        .expect("a minted testTemplateArn")
        .to_string();

    // Version 2 states only the criteria: the actions carry over from version 1.
    let (status, answered) = create_version(
        &router,
        json!({"testTemplateArn": arn, "evaluationCriteria": "SUSTAINED_HEALTH"}),
    )
    .await;
    let second = template_of("criteria only", status, &answered);
    assert_eq!(
        second["version"].as_str(),
        Some("2"),
        "expected the appended version to be 2, got {second:?}"
    );
    assert_eq!(
        second["evaluationCriteria"].as_str(),
        Some("SUSTAINED_HEALTH"),
        "expected the stated criteria, got {second:?}"
    );
    assert_eq!(
        second["actions"], first["actions"],
        "an unstated member keeps the previous latest version's value, got {second:?}"
    );
    assert!(
        second["versionCreatedAt"].is_i64() || second["versionCreatedAt"].is_f64(),
        "a version after the first reports when it was created, got {:?}",
        second["versionCreatedAt"]
    );

    // Version 3 states only the actions and a description of the change: the criteria carry
    // over from version 2, not from version 1.
    let (status, answered) = create_version(
        &router,
        json!({
            "testTemplateArn": arn,
            "actions": [action("wait", WAIT, json!({"duration": "PT9M"}), &[])],
            "versionDescription": "Wait instead of stopping.",
        }),
    )
    .await;
    let third = template_of("actions and description", status, &answered);
    assert_eq!(
        third["version"].as_str(),
        Some("3"),
        "expected the appended version to be 3, got {third:?}"
    );
    assert_eq!(
        third["evaluationCriteria"].as_str(),
        Some("SUSTAINED_HEALTH"),
        "an unstated member keeps the previous latest version's value, got {third:?}"
    );
    assert_eq!(
        third["versionDescription"].as_str(),
        Some("Wait instead of stopping."),
        "expected the stated version description, got {third:?}"
    );
    assert_eq!(
        third["maxDurationInMinutes"].as_i64(),
        Some(9),
        "the duration follows the version's own actions, got {third:?}"
    );

    // Every version reads back as it was, and the latest is the one a read without a version
    // answers.
    for (case, version, expected) in [
        ("version 1", "1", &first),
        ("version 2", "2", &second),
        ("version 3", "3", &third),
    ] {
        let (status, body) = get_template_version(&router, &arn, Some(version)).await;
        let read = template_of(case, status, &body);
        assert_eq!(
            &read, expected,
            "case {case:?}: a version must read back exactly as it was created"
        );
    }
    let (status, body) = get_template_version(&router, &arn, None).await;
    let latest = template_of("latest", status, &body);
    assert_eq!(
        latest, third,
        "a read that names no version answers the latest version, got {latest:?}"
    );

    // The versions are enumerated in version order, each carrying its own description.
    let listed = list_versions(&router, "listed versions", &arn).await;
    let versions: Vec<&str> = listed
        .iter()
        .map(|entry| entry["version"].as_str().unwrap_or_default())
        .collect();
    assert_eq!(
        versions,
        vec!["1", "2", "3"],
        "expected every version in version order, got {listed:?}"
    );
    assert_eq!(
        listed[2]["versionDescription"].as_str(),
        Some("Wait instead of stopping."),
        "a version summary carries the description of its own changes, got {:?}",
        listed[2]
    );

    // A version that would change nothing and describe nothing is refused.
    let (status, answered) = create_version(&router, json!({"testTemplateArn": arn})).await;
    assert_refusal(
        "nothing to version",
        status,
        &answered,
        400,
        "ValidationException",
        NOTHING_TO_VERSION_MESSAGE,
    );
    assert_eq!(
        list_versions(&router, "nothing to version", &arn).await.len(),
        3,
        "a refused request must append no version"
    );
}

/// RULE: `UpdateTestTemplate` writes the two members that belong to the template as a whole
/// and creates no version; a member it does not state is left where it was.
#[tokio::test]
async fn an_update_changes_the_template_and_no_version() {
    let router = emulator();
    let (status, answered) = create_template(
        &router,
        create_body(
            "Updatable",
            "REGION",
            "RTO",
            json!([action("stop", STOP_INSTANCES, json!({"duration": "PT5M"}), &[])]),
        ),
    )
    .await;
    let created = template_of("created", status, &answered);
    let arn = created["testTemplateArn"]
        .as_str()
        .expect("a minted testTemplateArn")
        .to_string();
    assert_eq!(
        created["sharingEnabled"].as_bool(),
        Some(false),
        "a template created without the member shares with no organization, got {created:?}"
    );

    let rows: Vec<(&str, Value, &str, bool)> = vec![
        (
            "description only",
            json!({"testTemplateArn": arn, "description": "A new description."}),
            "A new description.",
            false,
        ),
        (
            "sharing only",
            json!({"testTemplateArn": arn, "sharingEnabled": true}),
            "A new description.",
            true,
        ),
        (
            "both",
            json!({"testTemplateArn": arn, "description": "Both.", "sharingEnabled": false}),
            "Both.",
            false,
        ),
    ];
    for (case, body, description, sharing) in rows {
        let (status, answered) = call(&router, "POST", UPDATE_TEST_TEMPLATE, Some(body)).await;
        let updated = template_of(case, status, &answered);
        assert_eq!(
            updated["description"].as_str(),
            Some(description),
            "case {case:?}: unexpected description {:?}",
            updated["description"]
        );
        assert_eq!(
            updated["sharingEnabled"].as_bool(),
            Some(sharing),
            "case {case:?}: unexpected sharingEnabled {:?}",
            updated["sharingEnabled"]
        );
        assert_eq!(
            updated["version"].as_str(),
            Some("1"),
            "case {case:?}: an update creates no version, got {updated:?}"
        );
        assert_eq!(
            list_versions(&router, case, &arn).await.len(),
            1,
            "case {case:?}: an update creates no version"
        );
        let (status, body) = get_test_template(&router, &arn).await;
        let read = template_of(case, status, &body);
        assert_eq!(
            read, updated,
            "case {case:?}: a read must answer what the update stored"
        );
    }

    // A blank description is refused by an update for the reason it is refused by a create.
    let (status, answered) = call(
        &router,
        "POST",
        UPDATE_TEST_TEMPLATE,
        Some(json!({"testTemplateArn": arn, "description": ""})),
    )
    .await;
    assert_refusal(
        "blank description",
        status,
        &answered,
        400,
        "ValidationException",
        BLANK_DESCRIPTION_MESSAGE,
    );
}

/// RULE: deleting a custom template removes it and all of its versions, frees the name it
/// occupied, and leaves every later read of it answering `ResourceNotFoundException`.
#[tokio::test]
async fn a_delete_removes_every_version_and_frees_the_name() {
    let router = emulator();
    let body = create_body(
        "Removable",
        "REGION",
        "RTO",
        json!([action("stop", STOP_INSTANCES, json!({}), &[])]),
    );
    let (status, answered) = create_template(&router, body.clone()).await;
    let created = template_of("created", status, &answered);
    let arn = created["testTemplateArn"]
        .as_str()
        .expect("a minted testTemplateArn")
        .to_string();
    let (status, answered) =
        create_version(&router, json!({"testTemplateArn": arn, "versionDescription": "Second."}))
            .await;
    template_of("second version", status, &answered);

    let (status, answered) = call(
        &router,
        "POST",
        DELETE_TEST_TEMPLATE,
        Some(json!({"testTemplateArn": arn})),
    )
    .await;
    assert_eq!(
        status, 200,
        "deleting the template expected HTTP 200, got {status} {answered:?}"
    );
    assert_eq!(
        answered["testTemplateArn"].as_str(),
        Some(arn.as_str()),
        "the delete reports the ARN it removed, got {answered:?}"
    );

    for (case, target) in [
        ("read", format!("/v2/get-test-template?testTemplateArn={arn}")),
        (
            "versions",
            format!("{LIST_TEST_TEMPLATE_VERSIONS}?testTemplateArn={arn}"),
        ),
    ] {
        let (status, body) = call(&router, "GET", &target, None).await;
        assert_eq!(
            status, 404,
            "case {case:?}: a deleted template resolves to nothing, got {status} {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {case:?}: expected a ResourceNotFoundException, got {body:?}"
        );
    }
    let (status, answered) = call(
        &router,
        "POST",
        DELETE_TEST_TEMPLATE,
        Some(json!({"testTemplateArn": arn})),
    )
    .await;
    assert_eq!(
        status, 404,
        "deleting a template twice resolves to nothing the second time, got {status} {answered:?}"
    );

    // The name is free again, and the template created under it is a NEW one.
    let (status, answered) = create_template(&router, body).await;
    let recreated = template_of("recreated", status, &answered);
    assert_ne!(
        recreated["testTemplateArn"], created["testTemplateArn"],
        "a template created under a freed name gets an identifier of its own, got {recreated:?}"
    );
    assert_eq!(
        list_versions(&router, "recreated", recreated["testTemplateArn"].as_str().unwrap_or_default())
            .await
            .len(),
        1,
        "a recreated template starts again at one version"
    );
}

/// RULE: the templates AWS publishes are not a caller's to version, update or delete, and a
/// listing reports them under source `AWS` beside the account's own under `SELF` — which is
/// what the `source` filter selects between.
#[tokio::test]
async fn published_templates_are_read_only_and_told_apart_by_source() {
    let router = emulator();
    let published = template_arn(&router, AZ_RECOVERY_TEMPLATE).await;
    let (status, answered) = create_template(
        &router,
        create_body(
            "Mine",
            "REGION",
            "RTO",
            json!([action("stop", STOP_INSTANCES, json!({}), &[])]),
        ),
    )
    .await;
    let mine = template_of("mine", status, &answered);
    let mine_arn = mine["testTemplateArn"]
        .as_str()
        .expect("a minted testTemplateArn")
        .to_string();

    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "a version of a published template",
            CREATE_TEST_TEMPLATE_VERSION,
            json!({"testTemplateArn": published, "versionDescription": "Mine now."}),
            "You can't create a version of a recommended test template. Address a custom test \
             template and try again."
                .to_string(),
        ),
        (
            "an update of a published template",
            UPDATE_TEST_TEMPLATE,
            json!({"testTemplateArn": published, "description": "Mine now."}),
            "You can't update a recommended test template. Address a custom test template and \
             try again."
                .to_string(),
        ),
        (
            "a delete of a published template",
            DELETE_TEST_TEMPLATE,
            json!({"testTemplateArn": published}),
            "You can't delete a recommended test template. Address a custom test template and \
             try again."
                .to_string(),
        ),
    ];
    for (case, route, body, message) in rows {
        let (status, answered) = call(&router, "POST", route, Some(body)).await;
        assert_refusal(case, status, &answered, 400, "ValidationException", &message);
    }

    // Every published template still reads back, at its single version.
    let (status, body) = get_test_template(&router, &published).await;
    let read = template_of("published read", status, &body);
    assert_eq!(
        read["version"].as_str(),
        Some("1"),
        "a published template has a single version, got {read:?}"
    );
    let (status, body) = get_template_version(&router, &published, Some("2")).await;
    assert_eq!(
        status, 404,
        "a published template has no second version, got {status} {body:?}"
    );

    // The listing tells the two kinds apart, and the filter selects between them.
    let all = list_templates(&router, "all sources", None).await;
    let aws: Vec<&Value> = all
        .iter()
        .filter(|entry| entry["source"].as_str() == Some(TEST_TEMPLATE_SOURCE_AWS))
        .collect();
    let own: Vec<&Value> = all
        .iter()
        .filter(|entry| entry["source"].as_str() == Some(TEST_TEMPLATE_SOURCE_SELF))
        .collect();
    assert!(
        !aws.is_empty() && own.len() == 1,
        "a listing with no filter reports templates from all sources, got {all:?}"
    );
    assert_eq!(
        own[0]["testTemplateArn"].as_str(),
        Some(mine_arn.as_str()),
        "the account's own template is the SELF row, got {:?}",
        own[0]
    );
    assert_eq!(
        own[0]["latestVersion"].as_str(),
        Some("1"),
        "a summary reports the template's latest version, got {:?}",
        own[0]
    );

    for (case, source, expected) in [
        ("only AWS", TEST_TEMPLATE_SOURCE_AWS, aws.len()),
        ("only SELF", TEST_TEMPLATE_SOURCE_SELF, own.len()),
    ] {
        let filtered = list_templates(&router, case, Some(source)).await;
        assert_eq!(
            filtered.len(),
            expected,
            "case {case:?}: the source filter selects exactly that kind, got {filtered:?}"
        );
        assert!(
            filtered
                .iter()
                .all(|entry| entry["source"].as_str() == Some(source)),
            "case {case:?}: every row of a filtered listing carries that source, got {filtered:?}"
        );
    }
}

/// RULE: a test is PINNED to the version of the template it was created from — it keeps
/// running that version's actions after a newer version is created, until an update re-pins
/// it — and a test created from a published template cannot be re-pinned at all.
#[tokio::test]
async fn a_test_runs_the_template_version_it_is_pinned_to() {
    let router = emulator();
    let case = "pinned test";
    let (status, answered) = create_template(
        &router,
        create_body(
            "Pinnable",
            "REGION",
            "SUSTAINED_HEALTH",
            json!([action("stop", STOP_INSTANCES, json!({"duration": "PT5M"}), &[])]),
        ),
    )
    .await;
    let first = template_of(case, status, &answered);
    let arn = first["testTemplateArn"]
        .as_str()
        .expect("a minted testTemplateArn")
        .to_string();
    let service_arn = create_service(&router, case, "PinnedService", None).await;

    let (status, answered) = create_test(
        &router,
        json!({"serviceArn": service_arn, "testTemplateArn": arn}),
    )
    .await;
    let created = test_of(case, status, &answered);
    let test_id = created["testId"].as_str().expect("a minted testId").to_string();
    assert_eq!(
        created["testTemplateVersion"].as_str(),
        Some("1"),
        "a test created without a version is pinned to the template's latest, got {created:?}"
    );
    assert_eq!(
        created["actions"], first["actions"],
        "a test runs the actions of the version it is pinned to, got {created:?}"
    );
    assert_eq!(
        created["evaluationCriteria"].as_str(),
        Some("SUSTAINED_HEALTH"),
        "a test created from a custom template reports that version's criteria, got {created:?}"
    );
    assert_eq!(
        created["testBoundary"].as_str(),
        Some("REGION"),
        "a test created from a custom template reports the template's boundary, got {created:?}"
    );
    assert_eq!(
        created["maxDurationInMinutes"].as_i64(),
        Some(5),
        "a test reports the duration of the version it is pinned to, got {created:?}"
    );

    // A newer version leaves the pinned test where it is.
    let (status, answered) = create_version(
        &router,
        json!({
            "testTemplateArn": arn,
            "actions": [action("wait", WAIT, json!({"duration": "PT30M"}), &[])],
        }),
    )
    .await;
    let second = template_of("second version", status, &answered);
    let (status, body) = get_test(&router, &service_arn, &test_id).await;
    let read = test_of("after the new version", status, &body);
    assert_eq!(
        read["testTemplateVersion"].as_str(),
        Some("1"),
        "a new version of the template does not re-pin a test, got {read:?}"
    );
    assert_eq!(
        read["actions"], first["actions"],
        "a pinned test keeps running its own version's actions, got {read:?}"
    );

    // An update re-pins it, and the test then runs the other version.
    let (status, answered) = update_test(
        &router,
        json!({
            "serviceArn": service_arn,
            "testId": test_id,
            "testTemplateVersion": "2",
        }),
    )
    .await;
    let repinned = test_of("re-pinned", status, &answered);
    assert_eq!(
        repinned["testTemplateVersion"].as_str(),
        Some("2"),
        "an update re-pins the test to the version it names, got {repinned:?}"
    );
    assert_eq!(
        repinned["actions"], second["actions"],
        "a re-pinned test runs the other version's actions, got {repinned:?}"
    );
    assert_eq!(
        repinned["maxDurationInMinutes"].as_i64(),
        Some(30),
        "a re-pinned test reports that version's duration, got {repinned:?}"
    );

    // A version the template does not have is refused, and the test stays where it was.
    let (status, answered) = update_test(
        &router,
        json!({"serviceArn": service_arn, "testId": test_id, "testTemplateVersion": "9"}),
    )
    .await;
    assert_eq!(
        status, 404,
        "a version the template does not have resolves to nothing, got {status} {answered:?}"
    );
    let (status, body) = get_test(&router, &service_arn, &test_id).await;
    let unchanged = test_of("after the refused re-pin", status, &body);
    assert_eq!(
        unchanged["testTemplateVersion"].as_str(),
        Some("2"),
        "a refused re-pin leaves the test pinned where it was, got {unchanged:?}"
    );
}

/// RULE: a test created from a PUBLISHED template is pinned to version 1, reports the members
/// that are present for custom templates only as absent, accepts no version of its own, and a
/// test created from a custom template accepts no parameters because such a template declares
/// none.
#[tokio::test]
async fn a_published_template_pins_version_one_and_a_custom_one_takes_no_parameters() {
    let router = emulator();
    let case = "published template test";
    let published = template_arn(&router, DEPENDENCY_VALIDATION_TEMPLATE).await;
    let service_arn = create_service(&router, case, "PublishedService", None).await;
    let (status, answered) = create_test(
        &router,
        json!({
            "serviceArn": service_arn,
            "testTemplateArn": published,
            "parameters": {"region": ["us-east-1"]},
        }),
    )
    .await;
    let created = test_of(case, status, &answered);
    assert_eq!(
        created["testTemplateVersion"].as_str(),
        Some("1"),
        "a recommended test template has only version 1, got {created:?}"
    );
    for member in ["evaluationCriteria", "testBoundary", "maxDurationInMinutes"] {
        assert!(
            created[member].is_null(),
            "case {case:?}: {member} is present for tests from custom templates only, got {:?}",
            created[member]
        );
    }
    let test_id = created["testId"].as_str().expect("a minted testId").to_string();
    let (status, answered) = update_test(
        &router,
        json!({"serviceArn": service_arn, "testId": test_id, "testTemplateVersion": "1"}),
    )
    .await;
    assert_refusal(
        "re-pinning a published template's test",
        status,
        &answered,
        400,
        "ValidationException",
        RECOMMENDED_TEST_VERSION_MESSAGE,
    );

    // A custom template declares no parameters, so a configuration that states any is refused.
    let (status, answered) = create_template(
        &router,
        create_body(
            "NoParameters",
            "REGION",
            "RTO",
            json!([action("stop", STOP_INSTANCES, json!({}), &[])]),
        ),
    )
    .await;
    let custom = template_of("custom template", status, &answered);
    let custom_arn = custom["testTemplateArn"]
        .as_str()
        .expect("a minted testTemplateArn")
        .to_string();
    assert!(
        custom["parameters"].is_null(),
        "a custom template declares no parameters of its own, got {custom:?}"
    );
    let (status, answered) = create_test(
        &router,
        json!({
            "serviceArn": service_arn,
            "testTemplateArn": custom_arn,
            "parameters": {"region": ["us-east-1"]},
        }),
    )
    .await;
    assert_refusal(
        "parameters offered to a custom template",
        status,
        &answered,
        400,
        "ValidationException",
        NO_PARAMETERS_ACCEPTED_MESSAGE,
    );
}

/// One row of the precondition table: the case, the boundary and criteria the template
/// declares, the Regions the service has resources in, whether a multi-AZ recovery time
/// objective is in force for it, and whether the create is served.
type PreconditionRow = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
    bool,
    bool,
);

/// RULE: what a custom template requires OF THE SERVICE follows from the boundary it simulates
/// and the criteria its runs are evaluated by, exactly as it does for the templates AWS
/// publishes: a disruption spanning Regions needs a service with resources in more than one,
/// and a single-Availability-Zone disruption evaluated against the recovery time objective
/// needs that objective in force.
#[tokio::test]
async fn a_custom_template_requires_of_the_service_what_its_boundary_and_criteria_say() {
    let router = emulator();

    // Each row: the case, the boundary and criteria the template declares, the Regions the
    // service has resources in, whether a multi-AZ RTO is in force for it, and whether the
    // create is served.
    let rows: Vec<PreconditionRow> = vec![
        ("a single-Region disruption needs nothing", "REGION", "SUSTAINED_HEALTH", &["us-east-1"], false, true),
        ("an AZ disruption evaluated by RTO needs the objective", "AVAILABILITY_ZONE", "RTO", &["us-east-1"], false, false),
        ("the same template is served once the objective is in force", "AVAILABILITY_ZONE", "RTO", &["us-east-1"], true, true),
        ("an AZ disruption evaluated by health needs nothing", "AVAILABILITY_ZONE", "SUSTAINED_HEALTH", &["us-east-1"], false, true),
        ("a Multi-Region disruption needs a second Region", "MULTI_REGION", "SUSTAINED_HEALTH", &["us-east-1"], false, false),
        ("the same template is served on a two-Region service", "MULTI_REGION", "SUSTAINED_HEALTH", &["us-east-1", "us-west-2"], false, true),
    ];

    for (index, (case, boundary, criteria, regions, rto, served)) in rows.into_iter().enumerate() {
        let name = format!("Precondition{index}");
        let (status, answered) = create_template(
            &router,
            create_body(
                &name,
                boundary,
                criteria,
                json!([action("stop", STOP_INSTANCES, json!({"duration": "PT5M"}), &[])]),
            ),
        )
        .await;
        let template = template_of(case, status, &answered);
        let arn = template["testTemplateArn"]
            .as_str()
            .expect("a minted testTemplateArn")
            .to_string();

        let policy_arn = if rto {
            Some(
                create_policy(
                    &router,
                    case,
                    &format!("{name}Policy"),
                    &json!({"multiAz": {"rtoInMinutes": 15}}),
                )
                .await,
            )
        } else {
            None
        };
        let service_arn = crate::test_configuration::create_service_in(
            &router,
            case,
            &format!("{name}Service"),
            policy_arn.as_deref(),
            regions,
        )
        .await;

        let (status, answered) = create_test(
            &router,
            json!({"serviceArn": service_arn, "testTemplateArn": arn}),
        )
        .await;
        if served {
            test_of(case, status, &answered);
        } else {
            assert_eq!(
                status, 400,
                "case {case:?}: expected the create to be refused, got {status} {answered:?}"
            );
            assert_eq!(
                error_code(&answered),
                "ValidationException",
                "case {case:?}: expected a ValidationException, got {answered:?}"
            );
        }
    }
}
