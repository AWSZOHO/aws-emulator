// SPDX-License-Identifier: CC0-1.0

//! How this front door CLASSIFIES a request the model's own rules refused, and the order it
//! states an enumerated type's value set in.
//!
//! Two rules, each asserted over a table rather than over one call.
//!
//! RULE 1 — the error CODE a value outside a modelled constraint is refused under is a fact of
//! the OPERATION the request addressed, not of the constraint the value broke: the DB proxy
//! operations are validated by a front door of their own, which states a broken constraint
//! under the generic request-validation code `ValidationError`, while every other operation of
//! this endpoint answers the Query API's published parameter code `InvalidParameterValue`. The
//! sentence is the same either way — the constraint report `1 validation error detected: Value
//! '<value>' at '<member>' failed to satisfy constraint: <requirement>` — and so is the status,
//! 400, and the `Sender` fault. The rows span what the rule generalises over: the operation (a
//! create, a modify, a delete and a paginated report of the proxy API, against creates, a
//! modify and a report outside it), the constraint CLASS (an enumerated value set, each end of
//! a `@length`, a `@pattern`, a `@range`), and the member — with ONE bound, `MaxRecords`'s
//! 20..100, broken on an operation of each side, so the code cannot be a fact of the constraint.
//!
//! RULE 2 — the values a requirement clause lists for an enumerated type are stated in the
//! order the SERVICE publishes, which for a few types is neither the order the model declares
//! them in nor a sort of them. `EngineFamily` is declared `MYSQL, POSTGRESQL, SQLSERVER` and
//! `DatabaseInsightsMode` is declared `standard, advanced`
//! (`smithy_query(query="shape", shape="EngineFamily,DatabaseInsightsMode",
//! model_path="services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json")`);
//! the clauses state them as `[MYSQL, SQLSERVER, POSTGRESQL]` and `[advanced, standard]`,
//! identically wherever the type is reached. The rows reach each type through several
//! operations and member positions, and the positive controls show the sets themselves are
//! unchanged: a value either type admits is still accepted.
//!
//! Every call goes over the wire through `db_instances::emulator`, as a real awsQuery form POST.

use crate::db_instances::{call, emulator, expect_error, expect_ok, text, wait_for_settle};

/// The code the DB proxy operations' own validating front door states a broken constraint
/// under.
const VALIDATION_ERROR: &str = "ValidationError";

/// The code every other operation of this endpoint states the same class under: the Query API's
/// common error for a value its parameter does not accept.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// An IAM role ARN of the form `CreateDBProxy$RoleArn` takes.
const PROXY_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/rds-proxy";

/// A subnet id of the form `CreateDBProxy$VpcSubnetIds` takes, and the second one a proxy's
/// placement needs beside it.
const SUBNET_ID: &str = "subnet-0a1b2c3d";
const SECOND_SUBNET_ID: &str = "subnet-0e4f5a6b";

/// `DBProxyName`'s published length maximum (`@length` 1..63), and a value one character past
/// it.
const PROXY_NAME_MAX: usize = 63;

/// `EngineFamily`'s value set as this service STATES it, and `DatabaseInsightsMode`'s — the
/// order the requirement clause lists each type's values in.
const ENGINE_FAMILY_SET: &str = "MYSQL, SQLSERVER, POSTGRESQL";
const DATABASE_INSIGHTS_MODE_SET: &str = "advanced, standard";

/// `DBProxyName`'s published pattern as the clause QUOTES it: the model's
/// `^[a-zA-Z](?:-?[a-zA-Z0-9]+)*$` less the whole-value anchor pair.
const PROXY_NAME_PATTERN: &str = "[a-zA-Z](?:-?[a-zA-Z0-9]+)*";

/// One row: a request carrying exactly one value outside a modelled constraint, and the clause
/// the refusal must state it with.
struct Row {
    case: String,
    action: &'static str,
    params: Vec<(&'static str, String)>,
    /// The code the refusal must carry — the whole point of the table.
    code: &'static str,
    /// The value the clause quotes back.
    value: String,
    /// The member position the clause names.
    member_path: &'static str,
    /// The requirement the clause states.
    requirement: String,
}

/// The members a `CreateDBProxy` needs beside the one a row makes invalid.
fn proxy_rest(engine_family: &str) -> Vec<(&'static str, String)> {
    vec![
        ("EngineFamily", engine_family.to_string()),
        ("RoleArn", PROXY_ROLE_ARN.to_string()),
        ("VpcSubnetIds.member.1", SUBNET_ID.to_string()),
        ("VpcSubnetIds.member.2", SECOND_SUBNET_ID.to_string()),
        ("DefaultAuthScheme", "IAM_AUTH".to_string()),
    ]
}

/// The requirement clause for a value outside `type`'s stated value set.
fn value_set(stated: &str) -> String {
    format!("Member must satisfy enum value set: [{stated}]")
}

/// The rows of the classification table.
fn rows() -> Vec<Row> {
    let too_long = "a".repeat(PROXY_NAME_MAX + 1);
    let mut rows = Vec::new();

    // ---- the DB proxy API: the generic request-validation code ----
    rows.push(Row {
        case: "CreateDBProxy, a value outside EngineFamily's value set".to_string(),
        action: "CreateDBProxy",
        params: {
            let mut params = vec![("DBProxyName", "emu-proxy-enum".to_string())];
            params.extend(proxy_rest("ORACLE"));
            params
        },
        code: VALIDATION_ERROR,
        value: "ORACLE".to_string(),
        member_path: "engineFamily",
        requirement: value_set(ENGINE_FAMILY_SET),
    });
    rows.push(Row {
        case: "CreateDBProxy, a name one character past its length maximum".to_string(),
        action: "CreateDBProxy",
        params: {
            let mut params = vec![("DBProxyName", too_long.clone())];
            params.extend(proxy_rest("MYSQL"));
            params
        },
        code: VALIDATION_ERROR,
        value: too_long.clone(),
        member_path: "dBProxyName",
        requirement: format!("Member must have length less than or equal to {PROXY_NAME_MAX}"),
    });
    rows.push(Row {
        case: "CreateDBProxy, a name its pattern does not admit".to_string(),
        action: "CreateDBProxy",
        params: {
            let mut params = vec![("DBProxyName", "9emu-proxy".to_string())];
            params.extend(proxy_rest("MYSQL"));
            params
        },
        code: VALIDATION_ERROR,
        value: "9emu-proxy".to_string(),
        member_path: "dBProxyName",
        requirement: format!("Member must satisfy regular expression pattern: {PROXY_NAME_PATTERN}"),
    });
    rows.push(Row {
        case: "DeleteDBProxy, a name one character past its length maximum".to_string(),
        action: "DeleteDBProxy",
        params: vec![("DBProxyName", too_long.clone())],
        code: VALIDATION_ERROR,
        value: too_long.clone(),
        member_path: "dBProxyName",
        requirement: format!("Member must have length less than or equal to {PROXY_NAME_MAX}"),
    });
    rows.push(Row {
        case: "DeleteDBProxy, a name with two consecutive hyphens".to_string(),
        action: "DeleteDBProxy",
        params: vec![("DBProxyName", "emu--proxy".to_string())],
        code: VALIDATION_ERROR,
        value: "emu--proxy".to_string(),
        member_path: "dBProxyName",
        requirement: format!("Member must satisfy regular expression pattern: {PROXY_NAME_PATTERN}"),
    });
    rows.push(Row {
        case: "ModifyDBProxy, a new name its pattern does not admit".to_string(),
        action: "ModifyDBProxy",
        params: vec![
            ("DBProxyName", "emu-proxy-modify".to_string()),
            ("NewDBProxyName", "-emu-proxy".to_string()),
        ],
        code: VALIDATION_ERROR,
        value: "-emu-proxy".to_string(),
        member_path: "newDBProxyName",
        requirement: format!("Member must satisfy regular expression pattern: {PROXY_NAME_PATTERN}"),
    });
    rows.push(Row {
        case: "CreateDBProxyEndpoint, an endpoint name its pattern does not admit".to_string(),
        action: "CreateDBProxyEndpoint",
        params: vec![
            ("DBProxyName", "emu-proxy-endpoint".to_string()),
            ("DBProxyEndpointName", "emu.endpoint".to_string()),
            ("VpcSubnetIds.member.1", SUBNET_ID.to_string()),
        ],
        code: VALIDATION_ERROR,
        value: "emu.endpoint".to_string(),
        member_path: "dBProxyEndpointName",
        requirement: format!("Member must satisfy regular expression pattern: {PROXY_NAME_PATTERN}"),
    });
    rows.push(Row {
        case: "DescribeDBProxies, a page size below the modelled minimum".to_string(),
        action: "DescribeDBProxies",
        params: vec![("MaxRecords", "19".to_string())],
        code: VALIDATION_ERROR,
        value: "19".to_string(),
        member_path: "maxRecords",
        requirement: "Member must have value greater than or equal to 20".to_string(),
    });
    rows.push(Row {
        case: "RegisterDBProxyTargets, a proxy name its pattern does not admit".to_string(),
        action: "RegisterDBProxyTargets",
        params: vec![
            ("DBProxyName", "emu-proxy-".to_string()),
            ("DBInstanceIdentifiers.member.1", "emu-target".to_string()),
        ],
        code: VALIDATION_ERROR,
        value: "emu-proxy-".to_string(),
        member_path: "dBProxyName",
        requirement: format!("Member must satisfy regular expression pattern: {PROXY_NAME_PATTERN}"),
    });

    // ---- every other operation: the Query API's published parameter code ----
    rows.push(Row {
        case: "ModifyDBInstance, a value outside DatabaseInsightsMode's value set".to_string(),
        action: "ModifyDBInstance",
        params: vec![
            ("DBInstanceIdentifier", "emu-insights-modify".to_string()),
            ("DatabaseInsightsMode", "turbo".to_string()),
        ],
        code: INVALID_PARAMETER_VALUE,
        value: "turbo".to_string(),
        member_path: "databaseInsightsMode",
        requirement: value_set(DATABASE_INSIGHTS_MODE_SET),
    });
    rows.push(Row {
        case: "CreateDBInstanceReadReplica, the same value outside that set".to_string(),
        action: "CreateDBInstanceReadReplica",
        params: vec![
            ("DBInstanceIdentifier", "emu-insights-replica".to_string()),
            (
                "SourceDBInstanceIdentifier",
                "emu-insights-source".to_string(),
            ),
            ("DatabaseInsightsMode", "TURBO".to_string()),
        ],
        code: INVALID_PARAMETER_VALUE,
        value: "TURBO".to_string(),
        member_path: "databaseInsightsMode",
        requirement: value_set(DATABASE_INSIGHTS_MODE_SET),
    });
    rows.push(Row {
        case: "CreateDBInstance, a value outside that set".to_string(),
        action: "CreateDBInstance",
        params: vec![
            ("DBInstanceIdentifier", "emu-insights-create".to_string()),
            ("Engine", "mysql".to_string()),
            ("DBInstanceClass", "db.t3.micro".to_string()),
            ("DatabaseInsightsMode", "standard-plus".to_string()),
        ],
        code: INVALID_PARAMETER_VALUE,
        value: "standard-plus".to_string(),
        member_path: "databaseInsightsMode",
        requirement: value_set(DATABASE_INSIGHTS_MODE_SET),
    });
    rows.push(Row {
        case: "DescribeDBMajorEngineVersions, the same page size below the same bound"
            .to_string(),
        action: "DescribeDBMajorEngineVersions",
        params: vec![("MaxRecords", "19".to_string())],
        code: INVALID_PARAMETER_VALUE,
        value: "19".to_string(),
        member_path: "maxRecords",
        requirement: "Member must have value greater than or equal to 20".to_string(),
    });
    rows.push(Row {
        case: "SwitchoverBlueGreenDeployment, an identifier its pattern does not admit"
            .to_string(),
        action: "SwitchoverBlueGreenDeployment",
        params: vec![(
            "BlueGreenDeploymentIdentifier",
            "9bgd-not-an-identifier".to_string(),
        )],
        code: INVALID_PARAMETER_VALUE,
        value: "9bgd-not-an-identifier".to_string(),
        member_path: "blueGreenDeploymentIdentifier",
        requirement: "Member must satisfy regular expression pattern: [A-Za-z][0-9A-Za-z-:._]*"
            .to_string(),
    });

    rows
}

/// RULE 1 and RULE 2 together: the clause is the same for every row and the code is the one the
/// operation answers that class under.
#[tokio::test]
async fn a_broken_constraint_carries_the_code_of_the_operation_that_carried_it() {
    let router = emulator();

    for row in rows() {
        let params: Vec<(&str, &str)> = row
            .params
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        let body = expect_error(
            &row.case,
            call(&router, row.action, &params).await,
            400,
            row.code,
        );
        let expected = format!(
            "1 validation error detected: Value '{}' at '{}' failed to satisfy constraint: {}",
            row.value, row.member_path, row.requirement
        );
        let message = text(&body, "Message");
        assert_eq!(
            message, expected,
            "case {:?}: expected {expected:?}, got {message:?}",
            row.case
        );
        // The envelope is the one every refusal of this front door carries, whichever code it
        // travels with.
        let fault = text(&body, "Type");
        assert_eq!(
            fault, "Sender",
            "case {:?}: expected a Sender fault, got {body}",
            row.case
        );
    }
}

/// RULE 2's other half: the sets themselves are unchanged — a value either type ADMITS is
/// accepted, so the reordering above moved the listing and nothing else.
#[tokio::test]
async fn a_value_the_published_set_admits_is_still_accepted() {
    let router = emulator();

    // Every value `EngineFamily` declares is accepted, in the order the clause does NOT state
    // them in — one proxy per family.
    for (index, engine_family) in ["MYSQL", "POSTGRESQL", "SQLSERVER"].iter().enumerate() {
        let case = format!("a proxy of the {engine_family} family");
        let name = format!("emu-admitted-family-{index}");
        let mut params: Vec<(&str, String)> = vec![("DBProxyName", name.clone())];
        params.extend(proxy_rest(engine_family));
        let params: Vec<(&str, &str)> = params
            .iter()
            .map(|(member, value)| (*member, value.as_str()))
            .collect();
        let created = expect_ok(&case, call(&router, "CreateDBProxy", &params).await);
        assert_eq!(
            text(&created, "EngineFamily"),
            *engine_family,
            "case {case:?}: expected the created proxy to report its family, got {created}"
        );
    }

    // And a `DatabaseInsightsMode` the type admits is taken by the instance that reports it.
    expect_ok(
        "the instance the insights mode is set on",
        call(
            &router,
            "CreateDBInstance",
            &[
                ("DBInstanceIdentifier", "emu-insights-admitted"),
                ("Engine", "mysql"),
                ("DBInstanceClass", "db.t3.micro"),
            ],
        )
        .await,
    );
    wait_for_settle();
    let modified = expect_ok(
        "a database insights mode the type admits",
        call(
            &router,
            "ModifyDBInstance",
            &[
                ("DBInstanceIdentifier", "emu-insights-admitted"),
                ("DatabaseInsightsMode", "standard"),
            ],
        )
        .await,
    );
    assert_eq!(
        text(&modified, "DatabaseInsightsMode"),
        "standard",
        "case \"a database insights mode the type admits\": expected the instance to report it, \
         got {modified}"
    );
}
