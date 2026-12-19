// SPDX-License-Identifier: CC0-1.0

//! WHEN a write whose billed cost is larger than its table's whole per-second rate follows
//! ANOTHER such write on a table that has just been created.
//!
//! RULE: the capacity a table provisions is a sustained rate and not a per-request ceiling, so
//! no single write is refused FOR its size — and that holds for the write that arrives on the
//! deficit a previous such write left, not only for the first one. A draw larger than one second
//! of the rate ([`large_write_on_a_table_seconds_old`] holds the first-write half of the rule)
//! is served while the table has not already been lent, ahead of its own refill, more than the
//! greater of the documented burst window's worth of its rate ("DynamoDB currently retains up to
//! 300 seconds (5 minutes) of unused read and write capacity", Developer Guide, "Using burst
//! capacity effectively") and this one draw's own billed cost. So a client that writes a large
//! item to a table it has just created and then writes it again TRANSACTIONALLY — which "require
//! two write capacity units per 1 KB" and so costs twice what the single-item write of the same
//! item cost, more than a small table's whole window of credit — is served both times and
//! charged what each consumed; a RUN of such writes still runs the lending out and is then
//! refused `ProvisionedThroughputExceededException` (HTTP 400, a modelled error of every write
//! surface, `smithy_query(query="operation", operation="PutItem")`) with the fixed sentence that
//! quota states and the `ThrottlingReason` of the ceiling that bound.
//!
//! The rows are a TABLE spanning what the rule generalises over: the surface the second draw
//! arrives on (the item API's put and update, a transaction, a PartiQL transaction), the units
//! the table is provisioned for, and the size of the item — one whose single-item cost is inside
//! the window's worth and one whose transactional cost is well past it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok, REGION};

/// The bytes one write capacity unit covers: "one write request unit represents one write for an
/// item up to 1 KB in size" (Developer Guide, "Read/write capacity mode").
const WRITE_UNIT_BYTES: usize = 1024;

/// Ample read capacity beside the write units under test, so the reads that prove the round trip
/// never meet a ceiling of their own: the per-table account quota ("Per table – 40,000 read
/// request units and 40,000 write request units", "Service, Account, and Table Quotas in Amazon
/// DynamoDB").
const AMPLE_UNITS: i64 = 40_000;

/// The fixed sentence a request past the throughput its table is provisioned for is refused with:
/// fixed text, with no value from the request or from state in it.
const THROUGHPUT_EXCEEDED: &str = "The level of configured provisioned throughput for the \
                                   table was exceeded. Consider increasing your \
                                   provisioning level with the UpdateTable API.";

/// The `ThrottlingReason$reason` the write half of a provisioned table's ceiling states: "the
/// throttling reason follows a specific format: ResourceType + OperationType + LimitType".
const WRITE_PROVISIONED: &str = "TableWriteProvisionedThroughputExceeded";

/// How many further draws a row makes before it calls the lending unbounded. Generous, because
/// what is under test is that the run ENDS on the quota's refusal and not how many draws the
/// lending covers first.
const RUN_ATTEMPTS: usize = 40;

/// One row: the operation the second draw arrives on, the write units the table is provisioned
/// for, the bytes of the one non-key attribute the item carries, and what that surface is
/// charged relative to a single-item write of the same item.
struct Row {
    case: &'static str,
    /// The operation every draw after the first is made with.
    operation: &'static str,
    /// The write units per second the table is provisioned for.
    write_units: i64,
    /// The bytes of the one non-key attribute the item carries.
    payload: usize,
    /// What one draw of this surface costs as a multiple of the single-item write of the same
    /// item: one for the item API, two for the transactional surfaces ("transactional write
    /// requests require two write capacity units per 1 KB").
    factor: f64,
    /// Whether the surface writes exactly the item the first draw wrote, so its charge is
    /// `factor` times that write's to the unit; a surface that REWRITES one attribute of it
    /// stores an item of its own size, so its charge is only bounded below.
    same_item: bool,
}

impl Row {
    /// The capacity units one single-item write of this row's item costs, at a unit per
    /// [`WRITE_UNIT_BYTES`] — the floor the reported figure is checked against.
    fn single_item_cost(&self) -> f64 {
        self.payload.div_ceil(WRITE_UNIT_BYTES) as f64
    }

    /// The request this row's surface makes against `table` at `key`, and the key it addresses.
    fn request(&self, table: &str, slot: usize) -> (String, Value) {
        let key = match self.operation {
            // The surfaces that rewrite the item the first draw stored address its key; the
            // ones that store an item of their own take a key of their own.
            "UpdateItem" | "ExecuteTransaction" => "big".to_string(),
            _ => format!("big{slot}"),
        };
        let payload = "g".repeat(self.payload);
        let body = match self.operation {
            "PutItem" => json!({"TableName": table,
                                "Item": {"pk": {"S": &key}, "payload": {"S": payload}},
                                "ReturnConsumedCapacity": "TOTAL"}),
            "UpdateItem" => json!({"TableName": table, "Key": {"pk": {"S": &key}},
                                   "UpdateExpression": "SET payload = :p",
                                   "ExpressionAttributeValues": {":p": {"S": payload}},
                                   "ReturnConsumedCapacity": "TOTAL"}),
            "TransactWriteItems" => json!({
                "TransactItems": [{"Put": {"TableName": table,
                                           "Item": {"pk": {"S": &key},
                                                    "payload": {"S": payload}}}}],
                "ReturnConsumedCapacity": "TOTAL"}),
            "ExecuteTransaction" => json!({
                "TransactStatements": [{
                    "Statement": format!("UPDATE \"{table}\" SET marker = ? WHERE pk = ?"),
                    "Parameters": [{"N": slot.to_string()}, {"S": &key}],
                }],
                "ReturnConsumedCapacity": "TOTAL"}),
            other => panic!("this suite makes no {other} request"),
        };
        (key, body)
    }

    /// The `CapacityUnits` an answer reports for the table, whichever shape the operation
    /// reports its consumption in.
    fn charged(&self, answered: &Value) -> f64 {
        let reported = match self.operation {
            "TransactWriteItems" | "ExecuteTransaction" => &answered["ConsumedCapacity"][0],
            _ => &answered["ConsumedCapacity"],
        };
        reported["CapacityUnits"].as_f64().unwrap_or_default()
    }
}

/// The rows: the recorded shape (a ~372 KB item on a table provisioned for one write unit,
/// rewritten by a PartiQL transaction, which costs twice its rounded size) and the same rule
/// over the other write surfaces, a higher rate and a smaller item.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one write unit, a PartiQL transaction over a ~372 KB item",
            operation: "ExecuteTransaction",
            write_units: 1,
            payload: 372 * 1024,
            factor: 2.0,
            same_item: false,
        },
        Row {
            case: "one write unit, a transaction re-putting the same ~372 KB item",
            operation: "TransactWriteItems",
            write_units: 1,
            payload: 372 * 1024,
            factor: 2.0,
            same_item: true,
        },
        Row {
            case: "one write unit, another put of a 120 KB item",
            operation: "PutItem",
            write_units: 1,
            payload: 120 * 1024,
            factor: 1.0,
            same_item: true,
        },
        Row {
            case: "one write unit, an update rewriting the 120 KB item",
            operation: "UpdateItem",
            write_units: 1,
            payload: 120 * 1024,
            factor: 1.0,
            same_item: false,
        },
        Row {
            case: "five write units, a transaction re-putting a 350 KB item",
            operation: "TransactWriteItems",
            write_units: 5,
            payload: 350 * 1024,
            factor: 2.0,
            same_item: true,
        },
    ]
}

/// Create the table a row runs against — provisioned for its write rate and amply for reads —
/// and wait out its `CREATING` span, so the draws below arrive at a table that has accrued only
/// the seconds of credit its own age gives it.
async fn table_for(router: &MultiServiceRouter, name: &str, row: &Row) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": name,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": "PROVISIONED",
            "ProvisionedThroughput": {"ReadCapacityUnits": AMPLE_UNITS,
                                      "WriteCapacityUnits": row.write_units},
        }),
    )
    .await;
    describe_when_active(router, name, name).await;
}

#[tokio::test]
async fn a_draw_past_the_rate_is_served_on_the_deficit_the_last_one_left() {
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let router = emulator();
        let table = format!("Succession{index}");
        table_for(&router, &table, &row).await;

        // The FIRST draw past the rate: one large item, written through the item API, which the
        // table is served ahead of its own refill and charged the units it consumed.
        let seeded = call(
            &router,
            "PutItem",
            json!({"TableName": &table,
                   "Item": {"pk": {"S": "big"}, "payload": {"S": "g".repeat(row.payload)}},
                   "ReturnConsumedCapacity": "TOTAL"}),
        )
        .await;
        assert_eq!(
            seeded.0, 200,
            "case {case:?}: the first write past one second of the rate is served, got {} with {}",
            seeded.0, seeded.1
        );
        let seeded_units = seeded.1["ConsumedCapacity"]["CapacityUnits"]
            .as_f64()
            .unwrap_or_default();
        assert!(
            seeded_units >= row.single_item_cost(),
            "case {case:?}: that write is charged the ~{} units it consumed, the answer reports \
             {seeded_units}",
            row.single_item_cost()
        );

        // The SECOND one, sent immediately after it onto the deficit the first left: it is
        // served too, because the capacity a table provisions bounds a rate and not the cost of
        // one request — and it is charged what its own surface costs.
        let (key, body) = row.request(&table, 0);
        let (status, answered) = call(&router, row.operation, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a {} of ~{} units arriving on the deficit the first draw left must \
             be served rather than refused for its size, got {status} with {answered}",
            row.operation,
            row.factor * row.single_item_cost()
        );
        let charged = row.charged(&answered);
        if row.same_item {
            assert_eq!(
                charged,
                row.factor * seeded_units,
                "case {case:?}: the draw must be charged {} times what the single-item write of \
                 the same item was charged ({seeded_units}), the answer reports {charged}",
                row.factor
            );
        } else {
            assert!(
                charged >= row.factor * row.single_item_cost(),
                "case {case:?}: the draw must be charged the ~{} units it consumed, the answer \
                 reports {charged}",
                row.factor * row.single_item_cost()
            );
        }
        // It LANDED: the item the draw wrote reads back through the table's own reader.
        let stored = ok(
            &router,
            "GetItem",
            json!({"TableName": &table, "Key": {"pk": {"S": &key}}, "ConsistentRead": true}),
        )
        .await;
        assert_eq!(
            stored["Item"]["payload"]["S"].as_str().map(str::len),
            Some(row.payload),
            "case {case:?}: the item the served draw stored reads back whole, {key} reads back \
             as an item of {:?} payload bytes",
            stored["Item"]["payload"]["S"].as_str().map(str::len)
        );

        // The lending is still BOUNDED: a run of such draws spends it and is refused from then
        // on, so the sustained rate is the rate the table is provisioned for.
        let mut served = 2usize;
        let mut refusal: Option<Value> = None;
        for slot in 1..=RUN_ATTEMPTS {
            let (_, body) = row.request(&table, slot);
            let (status, answered) = call(&router, row.operation, body).await;
            if status == 200 {
                served += 1;
                continue;
            }
            refusal = Some(answered);
            break;
        }
        let refusal = refusal.unwrap_or_else(|| {
            panic!(
                "case {case:?}: the lending a table takes ahead of its refill is bounded, so a \
                 run of ~{}-unit draws must be refused; {served} of them were served",
                row.factor * row.single_item_cost()
            )
        });
        assert_eq!(
            (error_code(&refusal).as_str(), message(&refusal)),
            (
                "ProvisionedThroughputExceededException",
                THROUGHPUT_EXCEEDED.to_string()
            ),
            "case {case:?}: the draw past the lending is refused with the provisioning sentence, \
             got {refusal}"
        );
        assert_eq!(
            refusal["ThrottlingReasons"],
            json!([{"reason": WRITE_PROVISIONED,
                    "resource": format!("arn:aws:dynamodb:{REGION}:000000000000:table/{table}")}]),
            "case {case:?}: the refusal names the ceiling that bound and the table it bound on, \
             got {refusal}"
        );
    }
}
