// SPDX-License-Identifier: CC0-1.0

//! The schedule interval a cron-driven creation rule may state, end to end over
//! HTTP.
//!
//! The rule under test: `CreateRule$CronExpression` documents "The schedule, as a
//! Cron expression. The schedule interval must be between 1 hour and 1 year."
//! (`smithy_query(query="doc", shape="CreateRule", member="CronExpression")`), so
//! an expression whose shortest span between two of the instants it names falls
//! below an hour or above a year states an interval the member does not offer,
//! and a create or an update stating one is refused with
//! `InvalidRequestException` (HTTP 400, `Code` `InvalidParameter`) before
//! anything is stored or changed — whether or not the schedule carries an
//! `ArchiveRule`. An expression stating an interval inside the domain is accepted
//! and read back.
//!
//! The domain is the member's own, exactly as "The supported values are 1, 2, 3,
//! 4, 6, 8, 12, and 24" is `CreateRule$Interval`'s for the sibling form, and
//! nothing in the model expresses it: the member carries a `@pattern` and a
//! `@length` over the TEXT of the expression
//! (`smithy_query(query="shape", shape="CreateRule")`), which say nothing about
//! the instants it names.
//!
//! The table spans the domain rather than the one expression the issue cited: the
//! rows differ in the frequency the expression states — sub-hour spellings (a
//! step, a minute list, a two-minute list), both published bounds (an hourly
//! expression ON the floor, a yearly one ON the ceiling), the frequencies between
//! them, and multi-year spellings one past the ceiling (a year list, the leap-day
//! expression). Two spellings of the Amazon Web Services dialect this service
//! computes no instants from pin the permissive end: an interval that cannot be
//! decided is not refused. Every row is driven through both write paths (the
//! create and the update, which share one rule engine) and with and without an
//! `ArchiveRule`.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_dlm_dlm_20180112::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region these requests are signed for.
const REGION: &str = "us-west-2";

/// The modelled client error this service answers for a refused parameter, its
/// `@httpError` status and its `Code`.
const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";
const INVALID_REQUEST_STATUS: u16 = 400;
const INVALID_PARAMETER_CODE: &str = "InvalidParameter";

/// The sentence the refusal states, the domain `CreateRule$CronExpression`
/// publishes on the schedule interval its expression states.
const DOCUMENTED_DOMAIN: &str = "The schedule interval must be between 1 hour and 1 year.";

/// The name the schedule under test carries, so a refusal can be seen to blame
/// it and not another schedule of the same policy.
const SUBJECT_SCHEDULE: &str = "under-test";

/// An `ExecutionRoleArn` satisfying `^arn:aws(-[a-z]{1,3}){0,2}:iam::\d+:role/`
/// in the emulator's own account, so `iam:PassRole` is granted.
fn role_arn() -> String {
    format!(
        "arn:aws:iam::{}:role/AWSDataLifecycleManagerDefaultRole",
        engine::emulator_account_id()
    )
}

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    fn policy(&self) -> &Value {
        &self.body["Policy"]
    }

    fn policy_id(&self) -> String {
        self.body["PolicyId"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }

    /// The wire error code (`__type`), or the empty string on a success.
    fn error_code(&self) -> &str {
        self.body["__type"].as_str().unwrap_or_default()
    }

    fn message(&self) -> &str {
        self.body["Message"]
            .as_str()
            .or_else(|| self.body["message"].as_str())
            .unwrap_or_default()
    }
}

/// A SigV4 credential scope naming this service — what routes the request to dlm.
fn signed_for(region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/dlm/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("dlm.{REGION}.amazonaws.com"))
        .header("authorization", signed_for(REGION));
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

async fn create(router: &MultiServiceRouter, request: Value) -> Answer {
    call(router, "POST", "/policies", Some(request)).await
}

async fn get(router: &MultiServiceRouter, id: &str) -> Answer {
    call(router, "GET", &format!("/policies/{id}"), None).await
}

async fn update(router: &MultiServiceRouter, id: &str, request: Value) -> Answer {
    call(router, "PATCH", &format!("/policies/{id}"), Some(request)).await
}

/// How many policies the store holds, read through `GetLifecyclePolicies`.
async fn policy_count(router: &MultiServiceRouter) -> usize {
    call(router, "GET", "/policies", None).await.body["Policies"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_default()
}

fn at(value: &Value, pointer: &str) -> Value {
    value.pointer(pointer).cloned().unwrap_or(Value::Null)
}

/// A create request carrying `configuration` on top of the three members the
/// model marks `@required`. The description is spelled in the characters
/// `PolicyDescription`'s `@pattern(^[0-9A-Za-z _-]+$)` admits and clipped to its
/// `@length(max: 500)`, so a case name is never what is refused.
fn create_request(description: &str, configuration: Value) -> Value {
    let spelled: String = description
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, ' ' | '_' | '-') {
                character
            } else {
                '-'
            }
        })
        .take(500)
        .collect();
    json!({
        "ExecutionRoleArn": role_arn(),
        "Description": spelled,
        "State": "ENABLED",
        "PolicyDetails": configuration,
    })
}

/// A complete custom EBS snapshot policy configuration carrying `schedules`.
fn snapshot_details(schedules: Vec<Value>) -> Value {
    json!({
        "PolicyType": "EBS_SNAPSHOT_MANAGEMENT",
        "ResourceTypes": ["VOLUME"],
        "TargetTags": [{"Key": "backup", "Value": "daily"}],
        "Schedules": schedules,
    })
}

/// A schedule this service accepts, for the policy an update patches: a daily
/// creation rule in the interval form and count-based retention.
fn good_schedule(name: &str) -> Value {
    json!({
        "Name": name,
        "CreateRule": {"Interval": 24, "IntervalUnit": "HOURS"},
        "RetainRule": {"Count": 2},
    })
}

/// What the service owes a request stating one of the expressions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Owed {
    /// The schedule interval falls inside the documented domain, or is not one
    /// this service can decide, so the request is applied.
    Accepted,
    /// The schedule interval falls outside the documented domain, so the request
    /// is refused naming the member, the schedule and the expression.
    Refused,
}

/// One expression under test: how the case names the frequency it states, the
/// expression itself, what the service owes it, and whether the row is driven
/// beside an `ArchiveRule` as well.
///
/// The domain is the member's own, so an expression outside it is driven both
/// ways; an expression INSIDE it is driven beside an `ArchiveRule` only when the
/// frequency it states also clears the separate 28-day floor that rule publishes
/// (`archive_creation_frequency.rs` is where THAT sentence is tested), since a
/// row refused by the other sentence would say nothing about this one.
#[derive(Debug, Clone, Copy)]
struct ExpressionCase {
    frequency: &'static str,
    expression: &'static str,
    owed: Owed,
    beside_archive_rule: bool,
}

/// Every expression the table drives, as Amazon Web Services cron expressions are
/// written: minute, hour, day-of-month, month, day-of-week and year.
const EXPRESSIONS: [ExpressionCase; 13] = [
    // Below the floor: the shortest span between two instants is minutes, in
    // each of the spellings that states such a span.
    ExpressionCase {
        frequency: "every 5 minutes",
        expression: "cron(*/5 * * * ? *)",
        owed: Owed::Refused,
        beside_archive_rule: true,
    },
    ExpressionCase {
        frequency: "four times an hour",
        expression: "cron(0,15,30,45 * * * ? *)",
        owed: Owed::Refused,
        beside_archive_rule: true,
    },
    ExpressionCase {
        frequency: "twice an hour",
        expression: "cron(0,30 * * * ? *)",
        owed: Owed::Refused,
        beside_archive_rule: true,
    },
    // One minute apart: the shortest interval the grammar can state at all.
    ExpressionCase {
        frequency: "twice a minute apart",
        expression: "cron(0,1 * * * ? *)",
        owed: Owed::Refused,
        beside_archive_rule: true,
    },
    // ON the floor the member publishes.
    ExpressionCase {
        frequency: "every hour",
        expression: "cron(0 * * * ? *)",
        owed: Owed::Accepted,
        beside_archive_rule: false,
    },
    // Inside the domain, between the two bounds.
    ExpressionCase {
        frequency: "every two hours",
        expression: "cron(0 */2 * * ? *)",
        owed: Owed::Accepted,
        beside_archive_rule: false,
    },
    ExpressionCase {
        frequency: "every day",
        expression: "cron(0 12 * * ? *)",
        owed: Owed::Accepted,
        beside_archive_rule: false,
    },
    ExpressionCase {
        frequency: "every month",
        expression: "cron(0 0 1 * ? *)",
        owed: Owed::Accepted,
        beside_archive_rule: true,
    },
    // ON the ceiling the member publishes: a yearly expression's shortest span
    // is one common year.
    ExpressionCase {
        frequency: "every year",
        expression: "cron(0 0 1 1 ? *)",
        owed: Owed::Accepted,
        beside_archive_rule: true,
    },
    // Past the ceiling: the year field names instants years apart.
    ExpressionCase {
        frequency: "every two years",
        expression: "cron(0 0 1 1 ? 2030,2032,2034)",
        owed: Owed::Refused,
        beside_archive_rule: true,
    },
    ExpressionCase {
        frequency: "every five years",
        expression: "cron(0 0 1 1 ? 2030,2035)",
        owed: Owed::Refused,
        beside_archive_rule: true,
    },
    // The leap day comes round every four years, so the expression that names
    // it states a four-year interval.
    ExpressionCase {
        frequency: "every leap day",
        expression: "cron(0 0 29 2 ? *)",
        owed: Owed::Refused,
        beside_archive_rule: true,
    },
    // A spelling this service computes no instants from — the
    // last-day-of-the-month `L` of the Amazon Web Services dialect. An
    // expression whose interval cannot be decided states none this sentence can
    // be asked about, so it is NOT refused: refusing it would refuse schedules
    // AWS accepts.
    ExpressionCase {
        frequency: "an hourly last-day-of-the-month spelling",
        expression: "cron(0 * L * ? *)",
        owed: Owed::Accepted,
        beside_archive_rule: true,
    },
];

/// Whether `row` is driven without an `ArchiveRule`, beside one, or both.
fn archive_variants(row: &ExpressionCase) -> &'static [bool] {
    if row.beside_archive_rule {
        &[false, true]
    } else {
        &[false]
    }
}

/// The archiving rule the `archived` half of each row carries: the count-based
/// tier a count-based schedule retains archived snapshots by, stated so that the
/// tier's own documented retention is met by a yearly creation frequency.
fn archive_rule() -> Value {
    json!({"RetainRule": {"RetentionArchiveTier": {"Count": 90}}})
}

/// The schedule a row drives: the expression under test, count-based retention
/// and, when the row archives, an `ArchiveRule` beside them.
fn schedule_for(expression: &str, archived: bool) -> Value {
    let mut schedule = json!({
        "Name": SUBJECT_SCHEDULE,
        "CreateRule": {"CronExpression": expression},
        "RetainRule": {"Count": 2},
    });
    if archived {
        schedule["ArchiveRule"] = archive_rule();
    }
    schedule
}

/// Assert a refusal is the modelled one and names what the caller must correct.
fn assert_refused(case: &str, answer: &Answer, expression: &str) {
    assert_eq!(
        answer.status, INVALID_REQUEST_STATUS,
        "case {case:?}: expected HTTP {INVALID_REQUEST_STATUS}, got {} with {:?}",
        answer.status, answer.body
    );
    assert!(
        answer.error_code().ends_with(INVALID_REQUEST_EXCEPTION),
        "case {case:?}: expected the modelled {INVALID_REQUEST_EXCEPTION}, got {:?}",
        answer.error_code()
    );
    assert_eq!(
        at(&answer.body, "/Code"),
        json!(INVALID_PARAMETER_CODE),
        "case {case:?}: expected Code {INVALID_PARAMETER_CODE:?}, got {:?}",
        at(&answer.body, "/Code")
    );
    let message = answer.message();
    for named in [
        "CreateRule.CronExpression",
        &format!("{{{SUBJECT_SCHEDULE}}}"),
        expression,
        DOCUMENTED_DOMAIN,
    ] {
        assert!(
            message.contains(named),
            "case {case:?}: the refusal must name {named:?}, got {message:?}"
        );
    }
}

/// A policy holding a configuration the service accepts, for the update rows to
/// patch.
async fn subject(router: &MultiServiceRouter) -> String {
    let created = create(
        router,
        create_request(
            "cron schedule interval subject",
            snapshot_details(vec![good_schedule("daily")]),
        ),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "the subject policy must be created, got {} with {:?}",
        created.status, created.body
    );
    created.policy_id()
}

/// RULE: the schedule interval a cron-driven creation rule states — the shortest
/// span between two of the instants its expression names — falls between the
/// bounds `CreateRule$CronExpression` publishes, an hour and a year inclusive,
/// and a create stating one outside them is refused and stores nothing.
#[tokio::test]
async fn a_create_states_a_cron_schedule_interval_within_the_documented_domain() {
    let router = emulator();

    for row in EXPRESSIONS {
        for &archived in archive_variants(&row) {
            let case = format!(
                "a creation rule of {} {} an ArchiveRule (through the create)",
                row.frequency,
                if archived { "beside" } else { "without" }
            );
            let stated = schedule_for(row.expression, archived);
            let details = snapshot_details(vec![stated.clone()]);
            let before = policy_count(&router).await;
            let answer = create(&router, create_request(&case, details)).await;

            match row.owed {
                Owed::Accepted => {
                    assert_eq!(
                        answer.status, 200,
                        "case {case:?}: expected HTTP 200, got {} with {:?}",
                        answer.status, answer.body
                    );
                    assert_eq!(
                        policy_count(&router).await,
                        before + 1,
                        "case {case:?}: an accepted create must store its policy"
                    );
                    // The stored schedule reports the very expression it stated,
                    // so what a read reports is what the domain admitted.
                    let reported = at(
                        get(&router, &answer.policy_id()).await.policy(),
                        "/PolicyDetails/Schedules/0/CreateRule/CronExpression",
                    );
                    assert_eq!(
                        reported,
                        json!(row.expression),
                        "case {case:?}: the stored schedule must report the expression it \
                         stated, got {reported:?}"
                    );
                }
                Owed::Refused => {
                    assert_refused(&case, &answer, row.expression);
                    assert_eq!(
                        policy_count(&router).await,
                        before,
                        "case {case:?}: a refused create must store no policy"
                    );
                }
            }
        }
    }
}

/// RULE, on the other write path: the update is held to the same domain, and a
/// refused update leaves the stored configuration exactly as it was.
#[tokio::test]
async fn an_update_states_a_cron_schedule_interval_within_the_documented_domain() {
    let router = emulator();
    let subject_id = subject(&router).await;

    for row in EXPRESSIONS {
        for &archived in archive_variants(&row) {
            let case = format!(
                "a creation rule of {} {} an ArchiveRule (through the update)",
                row.frequency,
                if archived { "beside" } else { "without" }
            );
            // The schedule under test is the SECOND of two, so a refusal is seen
            // to name the schedule that carries the expression.
            let stated = schedule_for(row.expression, archived);
            let details = snapshot_details(vec![good_schedule("leading"), stated.clone()]);
            let before = at(get(&router, &subject_id).await.policy(), "/PolicyDetails");
            let answer = update(&router, &subject_id, json!({"PolicyDetails": details})).await;
            let read = at(get(&router, &subject_id).await.policy(), "/PolicyDetails");

            match row.owed {
                Owed::Accepted => {
                    assert_eq!(
                        answer.status, 200,
                        "case {case:?}: expected HTTP 200, got {} with {:?}",
                        answer.status, answer.body
                    );
                    let reported = at(&read, "/Schedules/1/CreateRule/CronExpression");
                    assert_eq!(
                        reported,
                        json!(row.expression),
                        "case {case:?}: an accepted update must store the expression it stated, \
                         got {reported:?}"
                    );
                }
                Owed::Refused => {
                    assert_refused(&case, &answer, row.expression);
                    assert_eq!(
                        read, before,
                        "case {case:?}: a refused update must leave the stored configuration \
                         unchanged, got {read:?}"
                    );
                }
            }
        }
    }
}

/// RULE, at the boundary between the two sentences about a cron creation
/// frequency: an expression INSIDE the documented domain that creates snapshots
/// more often than an `ArchiveRule` allows is still refused by the archiving
/// floor, naming that floor rather than the member's domain — the two sentences
/// judge the same span and each keeps its own wording.
#[tokio::test]
async fn an_in_domain_expression_is_still_held_to_the_archiving_floor() {
    let router = emulator();

    // Daily: inside the domain (an hour to a year) and below the 28-day floor a
    // schedule carrying an `ArchiveRule` must create at.
    let expression = "cron(0 12 * * ? *)";
    let case = "a daily creation rule beside an ArchiveRule";
    let details = snapshot_details(vec![schedule_for(expression, true)]);
    let answer = create(&router, create_request(case, details)).await;

    assert_eq!(
        answer.status, INVALID_REQUEST_STATUS,
        "case {case:?}: expected HTTP {INVALID_REQUEST_STATUS}, got {} with {:?}",
        answer.status, answer.body
    );
    let message = answer.message();
    assert!(
        message.contains("28 days"),
        "case {case:?}: the archiving floor must be what refuses it, got {message:?}"
    );
    assert!(
        !message.contains(DOCUMENTED_DOMAIN),
        "case {case:?}: the member's own domain admits a daily expression, got {message:?}"
    );
}
