Issue-Source: trace-sweep-divergence
Issue-Trace: redshiftserverless-data-api-batch-sql-round-trip
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: redshiftserverless-data-api-batch-sql-round-trip
Issue-Shape-Id: com.amazonaws.redshiftserverless#RedshiftServerless
Issue-Key: redshift-serverless|GetWorkgroup|2xx->2xx|$.workgroup.endpoint.port
Issue-Finder-Service: com.amazonaws.redshiftserverless#RedshiftServerless
Issue-Trace-Services: com.amazonaws.redshiftserverless#RedshiftServerless
Issue-Commit: c913701858a6afeaf78c9c8a106c2581b09d1978

# redshift-serverless: GetWorkgroup publishes the emulator's ephemeral listener port as workgroup.endpoint.port instead of the workgroup's configured port (default 5439)

> _Note: this issue was identified against the code base at commit `c913701858a6afeaf78c9c8a106c2581b09d1978`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetWorkgroup

## Description
Cause 1 of 1: the workgroup read path reports a runtime listener port in `Workgroup.endpoint.port` rather than the workgroup's own port attribute.

AWS: `GetWorkgroup` returns a `Workgroup` whose `endpoint` is an `Endpoint` structure; `Endpoint.port` is documented as "The port that Amazon Redshift Serverless listens on", and that port is the workgroup's configured port. Smithy: `redshiftserverless#Workgroup$port` and `redshiftserverless#CreateWorkgroupRequest$port` both document "The custom port to use when connecting to a workgroup. Valid port ranges are 5431-5455 and 8191-8215. The default is 5439." So for a workgroup created without an explicit `port`, AWS reports `endpoint.port` = 5439, and for one created with an explicit `port` it reports exactly that value; in every case the value lies inside the two modelled ranges. This is durable workgroup state set at create time, not a per-run or per-host value: `GetWorkgroup`, `ListWorkgroups` and `UpdateWorkgroup` all report the same number for the life of the workgroup. The recording confirms this: the fixture creates the workgroup with no `port` and the recorded `GetWorkgroup` response carries `$.workgroup.endpoint.port` = 5439.

Emulator: the replayed `GetWorkgroup` answered HTTP 200 with a structurally correct `Workgroup`, but `$.workgroup.endpoint.port` was 36511 — the emulator's own ephemeral data-listener port for that boot — where 5439 was expected. The number is not merely different from the recording, it is outside both ranges the model declares valid (5431-5455, 8191-8215), so no value a client could legally have requested can produce it. It also changes from boot to boot, i.e. the emulator is reporting a process-local socket rather than the attribute the API models.

Why: a client reads `endpoint.port` to build the JDBC/psql connection string for the workgroup (`<endpoint.address>:<endpoint.port>/<database>`), and tooling validates it against the documented Redshift port ranges. A caller that round-trips `CreateWorkgroup(port=...)` -> `GetWorkgroup` sees its configured port silently replaced, so configuration assertions and infrastructure drift checks fail; a caller that merely formats the endpoint gets a port number that is meaningless outside this emulator process and that differs on the next boot, making any persisted connection string invalid. Nothing in the response tells the client the value is synthesized.

Fix: belongs in the redshift-serverless workgroup state/read path — the workgroup record should store the `port` supplied to `CreateWorkgroup` (defaulting to 5439 when absent, and rejecting values outside 5431-5455 / 8191-8215), and `GetWorkgroup`/`ListWorkgroups`/`UpdateWorkgroup` should serialize `endpoint.port` from that stored attribute instead of from the live listener socket. The same substitution is already filed for the provisioned-cluster side of Redshift and is NOT covered by those issues (different service and operation): see open issues `20261121T203056Z-cloudformation-iam-redshift-an-available-cluster-publishes-the` and `20261205T144504Z-redshift-read-paths-publish-emulator-synthesized-values-cluster`, which concern `redshift` `Cluster.Endpoint.Port`, not `redshift-serverless` `Workgroup.endpoint.port`.

Traces: redshiftserverless-data-api-batch-sql-round-trip#task#1 (GetWorkgroup, verdict mismatch).

## Evidence
Fixture `redshiftserverless-data-api-batch-sql-round-trip`, step `task#1`, operation `GetWorkgroup`, service `redshift-serverless`.

Expected (recorded AWS response): HTTP 200, `$.workgroup.endpoint.port` = 5439 — the documented default port for a workgroup created with no explicit `port`.
Actual (emulator): HTTP 200, `$.workgroup.endpoint.port` = 36511.
Replay detail, verbatim: `$.workgroup.endpoint.port: value_mismatch (expected 5439, got 36511)`; divergence key `service=redshift-serverless|GetWorkgroup|status=200->200|keys=$.workgroup.endpoint.port`.

Status and error code agree (200, no error); the divergence is confined to the body member. 36511 is the emulator's ephemeral data listener port for that boot (the replay harness reported the data listener on a port in the same ephemeral range), and it falls outside both port ranges the Smithy model declares valid for a Redshift Serverless workgroup (5431-5455, 8191-8215). Model citations: `Workgroup$port` / `CreateWorkgroupRequest$port` — "Valid port ranges are 5431-5455 and 8191-8215. The default is 5439."; `Endpoint$port` — "The port that Amazon Redshift Serverless listens on."

## Steps to Reproduce
1. Boot the emulator and replay fixture `redshiftserverless-data-api-batch-sql-round-trip`.
2. At step `task#1` the harness calls `GetWorkgroup` for the workgroup the fixture created earlier with no `port` member.
3. Compare `$.workgroup.endpoint.port` in the response against the recorded value 5439.
4. Observed: the emulator returns its own ephemeral listener port (36511 in this run); the value changes on each boot and lies outside the modelled 5431-5455 / 8191-8215 ranges.
5. Equivalent by hand: `CreateWorkgroup` with no `port` then `GetWorkgroup` -> expect `endpoint.port` 5439; `CreateWorkgroup` with `port=5441` then `GetWorkgroup` -> expect `endpoint.port` 5441.
