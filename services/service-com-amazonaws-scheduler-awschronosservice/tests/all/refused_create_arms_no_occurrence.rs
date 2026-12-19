// SPDX-License-Identifier: CC0-1.0

//! A `CreateSchedule` this service REFUSES arms nothing on the invocation clock, while the
//! creates beside it that are SERVED each fire their own occurrence: end to end over the
//! wire through the real `MultiServiceRouter`, with AWS Batch, Amazon SQS and IAM mounted
//! beside EventBridge Scheduler on ONE engine — so both halves are judged where a client
//! observes them, in the tags AWS Batch's own `ListTagsForResource` reports for the
//! resource the invoked call acts on.
//!
//! RULE: a `CreateSchedule` the service refuses persists no schedule, so no occurrence of
//! the name it asked for is ever dispatched and the call its `Target.Input` named is never
//! made; a `CreateSchedule` it serves arms a series whose due occurrence IS that call — the
//! AWS SDK operation `arn:<partition>:scheduler:::aws-sdk:<service>:<operation>` names, made
//! under `Target.RoleArn` with `Target.Input` as that operation's own request and the
//! reserved schedule context attributes resolved against the FIRING schedule, whose identity
//! is the pair of its group and its name
//! (`^arn:aws[a-z-]*:scheduler:[a-z0-9\-]+:\d{12}:schedule\/[0-9a-zA-Z-_.]+\/[0-9a-zA-Z-_.]+$`,
//! `smithy_query(query="operation",operation="CreateSchedule")`).
//!
//! This is the DELIVERY consequence of a refusal: that a refused write answers the right
//! refusal and stores no record is the table in
//! `tests/all/schedule_identity_is_group_and_name.rs`, and that a refused write leaves a
//! LIVE schedule's series alone is `tests/all/refused_write_keeps_the_universal_target_firing.rs`;
//! what this suite adds is that the refused request's own call never reaches the target
//! service at all, asserted beside served schedules that do reach it.
//!
//! The rows span the class rather than one recorded case: the refusals differ along WHY the
//! create is refused (a name one character past the published maximum, a name well past it,
//! a duplicate of a name the addressed group already holds, and a target leaving a
//! `@required` member null), along the refusal's own class (`ValidationException` at 400 and
//! `ConflictException` at 409) and along the group the refused write addresses (the built-in
//! group and a created one) — and the served schedules are what make the rest falsifiable: a
//! suite whose target service simply never heard from the scheduler would pass every refused
//! row too.
//!
//! Nothing here waits for a fixed span: the wait for the occurrences watches for the
//! CONDITION it expects until a generous deadline, and the check of the absences keeps
//! looking for as long as an invocation this emulator would have made needs.

use std::collections::BTreeMap;
use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::schedule_invocation::{
    at_expression_body, given_execution_role_granting, schedule_read, scheduler, seconds_from_now,
    POLL_INTERVAL, REGION,
};
use crate::universal_target_batch_invocation::{
    emulator, given_group, given_scheduling_policy, listed_tags, SCHEDULE_ARN_ATTRIBUTE,
    TAG_RESOURCE, UNIVERSAL_TARGET,
};
use crate::wire_harness::{account_id, clause, encode_label, envelope, error_code, error_message};

/// The published maximum of `Name`'s `@length`
/// (`smithy_query(query="operation",operation="CreateSchedule")`: min 1, max 64).
const NAME_MAX: usize = 64;

/// The built-in schedule group every account owns, which the rows pair with a created one.
const BUILT_IN_GROUP: &str = "default";

/// The group this suite creates, so a name is held — and a refusal answered — in a created
/// group as well as in the built-in one.
const CREATED_GROUP: &str = "refusal-tenant";

/// How far ahead of its own create each SERVED schedule states its one occurrence: room for
/// the refused writes and the read-backs that follow, so the instant is still ahead of the
/// clock when the last of them lands.
const OCCURRENCE_IN: u64 = 10;

/// How long the wait for the served occurrences watches for the condition it expects: room
/// for the invocation clock's ticks and the in-process calls on a host running every suite at
/// once, not a latency expectation.
const PATIENCE: Duration = Duration::from_secs(90);

/// How long the check of the invocations that must NOT happen keeps looking, so a call this
/// emulator would have made has had its chance. Nothing is asserted about how long anything
/// took.
const QUIET_WINDOW: Duration = Duration::from_secs(10);

/// The code this service models for a request it will not act on
/// (`smithy_query(query="operation",operation="CreateSchedule")`: `ValidationException`,
/// `@httpError 400`).
const VALIDATION: &str = "ValidationException";

/// The code this service models for a create that collides with a schedule the addressed
/// group already holds (`ConflictException`, `@httpError 409`).
const CONFLICT: &str = "ConflictException";

/// The code a read of a schedule this account holds none of answers
/// (`ResourceNotFoundException`, `@httpError 404`).
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The `ScheduleState` every schedule here is written in.
const ENABLED: &str = "ENABLED";

/// WHY one row's `CreateSchedule` is refused — one from the request walk's own constraints,
/// one from the name bound at two distances past it, and one from the group's own uniqueness.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Broken {
    /// A `Name` one character past the published maximum.
    NameOnePastTheMaximum,
    /// A `Name` well past it, so the refusal is the bound and not an off-by-one.
    NameWellPastTheMaximum,
    /// A legal `Name` the addressed group already holds.
    DuplicateOfALiveName,
    /// A legal `Name`, with a `Target` carrying `RoleArn` and `Input` and no `Arn` at all:
    /// `Target$Arn` is `@required`.
    TargetWithNoArn,
}

/// One refused row: the group it addresses, why it is refused, and the tag key its
/// `Target.Input` asks for — the key that must never reach the resource.
struct Row {
    case: &'static str,
    group: &'static str,
    broken: Broken,
    key: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "a name one character past the published maximum, in a created group",
        group: CREATED_GROUP,
        broken: Broken::NameOnePastTheMaximum,
        key: "nothing-one-past-the-maximum",
    },
    Row {
        case: "a name well past the published maximum, in the built-in group",
        group: BUILT_IN_GROUP,
        broken: Broken::NameWellPastTheMaximum,
        key: "nothing-well-past-the-maximum",
    },
    Row {
        case: "a duplicate of the name the created group already holds",
        group: CREATED_GROUP,
        broken: Broken::DuplicateOfALiveName,
        key: "nothing-for-the-duplicate",
    },
    Row {
        case: "a target leaving the required Arn null, in the built-in group",
        group: BUILT_IN_GROUP,
        broken: Broken::TargetWithNoArn,
        key: "nothing-for-the-null-target-arn",
    },
];

/// The name a refused row asks for, against the `legal` name the served schedules hold.
///
/// Every one of them begins with the same character as `legal`, so the listing below —
/// taken under that shared prefix — is a real check that the refusal stored no record.
fn refused_name(broken: Broken, legal: &str) -> String {
    match broken {
        Broken::NameOnePastTheMaximum => format!("{legal}n"),
        Broken::NameWellPastTheMaximum => format!("{legal}.{legal}"),
        Broken::DuplicateOfALiveName => legal.to_string(),
        Broken::TargetWithNoArn => "nothing-stored-for-a-broken-target".to_string(),
    }
}

/// The status, the code and the MESSAGE the row's refusal carries.
///
/// Every variable part is the request's own: the value and the member path of the clause are
/// the name the request submitted, the limit is the member's published maximum, and the
/// schedule a duplicate collides with is the name it asked for.
fn expected_refusal(broken: Broken, name: &str) -> (u16, &'static str, String) {
    match broken {
        Broken::NameOnePastTheMaximum | Broken::NameWellPastTheMaximum => (
            400,
            VALIDATION,
            envelope(&[clause(
                name,
                "name",
                &format!("Member must have length less than or equal to {NAME_MAX}"),
            )]),
        ),
        Broken::DuplicateOfALiveName => (409, CONFLICT, format!("Schedule {name} already exists.")),
        Broken::TargetWithNoArn => (
            400,
            VALIDATION,
            envelope(&[
                "Value null at 'target.arn' failed to satisfy constraint: Member must not be null"
                    .to_string(),
            ]),
        ),
    }
}

/// The ARN a schedule of `name` in `group` is identified by: the total function of the
/// partition, the service, the Region, the account, the GROUP and the name that a schedule
/// ARN is, written out here so every expectation is computed rather than read back out of the
/// answer being checked.
fn schedule_arn(group: &str, name: &str) -> String {
    format!(
        "arn:aws:scheduler:{REGION}:{}:schedule/{group}/{name}",
        account_id()
    )
}

/// The definition a schedule is written with: the universal AWS Batch tag write, whose one
/// tag carries the reserved schedule-arn context attribute, due at `at`.
fn definition(group: &str, role: &str, policy_arn: &str, key: &str, at: SystemTime) -> Value {
    let input =
        json!({ "ResourceArn": policy_arn, "Tags": { key: SCHEDULE_ARN_ATTRIBUTE } }).to_string();
    json!({
        "GroupName": group,
        "ScheduleExpression": format!("at({})", at_expression_body(at)),
        "ScheduleExpressionTimezone": "UTC",
        "FlexibleTimeWindow": { "Mode": "OFF" },
        "State": ENABLED,
        "Target": {
            "Arn": UNIVERSAL_TARGET,
            "RoleArn": role,
            "Input": input,
            "RetryPolicy": { "MaximumRetryAttempts": 3, "MaximumEventAgeInSeconds": 300 },
        },
    })
}

/// `CreateSchedule` for one name, with `body` as its definition.
async fn create(router: &MultiServiceRouter, name: &str, body: Value) -> (u16, Value) {
    scheduler(
        router,
        "POST",
        &format!("/schedules/{}", encode_label(name)),
        Some(body),
    )
    .await
}

/// The names `ListSchedules` reports for `group` under `prefix`, each with the ARN it is
/// listed under.
async fn listed(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    prefix: &str,
) -> Vec<(String, String)> {
    let (status, body) = scheduler(
        router,
        "GET",
        &format!(
            "/schedules?ScheduleGroup={}&NamePrefix={}",
            encode_label(group),
            encode_label(prefix)
        ),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListSchedules answered {status} {body}"
    );
    body["Schedules"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no Schedules list in {body}"))
        .iter()
        .map(|summary| {
            (
                summary["Name"].as_str().unwrap_or_default().to_string(),
                summary["Arn"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// The table: two served schedules sharing one name across two groups each fire their own
/// universal AWS Batch call with their OWN ARN substituted, and every refused create beside
/// them — whatever refused it — leaves no schedule, no listing entry and no call at all.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refused_create_never_invokes_while_the_served_ones_do() {
    let emulator = emulator();
    let table = "the refused-create table";
    // ONE resource every call of the table would act on, so what the served occurrences wrote
    // and what the refused creates did not are read side by side on the same resource.
    let policy_arn = given_scheduling_policy(&emulator, table, "refused-create-policy").await;
    let role = given_execution_role_granting(
        &emulator,
        table,
        "refused-create-role",
        &[(TAG_RESOURCE, policy_arn.as_str())],
    )
    .await;
    given_group(&emulator, table, CREATED_GROUP).await;

    // The name both served holders share: the published maximum itself, so the create at the
    // bound is served while the rows one past it and well past it are refused.
    let legal = "n".repeat(NAME_MAX);

    // The two creates the service SERVES: one name in two groups is two schedules, each
    // tagging the resource with a key of its own.
    let served: [(&str, &str); 2] = [
        (CREATED_GROUP, "fired-in-the-created-group"),
        (BUILT_IN_GROUP, "fired-in-the-built-in-group"),
    ];
    let mut expected: BTreeMap<String, String> = BTreeMap::new();
    for (group, key) in served {
        let at = seconds_from_now(OCCURRENCE_IN);
        let (status, created) = create(
            &emulator,
            &legal,
            definition(group, &role, &policy_arn, key, at),
        )
        .await;
        let arn = schedule_arn(group, &legal);
        assert_eq!(
            (status, created["ScheduleArn"].as_str()),
            (200, Some(arn.as_str())),
            "case {table:?}: expected the create in {group:?} answered {arn:?}, got {status} \
             {created}"
        );
        // Read back through the service's own reader: the schedule really is stored under the
        // group and the name its ARN carries.
        let (status, read) = schedule_read(&emulator, group, &legal).await;
        assert_eq!(
            (
                status,
                read["Arn"].as_str(),
                read["GroupName"].as_str(),
                read["Name"].as_str(),
                read["State"].as_str(),
            ),
            (
                200,
                Some(arn.as_str()),
                Some(group),
                Some(legal.as_str()),
                Some(ENABLED),
            ),
            "case {table:?}: expected the schedule of {group:?} to read back as its own, got \
             {status} {read}"
        );
        expected.insert(key.to_string(), arn);
    }

    // Every refused create: the refusal the rule states, and nothing stored under the name it
    // asked for.
    for row in ROWS {
        let case = row.case;
        let name = refused_name(row.broken, &legal);
        let at = seconds_from_now(OCCURRENCE_IN);
        let mut body = definition(row.group, &role, &policy_arn, row.key, at);
        if row.broken == Broken::TargetWithNoArn {
            body["Target"]
                .as_object_mut()
                .expect("the target is an object")
                .remove("Arn");
        }
        let (status, answered) = create(&emulator, &name, body).await;
        let (expected_status, expected_code, expected_message) =
            expected_refusal(row.broken, &name);
        assert_eq!(
            (
                status,
                error_code(&answered).as_str(),
                error_message(&answered).as_str(),
            ),
            (expected_status, expected_code, expected_message.as_str()),
            "case {case:?}: expected the create refused as the rule states, got {status} \
             {answered}"
        );
        // A refused create whose name is one the service would READ resolves to nothing: the
        // refusal stored no schedule. The names past the published maximum are not read back,
        // the read's own `Name` carrying that very bound.
        if name.len() <= NAME_MAX && row.broken != Broken::DuplicateOfALiveName {
            let (status, missing) = schedule_read(&emulator, row.group, &name).await;
            assert_eq!(
                (
                    status,
                    error_code(&missing).as_str(),
                    error_message(&missing).as_str(),
                ),
                (
                    404,
                    NOT_FOUND,
                    format!("Schedule {name} does not exist.").as_str(),
                ),
                "case {case:?}: expected the refused name to resolve to nothing, got {status} \
                 {missing}"
            );
        }
    }

    // Each group lists exactly its own holder of the shared name under the prefix every name
    // of the table begins with: no refused create left an entry behind.
    let prefix = &legal[..1];
    for (group, _) in served {
        let reported = listed(&emulator, table, group, prefix).await;
        assert_eq!(
            reported,
            vec![(legal.clone(), schedule_arn(group, &legal))],
            "case {table:?}: expected {group:?} to list exactly its own schedule under the \
             prefix {prefix:?}"
        );
    }

    // Both served occurrences made their call: the resource carries one tag per served
    // schedule, each valued with that schedule's OWN group-qualified ARN. The wait watches for
    // that condition rather than for a span.
    let deadline = Instant::now() + PATIENCE;
    loop {
        let tags = listed_tags(&emulator, table, &policy_arn).await;
        let missing: BTreeMap<&String, &String> = expected
            .iter()
            .filter(|(key, value)| tags.get(*key) != Some(*value))
            .collect();
        if missing.is_empty() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {table:?}: expected each served schedule to invoke the universal target with \
             its own ARN; still missing {missing:?}, got {tags:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    // ...and no refused create's call was ever made: the key only its own `Target.Input` named
    // never reaches the resource, however long the check keeps looking.
    let deadline = Instant::now() + QUIET_WINDOW;
    while Instant::now() < deadline {
        let tags = listed_tags(&emulator, table, &policy_arn).await;
        for row in ROWS {
            let case = row.case;
            assert!(
                !tags.contains_key(row.key),
                "case {case:?}: expected the refused create to invoke nothing, so no {:?} tag, \
                 got {tags:?}",
                row.key
            );
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
