Issue-Source: trace-sweep-divergence
Issue-Trace: s3tables-replica-table-disassociation
Issue-Step: task#16
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3tables-replica-table-disassociation
Issue-Shape-Id: com.amazonaws.s3tables#S3TableBuckets
Issue-Key: s3tables|ListTables|2xx->2xx|$.tables[name="sim2real_probe_s3t_tbl_81dd2e8f"].type
Issue-Finder-Service: com.amazonaws.s3tables#S3TableBuckets
Issue-Trace-Services: com.amazonaws.s3tables#S3TableBuckets
Issue-Commit: 52bd24759de4ffb5143a7c74fcd8724d6d6a62e2

# s3tables: ListTables reports a disassociated replica table as type=aws instead of customer

> _Note: this issue was identified against the code base at commit `52bd24759de4ffb5143a7c74fcd8724d6d6a62e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTables

## Description
One net-new root cause in the s3tables emulator, replayed from the wire fixture s3tables-replica-table-disassociation.

Cause 1 of 1: a ListTables summary row for a table that was created by replication and has since been disassociated reports `type` as "aws" instead of "customer" (fixture/step: s3tables-replica-table-disassociation#task#16).

AWS: Smithy: ListTablesResponse.tables -> TableSummaryList of TableSummary; TableSummary.type -> TableType, @required, enum values {customer, aws}, doc "The type of the table". TableSummary.managedByService is the separate, optional member documented as "The Amazon Web Services service managing this table, if applicable. For example, a replicated table is managed by the S3 Tables replication service." — so the model draws the distinction explicitly: the MANAGING service is reported by managedByService, while `type` reports OWNERSHIP. The model does not enumerate which tables are of which type, so the mapping is recorded behavior only: the recording shows a table sitting in a customer's own table bucket — one created there as a replication destination and then made standalone by DisassociateTableReplication — listed with type "customer". Hypothesis: "aws" designates a table an AWS service owns in its own right, and a customer-bucket table that a service merely manages (or used to manage) stays "customer" for its whole life; replication and its removal never change ownership.

Emulator: the ListTables row for that table answers type "aws" where "customer" is expected, at HTTP 200 with every other member of the row matching. The value is copied straight off the stored record — services/service-com-amazonaws-s3tables-s3tablebuckets/src/ops/list_tables.rs line 235, `r#type: table.table_type.as_wire().to_string()` — so the listing faithfully reports a record that the replication/association path created with the wrong table_type, and that DisassociateTableReplication does not correct.

Why: `type` is how a client decides whether a table is its own to read, write and manage. A client that filters a listing for customer tables — a catalog sync, a maintenance/compaction or cost tool, a migration that must skip service-owned tables — never sees this table, even though by this point in the fixture it is an ordinary standalone customer table with no managing service at all. The table is effectively invisible to every customer-scoped enumeration, and the omission is silent: the listing is a 200 with a plausible row.

Fix: the s3tables table record's table_type as the replication/association path sets it (and as the disassociation path leaves it), plus the ListTables handler's TableSummary construction that reports it.

Traces: s3tables-replica-table-disassociation#task#16. Related open issue 20261217T022347Z-s3tables-a-replica-table-is-reported-type-aws.md covers the SAME fault for a different table instance (its replay keys name the row for table sim2real_probe_s3t_tbl_24d66298, and the GetTable reads at task#9/#13/#15 and the DisassociateTableReplication refusal at task#10/#17); it does NOT carry the replay key for this cluster — the ListTables row for sim2real_probe_s3t_tbl_81dd2e8f at task#16 — so that issue's replay would not exercise this step. Fixing the record's table_type at its source is expected to close both.

## Evidence
Step s3tables-replica-table-disassociation#task#16, ListTables on the table bucket after DisassociateTableReplication: expected HTTP 200 with the summary row for the table carrying "type": "customer"; actual HTTP 200 with that row carrying "type": "aws".

Replay detail, verbatim: `$.tables[name="sim2real_probe_s3t_tbl_81dd2e8f"].type: value_mismatch (expected 'customer', got 'aws')` (expected_status 200, actual_status 200, verdict mismatch, divergence_key service=s3tables|ListTables|status=200->200|keys=$.tables[name="sim2real_probe_s3t_tbl_81dd2e8f"].type). The table name in that JSON path is a per-run generated name from the recording, not part of the requirement: the requirement is that the row for a disassociated (and for a still-replicating) replica table reports type "customer". No status, error code or error message diverges here — the response is a success whose `type` member is wrong.

## Steps to Reproduce
Replay fixture s3tables-replica-table-disassociation against the emulator and observe step task#16. By hand:
1) CreateTableBucket and CreateNamespace, and set up table replication so a replica table is created in the destination table bucket.
2) DisassociateTableReplication(tableArn=<the replica's ARN>) — succeeds, leaving the table standalone.
3) ListTables(tableBucketARN=<destination bucket ARN>) — the summary row for that table reports "type": "aws"; AWS reports "type": "customer".
(The same wrong type is observable on the row while the table is still a replica, and via GetTable on the same table.)
