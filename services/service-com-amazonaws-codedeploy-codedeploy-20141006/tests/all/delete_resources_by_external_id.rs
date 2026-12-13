// SPDX-License-Identifier: CC0-1.0

//! `DeleteResourcesByExternalId` over the wire.
//!
//! RULE under test: the call removes every record of this service that is linked
//! to the external resource the request names, and only those — a record linked to
//! another id, or to none at all, is left exactly where it was, and the
//! applications and deployment groups the removed deployments belonged to stay,
//! because no record of either carries an external id. An id nothing is linked to
//! removes nothing and still succeeds (the operation models no "does not exist"
//! error), while a request that names no external resource at all — the member
//! absent, empty, or nothing but space — is refused with
//! `ExternalIdRequiredException`.
//!
//! The link itself is made by CloudFormation when it configures a blue/green
//! deployment on a caller's behalf: the model exposes the member on
//! `DeploymentInfo` alone and CodeDeploy's API has no operation that sets it, so
//! every deployment here is created through the front door and then linked in the
//! shared store the handlers write through (`state::service_state`) — the same way
//! `github_account_tokens` seeds a connection no API creates. Everything after the
//! link goes through the front door a client uses, so the link is first OBSERVED
//! back through `GetDeployment` and `ListDeployments` before anything is deleted.
//!
//! The harness (`Emulator`, `error_code`, `s3_revision`, `seeded_group`) is the
//! lifecycle suite's.

use serde_json::{json, Value};

use service_com_amazonaws_codedeploy_codedeploy_20141006 as codedeploy;

use crate::codedeploy_lifecycle::{error_code, s3_revision, seeded_group, Emulator};

/// The service role every deployment group here is created with.
const SERVICE_ROLE: &str = "arn:aws:iam::123456789012:role/CodeDeployRole";

/// `ExternalIdRequiredException`'s whole sentence, spelled out here so a later edit
/// to the service's wording fails this suite instead of passing it.
const EXTERNAL_ID_REQUIRED: &str = "External Id is required.";

/// Create `application` with two deployment groups and ONE deployment to each,
/// answering the two deployment ids and the two group names.
///
/// Two groups rather than two deployments to one, because a deployment group runs
/// one deployment at a time: the pair gives every case a record that is linked
/// beside a record of the same application that is not.
async fn application_with_two_deployments(
    emulator: &Emulator,
    application: &str,
) -> (String, String, String, String) {
    let first_group = seeded_group(emulator, application, "Server").await;
    let second_group = format!("{application}-dg-spared");
    emulator
        .ok(
            "CreateDeploymentGroup",
            json!({
                "applicationName": application,
                "deploymentGroupName": &second_group,
                "serviceRoleArn": SERVICE_ROLE,
            }),
        )
        .await;
    let mut ids = Vec::new();
    for group in [&first_group, &second_group] {
        let id = emulator
            .ok(
                "CreateDeployment",
                json!({
                    "applicationName": application,
                    "deploymentGroupName": group,
                    "revision": s3_revision("bundles", "app.zip"),
                }),
            )
            .await["deploymentId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        ids.push(id);
    }
    (
        ids[0].clone(),
        ids[1].clone(),
        first_group,
        second_group,
    )
}

/// Link the stored deployment `deployment_id` to `external_id`, as CloudFormation
/// links the resources it configures to its stack.
///
/// Writes the SAME store every handler reads through (`state::service_state`),
/// never a private one.
fn link(emulator: &Emulator, deployment_id: &str, external_id: &str) {
    let state = codedeploy::state::service_state(&*emulator.engine)
        .expect("the shared in-memory store is reachable");
    let mut guard = state.lock();
    guard
        .deployments
        .get_mut(deployment_id)
        .expect("the deployment the API just created is stored")
        .external_id = Some(external_id.to_string());
}

/// The deployment ids `ListDeployments` answers for `external_id`.
async fn listed_for(emulator: &Emulator, external_id: &str) -> Vec<String> {
    ids(
        &emulator
            .ok("ListDeployments", json!({"externalId": external_id}))
            .await,
    )
}

/// The deployment ids `ListDeployments` answers for one deployment group.
async fn listed_for_group(emulator: &Emulator, application: &str, group: &str) -> Vec<String> {
    ids(&emulator
        .ok(
            "ListDeployments",
            json!({"applicationName": application, "deploymentGroupName": group}),
        )
        .await)
}

/// The `deployments` member of a `ListDeployments` answer.
fn ids(answered: &Value) -> Vec<String> {
    answered["deployments"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|id| id.as_str().map(str::to_string))
        .collect()
}

/// `GetDeployment`'s status and body for `deployment_id`.
async fn read_deployment(emulator: &Emulator, deployment_id: &str) -> (u16, Value) {
    emulator
        .call("GetDeployment", json!({"deploymentId": deployment_id}))
        .await
}

/// Delete by `external_id`, requiring the success CodeDeploy answers and the empty
/// body its output shape describes.
async fn delete_by(emulator: &Emulator, external_id: &str, case: &str) {
    let (status, answered) = emulator
        .call(
            "DeleteResourcesByExternalId",
            json!({"externalId": external_id}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the deletion to succeed, got {status} {answered:?}"
    );
    assert!(
        answered == json!({}) || answered == Value::Null,
        "case {case:?}: expected an empty body, got {answered:?}"
    );
}

/// RULE: every deployment linked to the named external resource is removed — gone
/// for the reader, gone from the listings and gone from the deployment group's
/// derived last-deployment members — while the deployment of the same application
/// that is linked to nothing, the application itself and both deployment groups
/// stay.
#[tokio::test]
async fn deleting_by_an_external_id_removes_exactly_the_records_linked_to_it() {
    let emulator = Emulator::new();
    // Rows differ along the FORM of the external id: `ExternalId` is a bare string
    // (`smithy_query(query="shape",shape="ExternalId")`: no length, no pattern), so
    // a CloudFormation stack ARN, a bare stack id, a one-character id, an id of
    // punctuation and a long one are all ids a stack may carry.
    let long_id = format!("stack/{}", "s".repeat(200));
    let cases: &[(&str, &str)] = &[
        (
            "a CloudFormation stack ARN",
            "arn:aws:cloudformation:us-west-2:123456789012:stack/blue-green/0123abcd-4567-89ef",
        ),
        ("a bare stack id", "stack/blue-green"),
        ("a one-character id", "x"),
        ("an id of punctuation", "+=,.@_-:/"),
        ("a long id", long_id.as_str()),
    ];

    // One deployment linked to an id NO case deletes, so every deletion below can
    // be shown to spare a record that is linked to another external resource.
    let (other_linked, _, _, _) =
        application_with_two_deployments(&emulator, "external-id-other").await;
    link(&emulator, &other_linked, "stack/kept-by-every-case");

    for (index, (case, external_id)) in cases.iter().enumerate() {
        let application = format!("external-id-app-{index}");
        let (linked, spared, linked_group, spared_group) =
            application_with_two_deployments(&emulator, &application).await;
        link(&emulator, &linked, external_id);

        // The link is real through the front door BEFORE anything is deleted: the
        // reader reports it and the listing selects by it.
        let (status, body) = read_deployment(&emulator, &linked).await;
        assert_eq!(
            (status, body["deploymentInfo"]["externalId"].as_str()),
            (200, Some(*external_id)),
            "case {case:?}: expected the deployment to report its external id, got {status} \
             {body:?}"
        );
        assert_eq!(
            listed_for(&emulator, external_id).await,
            vec![linked.clone()],
            "case {case:?}: expected only the linked deployment listed for {external_id:?}"
        );

        delete_by(&emulator, external_id, case).await;

        // Gone for the reader: the modelled refusal, not an empty answer.
        let (status, body) = read_deployment(&emulator, &linked).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "DeploymentDoesNotExistException"),
            "case {case:?}: expected 400 DeploymentDoesNotExistException for the deleted \
             deployment, got {status} {body:?}"
        );
        // Gone from both listings that could still report it.
        assert_eq!(
            listed_for(&emulator, external_id).await,
            Vec::<String>::new(),
            "case {case:?}: expected nothing listed for {external_id:?} after the deletion"
        );
        assert_eq!(
            listed_for_group(&emulator, &application, &linked_group).await,
            Vec::<String>::new(),
            "case {case:?}: expected no deployment listed for {linked_group:?}"
        );
        // Gone from the group's DERIVED last-deployment members, which are read
        // out of the deployment index the record left.
        let group = emulator
            .ok(
                "GetDeploymentGroup",
                json!({"applicationName": &application, "deploymentGroupName": &linked_group}),
            )
            .await["deploymentGroupInfo"]
            .clone();
        assert_eq!(
            (
                &group["lastAttemptedDeployment"],
                &group["lastSuccessfulDeployment"]
            ),
            (&Value::Null, &Value::Null),
            "case {case:?}: expected the group to report no last deployment, got {group:?}"
        );

        // The deployment of the same application that is linked to nothing stays,
        // and so does the one linked to another external resource.
        for (which, survivor) in [("unlinked", &spared), ("linked elsewhere", &other_linked)] {
            let (status, body) = read_deployment(&emulator, survivor).await;
            assert_eq!(
                (status, body["deploymentInfo"]["deploymentId"].as_str()),
                (200, Some(survivor.as_str())),
                "case {case:?}: expected the {which} deployment to survive, got {status} {body:?}"
            );
        }
        assert_eq!(
            listed_for_group(&emulator, &application, &spared_group).await,
            vec![spared.clone()],
            "case {case:?}: expected {spared_group:?} to keep its deployment"
        );
        // The application and BOTH its groups are untouched: neither record
        // carries an external id, so neither is linked to one.
        let listed_groups = emulator
            .ok(
                "ListDeploymentGroups",
                json!({"applicationName": &application}),
            )
            .await["deploymentGroups"]
            .clone();
        assert_eq!(
            listed_groups,
            json!([&linked_group, &spared_group]),
            "case {case:?}: expected both deployment groups kept, got {listed_groups:?}"
        );
        let application_info = emulator
            .ok("GetApplication", json!({"applicationName": &application}))
            .await["application"]
            .clone();
        assert_eq!(
            application_info["applicationName"].as_str(),
            Some(application.as_str()),
            "case {case:?}: expected the application kept, got {application_info:?}"
        );
    }
}

/// RULE: the match is on the id a record is linked to, exactly — so a deletion by
/// an id nothing is linked to removes nothing and still succeeds, and that
/// includes an id that merely resembles one a record carries.
#[tokio::test]
async fn deleting_by_an_id_nothing_is_linked_to_changes_nothing() {
    let emulator = Emulator::new();
    let (linked, spared, _, _) =
        application_with_two_deployments(&emulator, "external-id-exact").await;
    link(&emulator, &linked, "Stack/Blue-Green");

    // Rows differ along HOW the requested id fails to name what the record is
    // linked to: an id never used at all, the stored id in another case, the
    // stored id with surrounding space, a prefix of it, and an extension of it.
    // Then the stored id itself, twice: the second delete is the idempotent one.
    let cases: &[(&str, &str, bool)] = &[
        ("an id nothing was ever linked to", "stack/never-used", true),
        ("the stored id in another case", "stack/blue-green", true),
        ("the stored id with surrounding space", " Stack/Blue-Green ", true),
        ("a prefix of the stored id", "Stack/Blue", true),
        ("the stored id with more after it", "Stack/Blue-Greener", true),
        ("the stored id itself", "Stack/Blue-Green", false),
        ("the stored id a second time", "Stack/Blue-Green", false),
    ];

    for (case, requested, survives) in cases {
        delete_by(&emulator, requested, case).await;
        let (status, body) = read_deployment(&emulator, &linked).await;
        if *survives {
            assert_eq!(
                (status, body["deploymentInfo"]["deploymentId"].as_str()),
                (200, Some(linked.as_str())),
                "case {case:?}: expected the linked deployment untouched by {requested:?}, got \
                 {status} {body:?}"
            );
        } else {
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "DeploymentDoesNotExistException"),
                "case {case:?}: expected the linked deployment gone for {requested:?}, got \
                 {status} {body:?}"
            );
        }
        // The deployment linked to nothing is never touched, whatever is deleted.
        let (status, body) = read_deployment(&emulator, &spared).await;
        assert_eq!(
            (status, body["deploymentInfo"]["deploymentId"].as_str()),
            (200, Some(spared.as_str())),
            "case {case:?}: expected the unlinked deployment untouched, got {status} {body:?}"
        );
    }
}

/// RULE: a request that names no external resource at all is refused with
/// `ExternalIdRequiredException` and its sentence, and changes nothing — an id that
/// names nothing can be linked to no record, so it is a bad request rather than a
/// deletion of everything or of nothing.
#[tokio::test]
async fn a_request_that_names_no_external_resource_is_refused() {
    let emulator = Emulator::new();
    let (linked, _, _, _) =
        application_with_two_deployments(&emulator, "external-id-refusal").await;
    link(&emulator, &linked, "stack/kept");

    // Rows span every way a request can name no external resource: the member
    // absent (it is OPTIONAL in the model), empty, and carrying nothing but
    // whitespace in each of its forms.
    let cases: &[(&str, Value)] = &[
        ("the member absent", json!({})),
        ("the member empty", json!({"externalId": ""})),
        ("the member one space", json!({"externalId": " "})),
        ("the member several spaces", json!({"externalId": "    "})),
        ("the member a tab", json!({"externalId": "\t"})),
        ("the member a newline", json!({"externalId": "\n"})),
        ("the member blanks and a tab", json!({"externalId": " \t "})),
    ];

    for (case, request) in cases {
        let (status, body) = emulator
            .call("DeleteResourcesByExternalId", request.clone())
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ExternalIdRequiredException"),
            "case {case:?}: expected 400 ExternalIdRequiredException, got {status} {body:?}"
        );
        let message = body["message"]
            .as_str()
            .or_else(|| body["Message"].as_str())
            .unwrap_or_default();
        assert_eq!(
            message, EXTERNAL_ID_REQUIRED,
            "case {case:?}: expected the sentence {EXTERNAL_ID_REQUIRED:?}, got {message:?}"
        );
    }

    // Every refused request changed nothing: the linked deployment is still there,
    // and still linked.
    let (status, body) = read_deployment(&emulator, &linked).await;
    assert_eq!(
        (
            status,
            body["deploymentInfo"]["externalId"].as_str(),
            body["deploymentInfo"]["deploymentId"].as_str()
        ),
        (200, Some("stack/kept"), Some(linked.as_str())),
        "case after the refusals: expected the linked deployment untouched, got {status} {body:?}"
    );
    assert_eq!(
        listed_for(&emulator, "stack/kept").await,
        vec![linked.clone()],
        "case after the refusals: expected the link still selected by ListDeployments"
    );
}
