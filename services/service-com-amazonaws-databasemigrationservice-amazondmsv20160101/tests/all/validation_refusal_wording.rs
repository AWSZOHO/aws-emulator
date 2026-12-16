// SPDX-License-Identifier: CC0-1.0

//! How DMS WORDS a request it refuses — end to end over the real wire path (`POST /` with
//! `X-Amz-Target: AmazonDMSv20160101.<Op>` and an awsJson1_1 body), so the error code, the
//! status and every character of the message are the ones a client reads.
//!
//! An error message is part of the contract, so each rule below is about the words as much as
//! about the code:
//!
//! 1. A value outside what an enumerated MEMBER admits is stated with the member's value set
//!    listed in the order the MEMBER's own documentation publishes it, where it publishes
//!    one; a member whose documentation publishes no list states its set as presented, even
//!    when it targets an enum declaring the very same values.
//! 2. A request refused against the MODEL's own rules comes back under the
//!    modelled-validation code for the operations of the data migration API, and under the
//!    parameter-value code DMS answers a refused argument with for every other operation.
//! 3. A required parameter naming a resource by its ARN that the request left out is stated
//!    in DMS's own missing-parameter sentence, naming the parameter as the MODEL spells it,
//!    while an absent member of any other class keeps AWS's constraint envelope.
//! 4. A value outside the event source types DMS announces is stated in the one sentence DMS
//!    words for that catalog — the pair it announces, which is wider than the one-value enum
//!    the model declares — wherever the value was read: the member the model types as that
//!    enum, refused by the request boundary, and the members it types as a plain string,
//!    refused by the handlers.
//! 5. A value an endpoint's engine-settings block does not admit is stated by DMS's
//!    endpoint-settings layer, naming the settings block, the role the request declared the
//!    endpoint in and the field, rather than in the constraint envelope.
//! 6. The sentence a filtered report answers when its `Filters` select nothing is DMS's own
//!    per resource kind, so the data migration report's names that resource as DMS spells it.
//!
//! The rows of each case span what its rule generalises over: the operation, the member and
//! the enum it targets, which rule the argument broke, how the value misses the set, and the
//! role an endpoint was declared in.

use serde_json::{json, Value};

use crate::migration_task_slice::{error_code, text, Emulator};

/// The error code DMS answers a refused argument with, for every operation but those of the
/// data migration API.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// The error code a request refused against the MODEL's own rules comes back under for the
/// operations of the data migration API, which is the code the framework's own boundary
/// renderer answers with.
const VALIDATION: &str = "ValidationException";

/// The error `DescribeDataMigrations` models for a filtered report that selects nothing.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundFault";

/// The whole message AWS's constraint envelope carries for ONE broken rule.
fn one_violation_envelope(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// Assert that `operation` refuses `body` with `code` and exactly `message`.
async fn assert_refused(
    emulator: &Emulator,
    case: &str,
    operation: &str,
    body: &Value,
    code: &str,
    message: &str,
) {
    let (status, response) = emulator.call(operation, body).await;
    assert_eq!(
        (status, error_code(&response), text(&response, "/message")),
        (400, code.to_string(), message.to_string()),
        "case {case:?} on {operation}: expected 400 {code} {message:?}, got {status} {response}"
    );
}

#[tokio::test]
async fn an_enum_member_states_the_value_set_its_own_documentation_publishes() {
    let emulator = Emulator::new();

    // `(case, operation, body, member path, value, stated set, code)`.
    //
    // `StartDataMigration$StartType` publishes its values: "Specifies the start type for the
    // data migration. Valid values include start-replication, reload-target, and
    // resume-processing"
    // (`smithy_query(query="doc",shape="StartDataMigrationMessage",member="StartType")`),
    // which is NOT the declaration order of the enum it targets
    // (`smithy_query(query="shape",shape="StartReplicationMigrationTypeValue")` ->
    // ["reload-target", "resume-processing", "start-replication"]).
    //
    // `StartReplicationTask$StartReplicationTaskType` targets an enum declaring the same
    // three values (`StartReplicationTaskTypeValue` -> ["start-replication",
    // "resume-processing", "reload-target"]) and its documentation publishes no list, so its
    // set is stated as presented — which is how one order can belong to a member rather than
    // to a value set.
    let rows: Vec<(&str, &str, Value, &str, &str, &str, &str)> = vec![
        (
            "a start type the member does not admit",
            "StartDataMigration",
            json!({ "DataMigrationIdentifier": "dm-absent", "StartType": "resume" }),
            "startType",
            "resume",
            "start-replication, reload-target, resume-processing",
            VALIDATION,
        ),
        (
            "an admitted start type in the wrong case",
            "StartDataMigration",
            json!({ "DataMigrationIdentifier": "dm-absent", "StartType": "Reload-Target" }),
            "startType",
            "Reload-Target",
            "start-replication, reload-target, resume-processing",
            VALIDATION,
        ),
        (
            "no characters at all",
            "StartDataMigration",
            json!({ "DataMigrationIdentifier": "dm-absent", "StartType": "" }),
            "startType",
            "",
            "start-replication, reload-target, resume-processing",
            VALIDATION,
        ),
        (
            "the same three values on a member publishing no list",
            "StartReplicationTask",
            json!({
                "ReplicationTaskArn": "arn:aws:dms:us-east-1:000000000000:task:ABSENT",
                "StartReplicationTaskType": "resume",
            }),
            "startReplicationTaskType",
            "resume",
            "start-replication, resume-processing, reload-target",
            INVALID_PARAMETER_VALUE,
        ),
        (
            // Another enum of another operation, which DMS publishes an order of its own for
            // — stated alike wherever that set is carried.
            "an origin outside the set its enum admits",
            "StartMetadataModelImport",
            json!({
                "MigrationProjectIdentifier": "mp-absent",
                "Origin": "BOTH",
                "SelectionRules": r#"{"rules":[]}"#,
            }),
            "origin",
            "BOTH",
            "TARGET, SOURCE",
            INVALID_PARAMETER_VALUE,
        ),
    ];

    for (case, operation, body, path, value, value_set, code) in rows {
        let message = one_violation_envelope(&format!(
            "Value '{value}' at '{path}' failed to satisfy constraint: Member must satisfy \
             enum value set: [{value_set}]"
        ));
        assert_refused(&emulator, case, operation, &body, code, &message).await;
    }
}

#[tokio::test]
async fn an_absent_required_arn_parameter_is_refused_in_the_missing_parameter_sentence() {
    let emulator = Emulator::new();

    // `(case, operation, body, parameter)`: the required ARN parameter of four operations,
    // left out, with every other member the operation takes well formed.
    let rows: Vec<(&str, &str, Value, &str)> = vec![
        (
            "the report addressed by a replication config",
            "DescribeReplicationTableStatistics",
            json!({}),
            "ReplicationConfigArn",
        ),
        (
            "the assessment addressed by a replication task",
            "StartReplicationTaskAssessment",
            json!({}),
            "ReplicationTaskArn",
        ),
        (
            "another operation taking the same parameter",
            "StopReplicationTask",
            json!({}),
            "ReplicationTaskArn",
        ),
        (
            "an endpoint a connection test is addressed by",
            "TestConnection",
            json!({ "ReplicationInstanceArn": "arn:aws:dms:us-east-1:000000000000:rep:ABSENT" }),
            "EndpointArn",
        ),
    ];

    for (case, operation, body, parameter) in rows {
        let message = format!("The parameter {parameter} must be provided and must not be blank.");
        assert_refused(
            &emulator,
            case,
            operation,
            &body,
            INVALID_PARAMETER_VALUE,
            &message,
        )
        .await;
    }

    // An absent member that is NOT a parameter naming a resource by ARN keeps the envelope:
    // the sentence belongs to that class of parameter and not to every absent member.
    let others: Vec<(&str, &str, Value, &str)> = vec![
        (
            "a structure argument",
            "ModifyConversionConfiguration",
            json!({ "MigrationProjectIdentifier": "mp-absent" }),
            "conversionConfiguration",
        ),
        (
            "a rules document",
            "DescribeMetadataModel",
            json!({ "MigrationProjectIdentifier": "mp-absent", "Origin": "SOURCE" }),
            "selectionRules",
        ),
        (
            "an identifier rather than an ARN",
            "DescribeExtensionPackAssociations",
            json!({}),
            "migrationProjectIdentifier",
        ),
    ];

    for (case, operation, body, path) in others {
        let message = one_violation_envelope(&format!(
            "Value null at '{path}' failed to satisfy constraint: Member must not be null"
        ));
        assert_refused(
            &emulator,
            case,
            operation,
            &body,
            INVALID_PARAMETER_VALUE,
            &message,
        )
        .await;
    }
}

#[tokio::test]
async fn an_unannounced_event_source_type_is_refused_in_the_event_source_sentence() {
    let emulator = Emulator::new();

    // The one sentence DMS words for that catalog, whichever member carried the value and
    // whichever layer read it: it names the pair DMS announces and not the value sent.
    let message = "Invalid event source type. Valid types are 'replication-instance', \
                   'replication-task'";

    // `(case, operation, body, code)`. `DescribeEvents$SourceType` is the member the model
    // types as the enum `SourceType` (`smithy_query(query="shape",shape="SourceType")` ->
    // ["replication-instance"]), so the request boundary refuses it before any handler runs
    // and the refusal carries the code DMS answers a refused argument with; the other two
    // operations' `SourceType` is a plain string their own handlers read against the same
    // catalog, and a value no entry of that catalog matches is a value the service will not
    // accept, so every row answers the one code DMS states for that — wherever the value was
    // read — and the one sentence it words for that catalog.
    let rows: Vec<(&str, &str, Value, &str)> = vec![
        (
            "a DMS resource type that generates no events",
            "DescribeEvents",
            json!({ "SourceType": "endpoint" }),
            INVALID_PARAMETER_VALUE,
        ),
        (
            "a type of no resource at all",
            "DescribeEvents",
            json!({ "SourceType": "not-a-source" }),
            INVALID_PARAMETER_VALUE,
        ),
        (
            "an announced type in the wrong case",
            "DescribeEvents",
            json!({ "SourceType": "Replication-Instance" }),
            INVALID_PARAMETER_VALUE,
        ),
        (
            "the same catalog on a report whose handler reads it",
            "DescribeEventCategories",
            json!({ "SourceType": "endpoint" }),
            INVALID_PARAMETER_VALUE,
        ),
        (
            "the same catalog on a subscription create",
            "CreateEventSubscription",
            json!({
                "SubscriptionName": "es-source-type",
                "SnsTopicArn": "arn:aws:sns:us-east-1:000000000000:dms-events",
                "SourceType": "endpoint",
            }),
            INVALID_PARAMETER_VALUE,
        ),
    ];

    for (case, operation, body, code) in rows {
        assert_refused(&emulator, case, operation, &body, code, message).await;
    }
}

#[tokio::test]
async fn a_refused_endpoint_setting_is_stated_by_the_endpoint_settings_layer() {
    let emulator = Emulator::new();

    // `(case, role, settings member, settings shape, field, value)`. The plugin name is the
    // recorded shape of the defect: `PostgreSQLSettings$PluginName` targets `PluginNameValue`
    // (`smithy_query(query="shape",shape="PluginNameValue")` -> ["no-preference",
    // "test-decoding", "pglogical"]), so a value outside it is refused by the request
    // boundary. The rows span the role the endpoint is declared in, the settings block and
    // the field, and the sentence names all three.
    let rows: Vec<(&str, &str, &str, &str, &str, Value)> = vec![
        (
            "a source endpoint's PostgreSQL plugin",
            "source",
            "PostgreSQLSettings",
            "PostgreSQLSettings",
            "pluginName",
            json!({ "PluginName": "wal2json" }),
        ),
        (
            "a target endpoint's PostgreSQL plugin",
            "target",
            "PostgreSQLSettings",
            "PostgreSQLSettings",
            "pluginName",
            json!({ "PluginName": "wal2json" }),
        ),
        (
            // Another engine's block, another field, another value set
            // (`smithy_query(query="shape",shape="TargetDbType")` -> ["specific-database",
            // "multiple-databases"]).
            "a target endpoint's MySQL target database type",
            "target",
            "MySQLSettings",
            "MySQLSettings",
            "targetDbType",
            json!({ "TargetDbType": "every-database" }),
        ),
    ];

    for (case, role, member, settings, field, block) in rows {
        let body = json!({
            "EndpointIdentifier": format!("endpoint-settings-{role}-{field}"),
            "EndpointType": role,
            "EngineName": "postgres",
            member: block,
        });
        let message = format!("Invalid value provided for {settings} {role} field {field}");
        assert_refused(
            &emulator,
            case,
            "CreateEndpoint",
            &body,
            INVALID_PARAMETER_VALUE,
            &message,
        )
        .await;
    }

    // A refused argument of the request ITSELF is not an endpoint setting, so it keeps the
    // envelope: the endpoint-settings sentence belongs to the settings blocks alone.
    let message = one_violation_envelope(
        "Value 'SOURCE' at 'endpointType' failed to satisfy constraint: Member must satisfy \
         enum value set: [source, target]",
    );
    assert_refused(
        &emulator,
        "an endpoint role outside the set its enum admits",
        "CreateEndpoint",
        &json!({
            "EndpointIdentifier": "endpoint-settings-role",
            "EndpointType": "SOURCE",
            "EngineName": "postgres",
        }),
        INVALID_PARAMETER_VALUE,
        &message,
    )
    .await;

    // And a settings block the engine DOES admit creates the endpoint, so the refusals above
    // are about the value and not about carrying a settings block at all.
    let created = emulator
        .ok(
            "a plugin the field admits",
            "CreateEndpoint",
            &json!({
                "EndpointIdentifier": "endpoint-settings-admitted",
                "EndpointType": "source",
                "EngineName": "postgres",
                "PostgreSQLSettings": { "PluginName": "pglogical" },
            }),
        )
        .await;
    assert_eq!(
        text(&created, "/Endpoint/PostgreSQLSettings/PluginName"),
        "pglogical",
        "case \"a plugin the field admits\": expected the setting to be persisted, got {created}"
    );
}

#[tokio::test]
async fn a_filtered_data_migration_report_that_selects_nothing_names_the_resource() {
    let emulator = Emulator::new();

    // Fixed text, with no variable part: neither the filter names nor the values the request
    // carried are quoted back, so every row reads the same sentence. The rows span the filter
    // names the report publishes (`smithy_query(query="doc",
    // shape="DescribeDataMigrationsMessage",member="Filters")`) and how many values one
    // filter carries.
    let message = "DMS can't find Data Migrations that match the provided filters. Change the \
                   filter values, and try again.";
    let rows: Vec<(&str, Value)> = vec![
        (
            "a migration identifier nobody holds",
            json!([{ "Name": "data-migration-identifier", "Values": ["dm-nobody-holds"] }]),
        ),
        (
            "a project no migration belongs to",
            json!([{ "Name": "migration-project-identifier", "Values": ["mp-nobody-holds"] }]),
        ),
        (
            "several values, none of them held",
            json!([{
                "Name": "data-migration-identifier",
                "Values": ["dm-nobody-holds", "dm-nobody-else-holds"],
            }]),
        ),
    ];

    for (case, filters) in rows {
        assert_refused(
            &emulator,
            case,
            "DescribeDataMigrations",
            &json!({ "Filters": filters }),
            RESOURCE_NOT_FOUND,
            message,
        )
        .await;
    }

    // An UNFILTERED report is narrowed by nothing, so it still answers with what the account
    // holds — which here is nothing.
    let described = emulator
        .ok(
            "an unfiltered report of an empty account",
            "DescribeDataMigrations",
            &json!({}),
        )
        .await;
    assert_eq!(
        described
            .pointer("/DataMigrations")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(0),
        "case \"an unfiltered report of an empty account\": expected an empty listing, got \
         {described}"
    );
}
