// SPDX-License-Identifier: CC0-1.0

//! `ImportTable` into a name a table an import's TASK has already created stands under.
//!
//! RULE under test: a request that asks for a table to be created under a name the account
//! already holds a table of in the Region asks to recreate a table that is there and is
//! refused SYNCHRONOUSLY, 400 `ResourceInUseException` ("You attempted to recreate an
//! existing table", the `ResourceInUseException` doc) with the sentence this service states
//! for a taken name — `Table already exists: ` and the `TableName` the request carried —
//! and registers nothing. WHAT that table is doing makes no difference, and neither does how
//! it came to be: a table the import that created it is STILL FILLING is a table of that
//! name exactly as a settled one is, so the refusal holds from the instant the task created
//! it rather than from the instant its import settled.
//!
//! The boundary the rows pin on the other side: creating the target table is the task's own
//! work ("the table id corresponding to the table created by the import task",
//! `ImportTableDescription$TableId`), so a name the task has NOT created a table under yet is
//! held by nobody and a second import of it is accepted as a job of its own — the race
//! `import_target_name_race` pins, and the discriminator between the two rules is whether a
//! table of the name is there when the request lands.
//!
//! The rows differ along what the rule generalises over: WHAT the table holding the name is
//! doing when the second request lands (still being filled, left by a task that failed on its
//! source, settled and serving) and, for the boundary row, a name no table stands under yet.
//! Every call is driven over the wire through the same `MultiServiceRouter` the emulator's
//! front doors use, with Amazon S3 mounted beside DynamoDB on ONE engine so the source really
//! is a bucket that service holds, and every status a caller must wait for is POLLED.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_dynamodb_dynamodb_20120810::state;

use crate::emulator::{
    call, create_bucket, emulator_with_s3, error_code, import_when_terminal, message, ok,
    put_object, table_once_created, table_when, REGION,
};

/// The bucket the readable rows read their source from.
const BUCKET: &str = "import-into-a-created-table";

/// A bucket the object store holds none of: a source the task cannot read, which fails the
/// job and still leaves the table it declared.
const MISSING_BUCKET: &str = "import-into-a-created-table-absent";

/// One `TableCreationParameters` declaring a single `HASH` key of type `S`: every row is
/// about the NAME, not the shape.
fn parameters(name: &str) -> Value {
    json!({
        "TableName": name,
        "KeySchema": [{"AttributeName": "Part", "KeyType": "HASH"}],
        "AttributeDefinitions": [{"AttributeName": "Part", "AttributeType": "S"}],
        "BillingMode": "PAY_PER_REQUEST",
    })
}

/// One import of `bucket` into `name`, in the DynamoDB JSON form a table export writes.
fn import_request(name: &str, bucket: &str) -> Value {
    json!({
        "S3BucketSource": {"S3Bucket": bucket, "S3KeyPrefix": "import-data/"},
        "InputFormat": "DYNAMODB_JSON",
        "TableCreationParameters": parameters(name),
    })
}

/// The `ImportArn` of an answered `ImportTableDescription`.
fn import_arn(body: &Value) -> String {
    body["ImportTableDescription"]["ImportArn"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The `ImportArn`s the catalogue holds for the table named `name`.
async fn imports_for(router: &MultiServiceRouter, name: &str) -> Vec<String> {
    ok(
        router,
        "ListImports",
        json!({"TableArn": state::table_arn(REGION, name)}),
    )
    .await["ImportSummaryList"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|summary| {
            summary["ImportArn"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// Poll `DescribeTable` until the account holds the table `name` — the precondition that makes
/// the next request a recreate of a table that is THERE ([`table_once_created`]).
async fn created_table(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    table_once_created(router, case, REGION, name).await
}

/// One row: the table the first import creates, the source it reads, and whether the second
/// request lands while the table is still being filled or once the job has settled.
struct Case {
    /// What this row is about, named in every assertion it raises.
    case: &'static str,
    /// The table both requests of the row name.
    table: &'static str,
    /// The bucket the source is read from.
    bucket: &'static str,
    /// Whether the suite waits for the first job to reach a terminal status before the
    /// second request lands.
    settled_first: bool,
    /// The `ImportStatus` the first job's own task reaches: a job that read its source
    /// completes, and one whose bucket the object store holds none of fails.
    terminal: &'static str,
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            case: "a table the import that created it is still filling",
            table: "CreatedByARunningTask",
            bucket: BUCKET,
            settled_first: false,
            terminal: "COMPLETED",
        },
        Case {
            case: "a table a task that could not read its source created",
            table: "CreatedByAFailingTask",
            bucket: MISSING_BUCKET,
            settled_first: false,
            terminal: "FAILED",
        },
        Case {
            case: "a table the import that created it has finished filling",
            table: "CreatedByASettledTask",
            bucket: BUCKET,
            settled_first: true,
            terminal: "COMPLETED",
        },
    ]
}

#[tokio::test]
async fn an_import_into_a_table_an_import_task_created_is_refused_while_it_is_still_filling() {
    let router = emulator_with_s3();
    create_bucket(&router, BUCKET).await;
    put_object(
        &router,
        BUCKET,
        "import-data/data.json",
        format!("{}\n", json!({"Item": {"Part": {"S": "imported"}}})).into_bytes(),
    )
    .await;

    for row in cases() {
        let case = row.case;
        let first = ok(&router, "ImportTable", import_request(row.table, row.bucket)).await;
        assert_eq!(
            first["ImportTableDescription"]["ImportStatus"],
            json!("IN_PROGRESS"),
            "case {case:?}: the first import of a free name is accepted and runs, got {first}"
        );
        let first_arn = import_arn(&first);
        if row.settled_first {
            import_when_terminal(&router, case, &first_arn).await;
        }

        // The precondition: a table of the name is THERE, whatever the job that created it
        // is still doing.
        let created = created_table(&router, case, row.table).await;
        assert_eq!(
            created["TableArn"],
            json!(state::table_arn(REGION, row.table)),
            "case {case:?}: the task created the table the import declared, got {created}"
        );

        // So a second import naming it asks to recreate a table that is there.
        let (status, refused) = call(&router, "ImportTable", import_request(row.table, row.bucket))
            .await;
        assert_eq!(
            (
                status,
                error_code(&refused).as_str(),
                message(&refused).as_str(),
            ),
            (
                400,
                "ResourceInUseException",
                format!("Table already exists: {}", row.table).as_str(),
            ),
            "case {case:?}: a name a table stands under is refused when the request lands, \
             got {status} with {refused}"
        );

        // And the refusal registered nothing: the catalogue still holds the one job that
        // created the table, and that job still settles into the status its own task reached.
        let held = imports_for(&router, row.table).await;
        assert_eq!(
            held,
            vec![first_arn.clone()],
            "case {case:?}: a refused import registers no job, so the catalogue holds only \
             {first_arn}, got {held:?}"
        );
        let described = import_when_terminal(&router, case, &first_arn).await;
        assert_eq!(
            (
                described["ImportArn"].clone(),
                described["ImportStatus"].clone(),
            ),
            (json!(first_arn), json!(row.terminal)),
            "case {case:?}: the first job is still the job it was and reaches {}, got \
             {described}",
            row.terminal
        );

        // And the table the name belongs to is left exactly as its own task filled it: the
        // refused request wrote nothing into it.
        let settled = table_when(&router, case, REGION, row.table, |table| {
            table["TableStatus"] == json!("ACTIVE")
        })
        .await;
        let expected_items = i64::from(row.bucket == BUCKET);
        assert_eq!(
            settled["ItemCount"].as_i64().unwrap_or_default(),
            expected_items,
            "case {case:?}: the table holds what its own task loaded and nothing the refused \
             request carried, got {settled}"
        );
    }
}

#[tokio::test]
async fn an_import_of_a_name_no_task_has_created_a_table_under_yet_is_accepted() {
    let router = emulator_with_s3();
    create_bucket(&router, BUCKET).await;
    put_object(
        &router,
        BUCKET,
        "import-data/data.json",
        format!("{}\n", json!({"Item": {"Part": {"S": "imported"}}})).into_bytes(),
    )
    .await;

    // The other side of the discriminator: while the task has not created the table, the
    // name is held by nobody, so a second request for it is a job of its own rather than a
    // refusal. No reader is consulted in between, because a poll for the table is exactly
    // the wait that would make the name taken.
    let table = "NotCreatedYet";
    let first = ok(&router, "ImportTable", import_request(table, BUCKET)).await;
    let (status, second) = call(&router, "ImportTable", import_request(table, BUCKET)).await;
    assert_eq!(
        (status, second["ImportTableDescription"]["ImportStatus"].clone()),
        (200, json!("IN_PROGRESS")),
        "case a name no table stands under: the second import is a job of its own, got \
         {status} with {second}"
    );
    let (first_arn, second_arn) = (import_arn(&first), import_arn(&second));
    assert_ne!(
        first_arn, second_arn,
        "case a name no table stands under: each accepted request answers an ImportArn of its \
         own, got {first_arn} and {second_arn}"
    );
    let mut held = imports_for(&router, table).await;
    held.sort();
    let mut expected = vec![first_arn, second_arn];
    expected.sort();
    assert_eq!(
        held, expected,
        "case a name no table stands under: both accepted jobs are registered, got {held:?}"
    );
}
