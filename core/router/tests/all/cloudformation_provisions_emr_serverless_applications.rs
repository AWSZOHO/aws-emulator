// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that declares an `AWS::EMRServerless::Application` really creates
//! that application in Amazon EMR Serverless.
//!
//! The rule under test: **a stack reaches a successful terminal state only once it has created
//! each declared resource through the OWNING service's own create API, and the identity the
//! stack publishes for such a resource is the one that service assigned — so right after the
//! stack completes the resource is readable through that service's own read, under that
//! identity, carrying what the template declared; and deleting the stack deletes the resource
//! there.** For an EMR Serverless application that identity is the `applicationId`
//! `CreateApplication` mints (`@pattern ^[0-9a-z]+$`), which is what `Ref`, the resource's
//! `PhysicalResourceId` and `Fn::GetAtt ApplicationId` all answer, with `Fn::GetAtt Arn` the ARN
//! that service built around it. Two crates have to agree for that to hold — CloudFormation
//! makes the calls and EMR Serverless serves them — so the suite lives here rather than in
//! either.
//!
//! What a client does with such a stack is the shape of every case: it reads the stack's
//! `Outputs` and then drives EMR Serverless' own API by the id it found there. A
//! `CREATE_COMPLETE` stack whose application `ListApplications` reports nothing for, or whose
//! published id `GetApplication` refuses on its `applicationId` pattern, is not a state AWS can
//! be in.
//!
//! The rows differ along what the rule generalises over: which engine the template asks for and
//! in which casing, the Amazon EMR release it pins, whether the template NAMES the application or
//! leaves it unnamed (`Name` is optional on both sides: `CreateApplication$name` is not required
//! and the identity is the minted id either way), whether it states the auto-start and auto-stop
//! configuration and with which values, whether it states the capacity blocks (a maximum, and an
//! initial capacity per worker type, which the two sides shape differently), and the Region the
//! stack is deployed in.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::query_wire::{authorization, elements, opt_element, outputs_of, query};

/// How long a case waits for a stack operation to reach a terminal status before giving up: the
/// stack owes each of its resources a clock-driven span, so the status is not terminal on the
/// first read. DELIBERATELY far longer than any stack here takes: the case polls for the
/// CONDITION and stops as soon as it holds, so this bounds only a stack that never settles — and
/// a host running the whole workspace's tests at once is slow enough that a tight bound here
/// would fail a stack that was merely waiting for the machine.
const SETTLE_DEADLINE: Duration = Duration::from_secs(600);

/// How long a poll waits between reads.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The `ApplicationState` a created application reports, and the one a deleted one keeps: EMR
/// Serverless' delete is a SOFT delete, so the record stays readable by its id. Written out here
/// rather than imported from the service crate, so a wrong constant in the implementation cannot
/// make this suite pass.
const CREATED: &str = "CREATED";
const TERMINATED: &str = "TERMINATED";

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them. Request authentication is off, as in every other suite
/// here; the in-process call CloudFormation makes signs its request either way (the credential
/// scope is what routes it).
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_emrserverless_awstoledowebservice::EmulatedService::new(engine),
    );
    router
}

/// The signing name and API version every CloudFormation call below is made under, as that
/// service's own model declares them.
const CLOUDFORMATION: &str = "cloudformation";
const CLOUDFORMATION_VERSION: &str = "2010-05-15";

/// Call one CloudFormation operation over its awsQuery wire, signed for `region` — the test
/// crate's own one awsQuery call ([`query`]), wrapped for the service this suite drives.
async fn cloudformation(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    query(
        router,
        CLOUDFORMATION,
        region,
        CLOUDFORMATION_VERSION,
        action,
        members,
    )
    .await
}

/// Call one EMR Serverless operation over the restJson1 wire its model declares, on the URI that
/// operation's own `@http` binding states, signed for `region`.
async fn emr_serverless(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    path: &str,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", format!("emr-serverless.{region}.amazonaws.com"))
        .header("authorization", authorization("emr-serverless", region))
        .body(Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, answered)
}

/// Read the stack until it reports a status that is no longer in progress, and answer that read's
/// body. The condition is polled for, so a case takes only as long as the stack does.
async fn poll_to_terminal(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
    stack: &str,
) -> String {
    let started = Instant::now();
    loop {
        let (status, described) =
            cloudformation(router, region, "DescribeStacks", &[("StackName", stack)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeStacks must answer 200, got {status} {described}"
        );
        let stack_status = opt_element(&described, "StackStatus").unwrap_or_default();
        if !stack_status.ends_with("_IN_PROGRESS") {
            return described;
        }
        assert!(
            started.elapsed() < SETTLE_DEADLINE,
            "case {case:?}: the stack stayed {stack_status:?} rather than settling"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Every application EMR Serverless reports for the account, over EVERY page of its paginated
/// listing, with no state filter at all — the inventory a client takes to cross-check a stack.
async fn listed_applications(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
) -> Vec<(String, String)> {
    let mut listed = Vec::new();
    let mut next: Option<String> = None;
    loop {
        // One result per page, so a case with more than one application really walks the
        // continuation rather than reading everything in one answer.
        let path = match &next {
            Some(token) => format!("/applications?maxResults=1&nextToken={token}"),
            None => "/applications?maxResults=1".to_string(),
        };
        let (status, answered) = emr_serverless(router, region, "GET", &path).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListApplications must answer 200, got {status} with {answered}"
        );
        for application in answered["applications"].as_array().cloned().unwrap_or_default() {
            listed.push((
                application["id"].as_str().unwrap_or_default().to_string(),
                application["name"].as_str().unwrap_or_default().to_string(),
            ));
        }
        match answered["nextToken"].as_str() {
            Some(token) if !token.is_empty() => next = Some(token.to_string()),
            _ => return listed,
        }
    }
}

/// Whether `id` is inside `ApplicationId`'s own pattern, `^[0-9a-z]+$` with `@length 1..64` —
/// which is also the pattern `GetApplication`'s `applicationId` label is validated against, so an
/// identifier outside it names no application that service could ever answer for.
fn is_application_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit())
}

/// Whether `answered` carries every member `expected` states, to any depth.
///
/// A SUBSET reading rather than an equality one: EMR Serverless reports a configuration block
/// under the member its model declares AND under the aliases its wire publishes beside it
/// (`autoStopConfig` beside `autoStopConfiguration`, `idleTimeout` beside
/// `idleTimeoutMinutes`), so comparing whole documents would assert on members no template
/// states and no rule here is about.
fn carries(answered: &Value, expected: &Value) -> bool {
    match (answered, expected) {
        (Value::Object(answered), Value::Object(expected)) => expected.iter().all(|(member, value)| {
            answered
                .get(member)
                .is_some_and(|held| carries(held, value))
        }),
        (Value::Array(answered), Value::Array(expected)) => {
            answered.len() == expected.len()
                && answered
                    .iter()
                    .zip(expected)
                    .all(|(held, value)| carries(held, value))
        }
        (held, value) => held == value,
    }
}

/// One row of the table: how the template states the application, and what EMR Serverless must
/// then report for it.
struct Row {
    case: &'static str,
    /// The Region the row deploys in, which is the Region the application is created in.
    region: &'static str,
    stack_name: &'static str,
    /// The name the template states, or `None` where it states none — which is a declaration EMR
    /// Serverless admits, `name` being optional on `CreateApplication`.
    declared_name: Option<&'static str>,
    /// The `ReleaseLabel` and the `Type` the template states.
    release_label: &'static str,
    declared_type: &'static str,
    /// The engine EMR Serverless reports for that `Type`: an open string the service reports in
    /// its own casing rather than the caller's ("The type of application, such as Spark or
    /// Hive").
    reported_type: &'static str,
    /// The remaining properties the template states, as the template writes them, and what the
    /// application must then carry for each.
    extra_properties: &'static str,
    expected_auto_start: fn() -> Value,
    expected_auto_stop: fn() -> Value,
    expected_maximum_capacity: fn() -> Option<Value>,
    expected_initial_capacity: fn() -> Option<Value>,
}

fn rows() -> Vec<Row> {
    vec![
        // The declaration the issue's own scenario deploys: a named Spark application whose
        // auto-start is switched OFF, with no capacity blocks at all. `AutoStartConfig$enabled`
        // and `AutoStopConfig` document their defaults, so what the application carries for the
        // blocks the template leaves out is that service's documented default.
        Row {
            case: "a named Spark application with auto-start disabled",
            region: "us-west-2",
            stack_name: "cfn-emrs-named",
            declared_name: Some("cfn-emrs-app"),
            release_label: "emr-7.9.0",
            declared_type: "SPARK",
            reported_type: "Spark",
            extra_properties: r#""AutoStartConfiguration": {"Enabled": false},"#,
            expected_auto_start: || json!({"enabled": false}),
            expected_auto_stop: || json!({"enabled": true, "idleTimeoutMinutes": 15}),
            expected_maximum_capacity: || None,
            expected_initial_capacity: || None,
        },
        // Another engine, another release, another Region, and no name at all — which must still
        // publish an id EMR Serverless minted, and leave the application without the name no
        // declaration asked for.
        Row {
            case: "an unnamed Hive application, in another Region",
            region: "eu-west-1",
            stack_name: "cfn-emrs-generated",
            declared_name: None,
            release_label: "emr-6.15.0",
            declared_type: "HIVE",
            reported_type: "Hive",
            extra_properties: r#""AutoStopConfiguration": {"Enabled": false},"#,
            expected_auto_start: || json!({"enabled": true}),
            expected_auto_stop: || json!({"enabled": false, "idleTimeoutMinutes": 15}),
            expected_maximum_capacity: || None,
            expected_initial_capacity: || None,
        },
        // The capacity blocks, which the two sides shape differently: `MaximumCapacity`'s members
        // are the API's with an upper-cased initial, and `InitialCapacity` is a LIST of
        // `{Key, Value}` where `initialCapacity` is a MAP from the worker type to its capacity.
        // The engine type is stated in lower case, which is a casing the service matches without
        // regard to case and reports in its own.
        Row {
            case: "a Spark application with a maximum and an initial capacity",
            region: "us-east-1",
            stack_name: "cfn-emrs-capacity",
            declared_name: Some("cfn-emrs-capacity-app"),
            release_label: "emr-7.2.0",
            declared_type: "spark",
            reported_type: "Spark",
            extra_properties: r#""AutoStartConfiguration": {"Enabled": true},
                 "MaximumCapacity": {"Cpu": "48 vCPU", "Memory": "192 GB", "Disk": "400 GB"},
                 "InitialCapacity": [
                   {"Key": "Driver",
                    "Value": {"WorkerCount": 1,
                              "WorkerConfiguration": {"Cpu": "2 vCPU", "Memory": "8 GB"}}},
                   {"Key": "Executor",
                    "Value": {"WorkerCount": 4,
                              "WorkerConfiguration": {"Cpu": "4 vCPU", "Memory": "16 GB",
                                                      "Disk": "40 GB"}}}],"#,
            expected_auto_start: || json!({"enabled": true}),
            expected_auto_stop: || json!({"enabled": true, "idleTimeoutMinutes": 15}),
            expected_maximum_capacity: || {
                Some(json!({"cpu": "48 vCPU", "memory": "192 GB", "disk": "400 GB"}))
            },
            expected_initial_capacity: || {
                Some(json!({
                    "Driver": {"workerCount": 1,
                               "workerConfiguration": {"cpu": "2 vCPU", "memory": "8 GB"}},
                    "Executor": {"workerCount": 4,
                                 "workerConfiguration": {"cpu": "4 vCPU", "memory": "16 GB",
                                                         "disk": "40 GB"}}}))
            },
        },
    ]
}

/// The template one row deploys: the application it declares, with the three values a client
/// reads back off the stack published as outputs.
fn template(row: &Row) -> String {
    let name = row
        .declared_name
        .map(|name| format!("\"Name\": \"{name}\","))
        .unwrap_or_default();
    let extra = row.extra_properties;
    let release_label = row.release_label;
    let declared_type = row.declared_type;
    format!(
        r#"{{"AWSTemplateFormatVersion": "2010-09-09",
             "Resources": {{
               "Application": {{"Type": "AWS::EMRServerless::Application",
                 "Properties": {{{name}{extra}
                   "ReleaseLabel": "{release_label}",
                   "Type": "{declared_type}"}}}}}},
             "Outputs": {{
               "ApplicationRef": {{"Value": {{"Ref": "Application"}}}},
               "ApplicationArn": {{"Value": {{"Fn::GetAtt": ["Application", "Arn"]}}}},
               "ApplicationId": {{"Value": {{"Fn::GetAtt": ["Application", "ApplicationId"]}}}}}}}}"#
    )
}

/// Every row: the stack reaches `CREATE_COMPLETE`, the id it publishes is one EMR Serverless
/// minted, that service's own unfiltered listing reports exactly that application, its own read
/// answers with what the template declared — and deleting the stack leaves the terminated record
/// that service keeps for a deleted application.
#[tokio::test]
async fn a_stack_declaring_an_emr_serverless_application_creates_it_in_emr_serverless() {
    for row in rows() {
        let router = build_router();
        let case = row.case;
        let body = template(&row);
        let (status, answered) = cloudformation(
            &router,
            row.region,
            "CreateStack",
            &[("StackName", row.stack_name), ("TemplateBody", &body)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateStack must answer 200, got {status} {answered}"
        );
        let stack_id = opt_element(&answered, "StackId").unwrap_or_default();
        assert!(
            stack_id.contains(":stack/"),
            "case {case:?}: CreateStack must answer the new stack's id, got {answered}"
        );

        let described = poll_to_terminal(&router, row.region, case, row.stack_name).await;
        assert_eq!(
            opt_element(&described, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the stack to reach CREATE_COMPLETE, got {described}"
        );
        let out = outputs_of(&described);
        let application_id = out
            .get("ApplicationRef")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: expected an ApplicationRef output, got {out:?}"));

        // THE IDENTITY: the one EMR Serverless minted, which is what `Ref`, the resource's own
        // physical id and `Fn::GetAtt ApplicationId` all answer — never the name the template
        // states, which need not even be inside the id's own pattern.
        assert!(
            is_application_id(&application_id),
            "case {case:?}: expected the Ref to be an applicationId matching ^[0-9a-z]+$, got \
             {application_id:?}"
        );
        if let Some(declared) = row.declared_name {
            assert_ne!(
                application_id, declared,
                "case {case:?}: expected the Ref to be the id EMR Serverless minted rather than \
                 the declared name, got {application_id:?}"
            );
        }
        assert_eq!(
            out.get("ApplicationId").map(String::as_str),
            Some(application_id.as_str()),
            "case {case:?}: expected Fn::GetAtt ApplicationId to be the same id, got {out:?}"
        );
        let (status, resources) = cloudformation(
            &router,
            row.region,
            "DescribeStackResource",
            &[
                ("StackName", &stack_id),
                ("LogicalResourceId", "Application"),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeStackResource must answer 200, got {status} {resources}"
        );
        assert_eq!(
            opt_element(&resources, "LogicalResourceId").as_deref(),
            Some("Application"),
            "case {case:?}: expected the resource the template declared, got {resources}"
        );
        assert_eq!(
            opt_element(&resources, "PhysicalResourceId").as_deref(),
            Some(application_id.as_str()),
            "case {case:?}: expected the resource's PhysicalResourceId to be the minted id, got \
             {resources}"
        );

        // THE APPLICATION, read through the service that OWNS it, by the id the stack published.
        let (status, answered) = emr_serverless(
            &router,
            row.region,
            "GET",
            &format!("/applications/{application_id}"),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a CREATE_COMPLETE stack's application must be readable in EMR \
             Serverless, got {status} with {answered}"
        );
        let application = &answered["application"];
        let name = application["name"].as_str().unwrap_or_default().to_string();
        match row.declared_name {
            Some(declared) => assert_eq!(
                name, declared,
                "case {case:?}: expected the name the template declared, got {application}"
            ),
            None => assert!(
                application.get("name").is_none(),
                "case {case:?}: expected no name on an application whose declaration states none, \
                 got {application}"
            ),
        }
        assert_eq!(
            application["state"],
            json!(CREATED),
            "case {case:?}: expected a created application, got {application}"
        );
        assert_eq!(
            application["releaseLabel"],
            json!(row.release_label),
            "case {case:?}: expected the release the template pinned, got {application}"
        );
        assert_eq!(
            application["type"],
            json!(row.reported_type),
            "case {case:?}: expected the engine EMR Serverless reports for the declared type, got \
             {application}"
        );
        let expected = (row.expected_auto_start)();
        assert!(
            carries(&application["autoStartConfiguration"], &expected),
            "case {case:?}: expected the auto-start configuration to carry {expected}, got \
             {application}"
        );
        let expected = (row.expected_auto_stop)();
        assert!(
            carries(&application["autoStopConfiguration"], &expected),
            "case {case:?}: expected the auto-stop configuration to carry {expected}, got \
             {application}"
        );
        if let Some(expected) = (row.expected_maximum_capacity)() {
            assert!(
                carries(&application["maximumCapacity"], &expected),
                "case {case:?}: expected the maximum capacity the template declared ({expected}), \
                 got {application}"
            );
        }
        if let Some(expected) = (row.expected_initial_capacity)() {
            assert!(
                carries(&application["initialCapacity"], &expected),
                "case {case:?}: expected the initial capacity the template declared, keyed by \
                 worker type ({expected}), got {application}"
            );
        }
        // The ARN the stack publishes is the one EMR Serverless built around the id it minted: a
        // handle a client reads out of the outputs has to be one that service answers for.
        assert_eq!(
            application["arn"],
            json!(out
                .get("ApplicationArn")
                .cloned()
                .unwrap_or_else(|| panic!("case {case:?}: expected an ApplicationArn output, got {out:?}"))),
            "case {case:?}: expected the stack's ApplicationArn to be the ARN EMR Serverless \
             reports, got {application}"
        );

        // And that service's own INVENTORY reports exactly that application: an unfiltered,
        // fully paginated listing, which a green stack over an empty account would answer empty.
        let listed = listed_applications(&router, row.region, case).await;
        assert_eq!(
            listed,
            vec![(application_id.clone(), name.clone())],
            "case {case:?}: expected ListApplications to report exactly the stack's application, \
             got {listed:?}"
        );

        // DELETING THE STACK deletes it there. That delete is a SOFT delete, so the record stays
        // readable by its id in the terminal state, and drops out of the unfiltered listing.
        let (status, answered) = cloudformation(
            &router,
            row.region,
            "DeleteStack",
            &[("StackName", row.stack_name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteStack must answer 200, got {status} {answered}"
        );
        let described = poll_to_terminal(&router, row.region, case, &stack_id).await;
        assert_eq!(
            opt_element(&described, "StackStatus").as_deref(),
            Some("DELETE_COMPLETE"),
            "case {case:?}: expected the delete to complete, got {described}"
        );
        let (status, answered) = emr_serverless(
            &router,
            row.region,
            "GET",
            &format!("/applications/{application_id}"),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the deleted application to stay readable by its id, got \
             {status} with {answered}"
        );
        assert_eq!(
            answered["application"]["state"],
            json!(TERMINATED),
            "case {case:?}: expected the terminated record a deleted application leaves, got \
             {answered}"
        );
        let listed = listed_applications(&router, row.region, case).await;
        assert!(
            listed.is_empty(),
            "case {case:?}: expected the deleted application to drop out of the unfiltered \
             listing, got {listed:?}"
        );
    }
}

/// The negative leg of the same rule: a release label EMR Serverless does not serve fails the
/// resource with THAT service's refusal — worded as this type's provider words one, carrying the
/// diagnostic that service's SDK appends — the stack does not reach `CREATE_COMPLETE`, and
/// nothing is left in that service.
///
/// The rows differ along the two members the owning service judges together: an engine type it
/// serves at no release at all, and an engine it serves asked for at a release that does not
/// offer it (one older than the earliest release the service itself is offered from).
#[tokio::test]
async fn an_unservable_engine_fails_the_resource_and_creates_no_application() {
    for (case, stack_name, declared_type, release_label, sentence) in [
        (
            "a release older than the service itself",
            "cfn-emrs-bad-release",
            "SPARK",
            "emr-5.36.0",
            "Type is not supported for the release label or release label does not exist",
        ),
        (
            "an engine the service serves at no release",
            "cfn-emrs-bad-engine",
            "PRESTO",
            "emr-7.9.0",
            "Type PRESTO is not supported for release label",
        ),
    ] {
        let region = "us-west-2";
        let router = build_router();
        let body = template(&Row {
            case,
            region,
            stack_name,
            declared_name: Some("cfn-emrs-unservable-app"),
            release_label,
            declared_type,
            reported_type: "",
            extra_properties: "",
            expected_auto_start: || Value::Null,
            expected_auto_stop: || Value::Null,
            expected_maximum_capacity: || None,
            expected_initial_capacity: || None,
        });
        let (status, answered) = cloudformation(
            &router,
            region,
            "CreateStack",
            &[("StackName", stack_name), ("TemplateBody", &body)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateStack must answer 200 — the template is well formed, got \
             {status} {answered}"
        );
        let stack_id = opt_element(&answered, "StackId").unwrap_or_default();

        let described = poll_to_terminal(&router, region, case, &stack_id).await;
        let reached = opt_element(&described, "StackStatus").unwrap_or_default();
        assert_ne!(
            reached, "CREATE_COMPLETE",
            "case {case:?}: expected the stack NOT to complete, got {described}"
        );
        assert!(
            reached.starts_with("ROLLBACK") || reached.starts_with("CREATE_FAILED"),
            "case {case:?}: expected a failed create, got {reached:?} in {described}"
        );

        // The failure says what the owning service said, as this type's provider words it: its
        // invalid-request exception's own opener, the service's sentence, and the diagnostic that
        // service's SDK appends. Only the FIXED text is asserted — the request id and the attempt
        // count are the call's own.
        let (status, events) = cloudformation(
            &router,
            region,
            "DescribeStackEvents",
            &[("StackName", &stack_id)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeStackEvents must answer 200, got {status} {events}"
        );
        let reasons = elements(&events, "ResourceStatusReason");
        assert!(
            reasons.iter().any(|reason| {
                reason.contains(&format!("Invalid request provided: {sentence}"))
                    && reason.contains("(Service: EmrServerless, Status Code: 400, Request ID: ")
                    && reason.contains("(SDK Attempt Count: ")
            }),
            "case {case:?}: expected a resource status reason carrying the provider's own \
             wording of {sentence:?} and EMR Serverless' SDK diagnostic, got {reasons:?}"
        );

        // And nothing was created: the account holds no application at all.
        let listed = listed_applications(&router, region, case).await;
        assert!(
            listed.is_empty(),
            "case {case:?}: expected the failed stack to leave no application behind, got \
             {listed:?}"
        );
    }
}
