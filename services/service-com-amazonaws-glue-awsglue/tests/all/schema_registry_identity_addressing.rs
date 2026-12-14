// SPDX-License-Identifier: CC0-1.0

//! How a schema-registry request ADDRESSES the registry or the schema set it is about, and
//! what the registry refuses an address with.
//!
//! RULE: a registry is addressed either by its `RegistryName` or by its `RegistryArn`, and a
//! schema set either by the registry-and-schema name pair or by its own `SchemaArn` — so a
//! wrapper carrying both forms states two addresses for one resource and a wrapper carrying
//! neither states none. Each is a bad parameter, answered before anything is read or written
//! with 400 `InvalidInputException` and the sentence that states the requirement; an ARN that
//! is no ARN of the resource the member names is refused by naming that member. Every
//! operation that resolves one of the two wrappers answers one of these the same way, because
//! what is judged is the SHAPE of the reference and not what it resolves to.
//!
//! A name member is held to the length the type a registry and a schema set are named by
//! declares (`SchemaRegistryNameString`, length 1..255, from
//! `smithy_query(query="operation",operation="CreateRegistry,CreateSchema")`): a value past
//! it earns the registry's own refusal naming the member, and a value AT it is served.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rows differ along what the rule generalises over: which OPERATION resolves the wrapper
//! (a read, an update, a delete, a create, a listing, a version registration), which of the
//! two wrappers it carries, whether the two addresses agree, which member carries the ARN,
//! and which name member is past its bound.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, error_code, error_message, ok, ACCOUNT_ID, REGION};

/// The registry every row of this suite addresses.
const REGISTRY: &str = "payments-registry";

/// The schema set it holds.
const SCHEMA: &str = "payments-schema";

/// The definition that schema set's one version holds.
const AVRO: &str =
    r#"{"type":"record","name":"Payment","fields":[{"name":"id","type":"string"}]}"#;

/// The whole `Message` a `RegistryId` carrying BOTH of its members earns.
const REGISTRY_ID_BOTH: &str =
    "One of registryName or registryArn has to be provided, both cannot be provided.";

/// The whole `Message` a `RegistryId` carrying NEITHER of them earns.
const REGISTRY_ID_NEITHER: &str = "At least one of registryName or registryArn has to be provided.";

/// The whole `Message` a `SchemaId` addressing a schema set both ways earns.
const SCHEMA_ID_BOTH: &str = "One of (registryName and schemaName) or schemaArn has to be \
     provided, both cannot be provided.";

/// The whole `Message` a `SchemaId` addressing none earns.
const SCHEMA_ID_NEITHER: &str =
    "At least one of (registryName and schemaName) or schemaArn has to be provided.";

/// The whole `Message` a member carrying a value that is no ARN of the resource it names
/// earns: the fixed sentence and the member, in the spelling the registry's own messages use.
fn parameter_not_valid(parameter: &str) -> String {
    format!(
        "The parameter value contains one or more characters that are not valid. Parameter \
         Name: {parameter}"
    )
}

/// The whole `Message` a name member past the length its type declares earns.
fn name_outside_its_length(parameter: &str) -> String {
    format!("The resource name contains too many or too few characters. Parameter Name: {parameter}")
}

/// The ARN of registry `name` as this endpoint mints it.
fn registry_arn(name: &str) -> String {
    format!("arn:aws:glue:{REGION}:{ACCOUNT_ID}:registry/{name}")
}

/// The ARN of schema set `schema` of registry `registry`, as this endpoint mints it.
fn schema_arn(registry: &str, schema: &str) -> String {
    format!("arn:aws:glue:{REGION}:{ACCOUNT_ID}:schema/{registry}/{schema}")
}

/// An emulator holding [`REGISTRY`] with [`SCHEMA`] in it, one version registered — so every
/// refusal below is answered about a resource that EXISTS, which is what makes it a verdict
/// on the reference rather than a miss.
async fn emulator_holding_a_schema() -> MultiServiceRouter {
    let router = emulator();
    ok(&router, "CreateRegistry", &json!({ "RegistryName": REGISTRY })).await;
    ok(
        &router,
        "CreateSchema",
        &json!({
            "RegistryId": { "RegistryName": REGISTRY },
            "SchemaName": SCHEMA,
            "DataFormat": "AVRO",
            "SchemaDefinition": AVRO,
        }),
    )
    .await;
    router
}

/// The request `operation` sends carrying `registry_id` as its `RegistryId`, with whatever
/// else that operation requires.
fn with_registry_id(operation: &str, registry_id: &Value) -> Value {
    match operation {
        "UpdateRegistry" => json!({ "RegistryId": registry_id, "Description": "updated" }),
        "CreateSchema" => json!({
            "RegistryId": registry_id,
            "SchemaName": "a-new-schema",
            "DataFormat": "AVRO",
        }),
        _ => json!({ "RegistryId": registry_id }),
    }
}

/// The same for an operation carrying a `SchemaId`.
fn with_schema_id(operation: &str, schema_id: &Value) -> Value {
    match operation {
        "GetSchemaByDefinition" | "RegisterSchemaVersion" => {
            json!({ "SchemaId": schema_id, "SchemaDefinition": AVRO })
        }
        "DeleteSchemaVersions" => json!({ "SchemaId": schema_id, "Versions": "1" }),
        "UpdateSchema" => json!({ "SchemaId": schema_id, "Compatibility": "NONE" }),
        _ => json!({ "SchemaId": schema_id }),
    }
}

/// The operations that resolve a `RegistryId`: a read, an update, a delete, and a create
/// into the registry.
const REGISTRY_ID_OPERATIONS: [&str; 4] = [
    "GetRegistry",
    "UpdateRegistry",
    "DeleteRegistry",
    "CreateSchema",
];

/// The operations that resolve a `SchemaId`: a read, an update, the read by definition, a
/// version registration and a version listing.
const SCHEMA_ID_OPERATIONS: [&str; 5] = [
    "GetSchema",
    "UpdateSchema",
    "GetSchemaByDefinition",
    "RegisterSchemaVersion",
    "ListSchemaVersions",
];

/// Assert one refusal: 400, `InvalidInputException`, and the `Message` verbatim.
async fn assert_bad_parameter(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
    expected: &str,
) {
    let (status, refused) = call(router, operation, body).await;
    assert_eq!(
        status, 400,
        "case {case}: expected {operation} to answer 400, got {status} with {refused}"
    );
    assert!(
        error_code(&refused).ends_with("InvalidInputException"),
        "case {case}: expected {operation} to answer InvalidInputException, got {} in \
         {refused}",
        error_code(&refused)
    );
    assert_eq!(
        error_message(&refused),
        expected,
        "case {case}: expected {operation} to state {expected:?}, got {:?}",
        error_message(&refused)
    );
}

/// A `RegistryId` carrying both of its members addresses no registry, whether or not the two
/// name one — and every operation that resolves one answers that the same way, leaving the
/// registry exactly as it was.
#[tokio::test]
async fn a_registry_id_carrying_both_members_is_refused() {
    let router = emulator_holding_a_schema().await;
    let rows = [
        (
            "both members naming one registry",
            json!({ "RegistryName": REGISTRY, "RegistryArn": registry_arn(REGISTRY) }),
        ),
        (
            "both members naming different registries",
            json!({ "RegistryName": REGISTRY, "RegistryArn": registry_arn("another-registry") }),
        ),
        (
            "both members, the ARN naming a registry nothing created",
            json!({ "RegistryName": REGISTRY, "RegistryArn": registry_arn("never-created") }),
        ),
        (
            "both members, the ARN belonging to another Region",
            json!({
                "RegistryName": REGISTRY,
                "RegistryArn": format!("arn:aws:glue:eu-west-1:{ACCOUNT_ID}:registry/{REGISTRY}"),
            }),
        ),
    ];

    for (case, registry_id) in rows {
        for operation in REGISTRY_ID_OPERATIONS {
            let case = format!("{case}, through {operation}");
            assert_bad_parameter(
                &router,
                &case,
                operation,
                &with_registry_id(operation, &registry_id),
                REGISTRY_ID_BOTH,
            )
            .await;
        }
    }

    // Nothing of the refused calls landed: the registry is still there, still readable by
    // either address on its own.
    for (case, registry_id) in [
        ("by name", json!({ "RegistryName": REGISTRY })),
        ("by ARN", json!({ "RegistryArn": registry_arn(REGISTRY) })),
    ] {
        let read = ok(&router, "GetRegistry", &json!({ "RegistryId": registry_id })).await;
        assert_eq!(
            read["RegistryName"].as_str().unwrap_or_default(),
            REGISTRY,
            "case {case}: the refused calls must leave the registry readable, got {read}"
        );
    }
}

/// The same for a `SchemaId` that addresses a schema set both by the name pair and by its own
/// ARN.
#[tokio::test]
async fn a_schema_id_carrying_both_addresses_is_refused() {
    let router = emulator_holding_a_schema().await;
    let arn = schema_arn(REGISTRY, SCHEMA);
    let rows = [
        (
            "the ARN beside the schema name",
            json!({ "SchemaArn": arn, "SchemaName": SCHEMA }),
        ),
        (
            "the ARN beside the whole name pair",
            json!({ "SchemaArn": arn, "SchemaName": SCHEMA, "RegistryName": REGISTRY }),
        ),
        (
            "the ARN beside the registry name alone",
            json!({ "SchemaArn": arn, "RegistryName": REGISTRY }),
        ),
        (
            "the ARN beside a name pair of another schema set",
            json!({ "SchemaArn": arn, "SchemaName": "another-schema", "RegistryName": REGISTRY }),
        ),
    ];

    for (case, schema_id) in rows {
        for operation in SCHEMA_ID_OPERATIONS {
            let case = format!("{case}, through {operation}");
            assert_bad_parameter(
                &router,
                &case,
                operation,
                &with_schema_id(operation, &schema_id),
                SCHEMA_ID_BOTH,
            )
            .await;
        }
    }

    // The schema set is untouched: it is still readable, and still holds the one version its
    // create registered.
    let read = ok(
        &router,
        "GetSchema",
        &json!({ "SchemaId": { "RegistryName": REGISTRY, "SchemaName": SCHEMA } }),
    )
    .await;
    assert_eq!(
        read["LatestSchemaVersion"].as_i64().unwrap_or_default(),
        1,
        "the refused calls must leave the schema set holding its one version, got {read}"
    );
}

/// A wrapper carrying NEITHER address states none, which every operation that resolves one
/// answers with the sentence that states the requirement.
#[tokio::test]
async fn a_wrapper_carrying_no_address_is_refused() {
    let router = emulator_holding_a_schema().await;

    for operation in REGISTRY_ID_OPERATIONS {
        let case = format!("an empty RegistryId through {operation}");
        assert_bad_parameter(
            &router,
            &case,
            operation,
            &with_registry_id(operation, &json!({})),
            REGISTRY_ID_NEITHER,
        )
        .await;
    }
    for operation in SCHEMA_ID_OPERATIONS {
        let case = format!("an empty SchemaId through {operation}");
        assert_bad_parameter(
            &router,
            &case,
            operation,
            &with_schema_id(operation, &json!({})),
            SCHEMA_ID_NEITHER,
        )
        .await;
    }
}

/// An ARN member carrying a value that is no ARN of the resource the member names is refused
/// by NAMING that member, whatever makes the value wrong.
#[tokio::test]
async fn an_arn_of_another_resource_is_refused_by_naming_the_member() {
    let router = emulator_holding_a_schema().await;

    let registry_arns = [
        (
            "a Glue ARN of a table",
            format!("arn:aws:glue:{REGION}:{ACCOUNT_ID}:table/sales/orders"),
        ),
        (
            "a Glue ARN of a schema set",
            schema_arn(REGISTRY, SCHEMA),
        ),
        ("a truncated Glue ARN", "arn:aws:glue:".to_string()),
        (
            "a registry ARN carrying a deeper resource path",
            format!("arn:aws:glue:{REGION}:{ACCOUNT_ID}:registry/outer/inner"),
        ),
    ];
    for (case, arn) in registry_arns {
        for operation in REGISTRY_ID_OPERATIONS {
            let case = format!("{case} as a RegistryArn, through {operation}");
            assert_bad_parameter(
                &router,
                &case,
                operation,
                &with_registry_id(operation, &json!({ "RegistryArn": arn })),
                &parameter_not_valid("registryArn"),
            )
            .await;
        }
    }

    let schema_arns = [
        (
            "a Glue ARN of a registry",
            registry_arn(REGISTRY),
        ),
        (
            "a Glue ARN of a database",
            format!("arn:aws:glue:{REGION}:{ACCOUNT_ID}:database/sales"),
        ),
        ("a truncated Glue ARN", "arn:aws:glue:".to_string()),
        (
            "a schema ARN naming no registry",
            format!("arn:aws:glue:{REGION}:{ACCOUNT_ID}:schema/only-one-name"),
        ),
    ];
    for (case, arn) in schema_arns {
        for operation in SCHEMA_ID_OPERATIONS {
            let case = format!("{case} as a SchemaArn, through {operation}");
            assert_bad_parameter(
                &router,
                &case,
                operation,
                &with_schema_id(operation, &json!({ "SchemaArn": arn })),
                &parameter_not_valid("schemaArn"),
            )
            .await;
        }
    }
}

/// The length the type a registry and a schema set are named by declares: one character past
/// it is the registry's own refusal, naming the member the value was sent at, and the value
/// AT the bound is served.
#[tokio::test]
async fn a_name_past_its_modelled_length_is_refused_by_naming_the_member() {
    let router = emulator_holding_a_schema().await;
    // `SchemaRegistryNameString`, length 1..255.
    let longest = "r".repeat(255);
    let one_too_long = "r".repeat(256);

    let past_the_bound: Vec<(String, &str, Value, &str)> = vec![
        (
            "a RegistryName inside a RegistryId".to_string(),
            "GetRegistry",
            json!({ "RegistryId": { "RegistryName": one_too_long } }),
            "registryName",
        ),
        (
            "a RegistryName a create states".to_string(),
            "CreateRegistry",
            json!({ "RegistryName": one_too_long }),
            "registryName",
        ),
        (
            "a RegistryName a schema create states".to_string(),
            "CreateSchema",
            json!({
                "RegistryId": { "RegistryName": one_too_long },
                "SchemaName": "a-new-schema",
                "DataFormat": "AVRO",
            }),
            "registryName",
        ),
        (
            "a SchemaName a create states".to_string(),
            "CreateSchema",
            json!({
                "RegistryId": { "RegistryName": REGISTRY },
                "SchemaName": one_too_long,
                "DataFormat": "AVRO",
            }),
            "schemaName",
        ),
        (
            "a SchemaName inside a SchemaId".to_string(),
            "GetSchema",
            json!({ "SchemaId": { "RegistryName": REGISTRY, "SchemaName": one_too_long } }),
            "schemaName",
        ),
        (
            "a RegistryName inside a SchemaId".to_string(),
            "ListSchemaVersions",
            json!({ "SchemaId": { "RegistryName": one_too_long, "SchemaName": SCHEMA } }),
            "registryName",
        ),
    ];
    for (case, operation, body, parameter) in past_the_bound {
        assert_bad_parameter(
            &router,
            &case,
            operation,
            &body,
            &name_outside_its_length(parameter),
        )
        .await;
    }

    // The name AT the bound is a name, and the create is served: the refusal above is the
    // bound and not the length of the value.
    let created = ok(
        &router,
        "CreateRegistry",
        &json!({ "RegistryName": longest }),
    )
    .await;
    assert_eq!(
        created["RegistryName"].as_str().unwrap_or_default(),
        longest,
        "a name at the published bound must be served, got {created}"
    );
    let read = ok(
        &router,
        "GetRegistry",
        &json!({ "RegistryId": { "RegistryName": longest } }),
    )
    .await;
    assert_eq!(
        read["RegistryName"].as_str().unwrap_or_default(),
        longest,
        "the registry created at the bound must be readable, got {read}"
    );
}
