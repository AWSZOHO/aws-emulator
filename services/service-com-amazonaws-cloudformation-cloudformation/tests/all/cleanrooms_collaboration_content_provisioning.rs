// SPDX-License-Identifier: CC0-1.0

//! The Clean Rooms resources a stack declares INSIDE a collaboration, end to end: a configured
//! table, its association with a membership, an analysis template and a privacy budget template
//! are all types a template may DECLARE, each declaration is deployed by calling Clean Rooms,
//! the handles the stack publishes resolve there, an update applies a changed declaration to the
//! resource that exists, and deleting the stack takes them away.
//!
//! RULE: a resource type AWS publishes is one a template may declare, and a declaration of it is
//! DEPLOYED by calling the service that owns the type — so `CreateStack` never answers
//! `Template format error: Unrecognized resource types` for one, the handle the stack publishes
//! (`Ref`) resolves in that service, and the values the type publishes are the ones that service
//! reported.
//!
//! The rows differ along what the rule generalises over: which of the four types the body
//! declares, whether the optional descriptions, the selected analysis methods, the inline
//! ANALYSIS RULES and the types' own `Tags` are stated at all, whether the budget's numbers are
//! written as numbers or quoted, and which published return value each `Outputs` block reads
//! back.
//!
//! Everything goes over the wire each service speaks through the one router `harness.rs` builds —
//! the CloudFormation calls over its awsQuery wire, the Clean Rooms calls over that service's own
//! `restJson1` wire — so what is asserted is what a client that deploys the template and then
//! calls Clean Rooms observes.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::{
    is_published, is_recognized,
};

use crate::harness::{
    call, create_stack, member, router, settled_stack_status, stack_event_reasons, REGION,
    SETTLE_DEADLINE, SETTLE_POLL_INTERVAL,
};
use crate::stack_lifecycle::{describe_stack, form_encode, output_value, ACCOUNT_ID};

/// The four resource types under test, as a template spells them.
const CONFIGURED_TABLE: &str = "AWS::CleanRooms::ConfiguredTable";
const TABLE_ASSOCIATION: &str = "AWS::CleanRooms::ConfiguredTableAssociation";
const ANALYSIS_TEMPLATE: &str = "AWS::CleanRooms::AnalysisTemplate";
const PRIVACY_BUDGET_TEMPLATE: &str = "AWS::CleanRooms::PrivacyBudgetTemplate";

/// The two estate types each of the four hangs off, which the same bodies declare.
const COLLABORATION: &str = "AWS::CleanRooms::Collaboration";
const MEMBERSHIP: &str = "AWS::CleanRooms::Membership";

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with: the
/// refusal no deploy row of this suite may ever see, and the one the misspelling table expects
/// verbatim.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// The separator CloudFormation joins the parts of a COMPOSITE physical resource id with, which
/// is what `Ref` returns for the three of these types whose primary identifier is the resource
/// and the membership it belongs to.
const IDENTITY_SEPARATOR: char = '|';

/// The role Clean Rooms assumes to read the configured table's data, of the form `RoleArn`'s own
/// pattern admits (`^arn:aws:iam::[\w]+:role/[\w+=./@-]+$`) and in the account these requests
/// are signed for, which is what that service's pass-role decision is about.
fn table_role_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT_ID}:role/clean-rooms-table")
}

/// The error code Clean Rooms answers for a resource it does not hold, and the status that error
/// carries (the modelled 404 of every read of one).
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";
const NOT_FOUND_STATUS: u16 = 404;

/// One Clean Rooms call over the `restJson1` wire its model declares, on the method and URI that
/// operation's own `@http` binding names, signed for `cleanrooms` — that model's own `sigv4Name`
/// — in the Region the stack's resources live in.
async fn cleanrooms(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map(ToString::to_string).unwrap_or_default();
    let host = format!("cleanrooms.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{uri}"))
        .header("host", host)
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/cleanrooms/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(payload))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let parsed = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Clean Rooms' own read of one configured table, unwrapped from the member it answers one in.
async fn get_configured_table(router: &MultiServiceRouter, id: &str) -> (u16, Value) {
    let (status, answered) = cleanrooms(
        router,
        "GET",
        &format!("/configuredTables/{}", form_encode(id)),
        None,
    )
    .await;
    (status, unwrapped(answered, "configuredTable"))
}

/// Clean Rooms' own read of one configured table association, addressed under the membership it
/// was made under — the two `@httpLabel`s of that operation's binding.
async fn get_association(
    router: &MultiServiceRouter,
    membership: &str,
    id: &str,
) -> (u16, Value) {
    let (status, answered) = cleanrooms(
        router,
        "GET",
        &format!(
            "/memberships/{}/configuredTableAssociations/{}",
            form_encode(membership),
            form_encode(id)
        ),
        None,
    )
    .await;
    (status, unwrapped(answered, "configuredTableAssociation"))
}

/// Clean Rooms' own read of one analysis template, addressed the same way.
async fn get_analysis_template(
    router: &MultiServiceRouter,
    membership: &str,
    id: &str,
) -> (u16, Value) {
    let (status, answered) = cleanrooms(
        router,
        "GET",
        &format!(
            "/memberships/{}/analysistemplates/{}",
            form_encode(membership),
            form_encode(id)
        ),
        None,
    )
    .await;
    (status, unwrapped(answered, "analysisTemplate"))
}

/// Clean Rooms' own read of one privacy budget template, addressed the same way.
async fn get_privacy_budget_template(
    router: &MultiServiceRouter,
    membership: &str,
    id: &str,
) -> (u16, Value) {
    let (status, answered) = cleanrooms(
        router,
        "GET",
        &format!(
            "/memberships/{}/privacybudgettemplates/{}",
            form_encode(membership),
            form_encode(id)
        ),
        None,
    )
    .await;
    (status, unwrapped(answered, "privacyBudgetTemplate"))
}

/// Clean Rooms' own read of the analysis rule of one type on a configured table.
async fn get_table_analysis_rule(
    router: &MultiServiceRouter,
    table: &str,
    rule_type: &str,
) -> (u16, Value) {
    let (status, answered) = cleanrooms(
        router,
        "GET",
        &format!(
            "/configuredTables/{}/analysisRule/{rule_type}",
            form_encode(table)
        ),
        None,
    )
    .await;
    (status, unwrapped(answered, "analysisRule"))
}

/// One answer's record, unwrapped from the member it is carried in.
fn unwrapped(answered: Value, member: &str) -> Value {
    answered.get(member).cloned().unwrap_or(answered)
}

/// Whether `value` is of the `UUID` form Clean Rooms mints an identity in
/// (`^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$`).
fn is_uuid(value: &str) -> bool {
    let groups: Vec<&str> = value.split('-').collect();
    groups.len() == 5
        && [8, 4, 4, 4, 12]
            .iter()
            .zip(&groups)
            .all(|(width, group)| group.len() == *width)
        && value
            .chars()
            .all(|c| c == '-' || c.is_ascii_digit() || ('a'..='f').contains(&c))
}

/// One member of a reported record, as the text it carries.
fn reported(case: &str, record: &Value, member: &str) -> String {
    record
        .get(member)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no {member} in {record}"))
        .to_string()
}

/// One output of a settled stack, or an explanation naming the body it is missing from.
fn published(case: &str, described: &str, key: &str) -> String {
    output_value(described, key)
        .unwrap_or_else(|| panic!("case {case:?}: no {key} output in {described}"))
}

/// The resource's own uuid and the membership it belongs to, out of the identity one of the
/// three membership-scoped types publishes.
fn identity_parts(case: &str, identity: &str) -> (String, String) {
    let parts: Vec<&str> = identity.split(IDENTITY_SEPARATOR).collect();
    assert_eq!(
        parts.len(),
        2,
        "case {case:?}: expected the published handle to be the resource and its membership \
         joined, got {identity:?}"
    );
    assert!(
        is_uuid(parts[0]) && is_uuid(parts[1]),
        "case {case:?}: expected both parts of {identity:?} to be uuids Clean Rooms minted"
    );
    (parts[0].to_string(), parts[1].to_string())
}

/// What one row of the deploy table declares and what the services should then hold for it.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    template: String,
    /// The `Name` the configured table is declared with and the description it should carry.
    table_name: &'static str,
    table_description: Option<&'static str>,
    /// The analysis method the table is configured for.
    analysis_method: &'static str,
    /// The columns the table exposes.
    allowed_columns: &'static [&'static str],
    /// The analysis rule TYPE the declaration states inline, if any.
    table_rule_type: Option<&'static str>,
    /// The alias the association is declared under.
    association_name: &'static str,
    /// The analysis template's name and format.
    analysis_name: &'static str,
    analysis_format: &'static str,
    /// The budget's refresh and the two parameters it should carry.
    auto_refresh: &'static str,
    epsilon: i64,
    users_noise_per_query: i64,
}

/// The body every row of this suite deploys, built from what that row varies.
#[allow(clippy::too_many_arguments)]
fn content_template(
    table_properties: Value,
    association_properties: Value,
    analysis_properties: Value,
    budget_properties: Value,
) -> String {
    json!({
        "Resources": {
            "Collab": {
                "Type": COLLABORATION,
                "Properties": {
                    "Name": "content-collaboration",
                    "CreatorDisplayName": "Creator",
                    "QueryLogStatus": "DISABLED",
                    "CreatorMemberAbilities": ["CAN_QUERY", "CAN_RECEIVE_RESULTS"],
                    "Members": []
                }
            },
            "Membership": {
                "Type": MEMBERSHIP,
                // The creator's own membership is RETAINED: Clean Rooms refuses to delete the
                // membership of a collaboration's creator while it is `ACTIVE`, so a stack that
                // released it would fail on that resource rather than on the four under test.
                "DeletionPolicy": "Retain",
                "Properties": {
                    "CollaborationIdentifier": {"Ref": "Collab"},
                    "QueryLogStatus": "DISABLED"
                }
            },
            "Table": {"Type": CONFIGURED_TABLE, "Properties": table_properties},
            "Assoc": {"Type": TABLE_ASSOCIATION, "Properties": association_properties},
            "Analysis": {"Type": ANALYSIS_TEMPLATE, "Properties": analysis_properties},
            "Budget": {"Type": PRIVACY_BUDGET_TEMPLATE, "Properties": budget_properties}
        },
        "Outputs": {
            "MembershipRef": {"Value": {"Ref": "Membership"}},
            "TableRef": {"Value": {"Ref": "Table"}},
            "TableArn": {"Value": {"Fn::GetAtt": ["Table", "Arn"]}},
            "TableId": {
                "Value": {"Fn::GetAtt": ["Table", "ConfiguredTableIdentifier"]}
            },
            "AssocRef": {"Value": {"Ref": "Assoc"}},
            "AssocArn": {"Value": {"Fn::GetAtt": ["Assoc", "Arn"]}},
            "AssocId": {
                "Value": {
                    "Fn::GetAtt": ["Assoc", "ConfiguredTableAssociationIdentifier"]
                }
            },
            "AnalysisRef": {"Value": {"Ref": "Analysis"}},
            "AnalysisArn": {"Value": {"Fn::GetAtt": ["Analysis", "Arn"]}},
            "AnalysisId": {
                "Value": {"Fn::GetAtt": ["Analysis", "AnalysisTemplateIdentifier"]}
            },
            "AnalysisCollabId": {
                "Value": {"Fn::GetAtt": ["Analysis", "CollaborationIdentifier"]}
            },
            "AnalysisMembershipArn": {
                "Value": {"Fn::GetAtt": ["Analysis", "MembershipArn"]}
            },
            "BudgetRef": {"Value": {"Ref": "Budget"}},
            "BudgetArn": {"Value": {"Fn::GetAtt": ["Budget", "Arn"]}},
            "BudgetId": {
                "Value": {
                    "Fn::GetAtt": ["Budget", "PrivacyBudgetTemplateIdentifier"]
                }
            },
            "BudgetCollabArn": {
                "Value": {"Fn::GetAtt": ["Budget", "CollaborationArn"]}
            },
            "BudgetMembershipArn": {
                "Value": {"Fn::GetAtt": ["Budget", "MembershipArn"]}
            }
        }
    })
    .to_string()
}

/// The rows of the deploy table: the two ends of every axis the rule generalises over.
fn rows() -> Vec<Row> {
    vec![
        // The lean end: only what each type requires, the budget's numbers written as numbers,
        // no inline analysis rule and no `Tags` anywhere.
        Row {
            case: "only the required properties of each of the four types",
            stack_name: "cleanrooms-content-lean",
            template: content_template(
                json!({
                    "Name": "lean-table",
                    "TableReference": {
                        "Glue": {"TableName": "events", "DatabaseName": "analytics"}
                    },
                    "AllowedColumns": ["id"],
                    "AnalysisMethod": "DIRECT_QUERY"
                }),
                json!({
                    "MembershipIdentifier": {"Ref": "Membership"},
                    "ConfiguredTableIdentifier": {"Ref": "Table"},
                    "Name": "lean_association",
                    "RoleArn": table_role_arn()
                }),
                json!({
                    "MembershipIdentifier": {"Ref": "Membership"},
                    "Name": "lean_analysis",
                    "Format": "SQL",
                    "Source": {"Text": "SELECT id FROM events"}
                }),
                json!({
                    "MembershipIdentifier": {"Ref": "Membership"},
                    "AutoRefresh": "NONE",
                    "PrivacyBudgetType": "DIFFERENTIAL_PRIVACY",
                    "Parameters": {"Epsilon": 1, "UsersNoisePerQuery": 10}
                }),
            ),
            table_name: "lean-table",
            table_description: None,
            analysis_method: "DIRECT_QUERY",
            allowed_columns: &["id"],
            table_rule_type: None,
            association_name: "lean_association",
            analysis_name: "lean_analysis",
            analysis_format: "SQL",
            auto_refresh: "NONE",
            epsilon: 1,
            users_noise_per_query: 10,
        },
        // The other end: every optional property stated, several allowed columns, an inline
        // analysis rule on the table and on the association, the budget's numbers QUOTED the way
        // a template may write any property value, and `Tags` on each of the four.
        Row {
            case: "every optional property, inline analysis rules, quoted numbers and Tags",
            stack_name: "cleanrooms-content-full",
            template: content_template(
                json!({
                    "Name": "full-table",
                    "Description": "A configured table a stack deployed.",
                    "TableReference": {
                        "Glue": {"TableName": "orders", "DatabaseName": "retail"}
                    },
                    "AllowedColumns": ["id", "amount", "region"],
                    "AnalysisMethod": "MULTIPLE",
                    "SelectedAnalysisMethods": ["DIRECT_QUERY", "DIRECT_JOB"],
                    "AnalysisRules": [{
                        "Type": "LIST",
                        "Policy": {
                            "V1": {
                                "List": {
                                    "JoinColumns": ["id"],
                                    "ListColumns": ["amount", "region"]
                                }
                            }
                        }
                    }],
                    "Tags": [{"Key": "tier", "Value": "gold"}]
                }),
                json!({
                    "MembershipIdentifier": {"Ref": "Membership"},
                    "ConfiguredTableIdentifier": {"Ref": "Table"},
                    "Name": "full_association",
                    "Description": "An association a stack deployed.",
                    "RoleArn": table_role_arn(),
                    "ConfiguredTableAssociationAnalysisRules": [{
                        "Type": "LIST",
                        "Policy": {
                            "V1": {
                                "List": {"AllowedResultReceivers": ["111122223333"]}
                            }
                        }
                    }],
                    "Tags": [{"Key": "tier", "Value": "gold"}]
                }),
                json!({
                    "MembershipIdentifier": {"Ref": "Membership"},
                    "Name": "full_analysis",
                    "Description": "An analysis a stack published.",
                    "Format": "SQL",
                    "Source": {"Text": "SELECT amount FROM orders WHERE region = :region"},
                    "AnalysisParameters": [
                        {"Name": "region", "Type": "VARCHAR", "DefaultValue": "eu"}
                    ],
                    "Tags": [{"Key": "tier", "Value": "gold"}]
                }),
                json!({
                    "MembershipIdentifier": {"Ref": "Membership"},
                    "AutoRefresh": "CALENDAR_MONTH",
                    "PrivacyBudgetType": "DIFFERENTIAL_PRIVACY",
                    "Parameters": {"Epsilon": "20", "UsersNoisePerQuery": "100"},
                    "Tags": [{"Key": "tier", "Value": "gold"}]
                }),
            ),
            table_name: "full-table",
            table_description: Some("A configured table a stack deployed."),
            analysis_method: "MULTIPLE",
            allowed_columns: &["id", "amount", "region"],
            table_rule_type: Some("LIST"),
            association_name: "full_association",
            analysis_name: "full_analysis",
            analysis_format: "SQL",
            auto_refresh: "CALENDAR_MONTH",
            epsilon: 20,
            users_noise_per_query: 100,
        },
    ]
}

/// Submit `template` and assert the submission is ACCEPTED: none of the four types may ever be
/// answered with the template-format refusal.
async fn submitted(router: &MultiServiceRouter, case: &str, stack_name: &str, template: &str) {
    let (status, body) = create_stack(router, stack_name, template, &[]).await;
    assert!(
        !body.contains(UNRECOGNIZED_PREFIX),
        "case {case:?}: expected the four types Amazon Web Services publishes to be recognised, \
         got {body}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack — {CONFIGURED_TABLE}, \
         {TABLE_ASSOCIATION}, {ANALYSIS_TEMPLATE} and {PRIVACY_BUDGET_TEMPLATE} are types a \
         template may declare — got {status} with body {body}"
    );
}

/// Deploy `template` as `stack_name` and answer the `DescribeStacks` body of the COMPLETED
/// stack, quoting the stack's own failure reasons when the create did not complete.
async fn deployed(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
    template: &str,
) -> String {
    submitted(router, case, stack_name, template).await;
    let reached = settled_stack_status(case, router, REGION, stack_name).await;
    assert_eq!(
        reached, "CREATE_COMPLETE",
        "case {case:?}: expected the create to complete, got {reached} with failure reasons {:?}",
        stack_event_reasons(router, REGION, stack_name).await
    );
    let (status, described) = describe_stack(router, stack_name).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeStacks, got {status} with {described}"
    );
    described
}

/// THE RULE, the positive direction: every resource the stack reports as created is a record
/// Clean Rooms holds, under the handle the stack published, configured as the template declared —
/// and the values each type publishes are the ones that service reported.
#[tokio::test]
async fn a_deployed_stack_publishes_the_content_clean_rooms_created() {
    for row in rows() {
        let router = router();
        let case = row.case;
        let described = deployed(&router, case, row.stack_name, &row.template).await;
        let membership_id = published(case, &described, "MembershipRef");

        // The CONFIGURED TABLE: its `Ref` is the uuid Clean Rooms minted, and that service holds
        // the table the template declared under it.
        let table_id = published(case, &described, "TableRef");
        assert!(
            is_uuid(&table_id),
            "case {case:?}: expected the published handle to be the uuid Clean Rooms mints, got \
             {table_id:?}"
        );
        let (status, table) = get_configured_table(&router, &table_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected Clean Rooms to report the configured table the stack created \
             under {table_id:?}, got {status} with {table}"
        );
        assert_eq!(
            (
                reported(case, &table, "id"),
                reported(case, &table, "name"),
                reported(case, &table, "analysisMethod"),
            ),
            (
                table_id.clone(),
                row.table_name.to_string(),
                row.analysis_method.to_string(),
            ),
            "case {case:?}: expected the declared configured table, got {table}"
        );
        assert_eq!(
            table.get("description").and_then(Value::as_str),
            row.table_description,
            "case {case:?}: expected the declared description, got {table}"
        );
        let columns: Vec<String> = table
            .get("allowedColumns")
            .and_then(Value::as_array)
            .map(|columns| {
                columns
                    .iter()
                    .filter_map(Value::as_str)
                    .map(ToString::to_string)
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            columns, row.allowed_columns,
            "case {case:?}: expected the declared allowed columns, got {table}"
        );
        assert_eq!(
            (
                published(case, &described, "TableArn"),
                published(case, &described, "TableId"),
            ),
            (reported(case, &table, "arn"), table_id.clone()),
            "case {case:?}: expected the published values to be the ones Clean Rooms reported, \
             got {table}"
        );

        // An inline ANALYSIS RULE is a rule of the created table, which that service holds and
        // reports on the table itself.
        if let Some(rule_type) = row.table_rule_type {
            let (status, rule) = get_table_analysis_rule(&router, &table_id, rule_type).await;
            assert_eq!(
                (status, reported(case, &rule, "type")),
                (200, rule_type.to_string()),
                "case {case:?}: expected Clean Rooms to hold the declared {rule_type} analysis \
                 rule, got {status} with {rule}"
            );
        }

        // The ASSOCIATION: its `Ref` is the PAIR its primary identifier is, and the table it
        // points at is the one the declaration referenced.
        let (association_id, association_membership) =
            identity_parts(case, &published(case, &described, "AssocRef"));
        assert_eq!(
            association_membership, membership_id,
            "case {case:?}: expected the association's identity to carry the membership the \
             declaration named, got {association_membership:?}"
        );
        let (status, association) =
            get_association(&router, &membership_id, &association_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected Clean Rooms to report the association the stack created, got \
             {status} with {association}"
        );
        assert_eq!(
            (
                reported(case, &association, "id"),
                reported(case, &association, "configuredTableId"),
                reported(case, &association, "name"),
                reported(case, &association, "roleArn"),
            ),
            (
                association_id.clone(),
                table_id.clone(),
                row.association_name.to_string(),
                table_role_arn(),
            ),
            "case {case:?}: expected the declared association, got {association}"
        );
        assert_eq!(
            (
                published(case, &described, "AssocArn"),
                published(case, &described, "AssocId"),
            ),
            (
                reported(case, &association, "arn"),
                association_id.clone()
            ),
            "case {case:?}: expected the published values to be the ones Clean Rooms reported, \
             got {association}"
        );

        // The ANALYSIS TEMPLATE: the same pair, with the collaboration Clean Rooms resolved from
        // the membership published beside it.
        let (analysis_id, analysis_membership) =
            identity_parts(case, &published(case, &described, "AnalysisRef"));
        assert_eq!(
            analysis_membership, membership_id,
            "case {case:?}: expected the analysis template's identity to carry the membership the \
             declaration named, got {analysis_membership:?}"
        );
        let (status, analysis) =
            get_analysis_template(&router, &membership_id, &analysis_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected Clean Rooms to report the analysis template the stack \
             created, got {status} with {analysis}"
        );
        assert_eq!(
            (
                reported(case, &analysis, "id"),
                reported(case, &analysis, "name"),
                reported(case, &analysis, "format"),
            ),
            (
                analysis_id.clone(),
                row.analysis_name.to_string(),
                row.analysis_format.to_string(),
            ),
            "case {case:?}: expected the declared analysis template, got {analysis}"
        );
        assert_eq!(
            (
                published(case, &described, "AnalysisArn"),
                published(case, &described, "AnalysisId"),
                published(case, &described, "AnalysisCollabId"),
                published(case, &described, "AnalysisMembershipArn"),
            ),
            (
                reported(case, &analysis, "arn"),
                analysis_id.clone(),
                reported(case, &analysis, "collaborationId"),
                reported(case, &analysis, "membershipArn"),
            ),
            "case {case:?}: expected the published values to be the ones Clean Rooms reported, \
             got {analysis}"
        );

        // The PRIVACY BUDGET TEMPLATE: the same pair again, and the FLAT parameters the
        // declaration stated reach the union member the budget type names — as the numbers that
        // service models them as, whichever way the template wrote them.
        let (budget_id, budget_membership) =
            identity_parts(case, &published(case, &described, "BudgetRef"));
        assert_eq!(
            budget_membership, membership_id,
            "case {case:?}: expected the privacy budget template's identity to carry the \
             membership the declaration named, got {budget_membership:?}"
        );
        let (status, budget) =
            get_privacy_budget_template(&router, &membership_id, &budget_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected Clean Rooms to report the privacy budget template the stack \
             created, got {status} with {budget}"
        );
        assert_eq!(
            (
                reported(case, &budget, "id"),
                reported(case, &budget, "autoRefresh"),
                reported(case, &budget, "privacyBudgetType"),
            ),
            (
                budget_id.clone(),
                row.auto_refresh.to_string(),
                "DIFFERENTIAL_PRIVACY".to_string(),
            ),
            "case {case:?}: expected the declared privacy budget template, got {budget}"
        );
        let parameters = budget
            .get("parameters")
            .and_then(|parameters| parameters.get("differentialPrivacy"))
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            (
                parameters.get("epsilon").and_then(Value::as_i64),
                parameters.get("usersNoisePerQuery").and_then(Value::as_i64),
            ),
            (Some(row.epsilon), Some(row.users_noise_per_query)),
            "case {case:?}: expected the declared budget parameters under the member the budget \
             type names, got {budget}"
        );
        assert_eq!(
            (
                published(case, &described, "BudgetArn"),
                published(case, &described, "BudgetId"),
                published(case, &described, "BudgetCollabArn"),
                published(case, &described, "BudgetMembershipArn"),
            ),
            (
                reported(case, &budget, "arn"),
                budget_id.clone(),
                reported(case, &budget, "collaborationArn"),
                reported(case, &budget, "membershipArn"),
            ),
            "case {case:?}: expected the published values to be the ones Clean Rooms reported, \
             got {budget}"
        );
    }
}

/// An update applies a changed declaration to the resources that EXIST: the table, the
/// association, the analysis template and the privacy budget template each keep the identity
/// Clean Rooms minted, carry what the new declaration states, and the analysis rule the
/// declaration drops is gone from that service.
#[tokio::test]
async fn an_update_changes_the_content_in_place_and_drops_the_rule_it_no_longer_declares() {
    let router = router();
    let case = "the declaration changed and the table's analysis rule dropped";
    let stack_name = "cleanrooms-content-updated";
    let row = rows().remove(1);

    let described = deployed(&router, case, stack_name, &row.template).await;
    let membership_id = published(case, &described, "MembershipRef");
    let table_id = published(case, &described, "TableRef");
    let (association_id, _) = identity_parts(case, &published(case, &described, "AssocRef"));
    let (analysis_id, _) = identity_parts(case, &published(case, &described, "AnalysisRef"));
    let (budget_id, _) = identity_parts(case, &published(case, &described, "BudgetRef"));

    let after = content_template(
        json!({
            "Name": "renamed-table",
            "Description": "A configured table a stack changed.",
            "TableReference": {"Glue": {"TableName": "orders", "DatabaseName": "retail"}},
            "AllowedColumns": ["id", "amount", "region"],
            "AnalysisMethod": "MULTIPLE",
            "SelectedAnalysisMethods": ["DIRECT_QUERY", "DIRECT_JOB"],
            "Tags": [{"Key": "tier", "Value": "gold"}]
        }),
        json!({
            "MembershipIdentifier": {"Ref": "Membership"},
            "ConfiguredTableIdentifier": {"Ref": "Table"},
            "Name": "full_association",
            "Description": "An association a stack changed.",
            "RoleArn": table_role_arn(),
            "Tags": [{"Key": "tier", "Value": "gold"}]
        }),
        json!({
            "MembershipIdentifier": {"Ref": "Membership"},
            "Name": "full_analysis",
            "Description": "An analysis a stack changed.",
            "Format": "SQL",
            "Source": {"Text": "SELECT amount FROM orders WHERE region = :region"},
            "AnalysisParameters": [
                {"Name": "region", "Type": "VARCHAR", "DefaultValue": "eu"}
            ],
            "Tags": [{"Key": "tier", "Value": "gold"}]
        }),
        json!({
            "MembershipIdentifier": {"Ref": "Membership"},
            "AutoRefresh": "CALENDAR_MONTH",
            "PrivacyBudgetType": "DIFFERENTIAL_PRIVACY",
            "Parameters": {"Epsilon": 15, "UsersNoisePerQuery": 50},
            "Tags": [{"Key": "tier", "Value": "gold"}]
        }),
    );
    let (status, body) = call(
        &router,
        "UpdateStack",
        &[
            member("StackName", stack_name),
            member("TemplateBody", &after),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from UpdateStack, got {status} with {body}"
    );
    let reached = settled_stack_status(case, &router, REGION, stack_name).await;
    assert_eq!(
        reached, "UPDATE_COMPLETE",
        "case {case:?}: expected the update to complete, got {reached} with failure reasons {:?}",
        stack_event_reasons(&router, REGION, stack_name).await
    );

    // The table is the one it was, renamed and described as the new declaration states.
    let (status, table) = get_configured_table(&router, &table_id).await;
    assert_eq!(
        (
            status,
            reported(case, &table, "id"),
            reported(case, &table, "name"),
            table.get("description").and_then(Value::as_str),
        ),
        (
            200,
            table_id.clone(),
            "renamed-table".to_string(),
            Some("A configured table a stack changed."),
        ),
        "case {case:?}: expected the table to be changed in place, got {table}"
    );
    // ...and the rule the declaration no longer states is gone from Clean Rooms.
    let (status, rule) = get_table_analysis_rule(&router, &table_id, "LIST").await;
    assert_eq!(
        (status, rule.get("__type").and_then(Value::as_str)),
        (NOT_FOUND_STATUS, Some(RESOURCE_NOT_FOUND)),
        "case {case:?}: expected the dropped analysis rule to be removed, got {status} with {rule}"
    );
    let rule_types: Vec<String> = table
        .get("analysisRuleTypes")
        .and_then(Value::as_array)
        .map(|types| {
            types
                .iter()
                .filter_map(Value::as_str)
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default();
    assert!(
        rule_types.is_empty(),
        "case {case:?}: expected the table to hold no analysis rule, got {rule_types:?}"
    );

    // The association keeps its identity and takes the new description.
    let (status, association) = get_association(&router, &membership_id, &association_id).await;
    assert_eq!(
        (
            status,
            reported(case, &association, "id"),
            association.get("description").and_then(Value::as_str),
        ),
        (
            200,
            association_id.clone(),
            Some("An association a stack changed."),
        ),
        "case {case:?}: expected the association to be changed in place, got {association}"
    );

    // The analysis template keeps its identity and takes the new description.
    let (status, analysis) = get_analysis_template(&router, &membership_id, &analysis_id).await;
    assert_eq!(
        (
            status,
            reported(case, &analysis, "id"),
            analysis.get("description").and_then(Value::as_str),
        ),
        (
            200,
            analysis_id.clone(),
            Some("An analysis a stack changed."),
        ),
        "case {case:?}: expected the analysis template to be changed in place, got {analysis}"
    );

    // The privacy budget template keeps its identity and takes the new parameters.
    let (status, budget) = get_privacy_budget_template(&router, &membership_id, &budget_id).await;
    let parameters = budget
        .get("parameters")
        .and_then(|parameters| parameters.get("differentialPrivacy"))
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(
        (
            status,
            reported(case, &budget, "id"),
            parameters.get("epsilon").and_then(Value::as_i64),
            parameters.get("usersNoisePerQuery").and_then(Value::as_i64),
        ),
        (200, budget_id.clone(), Some(15), Some(50)),
        "case {case:?}: expected the budget to be changed in place, got {budget}"
    );
}

/// Deleting the stack removes every one of the four resources from Clean Rooms, so a client's own
/// read of each reports what a read of a resource nobody created reports.
#[tokio::test]
async fn deleting_the_stack_removes_the_content_from_clean_rooms() {
    let router = router();
    let case = "the content released with the stack";
    let stack_name = "cleanrooms-content-released";
    let row = rows().remove(0);

    let described = deployed(&router, case, stack_name, &row.template).await;
    let membership_id = published(case, &described, "MembershipRef");
    let table_id = published(case, &described, "TableRef");
    let (association_id, _) = identity_parts(case, &published(case, &described, "AssocRef"));
    let (analysis_id, _) = identity_parts(case, &published(case, &described, "AnalysisRef"));
    let (budget_id, _) = identity_parts(case, &published(case, &described, "BudgetRef"));

    let (status, body) = call(
        &router,
        "DeleteStack",
        &[member("StackName", stack_name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with {body}"
    );
    // The four resources go with the stack. The removal is owed to the stack's own clock, so
    // what is waited for is the CONDITION rather than a span of wall clock, under a generous
    // deadline.
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, held) = get_configured_table(&router, &table_id).await;
        if status == NOT_FOUND_STATUS {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected the configured table {table_id:?} to be released with the \
             stack, it is still held: {held} — stack events {:?}",
            stack_event_reasons(&router, REGION, stack_name).await
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }

    let (status, answered) = get_configured_table(&router, &table_id).await;
    assert_eq!(
        (status, answered.get("__type").and_then(Value::as_str)),
        (NOT_FOUND_STATUS, Some(RESOURCE_NOT_FOUND)),
        "case {case:?}: expected the configured table to be gone, got {status} with {answered}"
    );
    let (status, answered) = get_association(&router, &membership_id, &association_id).await;
    assert_eq!(
        (status, answered.get("__type").and_then(Value::as_str)),
        (NOT_FOUND_STATUS, Some(RESOURCE_NOT_FOUND)),
        "case {case:?}: expected the association to be gone, got {status} with {answered}"
    );
    let (status, answered) = get_analysis_template(&router, &membership_id, &analysis_id).await;
    assert_eq!(
        (status, answered.get("__type").and_then(Value::as_str)),
        (NOT_FOUND_STATUS, Some(RESOURCE_NOT_FOUND)),
        "case {case:?}: expected the analysis template to be gone, got {status} with {answered}"
    );
    let (status, answered) =
        get_privacy_budget_template(&router, &membership_id, &budget_id).await;
    assert_eq!(
        (status, answered.get("__type").and_then(Value::as_str)),
        (NOT_FOUND_STATUS, Some(RESOURCE_NOT_FOUND)),
        "case {case:?}: expected the privacy budget template to be gone, got {status} with \
         {answered}"
    );
}

/// THE RULE again, for a declaration whose membership is stated LITERALLY rather than as a
/// reference to a resource of the same stack: a stack declaring ONE of these resources against a
/// membership a client already made deploys it just the same, and the values it publishes are
/// Clean Rooms' own.
#[tokio::test]
async fn one_declared_resource_against_a_membership_made_out_of_band_deploys() {
    let router = router();
    let case = "a single analysis template against an existing membership";
    let stack_name = "cleanrooms-content-literal";

    // The collaboration and the membership are made through Clean Rooms' own wire, so the
    // declaration names a membership this stack did not create.
    let (status, collaboration) = cleanrooms(
        &router,
        "POST",
        "/collaborations",
        Some(&json!({
            "name": "literal-collaboration",
            "description": "A collaboration a client made.",
            "creatorDisplayName": "Creator",
            "creatorMemberAbilities": ["CAN_QUERY", "CAN_RECEIVE_RESULTS"],
            "members": [],
            "queryLogStatus": "DISABLED"
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateCollaboration to answer, got {status} with {collaboration}"
    );
    let collaboration_id = reported(
        case,
        &unwrapped(collaboration, "collaboration"),
        "id",
    );
    let (status, membership) = cleanrooms(
        &router,
        "POST",
        "/memberships",
        Some(&json!({
            "collaborationIdentifier": collaboration_id,
            "queryLogStatus": "DISABLED"
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateMembership to answer, got {status} with {membership}"
    );
    let membership_id = reported(case, &unwrapped(membership, "membership"), "id");

    let template = json!({
        "Resources": {
            "Analysis": {
                "Type": ANALYSIS_TEMPLATE,
                "Properties": {
                    "MembershipIdentifier": membership_id,
                    "Name": "literal_analysis",
                    "Format": "SQL",
                    "Source": {"Text": "SELECT id FROM events"}
                }
            }
        },
        "Outputs": {
            "AnalysisRef": {"Value": {"Ref": "Analysis"}},
            "AnalysisArn": {"Value": {"Fn::GetAtt": ["Analysis", "Arn"]}},
            "AnalysisId": {
                "Value": {"Fn::GetAtt": ["Analysis", "AnalysisTemplateIdentifier"]}
            },
            "AnalysisCollabId": {
                "Value": {"Fn::GetAtt": ["Analysis", "CollaborationIdentifier"]}
            },
            "AnalysisCollabArn": {
                "Value": {"Fn::GetAtt": ["Analysis", "CollaborationArn"]}
            },
            "AnalysisMembershipArn": {
                "Value": {"Fn::GetAtt": ["Analysis", "MembershipArn"]}
            }
        }
    })
    .to_string();
    let described = deployed(&router, case, stack_name, &template).await;
    let (analysis_id, published_membership) =
        identity_parts(case, &published(case, &described, "AnalysisRef"));
    assert_eq!(
        published_membership, membership_id,
        "case {case:?}: expected the identity to carry the membership the declaration stated, got \
         {published_membership:?}"
    );
    let (status, analysis) = get_analysis_template(&router, &membership_id, &analysis_id).await;
    assert_eq!(
        (
            status,
            reported(case, &analysis, "id"),
            reported(case, &analysis, "name"),
        ),
        (200, analysis_id.clone(), "literal_analysis".to_string()),
        "case {case:?}: expected Clean Rooms to hold the declared template, got {analysis}"
    );
    assert_eq!(
        (
            published(case, &described, "AnalysisArn"),
            published(case, &described, "AnalysisId"),
            published(case, &described, "AnalysisCollabId"),
            published(case, &described, "AnalysisCollabArn"),
            published(case, &described, "AnalysisMembershipArn"),
        ),
        (
            reported(case, &analysis, "arn"),
            analysis_id,
            reported(case, &analysis, "collaborationId"),
            reported(case, &analysis, "collaborationArn"),
            reported(case, &analysis, "membershipArn"),
        ),
        "case {case:?}: expected the published values to be the ones Clean Rooms reported, got \
         {analysis}"
    );
}

/// THE RULE, the negative direction: the template-format refusal is reserved for a type that
/// does NOT exist, so each of the four is recognised while a neighbouring name in the same
/// namespace — a type Clean Rooms publishes no resource for, or one of these four misspelled — is
/// refused verbatim and creates nothing.
#[tokio::test]
async fn the_published_types_are_recognised_while_neighbouring_names_are_not() {
    for resource_type in [
        CONFIGURED_TABLE,
        TABLE_ASSOCIATION,
        ANALYSIS_TEMPLATE,
        PRIVACY_BUDGET_TEMPLATE,
    ] {
        assert!(
            is_published(resource_type) && is_recognized(resource_type),
            "case {resource_type:?}: expected the type to be one a template may declare"
        );
    }
    let router = router();
    for (case, spelled) in [
        ("a type that does not exist", "AWS::CleanRooms::NotAThing"),
        (
            "the configured table pluralised",
            "AWS::CleanRooms::ConfiguredTables",
        ),
        (
            "the association without its namespace segment",
            "AWS::CleanRooms::TableAssociation",
        ),
        (
            "the analysis template lower-cased",
            "AWS::CleanRooms::analysisTemplate",
        ),
        (
            "the budget template abbreviated",
            "AWS::CleanRooms::BudgetTemplate",
        ),
    ] {
        assert!(
            !is_recognized(spelled),
            "case {case:?}: expected {spelled:?} to be a type CloudFormation does not know"
        );
        let template = json!({
            "Resources": {"Thing": {"Type": spelled, "Properties": {"Name": "thing"}}}
        })
        .to_string();
        let (status, body) = create_stack(
            &router,
            &format!("cleanrooms-content-unknown-{}", spelled.len()),
            &template,
            &[],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for {spelled:?}, got {status} with {body}"
        );
        assert!(
            body.contains(&format!("{UNRECOGNIZED_PREFIX}{spelled}]")),
            "case {case:?}: expected the template-format refusal naming {spelled:?}, got {body}"
        );
    }
}
