// SPDX-License-Identifier: CC0-1.0

//! The CloudWatch Logs groups an online evaluation configuration may be written with.
//!
//! Two rules, both about a log group a WRITE of a configuration names, and both applied by
//! `CreateOnlineEvaluationConfig` and `UpdateOnlineEvaluationConfig` alike:
//!
//! 1. **a source log group the write names by name must already exist in the account's
//!    CloudWatch Logs**. The evaluation READS agent traces from those groups, so every name
//!    is resolved before the write is accepted: one that resolves to nothing is refused
//!    `ValidationException` (HTTP 400) with the fixed sentence `One or more specified log
//!    groups do not exist`, and nothing is persisted — no configuration is listed and no group
//!    of that name is created. A `logGroupNamePrefixes` entry matches groups rather than
//!    naming one, so it resolves to nothing to check.
//! 2. **the results group a write names may not be inside the service-reserved
//!    `/aws/bedrock-agentcore/evaluations/` namespace**, apart from that configuration's own
//!    service-managed default group: such a write is refused `ValidationException` (HTTP 400)
//!    with the sentence naming the member and the reserved prefix, and nothing is persisted.
//!
//! Sources: `smithy_query(query="shape",shape="CloudWatchLogsInputConfig")` for
//! `logGroupNames` being "The list of CloudWatch log group names to monitor for agent traces"
//! (at most 10) beside `logGroupNamePrefixes`, which matches "log groups by prefix";
//! `smithy_query(query="shape",shape="CloudWatchOutputConfig")` for `logGroupName` — "The name
//! can't be under the service-reserved `/aws/bedrock-agentcore/evaluations/` namespace, apart
//! from this configuration's own service-managed default group"; and
//! `smithy_query(query="operation",operation="CreateOnlineEvaluationConfig,\
//! UpdateOnlineEvaluationConfig")` for `ValidationException` at HTTP 400 and for the required
//! members every row carries.
//!
//! Every row drives the operations as a client does — one shared engine behind one router,
//! with the emulator's own CloudWatch Logs mounted beside the control plane, which is what the
//! assembled emulator is — and both holds and reads the groups through that service's own front
//! door (`CreateLogGroup`, `DescribeLogGroups`), because the owner of log groups is the only
//! thing that can say whether one exists.
//!
//! What the rows span: how many source groups the write names, which of them is absent, whether
//! they are named or matched by prefix, the Region the request is signed for, where under the
//! reserved namespace a results group sits, and whether the configuration arrives on a create or
//! on an update.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as agentcore;

/// The Region every row signs for.
const REGION: &str = "us-east-1";

/// The code and the whole sentence a write naming an absent source log group is refused with —
/// fixed text, carrying no part of the request.
const VALIDATION: &str = "ValidationException";
const ABSENT_SOURCE_MESSAGE: &str = "One or more specified log groups do not exist";

/// The service-reserved namespace a caller-named results group may not be under, and the whole
/// sentence a write naming one under it is refused with. Spelled out here rather than read off
/// the implementation, so a drift in either is a failing test.
const RESERVED_NAMESPACE: &str = "/aws/bedrock-agentcore/evaluations/";
const RESERVED_OUTPUT_MESSAGE: &str = "outputConfig.cloudWatchConfig.logGroupName must not be \
                                       under the service-reserved namespace \
                                       '/aws/bedrock-agentcore/evaluations/'.";

/// An IAM role ARN inside `RoleArn`'s pattern `^arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+$`.
/// No IAM is mounted, so nothing is known about the role and the role gate refuses nothing:
/// what each row turns on is the log groups.
const EXECUTION_ROLE: &str = "arn:aws:iam::000000000000:role/AgentCoreEvaluation";

/// How long a poll for the clock-owed `ACTIVE` keeps looking, and how long it waits between
/// looks. Generous: the condition is what the test waits for, not a duration.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);
const SETTLE_POLL: Duration = Duration::from_millis(50);

/// The emulator the rows run against: the control plane, and CloudWatch Logs beside it on the
/// one shared engine.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    // `default()` registers no authenticator, so the suite exercises routing and the handlers
    // rather than this process's SigV4 keys.
    let mut router = MultiServiceRouter::default();
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(engine),
    );
    router
}

/// One answer from the emulator: its status and its JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    fn of(response: http::Response<Bytes>) -> Self {
        let status = response.status().as_u16();
        let body = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        Self { status, body }
    }

    /// The error code `restJson1` puts in `__type`, and the sentence the refusal carries.
    fn refusal(&self) -> (String, String) {
        let code = self.body["__type"]
            .as_str()
            .unwrap_or("<no __type>")
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string();
        (code, text(&self.body, "message"))
    }
}

fn text(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// One `restJson1` request to the control plane, signed for `region` — which is what the router
/// routes on and what the handlers read the Region from.
async fn control_in(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    region: &str,
    body: Option<&Value>,
) -> Answer {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/bedrock-agentcore/\
         aws4_request, SignedHeaders=host, Signature=abc"
    );
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization)
        .header("host", "bedrock-agentcore-control.amazonaws.com");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    Answer::of(router.dispatch(request).await)
}

/// The same, signed for the Region every row but the cross-Region one uses.
async fn control(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> Answer {
    control_in(router, method, uri, REGION, body).await
}

async fn create_config_in(router: &MultiServiceRouter, region: &str, body: &Value) -> Answer {
    control_in(
        router,
        "POST",
        "/online-evaluation-configs/create",
        region,
        Some(body),
    )
    .await
}

async fn create_config(router: &MultiServiceRouter, body: &Value) -> Answer {
    create_config_in(router, REGION, body).await
}

async fn get_config(router: &MultiServiceRouter, id: &str) -> Answer {
    control(router, "GET", &format!("/online-evaluation-configs/{id}"), None).await
}

async fn update_config(router: &MultiServiceRouter, id: &str, body: &Value) -> Answer {
    control(
        router,
        "PUT",
        &format!("/online-evaluation-configs/{id}"),
        Some(body),
    )
    .await
}

/// The names `ListOnlineEvaluationConfigs` reports for this account — how a configuration that
/// was never written is observed.
async fn listed_names(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let answer = control(
        router,
        "POST",
        "/online-evaluation-configs",
        Some(&json!({})),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected HTTP 200 from ListOnlineEvaluationConfigs, got {} ({})",
        answer.status, answer.body
    );
    answer.body["onlineEvaluationConfigs"]
        .as_array()
        .map(|configs| {
            configs
                .iter()
                .filter_map(|config| config["onlineEvaluationConfigName"].as_str())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// One `awsJson1_1` request to CloudWatch Logs in `region`, as a client sends it.
async fn logs_in(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: &Value,
) -> Answer {
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/logs/aws4_request, \
         SignedHeaders=host, Signature=abc"
    );
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://logs.{region}.amazonaws.com/"))
        .header("authorization", authorization)
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("Logs_20140328.{operation}"))
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    Answer::of(router.dispatch(request).await)
}

async fn logs(router: &MultiServiceRouter, operation: &str, body: &Value) -> Answer {
    logs_in(router, REGION, operation, body).await
}

/// Hold one log group in `region`, through CloudWatch Logs' own front door.
async fn given_log_group_in(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    log_group: &str,
) {
    let answer = logs_in(
        router,
        region,
        "CreateLogGroup",
        &json!({"logGroupName": log_group}),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected HTTP 200 from CreateLogGroup for {log_group} in {region}, got {} \
         ({})",
        answer.status, answer.body
    );
}

/// Hold one log group, through CloudWatch Logs' own front door.
async fn given_log_group(router: &MultiServiceRouter, case: &str, log_group: &str) {
    given_log_group_in(router, case, REGION, log_group).await;
}

/// Every log group CloudWatch Logs reports under `prefix`.
async fn log_group_names(router: &MultiServiceRouter, case: &str, prefix: &str) -> Vec<String> {
    let answer = logs(
        router,
        "DescribeLogGroups",
        &json!({"logGroupNamePrefix": prefix}),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected HTTP 200 from DescribeLogGroups, got {} ({})",
        answer.status, answer.body
    );
    answer.body["logGroups"]
        .as_array()
        .map(|groups| {
            groups
                .iter()
                .filter_map(|group| group["logGroupName"].as_str())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// The source log group names a read of the configuration reports — the member carries the
/// modelled empty default for a write that named none.
fn reported_source_names(body: &Value) -> Vec<String> {
    body["dataSourceConfig"]["cloudWatchLogs"]["logGroupNames"]
        .as_array()
        .map(|names| {
            names
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// `names` as the read reports them.
fn as_names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_string()).collect()
}

/// A data source naming `names` by name and `prefixes` by prefix.
fn data_source(names: &[&str], prefixes: &[&str]) -> Value {
    let mut cloud_watch = json!({"serviceNames": ["agentservice"]});
    if !names.is_empty() {
        cloud_watch["logGroupNames"] = json!(names);
    }
    if !prefixes.is_empty() {
        cloud_watch["logGroupNamePrefixes"] = json!(prefixes);
    }
    json!({"cloudWatchLogs": cloud_watch})
}

/// A create carrying every required member, under `name`, reading from `data_source`.
fn create_body(name: &str, data_source: Value) -> Value {
    json!({
        "onlineEvaluationConfigName": name,
        "rule": {"samplingConfig": {"samplingPercentage": 100.0}},
        "dataSourceConfig": data_source,
        "evaluators": [{"evaluatorId": "Builtin.Helpfulness"}],
        "evaluationExecutionRoleArn": EXECUTION_ROLE,
        "enableOnCreate": false
    })
}

/// One create and what the source-group rule makes of it.
struct SourceRow {
    case: &'static str,
    /// The name this row creates under (`EvaluationConfigName` is `^[a-zA-Z][a-zA-Z0-9_]{0,47}$`).
    name: &'static str,
    /// The groups held in CloudWatch Logs before the create.
    held: &'static [&'static str],
    /// The groups the create names by name, and the prefixes it names instead.
    named: &'static [&'static str],
    prefixes: &'static [&'static str],
    accepted: bool,
}

/// What the rows span: a single absent name, a single held one, several names with the absent
/// one first, in the middle and last, the published maximum of names, prefixes alone, and a
/// prefix that matches a held group beside an absent name.
fn source_rows() -> Vec<SourceRow> {
    vec![
        SourceRow {
            case: "one source group that was never created",
            name: "sourceAbsentOne",
            held: &[],
            named: &["/acme/agents/absent"],
            prefixes: &[],
            accepted: false,
        },
        SourceRow {
            case: "one source group the account holds",
            name: "sourceHeldOne",
            held: &["/acme/agents/held"],
            named: &["/acme/agents/held"],
            prefixes: &[],
            accepted: true,
        },
        SourceRow {
            case: "three source groups, the first of them absent",
            name: "sourceAbsentFirst",
            held: &["/acme/agents/first-b", "/acme/agents/first-c"],
            named: &[
                "/acme/agents/first-a",
                "/acme/agents/first-b",
                "/acme/agents/first-c",
            ],
            prefixes: &[],
            accepted: false,
        },
        SourceRow {
            case: "three source groups, the middle one absent",
            name: "sourceAbsentMiddle",
            held: &["/acme/agents/mid-a", "/acme/agents/mid-c"],
            named: &[
                "/acme/agents/mid-a",
                "/acme/agents/mid-b",
                "/acme/agents/mid-c",
            ],
            prefixes: &[],
            accepted: false,
        },
        SourceRow {
            case: "three source groups, the last one absent",
            name: "sourceAbsentLast",
            held: &["/acme/agents/last-a", "/acme/agents/last-b"],
            named: &[
                "/acme/agents/last-a",
                "/acme/agents/last-b",
                "/acme/agents/last-c",
            ],
            prefixes: &[],
            accepted: false,
        },
        SourceRow {
            case: "three source groups the account holds",
            name: "sourceHeldThree",
            held: &[
                "/acme/agents/three-a",
                "/acme/agents/three-b",
                "/acme/agents/three-c",
            ],
            named: &[
                "/acme/agents/three-a",
                "/acme/agents/three-b",
                "/acme/agents/three-c",
            ],
            prefixes: &[],
            accepted: true,
        },
        SourceRow {
            // `logGroupNames` is @length max 10, so this row is the member's published maximum.
            case: "the published maximum of source groups, all held",
            name: "sourceHeldMax",
            held: &[
                "/acme/max/0", "/acme/max/1", "/acme/max/2", "/acme/max/3", "/acme/max/4",
                "/acme/max/5", "/acme/max/6", "/acme/max/7", "/acme/max/8", "/acme/max/9",
            ],
            named: &[
                "/acme/max/0", "/acme/max/1", "/acme/max/2", "/acme/max/3", "/acme/max/4",
                "/acme/max/5", "/acme/max/6", "/acme/max/7", "/acme/max/8", "/acme/max/9",
            ],
            prefixes: &[],
            accepted: true,
        },
        SourceRow {
            case: "the published maximum of source groups, one of them absent",
            name: "sourceMaxOneAbsent",
            held: &[
                "/acme/gap/0", "/acme/gap/1", "/acme/gap/2", "/acme/gap/3", "/acme/gap/4",
                "/acme/gap/5", "/acme/gap/6", "/acme/gap/8", "/acme/gap/9",
            ],
            named: &[
                "/acme/gap/0", "/acme/gap/1", "/acme/gap/2", "/acme/gap/3", "/acme/gap/4",
                "/acme/gap/5", "/acme/gap/6", "/acme/gap/7", "/acme/gap/8", "/acme/gap/9",
            ],
            prefixes: &[],
            accepted: false,
        },
        SourceRow {
            // A prefix MATCHES groups rather than naming one, so there is nothing to resolve
            // even where no group matches it yet.
            case: "prefixes instead of names, matching nothing",
            name: "sourcePrefixOnly",
            held: &[],
            named: &[],
            prefixes: &["/acme/prefix/"],
            accepted: true,
        },
        SourceRow {
            case: "an absent name beside a prefix that matches a held group",
            name: "sourcePrefixAndAbsent",
            held: &["/acme/mixed/held"],
            named: &["/acme/mixed/absent"],
            prefixes: &["/acme/mixed/"],
            accepted: false,
        },
    ]
}

/// RULE 1 on the create: a source log group the request names must resolve to a group the
/// account holds, and a create that names one it does not is refused with nothing persisted.
#[tokio::test]
async fn a_create_resolves_every_source_log_group_it_names() {
    let router = router();

    for row in source_rows() {
        let case = row.case;
        for group in row.held {
            given_log_group(&router, case, group).await;
        }

        let created = create_config(
            &router,
            &create_body(row.name, data_source(row.named, row.prefixes)),
        )
        .await;

        if row.accepted {
            assert_eq!(
                created.status, 202,
                "case {case:?}: expected HTTP 202 from CreateOnlineEvaluationConfig, got {} ({})",
                created.status, created.body
            );
            let id = text(&created.body, "onlineEvaluationConfigId");
            let read = get_config(&router, &id).await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: the accepted configuration reads back, got {} ({})",
                read.status, read.body
            );
            assert_eq!(
                reported_source_names(&read.body),
                as_names(row.named),
                "case {case:?}: the read reports the source groups the create named, got {}",
                read.body
            );
            continue;
        }

        assert_eq!(
            created.status, 400,
            "case {case:?}: expected HTTP 400 from CreateOnlineEvaluationConfig, got {} ({})",
            created.status, created.body
        );
        assert_eq!(
            created.refusal(),
            (VALIDATION.to_string(), ABSENT_SOURCE_MESSAGE.to_string()),
            "case {case:?}: expected the absent-source refusal, got {}",
            created.body
        );
        // Nothing is persisted: no configuration is listed under the name the create asked
        // for, and no group of the names it sent came into existence.
        let listed = listed_names(&router, case).await;
        assert!(
            !listed.contains(&row.name.to_string()),
            "case {case:?}: a refused create lists no configuration, got {listed:?}"
        );
        for named in row.named {
            let held = log_group_names(&router, case, named).await;
            let expected: Vec<String> = row
                .held
                .iter()
                .filter(|group| group.starts_with(*named))
                .map(|group| (*group).to_string())
                .collect();
            assert_eq!(
                held, expected,
                "case {case:?}: a refused create creates no log group, got {held:?} under \
                 {named:?}"
            );
        }
    }
}

/// RULE 1 on the update: the change is held to the same rule, and a refused change leaves the
/// stored configuration exactly as it was.
#[tokio::test]
async fn an_update_resolves_every_source_log_group_it_names() {
    let router = router();
    let case = "an updated data source";
    given_log_group(&router, case, "/acme/updates/held").await;
    given_log_group(&router, case, "/acme/updates/second").await;

    let created = create_config(
        &router,
        &create_body("updateSourceGroups", data_source(&["/acme/updates/held"], &[])),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "case {case:?}: expected HTTP 202 from the create, got {} ({})",
        created.status, created.body
    );
    let id = text(&created.body, "onlineEvaluationConfigId");
    // An update is refused while the create's own work is still under way, so each change is
    // asked once the configuration reports ACTIVE.
    poll_until_active(&router, case, &id).await;

    // (case, the groups the update names, whether the rule admits it)
    let rows: [(&str, &[&str], bool); 4] = [
        ("a group that was never created", &["/acme/updates/absent"], false),
        (
            "a held group beside an absent one",
            &["/acme/updates/held", "/acme/updates/absent"],
            false,
        ),
        ("a group the account holds", &["/acme/updates/second"], true),
        (
            "two groups the account holds",
            &["/acme/updates/held", "/acme/updates/second"],
            true,
        ),
    ];

    for (case, named, accepted) in rows {
        let before = get_config(&router, &id).await;
        let updated = update_config(
            &router,
            &id,
            &json!({"dataSourceConfig": data_source(named, &[])}),
        )
        .await;

        if accepted {
            assert_eq!(
                updated.status, 202,
                "case {case:?}: expected HTTP 202 from UpdateOnlineEvaluationConfig, got {} ({})",
                updated.status, updated.body
            );
            let read = get_config(&router, &id).await;
            assert_eq!(
                reported_source_names(&read.body),
                as_names(named),
                "case {case:?}: the read reports the source groups the update named, got {}",
                read.body
            );
            poll_until_active(&router, case, &id).await;
            continue;
        }

        assert_eq!(
            updated.status, 400,
            "case {case:?}: expected HTTP 400 from UpdateOnlineEvaluationConfig, got {} ({})",
            updated.status, updated.body
        );
        assert_eq!(
            updated.refusal(),
            (VALIDATION.to_string(), ABSENT_SOURCE_MESSAGE.to_string()),
            "case {case:?}: expected the absent-source refusal, got {}",
            updated.body
        );
        let after = get_config(&router, &id).await;
        assert_eq!(
            reported_source_names(&after.body),
            reported_source_names(&before.body),
            "case {case:?}: a refused update leaves the stored data source as it was, got {}",
            after.body
        );
    }
}

/// The BOUND on the work a write can ask for: `logGroupNames` publishes a maximum of 10 entries
/// (`smithy_query(query="shape",shape="CloudWatchLogsInputConfig")` — `logGroupNames` carries
/// `@length max 10`), so a list past that maximum is refused before any group is resolved, and
/// the maximum itself is served.
#[tokio::test]
async fn a_source_group_list_past_the_published_maximum_is_refused() {
    let router = router();
    let case = "a source group list past the published maximum";
    let over: Vec<String> = (0..11).map(|index| format!("/acme/over/{index}")).collect();
    for group in &over {
        given_log_group(&router, case, group).await;
    }

    let refused = create_config(
        &router,
        &json!({
            "onlineEvaluationConfigName": "sourceOverMax",
            "rule": {"samplingConfig": {"samplingPercentage": 100.0}},
            "dataSourceConfig": {"cloudWatchLogs": {
                "serviceNames": ["agentservice"],
                "logGroupNames": over
            }},
            "evaluators": [{"evaluatorId": "Builtin.Helpfulness"}],
            "evaluationExecutionRoleArn": EXECUTION_ROLE,
            "enableOnCreate": false
        }),
    )
    .await;
    assert_eq!(
        refused.status, 400,
        "case {case:?}: expected HTTP 400 for {} names, got {} ({})",
        over.len(),
        refused.status,
        refused.body
    );
    assert_eq!(
        refused.refusal().0,
        VALIDATION,
        "case {case:?}: expected the modelled validation refusal, got {}",
        refused.body
    );
    let listed = listed_names(&router, case).await;
    assert!(
        !listed.contains(&"sourceOverMax".to_string()),
        "case {case:?}: a refused create lists no configuration, got {listed:?}"
    );
}

/// RULE 1 across Regions: the group is resolved where the REQUEST's own Region holds it, so a
/// group of that name in another Region is no source for an evaluation in this one.
#[tokio::test]
async fn a_source_group_another_region_holds_is_no_source_for_this_region() {
    let router = router();
    let case = "a source group another Region holds";
    let group = "/acme/agents/elsewhere";
    given_log_group_in(&router, case, "us-west-2", group).await;

    let refused = create_config_in(
        &router,
        REGION,
        &create_body("sourceOtherRegion", data_source(&[group], &[])),
    )
    .await;
    assert_eq!(
        refused.status, 400,
        "case {case:?}: expected HTTP 400 for a create in {REGION}, got {} ({})",
        refused.status, refused.body
    );
    assert_eq!(
        refused.refusal(),
        (VALIDATION.to_string(), ABSENT_SOURCE_MESSAGE.to_string()),
        "case {case:?}: expected the absent-source refusal, got {}",
        refused.body
    );

    // The same request signed for the Region that DOES hold the group is accepted, so what the
    // row turns on is the Region and not the name.
    let case = "the same source group in the Region that holds it";
    let accepted = create_config_in(
        &router,
        "us-west-2",
        &create_body("sourceSameRegion", data_source(&[group], &[])),
    )
    .await;
    assert_eq!(
        accepted.status, 202,
        "case {case:?}: expected HTTP 202 for a create in us-west-2, got {} ({})",
        accepted.status, accepted.body
    );
}

/// One write's results group and what the reserved-namespace rule makes of it.
struct OutputRow {
    case: &'static str,
    name: &'static str,
    log_group: &'static str,
    accepted: bool,
}

/// What the rows span: a group outside the namespace, one whose name merely shares the
/// namespace's leading path, one directly inside it, one deep inside it, and one inside the
/// `results/` segment the service names its own groups under.
fn output_rows() -> Vec<OutputRow> {
    vec![
        OutputRow {
            case: "a group outside the reserved namespace",
            name: "outputOutside",
            log_group: "/acme/evaluations/results",
            accepted: true,
        },
        OutputRow {
            case: "a group whose name only shares the namespace's leading path",
            name: "outputNearNamespace",
            log_group: "/aws/bedrock-agentcore/evaluations-of-mine",
            accepted: true,
        },
        OutputRow {
            case: "a group directly inside the reserved namespace",
            name: "outputInsideNamespace",
            log_group: "/aws/bedrock-agentcore/evaluations/mine",
            accepted: false,
        },
        OutputRow {
            case: "a group deep inside the reserved namespace",
            name: "outputDeepInsideNamespace",
            log_group: "/aws/bedrock-agentcore/evaluations/team/a/results",
            accepted: false,
        },
        OutputRow {
            case: "a group inside the namespace's own results segment",
            name: "outputInsideResults",
            log_group: "/aws/bedrock-agentcore/evaluations/results/someone-0123456789",
            accepted: false,
        },
    ]
}

/// RULE 2 on the create: a results group inside the service's reserved namespace is refused,
/// with nothing persisted and no group created under it.
#[tokio::test]
async fn a_create_refuses_a_results_group_in_the_reserved_namespace() {
    let router = router();
    let case = "the reserved namespace";
    given_log_group(&router, case, "/acme/agents/reserved-source").await;

    for row in output_rows() {
        let case = row.case;
        let mut body = create_body(
            row.name,
            data_source(&["/acme/agents/reserved-source"], &[]),
        );
        body["outputConfig"] = json!({"cloudWatchConfig": {
            "resultDestination": "DEDICATED_LOG_GROUP",
            "logGroupName": row.log_group
        }});
        let created = create_config(&router, &body).await;

        if row.accepted {
            assert_eq!(
                created.status, 202,
                "case {case:?}: expected HTTP 202 from CreateOnlineEvaluationConfig, got {} ({})",
                created.status, created.body
            );
            assert_eq!(
                created.body["outputConfig"]["cloudWatchConfig"]["logGroupName"].as_str(),
                Some(row.log_group),
                "case {case:?}: the create reports the group it was given, got {}",
                created.body
            );
            continue;
        }

        assert_eq!(
            created.status, 400,
            "case {case:?}: expected HTTP 400 from CreateOnlineEvaluationConfig, got {} ({})",
            created.status, created.body
        );
        assert_eq!(
            created.refusal(),
            (VALIDATION.to_string(), RESERVED_OUTPUT_MESSAGE.to_string()),
            "case {case:?}: expected the reserved-namespace refusal, got {}",
            created.body
        );
        let listed = listed_names(&router, case).await;
        assert!(
            !listed.contains(&row.name.to_string()),
            "case {case:?}: a refused create lists no configuration, got {listed:?}"
        );
        let held = log_group_names(&router, case, row.log_group).await;
        assert!(
            held.is_empty(),
            "case {case:?}: a refused create creates no group under {:?}, got {held:?}",
            row.log_group
        );
    }
}

/// RULE 2 on the update, with the one exception the member documents: a configuration may be
/// pointed at its OWN service-managed default group inside the reserved namespace, and at no
/// other group under it.
#[tokio::test]
async fn an_update_refuses_a_reserved_results_group_but_takes_the_configurations_own() {
    let router = router();
    let case = "an updated results group";
    given_log_group(&router, case, "/acme/agents/reserved-update").await;

    let created = create_config(
        &router,
        &create_body(
            "updateReservedGroup",
            data_source(&["/acme/agents/reserved-update"], &[]),
        ),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "case {case:?}: expected HTTP 202 from the create, got {} ({})",
        created.status, created.body
    );
    let id = text(&created.body, "onlineEvaluationConfigId");
    let own_group = format!("{RESERVED_NAMESPACE}results/{id}");
    poll_until_active(&router, case, &id).await;

    // (case, the group the update names, whether the rule admits it)
    let rows: Vec<(&str, String, bool)> = vec![
        (
            "another configuration's group inside the results segment",
            format!("{RESERVED_NAMESPACE}results/another-0123456789"),
            false,
        ),
        (
            "a group directly inside the reserved namespace",
            format!("{RESERVED_NAMESPACE}updated"),
            false,
        ),
        (
            "this configuration's own service-managed group",
            own_group.clone(),
            true,
        ),
        (
            "a group outside the reserved namespace",
            "/acme/updates/results".to_string(),
            true,
        ),
    ];

    for (case, log_group, accepted) in rows {
        let before = get_config(&router, &id).await;
        let updated = update_config(
            &router,
            &id,
            &json!({"outputConfig": {"cloudWatchConfig": {
                "resultDestination": "DEDICATED_LOG_GROUP",
                "logGroupName": log_group
            }}}),
        )
        .await;

        if accepted {
            assert_eq!(
                updated.status, 202,
                "case {case:?}: expected HTTP 202 from UpdateOnlineEvaluationConfig, got {} ({})",
                updated.status, updated.body
            );
            let read = get_config(&router, &id).await;
            assert_eq!(
                read.body["outputConfig"]["cloudWatchConfig"]["logGroupName"].as_str(),
                Some(log_group.as_str()),
                "case {case:?}: the read reports the group the update named, got {}",
                read.body
            );
            poll_until_active(&router, case, &id).await;
            continue;
        }

        assert_eq!(
            updated.status, 400,
            "case {case:?}: expected HTTP 400 from UpdateOnlineEvaluationConfig, got {} ({})",
            updated.status, updated.body
        );
        assert_eq!(
            updated.refusal(),
            (VALIDATION.to_string(), RESERVED_OUTPUT_MESSAGE.to_string()),
            "case {case:?}: expected the reserved-namespace refusal, got {}",
            updated.body
        );
        let after = get_config(&router, &id).await;
        assert_eq!(
            after.body["outputConfig"], before.body["outputConfig"],
            "case {case:?}: a refused update leaves the stored destination as it was, got {}",
            after.body
        );
        let held = log_group_names(&router, case, &log_group).await;
        assert!(
            held.is_empty(),
            "case {case:?}: a refused update creates no group under {log_group:?}, got {held:?}"
        );
    }
}

/// Look again until the configuration reports `ACTIVE`, which is what a caller polling the
/// status does. The deadline only catches a configuration that never settles at all.
async fn poll_until_active(router: &MultiServiceRouter, case: &str, id: &str) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let answer = get_config(router, id).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: the read of {id} is served while polling for ACTIVE, got {} ({})",
            answer.status, answer.body
        );
        if text(&answer.body, "status") == "ACTIVE" {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {id} never reported ACTIVE, last read {}",
            answer.body
        );
        tokio::time::sleep(SETTLE_POLL).await;
    }
}
