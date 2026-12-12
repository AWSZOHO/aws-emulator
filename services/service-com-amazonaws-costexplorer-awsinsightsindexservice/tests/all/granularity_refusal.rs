// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for how Cost Explorer words a request it refuses at its boundary —
//! before any handler runs — and for the two refusals its handlers share with it.
//!
//! The service answers one of two sentences for such a request: the generic constraint
//! report ("1 validation error detected: Value '<value>' at '<member>' failed to satisfy
//! constraint: …"), which is what nearly every member takes, or its own sentence for the few
//! members whose rule it explains in its own words. Each test below pins which of the two a
//! class of member takes, over a table of inputs spanning that class.
//!
//! Every test drives the service over its real wire protocol through the shared
//! [`crate::harness`].

use serde_json::{json, Value};
use service_com_amazonaws_costexplorer_awsinsightsindexservice::service::{
    missing_time_period_end_refusal, BILLING_VIEW_ARN_REFUSAL, GROUP_DEFINITION_TYPE_REFUSAL,
    MISSING_METRICS_REFUSAL, MISSING_TIME_PERIOD_REFUSAL, TAG_CHARACTER_SET_REFUSAL,
};
use service_com_amazonaws_costexplorer_awsinsightsindexservice::state::{
    invalid_next_token_refusal, invalid_time_period_date,
};

use crate::harness::{error_code, error_message, Emulator};

/// Every operation whose input carries a `Granularity` member, from the model
/// (`smithy_query(query="digest")` — the `Granularity` member of
/// `GetCostAndUsageRequest`, `GetCostAndUsageWithResourcesRequest`,
/// `GetApproximateUsageRecordsRequest`, `GetCostForecastRequest`,
/// `GetUsageForecastRequest`, `GetReservationCoverageRequest`,
/// `GetReservationUtilizationRequest`, `GetSavingsPlansCoverageRequest`,
/// `GetSavingsPlansUtilizationRequest`). It is required on the first five and optional on
/// the rest.
const OPERATIONS_WITH_GRANULARITY: &[&str] = &[
    "GetCostAndUsage",
    "GetCostAndUsageWithResources",
    "GetApproximateUsageRecords",
    "GetCostForecast",
    "GetUsageForecast",
    "GetReservationCoverage",
    "GetReservationUtilization",
    "GetSavingsPlansCoverage",
    "GetSavingsPlansUtilization",
];

/// The modelled `Granularity` value set (`smithy_query(query="shape",
/// shape="Granularity")`).
const GRANULARITY_ENUM: &[&str] = &["DAILY", "MONTHLY", "HOURLY"];

/// The modelled `LookbackPeriodInDays` value set (`smithy_query(query="shape",
/// shape="LookbackPeriodInDays")`).
const LOOKBACK_PERIOD_ENUM: &[&str] = &["SEVEN_DAYS", "THIRTY_DAYS", "SIXTY_DAYS"];

/// A valid `TimePeriod` — the one member every operation below either requires or
/// accepts, kept valid so the member under test is the only thing being tested.
fn time_period() -> Value {
    json!({"Start": "2024-01-01", "End": "2024-02-01"})
}

/// A request body for `operation` whose every member other than `Granularity` is valid,
/// with `Granularity` set when one is given.
fn request(operation: &str, granularity: Option<&str>) -> Value {
    let mut body = match operation {
        // `TimePeriod` and `Metrics` are the other required members.
        "GetCostAndUsage" => json!({
            "TimePeriod": time_period(),
            "Metrics": ["UnblendedCost"],
        }),
        // `Filter` is required here, and is an `Expression`.
        "GetCostAndUsageWithResources" => json!({
            "TimePeriod": time_period(),
            "Filter": {"Dimensions": {"Key": "SERVICE", "Values": ["Amazon Simple Storage Service"]}},
        }),
        // `ApproximationDimension` is required and targets its own enum
        // (SERVICE, RESOURCE); no `TimePeriod` member exists on this input.
        "GetApproximateUsageRecords" => json!({"ApproximationDimension": "SERVICE"}),
        // `Metric` is required and targets the `Metric` enum.
        "GetCostForecast" | "GetUsageForecast" => json!({
            "TimePeriod": time_period(),
            "Metric": "UNBLENDED_COST",
        }),
        // `TimePeriod` is the only other required member.
        "GetReservationCoverage"
        | "GetReservationUtilization"
        | "GetSavingsPlansCoverage"
        | "GetSavingsPlansUtilization" => json!({"TimePeriod": time_period()}),
        other => panic!("no request body is defined for {other}"),
    };
    if let Some(granularity) = granularity {
        body["Granularity"] = json!(granularity);
    }
    body
}

/// The generic constraint report the framework renders for one violation: the clause names
/// the rejected value, the member path, and the requirement the value failed.
fn one_violation_report(value: &str, path: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{path}' failed to satisfy \
         constraint: {requirement}"
    )
}

/// The requirement clause an out-of-set enum value fails, with the value set stated in the
/// order the SERVICE reports it — which for `Granularity` is not the model's declaration
/// order.
fn enum_requirement(value_set: &[&str]) -> String {
    format!(
        "Member must satisfy enum value set: [{}]",
        value_set.join(", ")
    )
}

/// RULE: a value outside the modelled `Granularity` enum is refused 400
/// `ValidationException` with the GENERIC constraint report — the rejected value, the
/// member path and the enum's value set, stated in the order the service reports that enum
/// in — and not with a sentence of the service's own.
///
/// The table spans the class twice over: along the operation (every input that carries a
/// `Granularity`, required or optional) and along the rejected value (a plausible period
/// name, a wrong case, a near miss, the empty string, a padded admissible value, a
/// lower-cased one and a non-word).
#[tokio::test]
async fn an_unsupported_granularity_takes_the_generic_constraint_report() {
    let rejected = [
        ("a plausible period the service does not support", "WEEKLY"),
        ("another unsupported period", "ANNUAL"),
        ("an admissible value in the wrong case", "daily"),
        ("a near miss on an admissible value", "MONTHLYS"),
        ("the empty string", ""),
        ("an admissible value with surrounding whitespace", " HOURLY "),
        ("a non-word", "!"),
    ];
    // The order the service states the `Granularity` value set in, from its recorded
    // refusals; the SET is the modelled one, checked in the crate's own unit tests.
    let stated = enum_requirement(&["MONTHLY", "HOURLY", "DAILY"]);

    let emulator = Emulator::start();
    for operation in OPERATIONS_WITH_GRANULARITY {
        for (label, granularity) in &rejected {
            let (status, body) = emulator
                .call(operation, &request(operation, Some(granularity)))
                .await;
            let message = error_message(&body);
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "ValidationException"),
                "case {label:?} ({operation} Granularity={granularity:?}): expected a 400 \
                 ValidationException, got {status}: {body}"
            );
            assert_eq!(
                message,
                one_violation_report(granularity, "granularity", &stated),
                "case {label:?} ({operation} Granularity={granularity:?}): expected the \
                 generic constraint report, got {message:?}"
            );
        }
    }
}

/// RULE (the other half): every value the modelled enum carries is admitted at the
/// boundary, for every operation taking the member — so is an absent `Granularity` on the
/// operations whose model leaves it optional. Whatever those requests are answered with,
/// it is never an enum-set refusal.
#[tokio::test]
async fn every_modelled_granularity_passes_the_boundary() {
    let emulator = Emulator::start();
    for operation in OPERATIONS_WITH_GRANULARITY {
        for granularity in GRANULARITY_ENUM {
            let (status, body) = emulator
                .call(operation, &request(operation, Some(granularity)))
                .await;
            let message = error_message(&body);
            assert!(
                !message.contains("enum value set"),
                "case {operation:?} (Granularity={granularity:?}): a modelled granularity \
                 must not fail the enum-set validator, got {status}: {body}"
            );
        }

        // `GetCostAndUsage`, `GetCostAndUsageWithResources`,
        // `GetApproximateUsageRecords`, `GetCostForecast` and `GetUsageForecast` require
        // the member, so an absent one is the framework's missing-member refusal there —
        // a different rule. Everywhere else absence is admissible.
        let required = matches!(
            *operation,
            "GetCostAndUsage"
                | "GetCostAndUsageWithResources"
                | "GetApproximateUsageRecords"
                | "GetCostForecast"
                | "GetUsageForecast"
        );
        if !required {
            let (status, body) = emulator.call(operation, &request(operation, None)).await;
            let message = error_message(&body);
            assert!(
                !message.contains("granularity"),
                "case {operation:?} (Granularity absent): an optional granularity must not \
                 be refused, got {status}: {body}"
            );
        }
    }
}

/// RULE: a request that selects no cost and usage metrics — the required metric list absent
/// — is refused 400 `ValidationException` with the service's own fixed sentence, which
/// names neither the member path nor anything else from the request.
///
/// The table spans the class along the rest of the request: the sentence is the same
/// whatever granularity and whatever period the request carries, and whether the member is
/// omitted or sent as null.
#[tokio::test]
async fn a_request_selecting_no_metrics_takes_the_services_own_sentence() {
    let cases = [
        (
            "the member omitted, on a daily report",
            json!({"TimePeriod": time_period(), "Granularity": "DAILY"}),
        ),
        (
            "the member omitted, on a monthly report of another period",
            json!({
                "TimePeriod": {"Start": "2023-07-01", "End": "2023-08-01"},
                "Granularity": "MONTHLY",
            }),
        ),
        (
            "the member omitted beside a group-by",
            json!({
                "TimePeriod": time_period(),
                "Granularity": "MONTHLY",
                "GroupBy": [{"Type": "DIMENSION", "Key": "SERVICE"}],
            }),
        ),
        (
            "the member omitted, on an hourly report",
            json!({"TimePeriod": time_period(), "Granularity": "HOURLY"}),
        ),
    ];

    let emulator = Emulator::start();
    for (label, body) in cases {
        let (status, answered) = emulator.call("GetCostAndUsage", &body).await;
        let message = error_message(&answered);
        assert_eq!(
            (status, error_code(&answered).as_str(), message.as_str()),
            (400, "ValidationException", MISSING_METRICS_REFUSAL),
            "case {label:?}: got {status}: {answered}"
        );
    }

    // The other half: a metric list that is present passes the boundary, so this sentence
    // belongs to its absence alone.
    let (_, answered) = emulator
        .call("GetCostAndUsage", &request("GetCostAndUsage", Some("DAILY")))
        .await;
    let message = error_message(&answered);
    assert_ne!(
        message, MISSING_METRICS_REFUSAL,
        "case \"a request that does select metrics\": got {answered}"
    );
}

/// RULE: a value outside the modelled `LookbackPeriodInDays` enum is refused 400
/// `ValidationException` with the service's own sentence, which names the member as the
/// model spells it and lists the values it supports.
///
/// The table spans the rejected value (a plausible period the enum does not carry, a
/// lower-cased admissible value, a near miss, the empty string) and, in the other
/// direction, every value the enum does carry.
#[tokio::test]
async fn an_unsupported_lookback_period_names_the_member_and_its_supported_values() {
    let expected = format!(
        "Invalid LookbackPeriodInDays. Supported value(s): {}",
        LOOKBACK_PERIOD_ENUM.join(", ")
    );
    let rejected = [
        ("a plausible period the enum does not carry", "NINETY_DAYS"),
        ("an admissible value in the wrong case", "seven_days"),
        ("a near miss on an admissible value", "THIRTY_DAY"),
        ("the empty string", ""),
    ];

    let emulator = Emulator::start();
    for (label, lookback) in rejected {
        let (status, body) = emulator
            .call(
                "GetReservationPurchaseRecommendation",
                &json!({"Service": "Amazon Elastic Compute Cloud - Compute",
                        "LookbackPeriodInDays": lookback}),
            )
            .await;
        let message = error_message(&body);
        assert_eq!(
            (status, error_code(&body).as_str(), message.as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {label:?} (LookbackPeriodInDays={lookback:?}): got {status}: {body}"
        );
    }

    for lookback in LOOKBACK_PERIOD_ENUM {
        let (status, body) = emulator
            .call(
                "GetReservationPurchaseRecommendation",
                &json!({"Service": "Amazon Elastic Compute Cloud - Compute",
                        "LookbackPeriodInDays": lookback}),
            )
            .await;
        let message = error_message(&body);
        assert_ne!(
            message,
            expected.as_str(),
            "case {lookback:?}: a modelled lookback period must not be refused as \
             unsupported, got {status}: {body}"
        );
    }
}

/// RULE: a resource tag key or value holding a character the tagging surface does not admit
/// is refused 400 `ValidationException` with the service's own sentence naming the
/// characters a tag may hold — the same sentence wherever the tag reached the service from,
/// because the rule belongs to the tag shapes rather than to one operation's member.
///
/// The table spans the member the tag arrived in (a key of the key list `UntagResource`
/// takes, the key and the value of a tag pair, and a tag on a create) and the offending
/// character (punctuation outside the set, a control character, and one outside the ASCII
/// range that is not a letter).
#[tokio::test]
async fn a_tag_outside_the_admissible_character_set_takes_the_tag_sentence() {
    // An ARN of the right shape for the tagging surface; no resource is created, because
    // the refusal under test happens before any handler resolves it.
    let arn = "arn:aws:ce::000000000000:anomalymonitor/11111111-2222-3333-4444-555555555555";
    let rejected = [
        ("punctuation outside the set", "probe#key"),
        ("a percent sign", "spend%"),
        ("a tab, which is not a space separator", "two\twords"),
        ("a currency sign", "cost€"),
    ];

    let emulator = Emulator::start();
    for (label, bad) in rejected {
        let cases = [
            (
                "UntagResource's key list",
                "UntagResource",
                json!({"ResourceArn": arn, "ResourceTagKeys": ["Team", bad]}),
            ),
            (
                "a tag pair's key",
                "TagResource",
                json!({"ResourceArn": arn, "ResourceTags": [{"Key": bad, "Value": "finance"}]}),
            ),
            (
                "a tag pair's value",
                "TagResource",
                json!({"ResourceArn": arn, "ResourceTags": [{"Key": "Team", "Value": bad}]}),
            ),
            (
                "a tag seeded by a create",
                "CreateAnomalyMonitor",
                json!({
                    "AnomalyMonitor": {"MonitorName": "probe", "MonitorType": "DIMENSIONAL",
                                       "MonitorDimension": "SERVICE"},
                    "ResourceTags": [{"Key": "Team", "Value": bad}],
                }),
            ),
        ];
        for (member, operation, body) in cases {
            let (status, answered) = emulator.call(operation, &body).await;
            let message = error_message(&answered);
            assert_eq!(
                (status, error_code(&answered).as_str(), message.as_str()),
                (400, "ValidationException", TAG_CHARACTER_SET_REFUSAL),
                "case {label:?} in {member:?} ({operation}): got {status}: {answered}"
            );
        }
    }

    // The other half: a tag holding only admissible characters — a letter outside ASCII, a
    // digit, a space and each special character the sentence names — passes the boundary,
    // so the sentence belongs to the character set and not to tagging as such.
    for admitted in ["Ünï_code", "cost center 42", "_.:/=+-@"] {
        let (status, answered) = emulator
            .call(
                "UntagResource",
                &json!({"ResourceArn": arn, "ResourceTagKeys": [admitted]}),
            )
            .await;
        let message = error_message(&answered);
        assert_ne!(
            message, TAG_CHARACTER_SET_REFUSAL,
            "case {admitted:?}: an admissible tag key must not be refused, got \
             {status}: {answered}"
        );
    }
}

/// RULE: a time-period member the service cannot read as a `yyyy-MM-dd` date is refused 400
/// `ValidationException` with the service's own sentence, which names the member's role in
/// the period and the date format it accepts — whether the value is rejected at the
/// boundary (it is not of that form) or by the read itself (it is of that form and names no
/// day on the calendar).
///
/// The table spans the member (a period's start and its end), the operation whose period it
/// is, and the form of the unreadable value (another date order, slashes, a month name, a
/// timestamp that is not the modelled date-time form).
#[tokio::test]
async fn an_unreadable_time_period_date_takes_the_services_own_sentence() {
    let unreadable = [
        ("a date written with slashes", "2019/01/01"),
        ("a day-first date", "01-01-2019"),
        ("a month name", "01-Jan-2019"),
        (
            "a timestamp that is not the modelled form",
            "2019-01-01 00:00:00",
        ),
    ];

    let emulator = Emulator::start();
    for (label, value) in unreadable {
        for operation in ["GetTags", "GetCostCategories", "GetCostAndUsage"] {
            for (role, period) in [
                ("Start", json!({"Start": value, "End": "2024-02-01"})),
                ("End", json!({"Start": "2024-01-01", "End": value})),
            ] {
                let mut body = json!({"TimePeriod": period});
                if operation == "GetCostAndUsage" {
                    body["Granularity"] = json!("MONTHLY");
                    body["Metrics"] = json!(["UnblendedCost"]);
                }
                let (status, answered) = emulator.call(operation, &body).await;
                let message = error_message(&answered);
                assert_eq!(
                    (status, error_code(&answered).as_str(), message.as_str()),
                    (
                        400,
                        "ValidationException",
                        invalid_time_period_date(role).as_str()
                    ),
                    "case {label:?} ({operation} {role}={value:?}): got {status}: {answered}"
                );
            }
        }
    }

    // A value the modelled pattern ADMITS and the calendar does not is the same refusal,
    // answered by the read rather than at the boundary — so the two cannot be told apart by
    // a caller. Asserted on a read that is implemented, which is where the calendar is
    // consulted.
    for (role, period) in [
        ("Start", json!({"Start": "2026-02-30", "End": "2026-03-01"})),
        ("End", json!({"Start": "2026-03-01", "End": "2026-04-31"})),
    ] {
        let (status, answered) = emulator
            .call("GetCostCategories", &json!({"TimePeriod": period}))
            .await;
        let message = error_message(&answered);
        assert_eq!(
            (status, error_code(&answered).as_str(), message.as_str()),
            (
                400,
                "ValidationException",
                invalid_time_period_date(role).as_str()
            ),
            "case \"a date no calendar has\" ({role}): got {status}: {answered}"
        );
    }

    // The other half: both forms `YearMonthDay` admits — a bare date and a date-time — are
    // read, so neither is refused as unreadable.
    for (label, period) in [
        ("two bare dates", json!({"Start": "2024-01-01", "End": "2024-02-01"})),
        (
            "two date-times",
            json!({"Start": "2024-01-01T00:00:00Z", "End": "2024-01-02T00:00:00Z"}),
        ),
    ] {
        let (status, answered) = emulator
            .call("GetCostCategories", &json!({"TimePeriod": period}))
            .await;
        let message = error_message(&answered);
        for role in ["Start", "End"] {
            assert_ne!(
                message,
                invalid_time_period_date(role),
                "case {label:?}: an admissible period must not be refused, got \
                 {status}: {answered}"
            );
        }
    }
}

/// RULE: a pagination token this service never issued is refused with the service's own
/// sentence naming the REQUEST MEMBER that carried it — the member the caller has to drop —
/// and nothing of the token.
///
/// The table spans the reads that page (over both member names the model uses, and both the
/// modelled `InvalidNextTokenException` and the validation channel of a read that models no
/// token failure) and the unreadable token (not a cursor at all, and not even hex).
#[tokio::test]
async fn an_unissued_pagination_token_names_the_member_that_carried_it() {
    let reads = [
        (
            "a cost category report",
            "GetCostCategories",
            "NextPageToken",
            "InvalidNextTokenException",
        ),
        (
            "an anomaly monitor read",
            "GetAnomalyMonitors",
            "NextPageToken",
            "InvalidNextTokenException",
        ),
        (
            "an anomaly subscription read",
            "GetAnomalySubscriptions",
            "NextPageToken",
            "InvalidNextTokenException",
        ),
        (
            "a cost category list",
            "ListCostCategoryDefinitions",
            "NextToken",
            "ValidationException",
        ),
    ];

    let emulator = Emulator::start();
    for (label, operation, member, code) in reads {
        for (form, token) in [
            ("a token that is not this service's cursor", "not-a-token"),
            ("a token that is not even hex", "zzzz"),
        ] {
            let mut body = json!({member: token});
            if operation == "GetCostCategories" {
                body["TimePeriod"] = time_period();
            }
            let (status, answered) = emulator.call(operation, &body).await;
            let message = error_message(&answered);
            assert_eq!(
                (status, error_code(&answered).as_str(), message.as_str()),
                (400, code, invalid_next_token_refusal(member).as_str()),
                "case {label:?} ({form}, {member}={token:?}): got {status}: {answered}"
            );
        }
    }
}

/// RULE: a request that names no time period — the whole member absent, or the period
/// present and missing one of its two ends — is refused 400 `ValidationException` with the
/// service's own sentence, which names the period (or the end) in the service's own words
/// rather than as a member path.
///
/// The table spans the operation whose period it is and which part is absent.
#[tokio::test]
async fn a_request_naming_no_time_period_takes_the_services_own_sentence() {
    let emulator = Emulator::start();
    for operation in ["GetTags", "GetCostCategories", "GetCostAndUsage"] {
        // Everything the operation requires other than the period, so the period is the
        // only thing under test.
        let rest = match operation {
            "GetCostAndUsage" => json!({"Granularity": "MONTHLY", "Metrics": ["UnblendedCost"]}),
            _ => json!({}),
        };
        let cases = [
            (
                "the whole period absent",
                json!({}),
                MISSING_TIME_PERIOD_REFUSAL.to_string(),
            ),
            (
                "the period present without its start",
                json!({"TimePeriod": {"End": "2024-02-01"}}),
                missing_time_period_end_refusal("Start"),
            ),
            (
                "the period present without its end",
                json!({"TimePeriod": {"Start": "2024-01-01"}}),
                missing_time_period_end_refusal("End"),
            ),
        ];
        for (label, period, expected) in cases {
            let mut body = rest.clone();
            if let Some(given) = period.get("TimePeriod") {
                body["TimePeriod"] = given.clone();
            }
            let (status, answered) = emulator.call(operation, &body).await;
            let message = error_message(&answered);
            assert_eq!(
                (status, error_code(&answered).as_str(), message.as_str()),
                (400, "ValidationException", expected.as_str()),
                "case {label:?} ({operation}): got {status}: {answered}"
            );
        }
    }
}

/// RULE: a group definition whose `Type` is outside the modelled `GroupDefinitionType` enum
/// is refused 400 `ValidationException` with the service's own fixed sentence, which names
/// neither the rejected type, nor the group's position in the request, nor the admissible
/// types.
///
/// The table spans the rejected type and the position of the offending group in the list,
/// and the other direction checks every modelled type is admitted.
#[tokio::test]
async fn a_group_definition_type_outside_the_enum_takes_the_services_own_sentence() {
    /// The modelled `GroupDefinitionType` value set (`smithy_query(query="shape",
    /// shape="GroupDefinitionType")`).
    const GROUP_DEFINITION_TYPE_ENUM: &[&str] =
        &["DIMENSION", "TAG", "COST_CATEGORY", "PRODUCT_ATTRIBUTE"];

    let emulator = Emulator::start();
    for (label, group_type) in [
        ("a type the enum does not carry", "NOT_A_GROUP_TYPE"),
        ("an admissible type in the wrong case", "dimension"),
        ("the empty string", ""),
    ] {
        for (position, groups) in [
            (
                "the first group",
                json!([{"Type": group_type, "Key": "SERVICE"}]),
            ),
            (
                "the second group",
                json!([
                    {"Type": "DIMENSION", "Key": "SERVICE"},
                    {"Type": group_type, "Key": "REGION"},
                ]),
            ),
        ] {
            let (status, answered) = emulator
                .call(
                    "GetCostAndUsage",
                    &json!({
                        "TimePeriod": time_period(),
                        "Granularity": "MONTHLY",
                        "Metrics": ["UnblendedCost"],
                        "GroupBy": groups,
                    }),
                )
                .await;
            let message = error_message(&answered);
            assert_eq!(
                (status, error_code(&answered).as_str(), message.as_str()),
                (400, "ValidationException", GROUP_DEFINITION_TYPE_REFUSAL),
                "case {label:?} ({position}, Type={group_type:?}): got {status}: {answered}"
            );
        }
    }

    for group_type in GROUP_DEFINITION_TYPE_ENUM {
        let (status, answered) = emulator
            .call(
                "GetCostAndUsage",
                &json!({
                    "TimePeriod": time_period(),
                    "Granularity": "MONTHLY",
                    "Metrics": ["UnblendedCost"],
                    "GroupBy": [{"Type": group_type, "Key": "SERVICE"}],
                }),
            )
            .await;
        let message = error_message(&answered);
        assert_ne!(
            message, GROUP_DEFINITION_TYPE_REFUSAL,
            "case {group_type:?}: a modelled group definition type must not be refused, got \
             {status}: {answered}"
        );
    }
}

/// RULE: a recommendation request's `PageSize` outside the range its modelled shape declares
/// is refused 400 `ValidationException` with the service's own sentence, which states the
/// WHOLE inclusive range whichever bound the value fell outside.
///
/// The rows are one past each published bound of `RecommendationsPageSize` (range 0..6000)
/// and a value far outside it; each published bound itself must be admitted.
#[tokio::test]
async fn a_page_size_outside_the_published_range_states_the_whole_range() {
    let expected = "PageSize should be between 0 and 6000 inclusive";
    let emulator = Emulator::start();

    for (label, page_size) in [
        ("one below the lower bound", -1),
        ("one above the upper bound", 6001),
        ("far above the upper bound", 1_000_000),
    ] {
        let (status, answered) = emulator
            .call(
                "GetReservationPurchaseRecommendation",
                &json!({"Service": "Amazon Elastic Compute Cloud - Compute",
                        "PageSize": page_size}),
            )
            .await;
        let message = error_message(&answered);
        assert_eq!(
            (status, error_code(&answered).as_str(), message.as_str()),
            (400, "ValidationException", expected),
            "case {label:?} (PageSize={page_size}): got {status}: {answered}"
        );
    }

    for (label, page_size) in [("the lower bound", 0), ("the upper bound", 6000)] {
        let (status, answered) = emulator
            .call(
                "GetReservationPurchaseRecommendation",
                &json!({"Service": "Amazon Elastic Compute Cloud - Compute",
                        "PageSize": page_size}),
            )
            .await;
        let message = error_message(&answered);
        assert_ne!(
            message, expected,
            "case {label:?} (PageSize={page_size}): a published bound must be admitted, got \
             {status}: {answered}"
        );
    }
}

/// RULE: a `BillingViewArn` that is not an ARN of the billing view kind is refused 400
/// `ValidationException` with the service's own fixed sentence, which states what kind of
/// ARN the member takes and carries neither the rejected ARN nor the pattern it failed.
///
/// The table spans the operation the member belongs to and the form of the rejected value
/// (not an ARN at all, an ARN of another service's resource, and one naming a billing view
/// without an account id); an ARN of the right kind is admitted.
#[tokio::test]
async fn a_billing_view_arn_of_the_wrong_kind_takes_the_services_own_sentence() {
    let rejected = [
        ("a value that is not an ARN", "not-a-billing-view-arn"),
        (
            "an ARN of another service's resource",
            "arn:aws:ce::000000000000:anomalymonitor/11111111-2222-3333-4444-555555555555",
        ),
        (
            "a billing view ARN with no account id",
            "arn:aws:billing:::billingview/primary",
        ),
    ];

    let emulator = Emulator::start();
    for operation in ["GetTags", "GetCostCategories", "GetCostAndUsage"] {
        for (label, arn) in rejected {
            let mut body = json!({"TimePeriod": time_period(), "BillingViewArn": arn});
            if operation == "GetCostAndUsage" {
                body["Granularity"] = json!("MONTHLY");
                body["Metrics"] = json!(["UnblendedCost"]);
            }
            let (status, answered) = emulator.call(operation, &body).await;
            let message = error_message(&answered);
            assert_eq!(
                (status, error_code(&answered).as_str(), message.as_str()),
                (400, "ValidationException", BILLING_VIEW_ARN_REFUSAL),
                "case {label:?} ({operation} BillingViewArn={arn:?}): got {status}: {answered}"
            );
        }
    }

    let (status, answered) = emulator
        .call(
            "GetCostCategories",
            &json!({
                "TimePeriod": time_period(),
                "BillingViewArn": "arn:aws:billing::000000000000:billingview/primary",
            }),
        )
        .await;
    let message = error_message(&answered);
    assert_ne!(
        message, BILLING_VIEW_ARN_REFUSAL,
        "case \"an ARN of the billing view kind\": it must be admitted, got {status}: {answered}"
    );
}
