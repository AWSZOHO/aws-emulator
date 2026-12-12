// SPDX-License-Identifier: CC0-1.0

//! The bounds a schedule's own members publish on the spans of time they state,
//! end to end over HTTP.
//!
//! The rule under test: where a member of a schedule publishes a bound on the
//! span of time it states that the model does not express, a
//! `CreateLifecyclePolicy` or `UpdateLifecyclePolicy` request stating a span
//! outside that bound is refused with `InvalidRequestException` (HTTP 400, `Code`
//! `InvalidParameter`) before anything is stored or changed, and a span within it
//! is accepted, stored and read back. A span is judged as time rather than as a
//! member value, so a bound stated in days or years is comparable with a span
//! stated in any member of `RetentionIntervalUnitValues`.
//!
//! The members and their sentences:
//!
//! * `RetentionArchiveTier` — "The archive retention rule must retain snapshots
//!   in the archive tier for a minimum of 90 days"
//!   (`smithy_query(query="doc", shape="RetentionArchiveTier")`), a FLOOR, stated
//!   for each of the two forms the tier can be stated in. The age form states the
//!   retention directly; for the count form,
//!   `RetentionArchiveTier$Count` states the arithmetic — "The count must ensure
//!   that each snapshot remains in the archive tier for at least 90 days. For
//!   example, if the schedule creates snapshots every 30 days, you must specify a
//!   count of 3 or more to ensure that each snapshot is archived for at least 90
//!   days." (`smithy_query(query="doc", shape="RetentionArchiveTier",
//!   member="Count")`) — so the count is multiplied by how often the schedule
//!   creates a snapshot.
//! * `RetainRule$Interval`, `FastRestoreRule$Interval` and
//!   `CrossRegionCopyRetainRule$Interval` — "The maximum is 100 years. This is
//!   equivalent to 1200 months, 5200 weeks, or 36500 days", a CEILING, worded the
//!   same way on all three (`smithy_query(query="doc", shape="RetainRule",
//!   member="Interval")` and the same call on the other two shapes).
//!
//! None of it is expressible in the model: `RetentionArchiveTier$Count` is
//! `@range(min: 1, max: 1000)` and every `Interval` member is a floor and nothing
//! more (`@range(min: 0)` or `@range(min: 1)`), and the count form's bound is a
//! relation between the tier and the `CreateRule` beside it.
//!
//! The tables span the class rather than the requests the issue cited: both forms
//! of the archive tier, every member of `RetentionIntervalUnitValues`, each
//! published spelling of the ceiling and the first value past it, the bound itself
//! and the value either side of it, a creation frequency from monthly to yearly
//! crossed with counts from the floor of the count's range to its ceiling, each of
//! the three members the ceiling is published on, the first and a later element of
//! `CrossRegionCopyRules`, and both the create and the update.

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

/// `IntervalUnitValues` offers `HOURS` alone
/// (`smithy_query(query="shape", shape="IntervalUnitValues")`).
const CREATE_INTERVAL_UNIT: &str = "HOURS";

/// The documented floor on how long an archive tier keeps each snapshot it
/// archives, in days: "a minimum of 90 days".
const ARCHIVE_TIER_MIN_DAYS: i64 = 90;

/// The documented ceiling all three period members publish, in years: "The
/// maximum is 100 years".
const RETENTION_PERIOD_MAX_YEARS: i64 = 100;

/// How the schedule under test is named, so a refusal can be seen to blame it.
const SCHEDULE_NAME: &str = "under-test";

/// The Availability Zones a fast-restore rule names, which say WHERE fast restore
/// is enabled rather than for how long.
const FAST_RESTORE_ZONES: [&str; 1] = ["us-west-2a"];

/// The Regions a schedule's cross-Region copy rules target, none of them the one
/// the request is made in, one per element `Schedule$CrossRegionCopyRules` admits
/// (`@length(min: 0, max: 3)`). Each satisfies `CrossRegionCopyRule$Target`'s
/// `@pattern(^[\w:\-\/\*]+$)`.
const COPY_TARGET_REGIONS: [&str; 3] = ["us-east-1", "eu-west-1", "ap-south-1"];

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
///
/// `ArchiveRule` and `FastRestoreRule` are both `[Custom snapshot policies only]`
/// (`smithy_query(query="shape", shape="Schedule")`), so every configuration
/// under test is a snapshot policy.
fn snapshot_details(schedules: Vec<Value>) -> Value {
    json!({
        "PolicyType": "EBS_SNAPSHOT_MANAGEMENT",
        "ResourceTypes": ["VOLUME"],
        "TargetTags": [{"Key": "backup", "Value": "daily"}],
        "Schedules": schedules,
    })
}

/// A span of time stated as one of the `RetentionIntervalUnitValues` units
/// (`smithy_query(query="shape", shape="RetentionIntervalUnitValues")`: `DAYS`,
/// `WEEKS`, `MONTHS`, `YEARS`).
#[derive(Debug, Clone, Copy)]
struct Period {
    interval: i64,
    unit: &'static str,
}

impl Period {
    /// This span measured in twelfths of a day, the unit two spans stated in
    /// different units are comparable in.
    ///
    /// The conversion is the equivalence the members themselves publish — "100
    /// years ... equivalent to 1200 months, 5200 weeks, or 36500 days": a week is
    /// 7 days, a year is 365 days, and a month is a twelfth of that year.
    fn measured(self) -> i64 {
        let day = 12;
        let year = 365 * day;
        let unit = match self.unit {
            "DAYS" => day,
            "WEEKS" => 7 * day,
            "MONTHS" => year / 12,
            "YEARS" => year,
            other => panic!("{other:?} is not a RetentionIntervalUnitValues member"),
        };
        self.interval * unit
    }

    /// The two members that state this span, as a rule states them.
    fn rule(self) -> Value {
        json!({"Interval": self.interval, "IntervalUnit": self.unit})
    }

    /// How a refusal reports this span.
    fn reported(self) -> String {
        format!("{} {}", self.interval, self.unit)
    }
}

/// A period of `interval` `unit`.
fn period(interval: i64, unit: &'static str) -> Period {
    Period { interval, unit }
}

/// What the service owes one refused request: the member a refusal names, the
/// value it reports, the bound it cites and the schedule it blames, when the
/// member sits in one.
struct Refusal {
    member: String,
    stated: String,
    bound: String,
    /// The schedule a refusal names as carrying the fault. An event-based
    /// policy's action belongs to no schedule, so a refusal of one names the
    /// member by its path within the configuration instead.
    schedule: Option<&'static str>,
}

/// Assert `answer` is this service's modelled refusal of a span outside its
/// documented bound: the status and `Code` of `InvalidRequestException`, a message
/// naming the member, the schedule, the value stated and the bound it falls
/// outside, and neither structured parameter list (each names the request's own
/// parameters, and these rules are about structures nested inside one of them).
fn assert_refusal(case: &str, answer: &Answer, owed: &Refusal) {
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
    let mut expected = vec![
        owed.member.clone(),
        owed.stated.clone(),
        owed.bound.clone(),
    ];
    if let Some(schedule) = owed.schedule {
        expected.push(format!("{{{schedule}}}"));
    }
    for expected in expected {
        assert!(
            message.contains(&expected),
            "case {case:?}: the refusal must name {expected:?}, got {message:?}"
        );
    }
    for list in ["RequiredParameters", "MutuallyExclusiveParameters"] {
        let reported = at(&answer.body, &format!("/{list}"));
        assert_eq!(
            reported,
            Value::Null,
            "case {case:?}: {list} must be absent, got {reported:?}"
        );
    }
}

/// One configuration under test: the schedules it states, what the service owes
/// it, and — when the service owes it a success — the pointer a read reports the
/// stated value at and the value it must report there.
struct Case {
    case: String,
    schedules: Vec<Value>,
    stored: (String, Value),
    owed: Option<Refusal>,
}

/// Drive every row of `cases` through the create path: the configuration is
/// refused exactly when it states a span outside the documented bound, a refused
/// create stores nothing, and an accepted one is read back carrying what it
/// stated.
async fn run_create_cases(cases: Vec<Case>) {
    assert!(
        cases.iter().any(|case| case.owed.is_some())
            && cases.iter().any(|case| case.owed.is_none()),
        "the table must carry both accepted and refused rows"
    );
    let router = emulator();
    for case in cases {
        let details = snapshot_details(case.schedules.clone());
        let before = policy_count(&router).await;
        let answer = create(&router, create_request(&case.case, details)).await;

        if let Some(owed) = case.owed.as_ref() {
            assert_refusal(&case.case, &answer, owed);
            assert_eq!(
                policy_count(&router).await,
                before,
                "case {:?}: a refused create must store no policy",
                case.case
            );
            continue;
        }

        assert_eq!(
            answer.status, 200,
            "case {:?}: expected HTTP 200, got {} with {:?}",
            case.case, answer.status, answer.body
        );
        let stored = at(
            get(&router, &answer.policy_id()).await.policy(),
            "/PolicyDetails/Schedules/0",
        );
        let (pointer, value) = &case.stored;
        assert_eq!(
            at(&stored, pointer),
            *value,
            "case {:?}: the stored schedule must carry the value that was stated at {pointer}, \
             got {:?}",
            case.case,
            at(&stored, pointer)
        );
    }
}

/// A creation rule that creates one snapshot a month, the least frequent spelling
/// a schedule carrying an `ArchiveRule` is admitted at
/// (`tests/all/archive_creation_frequency.rs`).
const MONTHLY_CRON_EXPRESSION: &str = "cron(0 0 1 * ? *)";

/// A schedule that archives the snapshots it creates: `cron` as its creation
/// rule, `retain_rule` as its standard-tier retention and `tier` as the
/// archive-tier retention nested in its `ArchiveRule`.
fn archive_schedule(cron: &str, retain_rule: Value, tier: Value) -> Value {
    json!({
        "Name": SCHEDULE_NAME,
        "CreateRule": {"CronExpression": cron},
        "RetainRule": retain_rule,
        "ArchiveRule": {"RetainRule": {"RetentionArchiveTier": tier}},
    })
}

/// How a refusal names the archive tier's two members, relative to the schedule.
const TIER_COUNT: &str = "ArchiveRule.RetainRule.RetentionArchiveTier.Count";
const TIER_INTERVAL: &str = "ArchiveRule.RetainRule.RetentionArchiveTier.Interval";

/// How a refusal of either archive-tier form cites the floor.
fn archive_floor() -> String {
    format!("{ARCHIVE_TIER_MIN_DAYS} days")
}

/// RULE — an age-based archive tier retains each snapshot in the archive tier for
/// at least the documented minimum, whichever unit the period is stated in.
#[tokio::test]
async fn an_age_based_archive_tier_retains_for_the_documented_minimum() {
    // The bound in each unit the model offers, the value either side of it, and
    // the request the issue reproduced (30 days).
    let rows: Vec<Period> = vec![
        period(ARCHIVE_TIER_MIN_DAYS, "DAYS"),
        period(ARCHIVE_TIER_MIN_DAYS - 1, "DAYS"),
        period(ARCHIVE_TIER_MIN_DAYS + 1, "DAYS"),
        period(30, "DAYS"),
        period(1, "DAYS"),
        period(13, "WEEKS"),
        period(12, "WEEKS"),
        period(3, "MONTHS"),
        period(2, "MONTHS"),
        period(1, "YEARS"),
    ];
    let floor = period(ARCHIVE_TIER_MIN_DAYS, "DAYS").measured();

    let cases = rows
        .into_iter()
        .map(|retained| Case {
            case: format!("an archive tier retaining for {}", retained.reported()),
            // The tier states the form the schedule's retention mode requires,
            // so an age-based tier sits beside an age-based retention
            // (`tests/all/schedule_rule_forms.rs`).
            schedules: vec![archive_schedule(
                MONTHLY_CRON_EXPRESSION,
                period(30, "DAYS").rule(),
                retained.rule(),
            )],
            stored: (
                "/ArchiveRule/RetainRule/RetentionArchiveTier/Interval".to_string(),
                json!(retained.interval),
            ),
            owed: (retained.measured() < floor).then(|| Refusal {
                member: TIER_INTERVAL.to_string(),
                stated: retained.reported(),
                bound: archive_floor(),
                schedule: Some(SCHEDULE_NAME),
            }),
        })
        .collect();
    run_create_cases(cases).await;
}

/// One creation frequency a schedule carrying an `ArchiveRule` can run at: the
/// cron expression that names it, and the SHORTEST span between two of the
/// instants that expression names — which is how often the schedule creates a
/// snapshot, and so the span an archive-tier count keeps each one for.
struct Frequency {
    described: &'static str,
    expression: &'static str,
    /// The shortest span, in days, between two consecutive instants of
    /// `expression`: the shortest calendar month, pair of months, quarter or year
    /// it names.
    days: i64,
}

/// Creation frequencies from the most frequent a schedule that archives is
/// admitted at to one snapshot a year.
const CREATION_FREQUENCIES: [Frequency; 4] = [
    Frequency {
        described: "monthly",
        expression: MONTHLY_CRON_EXPRESSION,
        // February of a common year.
        days: 28,
    },
    Frequency {
        described: "every other month",
        expression: "cron(0 0 1 1,3,5,7,9,11 ? *)",
        // January and February of a common year.
        days: 59,
    },
    Frequency {
        described: "quarterly",
        expression: "cron(0 0 1 1,4,7,10 ? *)",
        // The first quarter of a common year.
        days: 90,
    },
    Frequency {
        described: "yearly",
        expression: "cron(0 0 1 1 ? *)",
        days: 365,
    },
];

/// RULE — a count-based archive tier states a count that, at the frequency its
/// schedule creates snapshots, keeps each archived snapshot in the tier for at
/// least the documented minimum.
#[tokio::test]
async fn a_count_based_archive_tier_keeps_each_snapshot_for_the_documented_minimum() {
    // The floor of the count's range (`@range(min: 1, max: 1000)`), the counts
    // either side of the documented example's "a count of 3 or more", and the
    // ceiling of that range.
    let counts: [i64; 5] = [1, 2, 3, 4, 1000];
    let mut cases = Vec::new();
    for frequency in CREATION_FREQUENCIES {
        for count in counts {
            let archived = count * frequency.days;
            cases.push(Case {
                case: format!(
                    "a {} schedule archiving {count} snapshots, which keeps each for {archived} \
                     days",
                    frequency.described
                ),
                // The tier states the form the schedule's retention mode
                // requires, so a count-based tier sits beside a count-based
                // retention (`tests/all/schedule_rule_forms.rs`).
                schedules: vec![archive_schedule(
                    frequency.expression,
                    json!({"Count": 2}),
                    json!({"Count": count}),
                )],
                stored: (
                    "/ArchiveRule/RetainRule/RetentionArchiveTier/Count".to_string(),
                    json!(count),
                ),
                owed: (archived < ARCHIVE_TIER_MIN_DAYS).then(|| Refusal {
                    member: TIER_COUNT.to_string(),
                    stated: count.to_string(),
                    bound: archive_floor(),
                    schedule: Some(SCHEDULE_NAME),
                }),
            });
        }
    }
    run_create_cases(cases).await;
}

/// Where a schedule states a period the one documented ceiling bounds.
#[derive(Debug, Clone, Copy)]
enum Bounded {
    /// `RetainRule$Interval`: how long the schedule retains each snapshot.
    Retain,
    /// `FastRestoreRule$Interval`: how long it enables fast snapshot restore for.
    FastRestore,
    /// `CrossRegionCopyRetainRule$Interval`: how long the copy rule at this
    /// 0-based position of `CrossRegionCopyRules` keeps its copies.
    Copy(usize),
}

impl Bounded {
    /// How a refusal names this member, relative to the schedule.
    fn member(self) -> String {
        match self {
            Bounded::Retain => "RetainRule.Interval".to_string(),
            Bounded::FastRestore => "FastRestoreRule.Interval".to_string(),
            Bounded::Copy(position) => format!(
                "CrossRegionCopyRules[{}].RetainRule.Interval",
                position + 1
            ),
        }
    }

    /// How a case name reads this member.
    fn described(self) -> String {
        match self {
            Bounded::Retain => "a schedule retaining".to_string(),
            Bounded::FastRestore => "a schedule enabling fast restore for".to_string(),
            Bounded::Copy(position) => format!(
                "a copy rule at position {} keeping its copies for",
                position + 1
            ),
        }
    }

    /// The JSON pointer, relative to the stored schedule, a read reports this
    /// period's interval at.
    fn pointer(self) -> String {
        match self {
            Bounded::Retain => "/RetainRule/Interval".to_string(),
            Bounded::FastRestore => "/FastRestoreRule/Interval".to_string(),
            Bounded::Copy(position) => {
                format!("/CrossRegionCopyRules/{position}/RetainRule/Interval")
            }
        }
    }

    /// A schedule stating `stated` in this member.
    ///
    /// A schedule that specifies a `FastRestoreRule` or a `CrossRegionCopyRule`
    /// must retain at least one snapshot for those rules to act on
    /// (`tests/all/schedule_retention_floor.rs`), and that retention is not the
    /// period under test in those two rows.
    fn schedule(self, stated: Period) -> Value {
        let mut schedule = json!({
            "Name": SCHEDULE_NAME,
            "CreateRule": {"Interval": 24, "IntervalUnit": CREATE_INTERVAL_UNIT},
            "RetainRule": {"Count": 2},
        });
        match self {
            Bounded::Retain => schedule["RetainRule"] = stated.rule(),
            Bounded::FastRestore => {
                schedule["FastRestoreRule"] = json!({
                    "Interval": stated.interval,
                    "IntervalUnit": stated.unit,
                    "AvailabilityZones": FAST_RESTORE_ZONES,
                });
            }
            Bounded::Copy(position) => {
                let mut copy_rules: Vec<Value> = (0..position)
                    .map(|leading| {
                        json!({
                            "Target": COPY_TARGET_REGIONS[leading],
                            "Encrypted": false,
                        })
                    })
                    .collect();
                copy_rules.push(json!({
                    "Target": COPY_TARGET_REGIONS[position],
                    "Encrypted": false,
                    "RetainRule": stated.rule(),
                }));
                schedule["CrossRegionCopyRules"] = json!(copy_rules);
            }
        }
        schedule
    }
}

/// Every period the ceiling bounds, in each spelling of the ceiling the sentence
/// publishes and one value past each, for every member that publishes it.
fn ceiling_cases() -> Vec<Case> {
    // "The maximum is 100 years. This is equivalent to 1200 months, 5200 weeks,
    // or 36500 days." A week being 7 days exactly, 5200 weeks is 100 days SHORT
    // of the ceiling, so the first week count past it is 5215 (36505 days) rather
    // than 5201.
    let rows: Vec<Period> = vec![
        period(3, "DAYS"),
        period(RETENTION_PERIOD_MAX_YEARS, "YEARS"),
        period(RETENTION_PERIOD_MAX_YEARS + 1, "YEARS"),
        period(1200, "MONTHS"),
        period(1201, "MONTHS"),
        period(5200, "WEEKS"),
        period(5215, "WEEKS"),
        period(36500, "DAYS"),
        period(36501, "DAYS"),
    ];
    let ceiling = period(RETENTION_PERIOD_MAX_YEARS, "YEARS").measured();

    let mut cases = Vec::new();
    for member in [
        Bounded::Retain,
        Bounded::FastRestore,
        Bounded::Copy(0),
        // The THIRD copy rule (`@length(min: 0, max: 3)`), which is the element a
        // refusal must name.
        Bounded::Copy(2),
    ] {
        for stated in &rows {
            cases.push(Case {
                case: format!("{} {}", member.described(), stated.reported()),
                schedules: vec![member.schedule(*stated)],
                stored: (member.pointer(), json!(stated.interval)),
                owed: (stated.measured() > ceiling).then(|| Refusal {
                    member: member.member(),
                    stated: stated.reported(),
                    bound: format!("{RETENTION_PERIOD_MAX_YEARS} years"),
                    schedule: Some(SCHEDULE_NAME),
                }),
            });
        }
    }
    cases
}

/// RULE — a period one of these three members states is no longer than the
/// ceiling that member publishes, whichever unit it is stated in and whichever of
/// the three members states it.
#[tokio::test]
async fn a_retention_period_is_bounded_by_the_documented_ceiling() {
    run_create_cases(ceiling_cases()).await;
}

/// A complete event-based policy configuration whose one action copies to another
/// Region and keeps the copy by `retain_rule`.
///
/// `CrossRegionCopyAction$RetainRule` targets the same
/// `CrossRegionCopyRetainRule` a schedule's copy rule does
/// (`smithy_query(query="shape", shape="CrossRegionCopyAction")`), so the
/// member's sentence reaches this configuration too.
fn event_based_details(retain_rule: Value) -> Value {
    json!({
        "PolicyType": "EVENT_BASED_POLICY",
        "EventSource": {
            "Type": "MANAGED_CWE",
            "Parameters": {
                "EventType": "shareSnapshot",
                "SnapshotOwner": ["000000000000"],
                "DescriptionRegex": "^.*$",
            },
        },
        "Actions": [{
            "Name": "copy",
            "CrossRegionCopy": [{
                "Target": COPY_TARGET_REGIONS[0],
                "EncryptionConfiguration": {"Encrypted": false},
                "RetainRule": retain_rule,
            }],
        }],
    })
}

/// RULE, on the same member reached outside `Schedules` — an event-based policy's
/// action keeps its cross-Region copies for no longer than the ceiling
/// `CrossRegionCopyRetainRule$Interval` publishes, and the refusal names the
/// member by its path within the configuration, there being no schedule to blame.
#[tokio::test]
async fn an_event_based_copy_retention_is_bounded_by_the_documented_ceiling() {
    let router = emulator();
    let ceiling = period(RETENTION_PERIOD_MAX_YEARS, "YEARS").measured();
    let rows: Vec<Period> = vec![
        period(1, "DAYS"),
        period(RETENTION_PERIOD_MAX_YEARS, "YEARS"),
        period(RETENTION_PERIOD_MAX_YEARS + 1, "YEARS"),
        period(36501, "DAYS"),
    ];

    for stated in rows {
        let case = format!(
            "an event-based action keeping its copies for {}",
            stated.reported()
        );
        let before = policy_count(&router).await;
        let answer = create(
            &router,
            create_request(&case, event_based_details(stated.rule())),
        )
        .await;

        if stated.measured() > ceiling {
            assert_refusal(
                &case,
                &answer,
                &Refusal {
                    member: "PolicyDetails.Actions[1].CrossRegionCopy[1].RetainRule.Interval"
                        .to_string(),
                    stated: stated.reported(),
                    bound: format!("{RETENTION_PERIOD_MAX_YEARS} years"),
                    schedule: None,
                },
            );
            assert_eq!(
                policy_count(&router).await,
                before,
                "case {case:?}: a refused create must store no policy"
            );
            continue;
        }

        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected HTTP 200, got {} with {:?}",
            answer.status, answer.body
        );
        let reported = at(
            get(&router, &answer.policy_id()).await.policy(),
            "/PolicyDetails/Actions/0/CrossRegionCopy/0/RetainRule/Interval",
        );
        assert_eq!(
            reported,
            json!(stated.interval),
            "case {case:?}: the stored action must carry the retention it stated, got {reported:?}"
        );
    }
}

/// The update path applies the same bounds, a refused update leaves the stored
/// configuration exactly as it was, and the configuration a read REPORTS is one
/// the update accepts back unchanged.
#[tokio::test]
async fn an_update_cannot_patch_a_span_outside_its_documented_bound() {
    let router = emulator();
    let accepted = snapshot_details(vec![archive_schedule(
        MONTHLY_CRON_EXPRESSION,
        json!({"Count": 2}),
        json!({"Count": 4}),
    )]);
    let created = create(&router, create_request("period bounds subject", accepted)).await;
    assert_eq!(
        created.status, 200,
        "the subject policy must be created, got {} with {:?}",
        created.status, created.body
    );
    let id = created.policy_id();
    let reported = at(get(&router, &id).await.policy(), "/PolicyDetails");

    // The configuration the service reports is one it accepts back unchanged.
    let round_trip = update(&router, &id, json!({"PolicyDetails": reported.clone()})).await;
    assert_eq!(
        round_trip.status, 200,
        "the configuration the service reports must be one it accepts, got {} with {:?}",
        round_trip.status, round_trip.body
    );
    assert_eq!(
        at(get(&router, &id).await.policy(), "/PolicyDetails"),
        reported,
        "re-sending the reported configuration must leave it unchanged"
    );

    // One refused row of each table, driven through the update instead.
    let refused: Vec<Case> = vec![
        Case {
            case: "an archive tier retaining for 30 DAYS".to_string(),
            schedules: vec![archive_schedule(
                MONTHLY_CRON_EXPRESSION,
                period(30, "DAYS").rule(),
                period(30, "DAYS").rule(),
            )],
            stored: (String::new(), Value::Null),
            owed: Some(Refusal {
                member: TIER_INTERVAL.to_string(),
                stated: period(30, "DAYS").reported(),
                bound: archive_floor(),
                schedule: Some(SCHEDULE_NAME),
            }),
        },
        Case {
            case: "an archive tier archiving one monthly snapshot".to_string(),
            schedules: vec![archive_schedule(
                MONTHLY_CRON_EXPRESSION,
                json!({"Count": 2}),
                json!({"Count": 1}),
            )],
            stored: (String::new(), Value::Null),
            owed: Some(Refusal {
                member: TIER_COUNT.to_string(),
                stated: "1".to_string(),
                bound: archive_floor(),
                schedule: Some(SCHEDULE_NAME),
            }),
        },
    ]
    .into_iter()
    .chain(
        ceiling_cases()
            .into_iter()
            .filter(|case| case.owed.is_some()),
    )
    .collect();

    for case in refused {
        let owed = case.owed.as_ref().expect("a refused row states its refusal");
        let details = snapshot_details(case.schedules.clone());
        let answer = update(&router, &id, json!({"PolicyDetails": details})).await;
        let case_name = format!("{} (update)", case.case);
        assert_refusal(&case_name, &answer, owed);
        assert_eq!(
            at(get(&router, &id).await.policy(), "/PolicyDetails"),
            reported,
            "case {case_name:?}: a refused update must leave the stored configuration alone"
        );
    }

    // An update stating a tier within the bound is applied.
    let within = snapshot_details(vec![archive_schedule(
        MONTHLY_CRON_EXPRESSION,
        json!({"Count": 2}),
        json!({"Count": 5}),
    )]);
    let answer = update(&router, &id, json!({"PolicyDetails": within})).await;
    assert_eq!(
        answer.status, 200,
        "an accepted update must answer HTTP 200, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        at(
            get(&router, &id).await.policy(),
            "/PolicyDetails/Schedules/0/ArchiveRule/RetainRule/RetentionArchiveTier/Count"
        ),
        json!(5),
        "an accepted update must store the archive tier it stated"
    );
}
