// SPDX-License-Identifier: CC0-1.0

//! What a ruleset's RULES are worth on the way into and out of state, and the refusals the
//! ruleset surface words.
//!
//! The rules pinned here:
//!
//! * A rule DataBrew applies row by row is decided by a threshold ("the non-aggregate check
//!   expression will be applied to each row in a specific column. Then the threshold will be
//!   used to determine whether the validation succeeds" — model:
//!   `smithy_query(query="shape", shape="Threshold")`), so a write stores the threshold the
//!   rule will be validated by: the one the request carried, completed with the service's
//!   comparison where the request left a member out, and the all-rows threshold where the
//!   request carried none. An AGGREGATE expression decides on its own and gets none. Every
//!   member of a stored threshold round-trips through `DescribeRuleset`.
//! * Every substitution variable a rule's check expression references has its value in that
//!   rule's own `SubstitutionMap` (model: `smithy_query(query="shape", shape="Rule")` —
//!   "column and value references are substitution variables that should start with the ':'
//!   symbol ... These values are defined in the SubstitutionMap"), so a write carrying a
//!   rule that references a variable it provides no value for is refused 400
//!   `ValidationException` naming that rule and the references left without a value, and
//!   stores nothing.
//! * `ListRulesets` narrows to the rulesets associated with the resource its `TargetArn`
//!   names, so it resolves that dataset first: a target this account holds no dataset under
//!   is refused 404 `ResourceNotFoundException` about the dataset, not answered with an
//!   empty page.
//! * A create that names an existing resource is refused 409 `ConflictException` in the
//!   sentence DataBrew words that resource KIND's refusals in — punctuated the way that
//!   kind's not-found sentence is, so the ruleset sentence ends without a period where the
//!   dataset sentence ends with one.
//!
//! Every case drives the real wire path (`MultiServiceRouter::dispatch` with a restJson1
//! request), so what is asserted is the HTTP status, the error code and the JSON body a
//! client sees.

use serde_json::{json, Value};

use crate::databrew_harness::{create_dataset, label, s3_input, Emulator, Reply, ARN_PREFIX};

/// The ARN of a DataBrew dataset of this account and Region, which is what a ruleset's
/// `TargetArn` carries.
fn dataset_arn(dataset: &str) -> String {
    format!("{ARN_PREFIX}dataset/{dataset}")
}

/// Create the dataset a ruleset is written against.
async fn given_dataset(emulator: &Emulator, name: &str) {
    let created = create_dataset(emulator, name, s3_input("orders.csv")).await;
    assert_eq!(
        created.status, 200,
        "the dataset {name:?} a ruleset targets must be created, got {} {:?}",
        created.status, created.body
    );
}

/// `CreateRuleset`: `POST /rulesets`.
async fn create_ruleset(emulator: &Emulator, name: &str, target: &str, rules: Value) -> Reply {
    emulator
        .call(
            "POST",
            "/rulesets",
            Some(json!({"Name": name, "TargetArn": target, "Rules": rules})),
        )
        .await
}

/// `DescribeRuleset`: `GET /rulesets/{Name}`.
async fn describe_ruleset(emulator: &Emulator, name: &str) -> Reply {
    emulator
        .call("GET", &format!("/rulesets/{}", label(name)), None)
        .await
}

/// `UpdateRuleset`: `PUT /rulesets/{Name}`.
async fn update_ruleset(emulator: &Emulator, name: &str, rules: Value) -> Reply {
    emulator
        .call(
            "PUT",
            &format!("/rulesets/{}", label(name)),
            Some(json!({"Rules": rules})),
        )
        .await
}

/// The threshold the service decides a non-aggregate rule by when the rule supplies none:
/// the whole sample, at or above it (model: `Threshold`, `ThresholdType`, `ThresholdUnit`).
fn all_rows() -> Value {
    json!({"Value": 100.0, "Type": "GREATER_THAN_OR_EQUAL", "Unit": "PERCENTAGE"})
}

/// One row of the threshold table: the threshold a rule carries, if any, and the threshold
/// a read of the stored rule must report.
struct ThresholdCase {
    case: &'static str,
    /// The rule's check expression, which decides whether a threshold applies at all.
    expression: &'static str,
    /// The `Threshold` the write carries, or `None` when it carries none.
    carried: Option<Value>,
    /// The `Threshold` a read must report, or `None` when it must report none.
    expected: Option<Value>,
}

/// The threshold table: the rows differ along whether the expression is aggregate, whether
/// the write carried a threshold at all, and which of the threshold's members it carried.
fn threshold_cases() -> Vec<ThresholdCase> {
    vec![
        ThresholdCase {
            case: "a non-aggregate rule carrying every threshold member",
            expression: ":col1 is_not_missing",
            carried: Some(json!({"Value": 95.5, "Type": "LESS_THAN", "Unit": "COUNT"})),
            expected: Some(json!({"Value": 95.5, "Type": "LESS_THAN", "Unit": "COUNT"})),
        },
        ThresholdCase {
            case: "a non-aggregate rule carrying a threshold value only",
            expression: ":col1 is_not_missing",
            carried: Some(json!({"Value": 42.0})),
            expected: Some(
                json!({"Value": 42.0, "Type": "GREATER_THAN_OR_EQUAL", "Unit": "PERCENTAGE"}),
            ),
        },
        ThresholdCase {
            case: "a non-aggregate rule carrying a value and a unit",
            expression: ":col1 is_not_missing",
            carried: Some(json!({"Value": 7.0, "Unit": "COUNT"})),
            expected: Some(json!({"Value": 7.0, "Type": "GREATER_THAN_OR_EQUAL", "Unit": "COUNT"})),
        },
        ThresholdCase {
            case: "a non-aggregate rule carrying a value and a comparison",
            expression: ":col1 > :val1",
            carried: Some(json!({"Value": 0.0, "Type": "GREATER_THAN"})),
            expected: Some(json!({"Value": 0.0, "Type": "GREATER_THAN", "Unit": "PERCENTAGE"})),
        },
        ThresholdCase {
            case: "a non-aggregate rule carrying no threshold",
            expression: ":col1 > :val1",
            carried: None,
            expected: Some(all_rows()),
        },
        ThresholdCase {
            case: "an aggregate rule carrying no threshold",
            expression: "AGG(COUNT_DISTINCT, :col1) > :val1",
            carried: None,
            expected: None,
        },
        ThresholdCase {
            case: "an aggregate rule carrying one",
            expression: "AGG(SUM, :col1) > :val1",
            carried: Some(json!({"Value": 1.0})),
            expected: Some(json!({"Value": 1.0})),
        },
    ]
}

/// The rule each threshold row writes: the expression, the values it substitutes and the
/// threshold the row carries.
fn threshold_rule(row: &ThresholdCase) -> Value {
    let mut rule = json!({
        "Name": "quality",
        "CheckExpression": row.expression,
        "SubstitutionMap": {":col1": "`amount`", ":val1": "0"},
    });
    if let Some(carried) = &row.carried {
        rule["Threshold"] = carried.clone();
    }
    json!([rule])
}

/// A stored rule reports the threshold it will be validated by: what the write carried,
/// completed with the service's own comparison, and the all-rows threshold for a
/// non-aggregate rule that carried none.
#[tokio::test]
async fn a_stored_rule_reports_the_threshold_it_is_decided_by() {
    let emulator = Emulator::new();
    given_dataset(&emulator, "orders").await;

    for (index, row) in threshold_cases().iter().enumerate() {
        let case = row.case;
        let name = format!("threshold-{index}");
        let created = create_ruleset(
            &emulator,
            &name,
            &dataset_arn("orders"),
            threshold_rule(row),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected CreateRuleset to answer 200, got {} {:?}",
            created.status, created.body
        );

        let described = describe_ruleset(&emulator, &name).await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: expected DescribeRuleset to answer 200, got {} {:?}",
            described.status, described.body
        );
        let served = &described.member("Rules")[0];
        assert_eq!(
            served.get("Threshold"),
            row.expected.as_ref(),
            "case {case:?}: unexpected Threshold, got {served:?}"
        );
        // The read is a report: asking twice answers the same threshold.
        let again = describe_ruleset(&emulator, &name).await;
        assert_eq!(
            again.member("Rules")[0].get("Threshold"),
            row.expected.as_ref(),
            "case {case:?}: a second read must report the same Threshold, got {:?}",
            again.member("Rules")
        );
    }
}

/// An update writes a rule's threshold the same way a create does: the ruleset's whole
/// definition is replaced, so what the update left out is completed by the service and what
/// it carried is kept.
#[tokio::test]
async fn an_update_stores_the_threshold_a_rule_is_decided_by() {
    let emulator = Emulator::new();
    given_dataset(&emulator, "orders").await;
    let name = "updated-threshold";
    assert_eq!(
        create_ruleset(
            &emulator,
            name,
            &dataset_arn("orders"),
            threshold_rule(&threshold_cases()[0]),
        )
        .await
        .status,
        200,
        "the ruleset the updates are applied to must be created"
    );

    for (index, row) in threshold_cases().iter().enumerate() {
        let case = row.case;
        let updated = update_ruleset(&emulator, name, threshold_rule(row)).await;
        assert_eq!(
            updated.status, 200,
            "case {case:?} (update {index}): expected UpdateRuleset to answer 200, got {} {:?}",
            updated.status, updated.body
        );
        let served = &describe_ruleset(&emulator, name).await.member("Rules")[0];
        assert_eq!(
            served.get("Threshold"),
            row.expected.as_ref(),
            "case {case:?} (update {index}): unexpected Threshold, got {served:?}"
        );
    }
}

/// One row of the substitution table: the rules a write carries and what the service
/// answers.
struct SubstitutionCase {
    case: &'static str,
    /// The rules the write carries.
    rules: Value,
    /// The `Message` the write is refused with, or `None` when the write is served.
    refusal: Option<&'static str>,
}

/// The substitution table: the rows differ along how many references an expression makes,
/// how many of them the rule provides values for, which rule of a list is the offending one,
/// and whether the rule provides a map at all.
fn substitution_cases() -> Vec<SubstitutionCase> {
    vec![
        SubstitutionCase {
            case: "every reference has a value",
            rules: json!([{
                "Name": "qty-in-range",
                "CheckExpression": "is_between :val1 and :val2",
                "SubstitutionMap": {":val1": "0", ":val2": "100"},
            }]),
            refusal: None,
        },
        SubstitutionCase {
            case: "an expression that references nothing needs no values",
            rules: json!([{"Name": "always", "CheckExpression": "COUNT > 0"}]),
            refusal: None,
        },
        SubstitutionCase {
            case: "one reference of two has no value",
            rules: json!([{
                "Name": "qty-in-range",
                "CheckExpression": "is_between :val1 and :val2",
                "SubstitutionMap": {":val1": "0"},
            }]),
            refusal: Some(
                "Rule qty-in-range is invalid. Values for the following keys weren't provided: \
                 :val2.",
            ),
        },
        SubstitutionCase {
            case: "two references of three have no value, reported in expression order",
            rules: json!([{
                "Name": "spread",
                "CheckExpression": ":col1 is_between :val1 and :val2",
                "SubstitutionMap": {":col1": "`amount`"},
            }]),
            refusal: Some(
                "Rule spread is invalid. Values for the following keys weren't provided: :val1, \
                 :val2.",
            ),
        },
        SubstitutionCase {
            case: "a rule that provides no values at all",
            rules: json!([{"Name": "bare", "CheckExpression": ":col1 is_not_missing"}]),
            refusal: Some(
                "Rule bare is invalid. Values for the following keys weren't provided: :col1.",
            ),
        },
        SubstitutionCase {
            case: "the offending rule is the second of three",
            rules: json!([
                {
                    "Name": "first",
                    "CheckExpression": ":col1 is_not_missing",
                    "SubstitutionMap": {":col1": "`amount`"},
                },
                {
                    "Name": "second",
                    "CheckExpression": ":col1 > :val1",
                    "SubstitutionMap": {":col1": "`amount`"},
                },
                {
                    "Name": "third",
                    "CheckExpression": ":col1 < :val1",
                    "SubstitutionMap": {":col1": "`amount`", ":val1": "9"},
                },
            ]),
            refusal: Some(
                "Rule second is invalid. Values for the following keys weren't provided: :val1.",
            ),
        },
        SubstitutionCase {
            case: "a reference repeated in the expression is reported once",
            rules: json!([{
                "Name": "repeat",
                "CheckExpression": "is_between :val1 and :val1",
            }]),
            refusal: Some(
                "Rule repeat is invalid. Values for the following keys weren't provided: :val1.",
            ),
        },
        SubstitutionCase {
            case: "an aggregate expression provides its references too",
            rules: json!([{
                "Name": "distinct",
                "CheckExpression": "AGG(COUNT_DISTINCT, :col1) > :val1",
                "SubstitutionMap": {":col1": "`id`", ":val1": "10"},
            }]),
            refusal: None,
        },
        SubstitutionCase {
            case: "an aggregate expression missing a value is refused like any other",
            rules: json!([{
                "Name": "distinct",
                "CheckExpression": "AGG(COUNT_DISTINCT, :col1) > :val1",
                "SubstitutionMap": {":col1": "`id`"},
            }]),
            refusal: Some(
                "Rule distinct is invalid. Values for the following keys weren't provided: :val1.",
            ),
        },
    ]
}

/// A write carrying a rule that references a substitution variable it provides no value for
/// is refused 400 `ValidationException` naming that rule and the references left without a
/// value, and stores nothing.
#[tokio::test]
async fn a_rule_that_references_a_value_it_does_not_provide_is_refused() {
    let emulator = Emulator::new();
    given_dataset(&emulator, "orders").await;

    for (index, row) in substitution_cases().into_iter().enumerate() {
        let SubstitutionCase {
            case,
            rules,
            refusal,
        } = row;
        let name = format!("substitution-{index}");
        let answered = create_ruleset(&emulator, &name, &dataset_arn("orders"), rules).await;
        match refusal {
            None => assert_eq!(
                answered.status, 200,
                "case {case:?}: expected CreateRuleset to answer 200, got {} {:?}",
                answered.status, answered.body
            ),
            Some(message) => {
                assert_eq!(
                    (answered.status, answered.error_type.as_deref()),
                    (400, Some("ValidationException")),
                    "case {case:?}: expected 400 ValidationException, got {} {:?}",
                    answered.status,
                    answered.body
                );
                assert_eq!(
                    answered.error_message(),
                    message,
                    "case {case:?}: unexpected Message, got {:?}",
                    answered.body
                );
                assert_eq!(
                    describe_ruleset(&emulator, &name).await.status,
                    404,
                    "case {case:?}: the refused create must store no ruleset"
                );
            }
        }
    }
}

/// The update is held to the same rule, and a refused update leaves the stored definition
/// as it was.
#[tokio::test]
async fn an_update_carrying_an_unprovided_reference_is_refused_and_changes_nothing() {
    let emulator = Emulator::new();
    given_dataset(&emulator, "orders").await;
    let name = "substitution-update";
    let stored = json!([{
        "Name": "qty-in-range",
        "CheckExpression": "is_between :val1 and :val2",
        "SubstitutionMap": {":val1": "0", ":val2": "100"},
    }]);
    assert_eq!(
        create_ruleset(&emulator, name, &dataset_arn("orders"), stored.clone())
            .await
            .status,
        200,
        "the ruleset the update addresses must be created"
    );

    for (case, rules, refusal) in substitution_cases()
        .into_iter()
        .filter_map(|row| row.refusal.map(|message| (row.case, row.rules, message)))
    {
        let refused = update_ruleset(&emulator, name, rules).await;
        assert_eq!(
            (refused.status, refused.error_type.as_deref()),
            (400, Some("ValidationException")),
            "case {case:?}: expected 400 ValidationException, got {} {:?}",
            refused.status,
            refused.body
        );
        assert_eq!(
            refused.error_message(),
            refusal,
            "case {case:?}: unexpected Message, got {:?}",
            refused.body
        );
        let described = describe_ruleset(&emulator, name).await;
        assert_eq!(
            described.member("Rules")[0].get("Name"),
            Some(&json!("qty-in-range")),
            "case {case:?}: the refused update must leave the stored rules alone, got {:?}",
            described.body["Rules"]
        );
    }
}

/// `ListRulesets` resolves the dataset its `TargetArn` names before it reports anything: a
/// dataset this account holds is listed (empty when it has no rulesets), one it does not
/// hold is refused 404 about that dataset, and a target that is no DataBrew dataset ARN at
/// all is refused 400.
#[tokio::test]
async fn a_listing_resolves_the_dataset_its_target_names() {
    let emulator = Emulator::new();
    for dataset in ["orders", "empty"] {
        given_dataset(&emulator, dataset).await;
    }
    assert_eq!(
        create_ruleset(
            &emulator,
            "orders-quality",
            &dataset_arn("orders"),
            json!([{
                "Name": "qty-in-range",
                "CheckExpression": "is_between :val1 and :val2",
                "SubstitutionMap": {":val1": "0", ":val2": "100"},
            }]),
        )
        .await
        .status,
        200,
        "the ruleset the listing reports must be created"
    );
    // The rows differ along the way the target resolves: a dataset with rulesets, one
    // without, every form of a dataset ARN, a dataset that was never created, one that was
    // deleted, and an ARN that names no DataBrew dataset.
    assert_eq!(
        create_dataset(&emulator, "doomed", s3_input("orders.csv"))
            .await
            .status,
        200,
        "the dataset the listing is refused about must be created before it is deleted"
    );
    assert_eq!(
        emulator.call("DELETE", "/datasets/doomed", None).await.status,
        200,
        "the dataset the listing is refused about must be deleted"
    );

    let served = [
        ("a dataset that holds a ruleset", dataset_arn("orders"), 1),
        // Both resource forms AWS writes name the same dataset, so the colon form of the
        // same dataset's ARN narrows to the same ruleset.
        (
            "the colon form of the same dataset's ARN",
            format!("{ARN_PREFIX}dataset:orders"),
            1,
        ),
        ("a dataset that holds none", dataset_arn("empty"), 0),
    ];
    for (case, target, expected) in served {
        let listed = emulator
            .call("GET", &format!("/rulesets?targetArn={}", label(&target)), None)
            .await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected ListRulesets to answer 200, got {} {:?}",
            listed.status, listed.body
        );
        assert_eq!(
            listed.member("Rulesets").as_array().map(Vec::len),
            Some(expected),
            "case {case:?}: unexpected listing, got {:?}",
            listed.body["Rulesets"]
        );
    }

    let refused = [
        (
            "a dataset nobody created",
            dataset_arn("gone"),
            404,
            "ResourceNotFoundException",
            "Dataset gone was not found".to_string(),
        ),
        (
            "a dataset that was deleted",
            dataset_arn("doomed"),
            404,
            "ResourceNotFoundException",
            "Dataset doomed was not found".to_string(),
        ),
        (
            "the colon form of a missing dataset",
            format!("{ARN_PREFIX}dataset:gone"),
            404,
            "ResourceNotFoundException",
            "Dataset gone was not found".to_string(),
        ),
        (
            "an ARN that names another kind of resource",
            format!("{ARN_PREFIX}ruleset/orders-quality"),
            400,
            "ValidationException",
            "TargetArn must be the Amazon Resource Name of a DataBrew dataset.".to_string(),
        ),
    ];
    for (case, target, status, error_type, message) in refused {
        let answered = emulator
            .call("GET", &format!("/rulesets?targetArn={}", label(&target)), None)
            .await;
        assert_eq!(
            (answered.status, answered.error_type.as_deref()),
            (status, Some(error_type)),
            "case {case:?}: expected {status} {error_type}, got {} {:?}",
            answered.status,
            answered.body
        );
        assert_eq!(
            answered.error_message(),
            message,
            "case {case:?}: unexpected Message, got {:?}",
            answered.body
        );
    }

    // The narrowing is still a report: the listing with no target serves every ruleset.
    let all = emulator.call("GET", "/rulesets", None).await;
    assert_eq!(
        all.member("Rulesets").as_array().map(Vec::len),
        Some(1),
        "a listing that names no target must serve every ruleset, got {:?}",
        all.body["Rulesets"]
    );
}

/// A create that names a resource this account already holds is refused 409
/// `ConflictException` in the sentence DataBrew words that KIND's refusals in: punctuated
/// the way that kind's not-found sentence is, so the ruleset sentence ends without a
/// terminating period and the dataset sentence ends with one.
#[tokio::test]
async fn an_already_existing_name_is_refused_in_that_kinds_own_sentence() {
    let emulator = Emulator::new();
    given_dataset(&emulator, "orders").await;
    let rules = json!([{
        "Name": "qty-in-range",
        "CheckExpression": "is_between :val1 and :val2",
        "SubstitutionMap": {":val1": "0", ":val2": "100"},
    }]);
    assert_eq!(
        create_ruleset(&emulator, "quality", &dataset_arn("orders"), rules.clone())
            .await
            .status,
        200,
        "the ruleset the second create conflicts with must be created"
    );

    // One row per resource kind whose create a name can conflict with, so the punctuation
    // asserted here is the kind's rather than one operation's.
    let conflicts = [
        (
            "a ruleset, whose sentence ends without a period",
            create_ruleset(&emulator, "quality", &dataset_arn("orders"), rules).await,
            "Ruleset quality already exists",
        ),
        (
            "a dataset, whose sentence ends with one",
            create_dataset(&emulator, "orders", s3_input("orders.csv")).await,
            "Dataset orders already exists.",
        ),
    ];
    for (case, refused, message) in conflicts {
        assert_eq!(
            (refused.status, refused.error_type.as_deref()),
            (409, Some("ConflictException")),
            "case {case:?}: expected 409 ConflictException, got {} {:?}",
            refused.status,
            refused.body
        );
        assert_eq!(
            refused.error_message(),
            message,
            "case {case:?}: unexpected Message, got {:?}",
            refused.body
        );
    }

    // The ruleset's own not-found sentence is punctuated the same way, which is what makes
    // the two a property of the kind rather than of the operation.
    let missing = describe_ruleset(&emulator, "nobody").await;
    assert_eq!(
        (missing.status, missing.error_message().as_str()),
        (404, "Ruleset nobody wasn't found"),
        "a missing ruleset must be refused in the ruleset sentence, got {:?}",
        missing.body
    );
}
