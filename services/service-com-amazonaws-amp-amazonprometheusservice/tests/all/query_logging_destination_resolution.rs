// SPDX-License-Identifier: CC0-1.0

//! Where a query logging configuration's DESTINATION is resolved: in the service that owns
//! log groups.
//!
//! The rule under test: a query logging configuration publishes into the CloudWatch Logs
//! log group its `destinations` name, so a write that names one
//! (`CreateQueryLoggingConfiguration`, `UpdateQueryLoggingConfiguration`) is accepted only
//! once CloudWatch Logs reports holding that group. A request naming a group it does not
//! hold is refused with the modelled `ValidationException` (400) carrying this service's
//! sentence for it, and nothing of this service's own is written: no configuration is
//! minted, and an update leaves the stored destination and its filters exactly as they
//! were. The gate is the owning service's state AT THE MOMENT OF THE CALL, not a list
//! written here — a group that resolved once stops resolving when CloudWatch Logs no
//! longer holds it.
//!
//! The ORDER is part of it: `{workspaceId}` names the call's PARENT resource, which this endpoint
//! owns, so it is resolved FIRST — a write whose workspace this Region does not hold is answered
//! the workspace's own `ResourceNotFoundException` (404) whatever the destination it names would
//! have been judged, because a configuration of a workspace that is not there could not be written
//! either way.
//!
//! The rows span what the rule generalises over rather than one recorded request: the log
//! group name (a slashed path, one with the dots, dashes and `#` the name rule allows),
//! whether the group was never created or was created and then deleted, the Region the
//! group was created in, and which of the two writers carries it.
//!
//! Both services are mounted on ONE shared engine, exactly as the assembled emulator mounts
//! them, so the destination is created through CloudWatch Logs' own wire and resolved
//! through the same state that service serves its own reads from. That is why this file
//! carries its own two-service harness instead of [`crate::workspace_lifecycle`]'s
//! single-service one, as `tests/all/scraper_source_subnets.rs` does for subnets.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_amp_amazonprometheusservice::state::QUERY_LOGGING_STATUS_ACTIVE;
use service_com_amazonaws_amp_amazonprometheusservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The sentence this service answers for a destination CloudWatch Logs does not hold, as a
/// LITERAL: the wire text is what is under test, so re-wording the constant in `src/state`
/// cannot keep this suite green.
const LOG_GROUP_DESTINATION_NOT_FOUND: &str = "Log group destination not found";

/// The sentence the workspace-addressed operations answer for a workspace this account does not
/// hold, as a LITERAL for the same reason.
const WORKSPACE_NOT_FOUND: &str = "Workspace not found.";

/// The Region every call below is signed for, and the Region the destination group must
/// live in to resolve for it.
const REGION: &str = "us-west-2";

/// A Region of the account OTHER than [`REGION`]: a group of the same name there is not one
/// this endpoint's configuration can publish into.
const OTHER_REGION: &str = "eu-west-1";

/// One emulator carrying this service beside CloudWatch Logs over one shared engine.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Pinned off so the suite does not depend on the process setting.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(engine),
        );
        Self { router }
    }

    /// The SigV4 `Authorization` header of a request signed for `service` in `region`,
    /// which is how the router picks the service a request belongs to and how a handler
    /// reads the Region it acts in.
    fn authorization(service: &str, region: &str) -> String {
        format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/{service}/aws4_request, \
             SignedHeaders=host, Signature=0123456789abcdef"
        )
    }

    async fn dispatch(&self, request: http::Request<Bytes>) -> (u16, Value) {
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = response.into_body();
        let parsed = if body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&body).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// One of this service's restJson1 calls, signed for [`REGION`].
    async fn aps(&self, method: &str, uri: &str, body: &Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", format!("aps.{REGION}.amazonaws.com"))
            .header("content-type", "application/json")
            .header("authorization", Self::authorization("aps", REGION))
            .body(Bytes::from(body.to_string()))
            .expect("a well-formed test request");
        self.dispatch(request).await
    }

    /// One CloudWatch Logs call, over its own awsJson1_1 wire.
    async fn logs(&self, region: &str, operation: &str, body: &Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("logs.{region}.amazonaws.com"))
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("Logs_20140328.{operation}"))
            .header("authorization", Self::authorization("logs", region))
            .body(Bytes::from(body.to_string()))
            .expect("a well-formed test request");
        self.dispatch(request).await
    }

    /// Create a log group in `region`, through CloudWatch Logs' own wire.
    async fn given_log_group(&self, region: &str, name: &str) {
        let (status, payload) = self
            .logs(region, "CreateLogGroup", &json!({ "logGroupName": name }))
            .await;
        assert_eq!(
            status, 200,
            "CreateLogGroup({name}) must succeed, got {status} with {payload}"
        );
    }

    /// Remove a log group, so CloudWatch Logs no longer holds it.
    async fn delete_log_group(&self, region: &str, name: &str) {
        let (status, payload) = self
            .logs(region, "DeleteLogGroup", &json!({ "logGroupName": name }))
            .await;
        assert_eq!(
            status, 200,
            "DeleteLogGroup({name}) must succeed, got {status} with {payload}"
        );
    }

    /// One workspace of this service, settled to `ACTIVE`.
    async fn active_workspace(&self, alias: &str) -> String {
        let (status, created) = self
            .aps("POST", "/workspaces", &json!({ "alias": alias }))
            .await;
        assert_eq!(
            status, 202,
            "CreateWorkspace must answer 202, got {status} with {created}"
        );
        let workspace_id = created["workspaceId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        self.settled(&workspace_id).await;
        workspace_id
    }

    /// Wait for the clock-owed transitions of `workspace_id` by polling the workspace
    /// until it reports `ACTIVE`.
    async fn settled(&self, workspace_id: &str) {
        let deadline = ::std::time::Instant::now() + ::std::time::Duration::from_secs(60);
        loop {
            let (_, described) = self
                .aps("GET", &format!("/workspaces/{workspace_id}"), &Value::Null)
                .await;
            if described["workspace"]["status"]["statusCode"] == json!("ACTIVE") {
                return;
            }
            assert!(
                ::std::time::Instant::now() < deadline,
                "the workspace never reached ACTIVE, last read {described}"
            );
            ::tokio::time::sleep(::std::time::Duration::from_millis(25)).await;
        }
    }

    /// Wait for a deleted workspace to be gone by polling it until the describe answers 404 —
    /// the CONDITION the deletion window owes, under a generous deadline.
    async fn deleted(&self, workspace_id: &str) {
        let deadline = ::std::time::Instant::now() + ::std::time::Duration::from_secs(60);
        loop {
            let (status, described) = self
                .aps("GET", &format!("/workspaces/{workspace_id}"), &Value::Null)
                .await;
            if status == 404 {
                return;
            }
            assert!(
                ::std::time::Instant::now() < deadline,
                "the workspace never finished deleting, last read {described}"
            );
            ::tokio::time::sleep(::std::time::Duration::from_millis(25)).await;
        }
    }

    /// The same for the workspace's query logging configuration: poll until the clock has
    /// settled it to `ACTIVE`, so what a later call finds is a record no transition is
    /// owed on.
    async fn settled_query_logging(&self, workspace_id: &str) {
        let deadline = ::std::time::Instant::now() + ::std::time::Duration::from_secs(60);
        loop {
            let (_, described) = self
                .aps(
                    "GET",
                    &format!("/workspaces/{workspace_id}/logging/query"),
                    &Value::Null,
                )
                .await;
            if described["queryLoggingConfiguration"]["status"]["statusCode"]
                == json!(QUERY_LOGGING_STATUS_ACTIVE)
            {
                return;
            }
            assert!(
                ::std::time::Instant::now() < deadline,
                "the query logging configuration never reached ACTIVE, last read {described}"
            );
            ::tokio::time::sleep(::std::time::Duration::from_millis(25)).await;
        }
    }
}

/// A log group ARN satisfying `CloudWatchLogDestination$logGroupArn`'s modelled pattern.
fn log_group_arn(region: &str, name: &str) -> String {
    format!(
        "arn:aws:logs:{region}:{}:log-group:{name}:*",
        engine::emulator_account_id()
    )
}

/// The `destinations` member: `LoggingDestinations` is modelled `len 1..1`.
fn destinations(arn: &str, qsp_threshold: i64) -> Value {
    json!([{
        "cloudWatchLogs": { "logGroupArn": arn },
        "filters": { "qspThreshold": qsp_threshold },
    }])
}

/// Assert a reply is the modelled `ValidationException` for a destination CloudWatch Logs
/// does not hold.
fn assert_destination_not_found(case: &str, status: u16, body: &Value) {
    assert_eq!(
        status, 400,
        "case {case:?}: a destination that is not there must be refused 400, got {body}"
    );
    assert_eq!(
        body["__type"].as_str().unwrap_or_default(),
        "ValidationException",
        "case {case:?}: unexpected error code, got {body}"
    );
    assert_eq!(
        body["message"].as_str().unwrap_or_default(),
        LOG_GROUP_DESTINATION_NOT_FOUND,
        "case {case:?}: unexpected message, got {body}"
    );
}

/// `UpdateQueryLoggingConfiguration` resolves the destination it is pointed at, and a
/// destination CloudWatch Logs does not hold leaves the stored one — ARN and `qspThreshold`
/// alike — exactly as it was.
///
/// The rows span the ways a destination can fail to resolve: a group nothing ever created,
/// one created and then deleted, and one that exists in ANOTHER Region of the account.
#[tokio::test]
async fn an_update_refuses_a_destination_cloudwatch_logs_does_not_hold() {
    let emulator = Emulator::new();
    let stored_group = "/aws/prometheus/query-logs";
    emulator.given_log_group(REGION, stored_group).await;
    let workspace_id = emulator.active_workspace("query-logging").await;

    let stored = log_group_arn(REGION, stored_group);
    let (status, created) = emulator
        .aps(
            "POST",
            &format!("/workspaces/{workspace_id}/logging/query"),
            &json!({ "destinations": destinations(&stored, 100) }),
        )
        .await;
    assert_eq!(
        status, 202,
        "case \"seed\": the create must be accepted for a group that is there, got {created}"
    );
    emulator.settled_query_logging(&workspace_id).await;

    // A group created and then deleted: its name is a real one, and CloudWatch Logs holds
    // it no longer.
    let removed_group = "/aws/prometheus/removed-logs";
    emulator.given_log_group(REGION, removed_group).await;
    emulator.delete_log_group(REGION, removed_group).await;

    // A group of the same account in another Region: this endpoint's configuration cannot
    // publish into it.
    let elsewhere_group = "prometheus/aps.elsewhere-logs_1#1";
    emulator.given_log_group(OTHER_REGION, elsewhere_group).await;

    for (case, arn) in [
        (
            "a log group nothing ever created",
            log_group_arn(REGION, "/aws/prometheus/never-created"),
        ),
        (
            "a log group created and then deleted",
            log_group_arn(REGION, removed_group),
        ),
        (
            "a log group held in another Region",
            log_group_arn(REGION, elsewhere_group),
        ),
    ] {
        let (status, refused) = emulator
            .aps(
                "PUT",
                &format!("/workspaces/{workspace_id}/logging/query"),
                &json!({ "destinations": destinations(&arn, 7) }),
            )
            .await;
        assert_destination_not_found(case, status, &refused);

        // The refused update wrote nothing: the destination and its filters still are the
        // ones the create stored, and the configuration is still ACTIVE.
        let (status, described) = emulator
            .aps(
                "GET",
                &format!("/workspaces/{workspace_id}/logging/query"),
                &Value::Null,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the describe must answer 200, got {described}"
        );
        let configuration = &described["queryLoggingConfiguration"];
        assert_eq!(
            configuration["destinations"],
            destinations(&stored, 100),
            "case {case:?}: the refused update must leave the stored destination alone, \
             got {described}"
        );
        assert_eq!(
            configuration["status"]["statusCode"],
            json!(QUERY_LOGGING_STATUS_ACTIVE),
            "case {case:?}: the refused update must leave the status alone, got {described}"
        );
    }

    // The same update naming a group CloudWatch Logs DOES hold is accepted, so the
    // refusals above are about the destination and not about the operation.
    let target_group = "/aws/prometheus/target-logs";
    emulator.given_log_group(REGION, target_group).await;
    let target = log_group_arn(REGION, target_group);
    let (status, accepted) = emulator
        .aps(
            "PUT",
            &format!("/workspaces/{workspace_id}/logging/query"),
            &json!({ "destinations": destinations(&target, 7) }),
        )
        .await;
    assert_eq!(
        status, 202,
        "case \"a group that is there\": the update must be accepted, got {accepted}"
    );
    let (_, described) = emulator
        .aps(
            "GET",
            &format!("/workspaces/{workspace_id}/logging/query"),
            &Value::Null,
        )
        .await;
    assert_eq!(
        described["queryLoggingConfiguration"]["destinations"],
        destinations(&target, 7),
        "case \"a group that is there\": the accepted update must be what reads report, \
         got {described}"
    );
}

/// The workspace a request names is resolved BEFORE the destination its `destinations` name: a
/// write on a workspace this Region does not hold is answered for that workspace — 404
/// `ResourceNotFoundException` — whatever CloudWatch Logs would have said about the group, and
/// nothing of either service is written.
///
/// The rows span what the rule generalises over: which of the two writers carries the request
/// (`CreateQueryLoggingConfiguration` and `UpdateQueryLoggingConfiguration`), how the workspace
/// fails to resolve (an id nothing was ever created under, and one of a workspace that was
/// created and then deleted), and whether the destination the request names resolves at all (a
/// log group CloudWatch Logs holds, and one it does not) — so the refusal is the workspace's
/// whichever way the destination would have been judged.
#[tokio::test]
async fn a_workspace_that_does_not_resolve_outranks_the_destination_it_names() {
    let emulator = Emulator::new();

    // One group CloudWatch Logs DOES hold, so a row naming it would pass the destination check,
    // and one it does not, so a row naming that one would fail it.
    let held_group = "/aws/prometheus/parent-order-logs";
    emulator.given_log_group(REGION, held_group).await;
    let held = log_group_arn(REGION, held_group);
    let absent = log_group_arn(REGION, "/aws/prometheus/never-created-at-all");

    // A workspace that was held and has finished deleting: its id named no workspace afterwards,
    // which is the second way the parent fails to resolve.
    let doomed = emulator.active_workspace("doomed").await;
    let (status, accepted) = emulator
        .aps("DELETE", &format!("/workspaces/{doomed}"), &Value::Null)
        .await;
    assert_eq!(
        status, 202,
        "the deletion must be accepted, got {status} with {accepted}"
    );
    emulator.deleted(&doomed).await;

    for (parent, workspace_id) in [
        (
            "an id no store ever minted",
            "ws-00000000-0000-4000-8000-000000000000".to_string(),
        ),
        ("a workspace that finished deleting", doomed.clone()),
    ] {
        for (destination, arn) in [
            ("a log group CloudWatch Logs holds", held.clone()),
            ("a log group nothing ever created", absent.clone()),
        ] {
            for (method, writer) in [
                ("POST", "CreateQueryLoggingConfiguration"),
                ("PUT", "UpdateQueryLoggingConfiguration"),
            ] {
                let case = format!("{writer} on {parent} naming {destination}");
                let (status, refused) = emulator
                    .aps(
                        method,
                        &format!("/workspaces/{workspace_id}/logging/query"),
                        &json!({ "destinations": destinations(&arn, 11) }),
                    )
                    .await;
                assert_eq!(
                    status, 404,
                    "case {case:?}: an unresolved workspace must answer 404, got {refused}"
                );
                assert_eq!(
                    refused["__type"].as_str().unwrap_or_default(),
                    "ResourceNotFoundException",
                    "case {case:?}: expected the modelled ResourceNotFoundException, got {refused}"
                );
                assert_eq!(
                    refused["message"].as_str().unwrap_or_default(),
                    WORKSPACE_NOT_FOUND,
                    "case {case:?}: expected the workspace's own sentence, got {refused}"
                );
            }
        }
    }

    // The destination check still stands where the workspace DOES resolve: the same create on a
    // held workspace, naming the group nothing created, is the destination refusal.
    let workspace_id = emulator.active_workspace("parent-order").await;
    let (status, refused) = emulator
        .aps(
            "POST",
            &format!("/workspaces/{workspace_id}/logging/query"),
            &json!({ "destinations": destinations(&absent, 11) }),
        )
        .await;
    assert_destination_not_found(
        "a held workspace naming a log group nothing ever created",
        status,
        &refused,
    );

    // And the same create naming the group CloudWatch Logs holds is accepted, so neither check
    // refuses a request both of them admit.
    let (status, accepted) = emulator
        .aps(
            "POST",
            &format!("/workspaces/{workspace_id}/logging/query"),
            &json!({ "destinations": destinations(&held, 11) }),
        )
        .await;
    assert_eq!(
        status, 202,
        "case \"a held workspace naming a group that is there\": the create must be accepted, \
         got {accepted}"
    );
}

/// `CreateQueryLoggingConfiguration` resolves the same destination the same way, and a
/// refused create leaves the workspace holding no configuration at all.
#[tokio::test]
async fn a_create_refuses_a_destination_cloudwatch_logs_does_not_hold() {
    let emulator = Emulator::new();
    let workspace_id = emulator.active_workspace("query-logging").await;

    let absent = log_group_arn(REGION, "/aws/prometheus/never-created");
    let (status, refused) = emulator
        .aps(
            "POST",
            &format!("/workspaces/{workspace_id}/logging/query"),
            &json!({ "destinations": destinations(&absent, 5) }),
        )
        .await;
    assert_destination_not_found("a log group nothing ever created", status, &refused);

    let (status, described) = emulator
        .aps(
            "GET",
            &format!("/workspaces/{workspace_id}/logging/query"),
            &Value::Null,
        )
        .await;
    assert_eq!(
        status, 404,
        "a refused create must leave the workspace holding no configuration, got {described}"
    );

    // And the same create for a group that is there is accepted.
    let held = "/aws/prometheus/query-logs";
    emulator.given_log_group(REGION, held).await;
    let (status, created) = emulator
        .aps(
            "POST",
            &format!("/workspaces/{workspace_id}/logging/query"),
            &json!({ "destinations": destinations(&log_group_arn(REGION, held), 5) }),
        )
        .await;
    assert_eq!(
        status, 202,
        "case \"a group that is there\": the create must be accepted, got {created}"
    );
}
