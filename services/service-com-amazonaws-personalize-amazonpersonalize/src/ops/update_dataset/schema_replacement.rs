// SPDX-License-Identifier: CC0-1.0

//! Replacing a dataset's schema, end to end over the wire.
//!
//! RULE: `UpdateDataset` replaces the schema of the dataset it names with the one the
//! request names, and a replacement may only ADD fields — a document that no longer
//! declares a field the dataset's current schema declares is refused with the modelled
//! `InvalidInputException` naming the fields it left out, leaving the dataset exactly as it
//! was. A dataset of a type whose schema this service does not replace at all is refused
//! naming that type, whatever the replacement declares. An accepted replacement is what
//! every later read of the dataset reports: its `schemaArn` is the named schema, its
//! `latestDatasetUpdate` describes that replacement, and the columns the ingestion plane
//! validates a record against are the new document's.
//!
//! Every case drives the production `MultiServiceRouter` with a buffered awsJson1_1
//! request (`POST /`, `X-Amz-Target: AmazonPersonalize.<Operation>`), so what is asserted
//! is what a signing AWS client would see — routing, deserialization, constraint
//! validation, the handler and serialization included.
//!
//! The tables below are rows of the class the rule generalises over: which dataset type
//! the schema is written for, how many fields the replacement adds or drops, the order and
//! the casing the surviving fields are spelled in, and which of the two ARNs a request
//! names resolves to nothing. The recorded case — a Users schema replaced by one that
//! drops a metadata field — is one row among them.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The region the test's SigV4 credential scope names; every minted ARN is scoped to it.
const REGION: &str = "us-east-1";

/// The account id every emulated ARN carries (`emulator_server::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = "000000000000";

/// The terminal status of a create and of an update in this emulator.
const STATUS_ACTIVE: &str = "ACTIVE";

/// One emulator over one shared engine, driven through the same `dispatch` the served
/// socket path uses. The engine is kept beside the router so a case can also read the
/// INGESTION registry this control plane writes a dataset's columns into.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<::engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The suite drives unsigned requests, so signature verification is off; the
        // `Authorization` header below is still what routes the request and names the
        // region, exactly as a signed client's would.
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// Call `operation` with `body`, returning the HTTP status and the parsed response.
    async fn call(&self, operation: &str, body: Value) -> (u16, Value) {
        let request = ::http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("AmazonPersonalize.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEMULATOR/20260101/{REGION}\
                     /personalize/aws4_request, SignedHeaders=host, Signature=0"
                ),
            )
            .body(::bytes::Bytes::from(
                ::serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            ::serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// The schema document the INGESTION registry validates this dataset's records
    /// against, or `None` for a dataset it does not hold.
    fn ingested_schema(&self, dataset_arn: &str) -> Option<String> {
        crate::state::ingestion_registry(&*self.engine)
            .and_then(|registry| registry.lock().dataset_mut(dataset_arn)?.schema.clone())
    }
}

/// The `__type` discriminator an awsJson error body carries, or `""`.
fn error_code(body: &Value) -> &str {
    body.get("__type").and_then(Value::as_str).unwrap_or("")
}

/// The `message` an awsJson error body carries, or `""`.
fn error_message(body: &Value) -> &str {
    body.get("message").and_then(Value::as_str).unwrap_or("")
}

/// An Avro record schema for `dataset_type` declaring `fields`, in the Avro JSON format
/// `CreateSchema` documents.
fn avro_schema(dataset_type: &str, fields: &[&str]) -> String {
    let declared: Vec<Value> = fields
        .iter()
        .map(|field| json!({"name": field, "type": "string"}))
        .collect();
    json!({
        "type": "record",
        "name": dataset_type,
        "namespace": "com.amazonaws.personalize.schema",
        "fields": declared,
        "version": "1.0",
    })
    .to_string()
}

/// The fields a schema for `dataset_type` declares: the ones that type requires, in the
/// upper-case spelling a Personalize schema writes them in, followed by `metadata`.
///
/// The required names come from the service's own per-type set
/// (`crate::state::required_schema_fields`), because `CreateSchema` refuses a document that
/// omits one of them — so no row of these tables can drop one.
fn fields_of(dataset_type: &str, metadata: &[&str]) -> Vec<String> {
    crate::state::required_schema_fields(dataset_type)
        .unwrap_or_default()
        .iter()
        .map(|field| field.to_ascii_uppercase())
        .chain(metadata.iter().map(|field| (*field).to_string()))
        .collect()
}

/// Create a schema for `dataset_type` declaring the required fields plus `metadata`, and
/// return its ARN and the document it was created from.
async fn create_schema(
    emulator: &Emulator,
    name: &str,
    dataset_type: &str,
    metadata: &[&str],
    case: &str,
) -> (String, String) {
    let fields = fields_of(dataset_type, metadata);
    let document = avro_schema(
        dataset_type,
        &fields.iter().map(String::as_str).collect::<Vec<&str>>(),
    );
    let (status, body) = emulator
        .call("CreateSchema", json!({"name": name, "schema": document}))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateSchema to answer 200, got {status} {body:?}"
    );
    let arn = body["schemaArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a schemaArn, got {body:?}"))
        .to_string();
    (arn, document)
}

/// Create a dataset group and return its ARN.
async fn create_group(emulator: &Emulator, name: &str, case: &str) -> String {
    let (status, body) = emulator
        .call("CreateDatasetGroup", json!({"name": name}))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateDatasetGroup to answer 200, got {status} {body:?}"
    );
    body["datasetGroupArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a datasetGroupArn, got {body:?}"))
        .to_string()
}

/// Create a dataset of `dataset_type` against `schema_arn` in `group_arn`, and return its
/// ARN.
async fn create_dataset(
    emulator: &Emulator,
    group_arn: &str,
    schema_arn: &str,
    dataset_type: &str,
    case: &str,
) -> String {
    let (status, body) = emulator
        .call(
            "CreateDataset",
            json!({
                "name": format!("ds-{}", dataset_type.to_ascii_lowercase()),
                "schemaArn": schema_arn,
                "datasetGroupArn": group_arn,
                "datasetType": dataset_type,
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateDataset to answer 200, got {status} {body:?}"
    );
    body["datasetArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a datasetArn, got {body:?}"))
        .to_string()
}

/// The `dataset` `DescribeDataset` reports for `dataset_arn`.
async fn describe(emulator: &Emulator, dataset_arn: &str, case: &str) -> Value {
    let (status, body) = emulator
        .call("DescribeDataset", json!({"datasetArn": dataset_arn}))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeDataset to answer 200, got {status} {body:?}"
    );
    body["dataset"].clone()
}

/// One dataset ready to have its schema replaced: the group, the dataset, and the schema
/// it was created against.
struct Fixture {
    dataset_arn: String,
    schema_arn: String,
    schema_document: String,
}

/// Create a group, a schema for `dataset_type` declaring `metadata` beside the required
/// fields, and a dataset of that type against it.
async fn fixture(
    emulator: &Emulator,
    slug: &str,
    dataset_type: &str,
    metadata: &[&str],
    case: &str,
) -> Fixture {
    let group_arn = create_group(emulator, &format!("dsg-{slug}"), case).await;
    let (schema_arn, schema_document) =
        create_schema(emulator, &format!("schema-{slug}"), dataset_type, metadata, case).await;
    let dataset_arn =
        create_dataset(emulator, &group_arn, &schema_arn, dataset_type, case).await;
    Fixture {
        dataset_arn,
        schema_arn,
        schema_document,
    }
}

/// One row of the acceptance table: the dataset type, the metadata fields its schema
/// declares now, and the ones the replacement declares.
struct ReplacementRow {
    case: &'static str,
    slug: &'static str,
    dataset_type: &'static str,
    /// The metadata fields beside the type's required ones, before the replacement.
    before: &'static [&'static str],
    /// The metadata fields the replacement declares. Every `before` field is still there,
    /// so the replacement only adds.
    after: &'static [&'static str],
}

/// Replacements that only ADD, across the dataset types this service replaces the schema
/// of, across how many fields they add, and across the spelling and the order the surviving
/// fields keep.
const ACCEPTED: &[ReplacementRow] = &[
    // The shape the recorded unit set up, replaced the other way round: the dataset's
    // Users schema gains a field.
    ReplacementRow {
        case: "a Users schema gains one metadata field",
        slug: "users-add",
        dataset_type: "Users",
        before: &["AGE", "LOCALE"],
        after: &["AGE", "LOCALE", "GENDER"],
    },
    // A schema that declared nothing but its required fields.
    ReplacementRow {
        case: "an Action_Interactions schema gains its first metadata field",
        slug: "action-interactions-add",
        dataset_type: "Action_Interactions",
        before: &[],
        after: &["IMPRESSION"],
    },
    // Several fields at once.
    ReplacementRow {
        case: "an Items schema gains three metadata fields",
        slug: "items-add",
        dataset_type: "Items",
        before: &["GENRES"],
        after: &["GENRES", "PRICE", "CREATION_TIMESTAMP", "DESCRIPTION"],
    },
    // The surviving fields are re-ordered and re-cased: a field is the same field
    // whatever case it is written in, so nothing was dropped here.
    ReplacementRow {
        case: "an Actions schema re-orders and re-cases its surviving fields",
        slug: "actions-reorder",
        dataset_type: "Actions",
        before: &["VALUE", "EXPIRATION_TIMESTAMP"],
        after: &["expiration_timestamp", "EXTRA_METADATA", "value"],
    },
    // The replacement declares exactly what the current schema declares, in the same
    // spelling: an update that changes which schema the dataset points at and nothing else.
    ReplacementRow {
        case: "an Action_Interactions schema is replaced by an identical document",
        slug: "action-interactions-same",
        dataset_type: "Action_Interactions",
        before: &["IMPRESSION"],
        after: &["IMPRESSION"],
    },
];

#[tokio::test]
async fn an_accepted_replacement_is_what_every_later_read_reports() {
    let emulator = Emulator::new();

    for row in ACCEPTED {
        let case = row.case;
        let setup = fixture(&emulator, row.slug, row.dataset_type, row.before, case).await;
        let before = describe(&emulator, &setup.dataset_arn, case).await;
        assert_eq!(
            before["latestDatasetUpdate"],
            Value::Null,
            "case {case:?}: expected no latestDatasetUpdate before any update, got {before:?}"
        );
        // What the ingestion plane validates this dataset's records against before the
        // replacement: the document the create associated with it.
        assert_eq!(
            emulator.ingested_schema(&setup.dataset_arn),
            Some(setup.schema_document.clone()),
            "case {case:?}: expected the created dataset's own columns to be ingested against"
        );

        let (replacement_arn, replacement_document) = create_schema(
            &emulator,
            &format!("schema-{}-v2", row.slug),
            row.dataset_type,
            row.after,
            case,
        )
        .await;

        let (status, body) = emulator
            .call(
                "UpdateDataset",
                json!({"datasetArn": setup.dataset_arn, "schemaArn": replacement_arn}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateDataset to answer 200, got {status} {body:?}"
        );
        assert_eq!(
            body["datasetArn"].as_str(),
            Some(setup.dataset_arn.as_str()),
            "case {case:?}: expected the updated dataset's ARN, got {body:?}"
        );

        let after = describe(&emulator, &setup.dataset_arn, case).await;
        assert_eq!(
            after["schemaArn"].as_str(),
            Some(replacement_arn.as_str()),
            "case {case:?}: expected DescribeDataset to report the replacement schema, got \
             {after:?}"
        );
        assert_eq!(
            after["latestDatasetUpdate"]["schemaArn"].as_str(),
            Some(replacement_arn.as_str()),
            "case {case:?}: expected latestDatasetUpdate to name the replacement, got {after:?}"
        );
        assert_eq!(
            after["latestDatasetUpdate"]["status"].as_str(),
            Some(STATUS_ACTIVE),
            "case {case:?}: expected the update to report {STATUS_ACTIVE}, got {after:?}"
        );
        // The update has its own instants, and the dataset's own last-updated stamp moved
        // with it: neither is before the dataset was created.
        let created = before["creationDateTime"].as_f64().unwrap_or_else(|| {
            panic!("case {case:?}: expected a creationDateTime, got {before:?}")
        });
        for member in ["creationDateTime", "lastUpdatedDateTime"] {
            let reported = after["latestDatasetUpdate"][member]
                .as_f64()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected the update's {member}, got {after:?}")
                });
            assert!(
                reported >= created,
                "case {case:?}: expected the update's {member} at or after the dataset's \
                 creation {created}, got {reported}"
            );
        }
        let updated = after["lastUpdatedDateTime"].as_f64().unwrap_or_else(|| {
            panic!("case {case:?}: expected a lastUpdatedDateTime, got {after:?}")
        });
        assert!(
            updated >= created,
            "case {case:?}: expected the dataset's lastUpdatedDateTime at or after its \
             creation {created}, got {updated}"
        );
        // Everything else about the dataset is what the create made it.
        for member in ["name", "datasetArn", "datasetGroupArn", "datasetType"] {
            assert_eq!(
                after[member], before[member],
                "case {case:?}: expected {member} to survive the replacement, got {after:?}"
            );
        }
        // A replacement is a replacement on the data plane too: a record put into this
        // dataset is validated against the document the update named, not the one the
        // create did.
        assert_eq!(
            emulator.ingested_schema(&setup.dataset_arn),
            Some(replacement_document),
            "case {case:?}: expected the ingested columns to be the replacement's"
        );
        // The schema the dataset no longer uses is untouched and still readable.
        let (status, body) = emulator
            .call("DescribeSchema", json!({"schemaArn": setup.schema_arn}))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the replaced schema to survive, got {status} {body:?}"
        );
    }
}

/// One row of the refusal table: the metadata fields the dataset's schema declares, the
/// ones the replacement declares, and the fields it therefore drops.
struct DropRow {
    case: &'static str,
    slug: &'static str,
    dataset_type: &'static str,
    before: &'static [&'static str],
    after: &'static [&'static str],
    /// The dropped fields, in the order the dataset's current schema declares them.
    dropped: &'static [&'static str],
}

/// Replacements that drop a field: one field, several, and one that adds a field while
/// dropping another, over three dataset types. A row can only drop a field the type does
/// not require, because `CreateSchema` refuses a document missing a required one.
const REFUSED: &[DropRow] = &[
    // The recorded case: a Users schema whose replacement no longer declares LOCALE.
    DropRow {
        case: "a Users replacement drops LOCALE",
        slug: "users-drop",
        dataset_type: "Users",
        before: &["AGE", "LOCALE"],
        after: &["AGE"],
        dropped: &["LOCALE"],
    },
    DropRow {
        case: "a Users replacement drops every metadata field",
        slug: "users-drop-all",
        dataset_type: "Users",
        before: &["AGE", "LOCALE", "GENDER"],
        after: &[],
        dropped: &["AGE", "LOCALE", "GENDER"],
    },
    DropRow {
        case: "an Items replacement adds one field and drops another",
        slug: "items-swap",
        dataset_type: "Items",
        before: &["GENRES", "PRICE"],
        after: &["PRICE", "DESCRIPTION"],
        dropped: &["GENRES"],
    },
    DropRow {
        case: "an Actions replacement drops its only metadata field",
        slug: "actions-drop",
        dataset_type: "Actions",
        before: &["VALUE"],
        after: &[],
        dropped: &["VALUE"],
    },
    // The dropped names are reported LOWER-CASED however the schema spells them, so a
    // schema declaring them in mixed or lower case reads the same as one shouting them.
    DropRow {
        case: "a Users replacement drops two fields the schema spells in mixed case",
        slug: "users-drop-mixed-case",
        dataset_type: "Users",
        before: &["Locale", "ageBracket", "GENDER"],
        after: &["GENDER"],
        dropped: &["Locale", "ageBracket"],
    },
];

/// The refusal a replacement dropping `dropped` answers with: the fixed two-sentence text,
/// whose one variable part is the bracketed list of the omitted names, lower-cased however
/// the schema declares them.
fn dropped_fields_message(dropped: &[&str]) -> String {
    let names: Vec<String> = dropped
        .iter()
        .map(|field| field.to_ascii_lowercase())
        .collect();
    format!(
        "Missing field(s) in new schema: [{}]. Deletion of schema fields is not supported yet.",
        names.join(", ")
    )
}

#[tokio::test]
async fn a_replacement_that_drops_a_field_is_refused_and_changes_nothing() {
    let emulator = Emulator::new();

    for row in REFUSED {
        let case = row.case;
        let setup = fixture(&emulator, row.slug, row.dataset_type, row.before, case).await;
        let (replacement_arn, _) = create_schema(
            &emulator,
            &format!("schema-{}-v2", row.slug),
            row.dataset_type,
            row.after,
            case,
        )
        .await;

        let (status, body) = emulator
            .call(
                "UpdateDataset",
                json!({"datasetArn": setup.dataset_arn, "schemaArn": replacement_arn}),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected UpdateDataset to refuse the replacement, got {status} \
             {body:?}"
        );
        assert!(
            error_code(&body).contains("InvalidInputException"),
            "case {case:?}: expected InvalidInputException, got {body:?}"
        );
        // The refusal names exactly the fields the replacement left out, lower-cased and in
        // the order the dataset's current schema declares them, and says that deleting a
        // schema field is what is not supported — not that the document is incomplete for
        // its dataset type.
        let expected = dropped_fields_message(row.dropped);
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: expected the message {expected:?}, got {body:?}"
        );

        // Nothing moved: the dataset still uses the schema it was created with, has no
        // update to describe, and the data plane still validates against the old columns.
        let after = describe(&emulator, &setup.dataset_arn, case).await;
        assert_eq!(
            after["schemaArn"].as_str(),
            Some(setup.schema_arn.as_str()),
            "case {case:?}: expected the refused replacement to leave the schema, got {after:?}"
        );
        assert_eq!(
            after["latestDatasetUpdate"],
            Value::Null,
            "case {case:?}: expected no latestDatasetUpdate after a refusal, got {after:?}"
        );
        assert_eq!(
            emulator.ingested_schema(&setup.dataset_arn),
            Some(setup.schema_document.clone()),
            "case {case:?}: expected the ingested columns to be unchanged"
        );
    }
}

/// One row of the unsupported-type table: the metadata fields the dataset's schema
/// declares, and the ones the document it is pointed at declares.
struct UnsupportedRow {
    case: &'static str,
    slug: &'static str,
    before: &'static [&'static str],
    after: &'static [&'static str],
}

/// The schema of a dataset of a type this service does not replace the schema of
/// (`crate::state::DATASET_TYPES_WITHOUT_SCHEMA_REPLACEMENT`) is not replaced whatever the
/// replacement document holds: one that adds a field, one identical to the current
/// document, and one that drops a field — which would be refused for dropping it if the
/// type were replaceable at all.
const UNSUPPORTED: &[UnsupportedRow] = &[
    UnsupportedRow {
        case: "an Interactions replacement that adds a metadata field",
        slug: "interactions-add",
        before: &[],
        after: &["EVENT_TYPE"],
    },
    UnsupportedRow {
        case: "an Interactions replacement identical to the current document",
        slug: "interactions-same",
        before: &["EVENT_TYPE"],
        after: &["EVENT_TYPE"],
    },
    UnsupportedRow {
        case: "an Interactions replacement that drops a metadata field",
        slug: "interactions-drop",
        before: &["EVENT_TYPE"],
        after: &[],
    },
];

/// The dataset type the rows above are written for, in the spelling `CreateDataset` takes.
const UNSUPPORTED_TYPE: &str = "Interactions";

/// What a replacement asked for a dataset of a type this service does not replace the
/// schema of answers. Written out here rather than read from `crate::state`: a test that
/// asserted the handler's own helper would pass whatever that helper said.
fn unsupported_message(dataset_arn: &str) -> String {
    format!(
        "Failed to update dataset: {dataset_arn}. Updates to {} dataset is not supported.",
        UNSUPPORTED_TYPE.to_ascii_uppercase()
    )
}

#[tokio::test]
async fn a_dataset_of_an_unreplaceable_type_keeps_the_schema_it_was_created_with() {
    let emulator = Emulator::new();

    for row in UNSUPPORTED {
        let case = row.case;
        let setup = fixture(&emulator, row.slug, UNSUPPORTED_TYPE, row.before, case).await;
        let (replacement_arn, _) = create_schema(
            &emulator,
            &format!("schema-{}-v2", row.slug),
            UNSUPPORTED_TYPE,
            row.after,
            case,
        )
        .await;

        let (status, body) = emulator
            .call(
                "UpdateDataset",
                json!({"datasetArn": setup.dataset_arn, "schemaArn": replacement_arn}),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected UpdateDataset to refuse the replacement, got {status} \
             {body:?}"
        );
        assert!(
            error_code(&body).contains("InvalidInputException"),
            "case {case:?}: expected InvalidInputException, got {body:?}"
        );
        let expected = unsupported_message(&setup.dataset_arn);
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: expected the message {expected:?}, got {body:?}"
        );

        // Nothing moved: the dataset still uses the schema it was created with, has no
        // update to describe, and the data plane still validates against those columns.
        let after = describe(&emulator, &setup.dataset_arn, case).await;
        assert_eq!(
            after["schemaArn"].as_str(),
            Some(setup.schema_arn.as_str()),
            "case {case:?}: expected the refused replacement to leave the schema, got {after:?}"
        );
        assert_eq!(
            after["latestDatasetUpdate"],
            Value::Null,
            "case {case:?}: expected no latestDatasetUpdate after a refusal, got {after:?}"
        );
        assert_eq!(
            emulator.ingested_schema(&setup.dataset_arn),
            Some(setup.schema_document.clone()),
            "case {case:?}: expected the ingested columns to be unchanged"
        );
    }
}

#[tokio::test]
async fn an_arn_that_names_nothing_is_refused_as_the_resource_it_names() {
    let emulator = Emulator::new();
    let case = "not-found setup";
    let setup = fixture(&emulator, "not-found", "Users", &["AGE"], case).await;
    let (other_arn, _) =
        create_schema(&emulator, "schema-not-found-v2", "Users", &["AGE"], case).await;

    let absent_dataset =
        format!("arn:aws:personalize:{REGION}:{ACCOUNT}:dataset/dsg-absent/USERS");
    let absent_schema = format!("arn:aws:personalize:{REGION}:{ACCOUNT}:schema/absent");

    // Each row names one ARN that resolves to nothing, and the sentence this service words
    // that KIND of missing resource with.
    let rows: &[(&str, &str, &str, String)] = &[
        (
            "a datasetArn that holds no dataset",
            absent_dataset.as_str(),
            other_arn.as_str(),
            format!("The given dataset does not exist: {absent_dataset}"),
        ),
        (
            "a schemaArn that holds no schema",
            setup.dataset_arn.as_str(),
            absent_schema.as_str(),
            format!("Resource Arn {absent_schema} does not exist."),
        ),
    ];

    for (case, dataset_arn, schema_arn, expected) in rows {
        let (status, body) = emulator
            .call(
                "UpdateDataset",
                json!({"datasetArn": dataset_arn, "schemaArn": schema_arn}),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected UpdateDataset to refuse the call, got {status} {body:?}"
        );
        assert!(
            error_code(&body).contains("ResourceNotFoundException"),
            "case {case:?}: expected ResourceNotFoundException, got {body:?}"
        );
        assert_eq!(
            error_message(&body),
            expected.as_str(),
            "case {case:?}: expected the message {expected:?}, got {body:?}"
        );
    }

    // Neither refusal touched the dataset.
    let after = describe(&emulator, &setup.dataset_arn, case).await;
    assert_eq!(
        after["schemaArn"].as_str(),
        Some(setup.schema_arn.as_str()),
        "case {case:?}: expected the dataset's schema to be unchanged, got {after:?}"
    );
    assert_eq!(
        after["latestDatasetUpdate"],
        Value::Null,
        "case {case:?}: expected no latestDatasetUpdate after a refusal, got {after:?}"
    );
}

#[tokio::test]
async fn successive_replacements_each_become_the_latest_update() {
    let emulator = Emulator::new();
    let case = "successive replacements of one Users dataset";
    let setup = fixture(&emulator, "successive", "Users", &["AGE"], case).await;

    // Each step adds a field to the one before it, so every replacement is a superset of
    // the dataset's schema AT THAT POINT — which is the one the previous update left.
    let mut metadata: Vec<&str> = vec!["AGE"];
    let steps: &[&str] = &["LOCALE", "GENDER", "SUBSCRIPTION"];
    let mut previous_schema = setup.schema_arn.clone();
    for (index, added) in steps.iter().enumerate() {
        metadata.push(added);
        let (replacement_arn, document) = create_schema(
            &emulator,
            &format!("schema-successive-v{}", index + 2),
            "Users",
            &metadata,
            case,
        )
        .await;
        let (status, body) = emulator
            .call(
                "UpdateDataset",
                json!({"datasetArn": setup.dataset_arn, "schemaArn": replacement_arn}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the replacement adding {added} to be accepted, got \
             {status} {body:?}"
        );

        let after = describe(&emulator, &setup.dataset_arn, case).await;
        assert_eq!(
            after["schemaArn"].as_str(),
            Some(replacement_arn.as_str()),
            "case {case:?}: expected the schema added {added} to be in force, got {after:?}"
        );
        assert_eq!(
            after["latestDatasetUpdate"]["schemaArn"].as_str(),
            Some(replacement_arn.as_str()),
            "case {case:?}: expected the latest update to name the newest schema, got {after:?}"
        );
        assert_eq!(
            emulator.ingested_schema(&setup.dataset_arn),
            Some(document),
            "case {case:?}: expected the ingested columns to follow the newest schema"
        );

        // Going BACK to the schema this step replaced would drop the field it added, so
        // the same superset rule refuses it against the dataset's new schema.
        let (status, body) = emulator
            .call(
                "UpdateDataset",
                json!({"datasetArn": setup.dataset_arn, "schemaArn": previous_schema}),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a roll-back past {added} to be refused, got {status} \
             {body:?}"
        );
        let expected = dropped_fields_message(&[added]);
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: expected the message {expected:?}, got {body:?}"
        );
        previous_schema = replacement_arn;
    }
}

/// One row of the dataset-type partition: a dataset type, the casing the create writes it
/// in, the upper-case name the service identifies it by, and whether a replacement is
/// applied to a dataset of that type at all.
struct DatasetTypeRow {
    case: &'static str,
    slug: &'static str,
    /// The `datasetType` the create writes, in the casing this row exercises.
    written_as: &'static str,
    /// The upper-case spelling the service reports the type as, and names it by in the
    /// refusal.
    identified_as: &'static str,
    /// Whether a replacement for a dataset of this type is applied rather than refused.
    replaced: bool,
}

/// Every dataset type this service accepts, each row writing its type in a casing of its
/// own, and whether `UpdateDataset` replaces the schema of a dataset of that type.
///
/// The five types are the whole set the model documents for the create's type member
/// (`smithy_query(query="doc", shape="CreateDatasetRequest", member="datasetType")`: "One of
/// the following (case insensitive) values: Interactions, Items, Users, Actions,
/// Action_Interactions"), so this table is the partition itself rather than the types the
/// recorded unit happened to use. The item-interaction records every model of a group is
/// fitted to are the ones whose columns a later call does not redefine, so a dataset of that
/// type is refused and one of each other type is replaced — and because the create matches
/// the type case-insensitively, which side of the partition a dataset falls on, and the word
/// the refusal names, do not depend on the casing the create was written in.
const DATASET_TYPE_PARTITION: &[DatasetTypeRow] = &[
    DatasetTypeRow {
        case: "an Interactions dataset created with the documented spelling",
        slug: "partition-interactions",
        written_as: "Interactions",
        identified_as: "INTERACTIONS",
        replaced: false,
    },
    DatasetTypeRow {
        case: "an Interactions dataset created in lower case",
        slug: "partition-interactions-lower",
        written_as: "interactions",
        identified_as: "INTERACTIONS",
        replaced: false,
    },
    DatasetTypeRow {
        case: "an Interactions dataset created in upper case",
        slug: "partition-interactions-upper",
        written_as: "INTERACTIONS",
        identified_as: "INTERACTIONS",
        replaced: false,
    },
    DatasetTypeRow {
        case: "an Items dataset created in mixed case",
        slug: "partition-items",
        written_as: "iTeMs",
        identified_as: "ITEMS",
        replaced: true,
    },
    DatasetTypeRow {
        case: "a Users dataset created in lower case",
        slug: "partition-users",
        written_as: "users",
        identified_as: "USERS",
        replaced: true,
    },
    DatasetTypeRow {
        case: "an Actions dataset created with the documented spelling",
        slug: "partition-actions",
        written_as: "Actions",
        identified_as: "ACTIONS",
        replaced: true,
    },
    DatasetTypeRow {
        case: "an Action_Interactions dataset created in lower case",
        slug: "partition-action-interactions",
        written_as: "action_interactions",
        identified_as: "ACTION_INTERACTIONS",
        replaced: true,
    },
];

/// Which dataset types a schema replacement is refused for, over the whole set of them.
///
/// One replacement shape — a document that only ADDS a field, which the superset rule
/// accepts — asked of a dataset of every type in turn, so the only thing varying across the
/// rows is the type of the dataset and the casing its create wrote that type in.
#[tokio::test]
async fn a_replacement_is_refused_for_exactly_the_unreplaceable_dataset_types() {
    let emulator = Emulator::new();

    for row in DATASET_TYPE_PARTITION {
        let case = row.case;
        let setup = fixture(&emulator, row.slug, row.written_as, &[], case).await;
        let before = describe(&emulator, &setup.dataset_arn, case).await;
        assert_eq!(
            before["datasetType"].as_str(),
            Some(row.identified_as),
            "case {case:?}: expected the dataset to report its type as {:?}, got {before:?}",
            row.identified_as
        );

        let (replacement_arn, replacement_document) = create_schema(
            &emulator,
            &format!("schema-{}-v2", row.slug),
            row.written_as,
            &["EXTRA_FIELD"],
            case,
        )
        .await;
        let (status, body) = emulator
            .call(
                "UpdateDataset",
                json!({"datasetArn": setup.dataset_arn, "schemaArn": replacement_arn}),
            )
            .await;

        if row.replaced {
            assert_eq!(
                status, 200,
                "case {case:?}: expected UpdateDataset to apply the replacement, got {status} \
                 {body:?}"
            );
            let after = describe(&emulator, &setup.dataset_arn, case).await;
            assert_eq!(
                after["schemaArn"].as_str(),
                Some(replacement_arn.as_str()),
                "case {case:?}: expected the replacement schema to be reported, got {after:?}"
            );
            assert_eq!(
                emulator.ingested_schema(&setup.dataset_arn),
                Some(replacement_document),
                "case {case:?}: expected the ingested columns to be the replacement's"
            );
        } else {
            assert_eq!(
                status, 400,
                "case {case:?}: expected UpdateDataset to refuse the replacement, got {status} \
                 {body:?}"
            );
            assert!(
                error_code(&body).contains("InvalidInputException"),
                "case {case:?}: expected InvalidInputException, got {body:?}"
            );
            // The fixed sentence, whose variable parts are the ARN the request named and the
            // type of the dataset it names.
            let expected = format!(
                "Failed to update dataset: {}. Updates to {} dataset is not supported.",
                setup.dataset_arn, row.identified_as
            );
            assert_eq!(
                error_message(&body),
                expected,
                "case {case:?}: expected the message {expected:?}, got {body:?}"
            );
            let after = describe(&emulator, &setup.dataset_arn, case).await;
            assert_eq!(
                after["schemaArn"].as_str(),
                Some(setup.schema_arn.as_str()),
                "case {case:?}: expected the refused replacement to leave the schema, got \
                 {after:?}"
            );
            assert_eq!(
                after["latestDatasetUpdate"],
                Value::Null,
                "case {case:?}: expected no latestDatasetUpdate after a refusal, got {after:?}"
            );
            assert_eq!(
                emulator.ingested_schema(&setup.dataset_arn),
                Some(setup.schema_document.clone()),
                "case {case:?}: expected the ingested columns to be unchanged"
            );
        }
    }
}
