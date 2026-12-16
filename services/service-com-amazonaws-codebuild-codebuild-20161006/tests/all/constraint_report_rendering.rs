// SPDX-License-Identifier: CC0-1.0

//! Cover for HOW CodeBuild renders the constraint report it refuses a request with, driven
//! over the wire the router serves: `POST /` with
//! `X-Amz-Target: CodeBuild_20161006.<Operation>` on awsJson1_1.
//!
//! The frame itself is fixed — `1 validation error detected: Value <value clause> at
//! '<member path>' failed to satisfy constraint: <requirement>` — and two things about it are
//! the rules under test, each asserted over a table spanning its class rather than over the
//! one member a recording exercises:
//!
//! * WHETHER a value clause appears. A clause stated at a member whose value this service does
//!   not DISCLOSE — the policy document a resource is shared under, a tag's key and its value —
//!   names the member and the requirement and states no value at all, and so does a clause
//!   about a COLLECTION all the walk could do is count. The clause about a collection whose
//!   elements the request can be quoted from states that collection, and every other member's
//!   clause states the value the request carried.
//! * WHERE the clause is stated. A constraint one SCALAR ELEMENT of a list broke is reported
//!   once at the LIST member — quoting the list the request carried and nesting the whole
//!   constraint set the element shape declares inside `Member must satisfy constraint: [ … ]`
//!   — rather than at a position of that list, which may name an element the list does not
//!   hold.

use serde_json::{json, Value};
use service_com_amazonaws_codebuild_codebuild_20161006::state;

use super::identifier_shape_refusals::message;
use super::project_build_lifecycle::{
    batch_enabled, call, create_project, emulator, error_type, REGION,
};
use smithy_server_runtime::MultiServiceRouter;

/// The frame every constraint report of this service opens with, for one broken rule.
const ONE_VIOLATION: &str = "1 validation error detected: ";

/// Call `operation` with `body` and hand back the message of the 400 `InvalidInputException`
/// it earns.
async fn refused(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: Value,
) -> String {
    let (status, answer) = call(router, operation, body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400 from {operation}, got {status} with {answer}"
    );
    assert_eq!(
        error_type(&answer),
        "InvalidInputException",
        "case {case:?}: expected InvalidInputException from {operation}, got {answer}"
    );
    message(&answer)
}

/// A string of `length` copies of `character`, for a value past a modelled ceiling.
fn text_of(character: char, length: usize) -> String {
    std::iter::repeat_n(character, length).collect()
}

/// An `UpdateReportGroup` request carrying `tags` for a report group of this account.
///
/// The ARN is well formed, so the refusal under test is the one the tags earn: a value that
/// addresses no report group is refused for that instead, whatever else the request carries.
fn tagged(tags: Value) -> Value {
    json!({
        "arn": state::report_group_arn(REGION, "report-tag-bounds"),
        "tags": tags,
    })
}

/// RULE: a clause stated at a member whose value this service does not DISCLOSE — the policy
/// document a resource is shared under, a tag's key and its value — states no value at all,
/// while every other member's clause states the value the request carried and a clause about a
/// collection quotes the collection the request carried.
///
/// The rows span the class: both bounds of the model's `@length` on a withheld member, both
/// members of the tag a list element carries, the offending element's own index, and — as the
/// other side of the rule — a member of the same type that is NOT withheld, an absent member
/// and a numeric `@range`.
#[tokio::test]
async fn a_clause_states_no_value_for_a_member_this_service_does_not_disclose() {
    let router = emulator();

    /// The longest a tag's key may be (`smithy_query(query="shape",shape="Tag")`, whose
    /// `key` is `@length(min: 1, max: 127)`).
    const KEY_CEILING: usize = 127;
    /// The longest a tag's value may be (the same shape's `value`, `@length(min: 0,
    /// max: 255)`).
    const VALUE_CEILING: usize = 255;

    // (case, operation, body, the clause expected after the frame)
    let rows: [(&str, &str, Value, String); 7] = [
        (
            "a policy document under its floor",
            "PutResourcePolicy",
            json!({
                "policy": "",
                "resourceArn": state::project_arn(REGION, "policy-target"),
            }),
            "Value at 'policy' failed to satisfy constraint: Member must have length greater \
             than or equal to 1"
                .to_string(),
        ),
        (
            "a tag key past its ceiling",
            "UpdateReportGroup",
            tagged(json!([{"key": text_of('k', KEY_CEILING + 1), "value": "held"}])),
            format!(
                "Value at 'tags.1.member.key' failed to satisfy constraint: Member must have \
                 length less than or equal to {KEY_CEILING}"
            ),
        ),
        (
            "a tag key under its floor",
            "UpdateReportGroup",
            tagged(json!([{"key": "", "value": "held"}])),
            "Value at 'tags.1.member.key' failed to satisfy constraint: Member must have \
             length greater than or equal to 1"
                .to_string(),
        ),
        (
            "a tag VALUE past its ceiling, on the second element",
            "UpdateReportGroup",
            tagged(json!([
                {"key": "held", "value": "held"},
                {"key": "held", "value": text_of('v', VALUE_CEILING + 1)},
            ])),
            format!(
                "Value at 'tags.2.member.value' failed to satisfy constraint: Member must \
                 have length less than or equal to {VALUE_CEILING}"
            ),
        ),
        (
            "the bucket a report group exports to, which this service does disclose",
            "UpdateReportGroup",
            json!({
                "arn": state::report_group_arn(REGION, "report-tag-bounds"),
                "exportConfig": {
                    "exportConfigType": "S3",
                    "s3Destination": {"bucket": ""},
                },
            }),
            "Value '' at 'exportConfig.s3Destination.bucket' failed to satisfy constraint: \
             Member must have length greater than or equal to 1"
                .to_string(),
        ),
        (
            "an absent member, which is no value to withhold",
            "BatchGetFleets",
            json!({}),
            "Value null at 'names' failed to satisfy constraint: Member must not be null"
                .to_string(),
        ),
        (
            "a number past its own @range, which is no length at all",
            "DescribeCodeCoverages",
            json!({
                "reportArn": state::report_arn(
                    REGION,
                    "coverage-group",
                    "3f3ec2b3-57b1-4a16-9a6a-4a4d2b9c9a11",
                ),
                "maxResults": 101,
            }),
            "Value '101' at 'maxResults' failed to satisfy constraint: Member must have value \
             less than or equal to 100"
                .to_string(),
        ),
    ];

    for (case, operation, body, clause) in rows {
        let stated = refused(&router, case, operation, body).await;
        assert_eq!(
            stated,
            format!("{ONE_VIOLATION}{clause}"),
            "case {case:?}: expected {clause:?} inside the frame, got {stated:?}"
        );
    }

    // The one clause that DOES state a value for a broken `@length`: the collection the
    // request carried, which the clause quotes element by element.
    /// The most batch build ids one read may name
    /// (`smithy_query(query="shape",shape="BuildBatchIds")`, `@length(min: 0, max: 100)`).
    const ID_CEILING: usize = 100;
    let ids: Vec<String> = (0..=ID_CEILING)
        .map(|nth| format!("over-long-{nth}:3f3ec2b3-57b1-4a16-9a6a-4a4d2b9c9a11"))
        .collect();
    let stated = refused(
        &router,
        "an id list past its ceiling",
        "BatchGetBuildBatches",
        json!({"ids": ids.clone()}),
    )
    .await;
    assert_eq!(
        stated,
        format!(
            "{ONE_VIOLATION}Value '[{}]' at 'ids' failed to satisfy constraint: Member must \
             have length less than or equal to {ID_CEILING}",
            ids.join(", ")
        ),
        "an id list past its ceiling: expected the clause quoting the list the request sent, \
         got {stated:?}"
    );
}

/// RULE: a constraint one SCALAR ELEMENT of a list broke is reported once at the LIST
/// member, with the list the request carried as the value clause and the whole constraint set
/// the element shape declares nested inside `Member must satisfy constraint: [ … ]` — never at
/// a position of that list.
///
/// The rows span where such a list sits in this model: a top-level list of identifiers, a
/// list nested two structures deep under a start call's override, its sibling naming fleets,
/// and the fleets a project's own configuration names — each with the offending
/// element alone and mixed in beside a value the rule admits. The compute types under a
/// PROJECT's configuration are not among them: that one member has a sentence of CodeBuild's
/// own for every value that is no compute type, the empty value included (the suite that owns
/// that rule is `semantic_input_refusals`).
#[tokio::test]
async fn an_element_constraint_is_reported_at_the_list_it_was_carried_in() {
    let router = emulator();
    create_project(&router, "element-rules", batch_enabled()).await;

    /// What a clause nests when the element shape is `NonEmptyString`
    /// (`smithy_query(query="shape",shape="NonEmptyString")`, `@length(min: 1)`).
    const NON_EMPTY_ELEMENT: &str =
        "Member must satisfy constraint: [Member must have length greater than or equal to 1]";

    /// A `StartBuildBatch` request whose batch restrictions carry `restrictions`.
    fn overriding(restrictions: Value) -> Value {
        json!({
            "projectName": "element-rules",
            "buildBatchConfigOverride": {
                "serviceRole": "arn:aws:iam::000000000000:role/service-role/codebuild",
                "timeoutInMins": 60,
                "restrictions": restrictions,
            },
        })
    }

    /// A `CreateProject` extra whose batch restrictions carry `restrictions`.
    fn configured(restrictions: Value) -> Value {
        json!({
            "buildBatchConfig": {
                "serviceRole": "arn:aws:iam::000000000000:role/service-role/codebuild",
                "timeoutInMins": 60,
                "restrictions": restrictions,
            },
        })
    }

    // (case, operation, body, the member path the clause is stated at, the list it quotes)
    let rows: [(&str, &str, Value, &str, &str); 6] = [
        (
            "a top-level list of identifiers holding one empty entry",
            "BatchGetFleets",
            json!({"names": [""]}),
            "names",
            "[]",
        ),
        (
            "the same list with the empty entry beside a held one",
            "BatchGetFleets",
            json!({"names": ["held-fleet", ""]}),
            "names",
            "[held-fleet, ]",
        ),
        (
            "a batch restriction's compute types, overridden by a start call",
            "StartBuildBatch",
            overriding(json!({"computeTypesAllowed": [""]})),
            "buildBatchConfigOverride.restrictions.computeTypesAllowed",
            "[]",
        ),
        (
            "the same restriction beside a compute type the service has",
            "StartBuildBatch",
            overriding(json!({"computeTypesAllowed": ["BUILD_GENERAL1_SMALL", ""]})),
            "buildBatchConfigOverride.restrictions.computeTypesAllowed",
            "[BUILD_GENERAL1_SMALL, ]",
        ),
        (
            "the fleets a batch build may be restricted to",
            "StartBuildBatch",
            overriding(json!({"fleetsAllowed": ["", "held-fleet"]})),
            "buildBatchConfigOverride.restrictions.fleetsAllowed",
            "[, held-fleet]",
        ),
        (
            "the fleets a project's own configuration names",
            "CreateProject",
            super::project_build_lifecycle::create_project_body(
                "element-rules-create",
                configured(json!({"fleetsAllowed": [""]})),
            ),
            "buildBatchConfig.restrictions.fleetsAllowed",
            "[]",
        ),
    ];

    for (case, operation, body, path, quoted) in rows {
        let stated = refused(&router, case, operation, body).await;
        assert_eq!(
            stated,
            format!(
                "{ONE_VIOLATION}Value '{quoted}' at '{path}' failed to satisfy constraint: \
                 {NON_EMPTY_ELEMENT}"
            ),
            "case {case:?}: expected the clause stated at {path:?} nesting the element's own \
             rule, got {stated:?}"
        );
        assert!(
            !stated.contains(".member"),
            "case {case:?}: the clause must not name a position of the list, got {stated:?}"
        );
    }

    // Two offending elements of ONE list are one validation error about one member: the
    // clause names the list, so it is not repeated per element.
    let stated = refused(
        &router,
        "two empty entries in one list",
        "BatchGetFleets",
        json!({"names": ["", "held-fleet", ""]}),
    )
    .await;
    assert_eq!(
        stated,
        format!(
            "{ONE_VIOLATION}Value '[, held-fleet, ]' at 'names' failed to satisfy constraint: \
             {NON_EMPTY_ELEMENT}"
        ),
        "two empty entries in one list: expected one clause naming the list, got {stated:?}"
    );

    // Nothing was accepted along the way: the refused create stored no project.
    let (status, read) = call(
        &router,
        "BatchGetProjects",
        json!({"names": ["element-rules-create"]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "BatchGetProjects: expected 200, got {status} with {read}"
    );
    assert_eq!(
        read["projectsNotFound"],
        json!(["element-rules-create"]),
        "a refused create must store no project, got {read}"
    );
}
