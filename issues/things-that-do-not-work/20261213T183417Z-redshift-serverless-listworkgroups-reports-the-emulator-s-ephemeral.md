Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift-serverless.listing-tracks-namespace-and-workgroup-lifecycle
Issue-Shape-Id: com.amazonaws.redshiftserverless#RedshiftServerless
Issue-Key: redshift-serverless.listing-tracks-namespace-and-workgroup-lifecycle|run#23|AssertionError|assert wg_entry["endpoint"]["port"] == 5439, (
Issue-Finder-Service: com.amazonaws.redshiftserverless#RedshiftServerless
Issue-Trace-Services: com.amazonaws.redshiftserverless#RedshiftServerless
Issue-Commit: 59f7f57fe08f1a02262acce0999d42fbd5c2a11a

# redshift-serverless: ListWorkgroups reports the emulator's ephemeral listener port in workgroups[].endpoint.port instead of the workgroup's configured port (default 5439)

> _Note: this issue was identified against the code base at commit `59f7f57fe08f1a02262acce0999d42fbd5c2a11a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListWorkgroups

## Description
Cause 1 of 1: the ListWorkgroups serializer fills `Workgroup.endpoint.port` from the emulator's live listener socket rather than from the workgroup's stored `port` attribute.

AWS: `ListWorkgroups` returns a list of `Workgroup` structures identical in content to what `GetWorkgroup` returns for the same workgroup. Smithy (`services/service-com-amazonaws-redshiftserverless-redshiftserverless/smithy-model/com-amazonaws-redshiftserverless-redshiftserverless.json`): `com.amazonaws.redshiftserverless#Workgroup$endpoint` targets `Endpoint`, whose member `port` is documented "The port that Amazon Redshift Serverless listens on"; `Workgroup$port` and `CreateWorkgroupRequest$port` are both documented "The custom port to use when connecting to a workgroup. Valid port ranges are 5431-5455 and 8191-8215. The default is 5439." So a workgroup created without an explicit `port` reports `endpoint.port` = 5439, and one created with an explicit `port` reports exactly that value; in every case the value lies inside one of the two modelled ranges. This is durable per-workgroup state fixed at create time, not a per-host or per-run value, and it is the same number in `CreateWorkgroup`, `GetWorkgroup`, `ListWorkgroups` and `UpdateWorkgroup` for the life of the workgroup.

Emulator: the check creates a workgroup with `baseCapacity=32`, `publiclyAccessible=false` and no `port`, waits for it to reach AVAILABLE, then pages `ListWorkgroups`. The returned entry is otherwise correct (workgroupId and workgroupArn match `GetWorkgroup`, baseCapacity 32, trackName 'current', status AVAILABLE) but `workgroups[].endpoint.port` was 35053 — a port in the emulator's ephemeral listener range for that boot — where 5439 was expected. The number changes from boot to boot and lies outside both ranges the model declares valid (5431-5455 and 8191-8215), so no value a client could legally have requested can produce it.

Why: a client reads `endpoint.address` and `endpoint.port` from a workgroup listing to build the JDBC/psql connection string for each workgroup (`<address>:<port>/<database>`), and infrastructure tooling validates the port against the documented Redshift Serverless ranges. A caller that round-trips `CreateWorkgroup(port=...)` -> `ListWorkgroups` sees its configured port silently replaced; a caller that merely formats or persists the endpoint gets a number meaningless outside this emulator process that differs on the next boot. Nothing in the response marks the value as synthesized, and listing and get paths can disagree.

Fix: belongs in the redshift-serverless workgroup state and the `ListWorkgroups` response serializer — the workgroup record should store the `port` supplied to `CreateWorkgroup` (defaulting to 5439 when absent) and every read path should serialize `endpoint.port` from that stored attribute instead of from the live listener socket.

Related but NOT covering this: open issue `20261213T175630Z-redshift-serverless-getworkgroup-publishes-the-emulator-s-ephemeral` records the same substitution on `GetWorkgroup` (replay key `redshift-serverless|GetWorkgroup|2xx->2xx|$.workgroup.endpoint.port`, grounded in wire fixture `redshiftserverless-data-api-batch-sql-round-trip#task#1`). It does not carry this behavioral check's replay key and does not cover the `ListWorkgroups` path, so this is filed separately; a fixer closing both should expect one shared root cause in the workgroup state.

Traces: behavioral check `redshift-serverless.listing-tracks-namespace-and-workgroup-lifecycle` (verdict mismatch).

## Evidence
Behavioral check `redshift-serverless.listing-tracks-namespace-and-workgroup-lifecycle`, service `redshift-serverless`, verdict mismatch.

Failure, verbatim from the replay output:
`AssertionError: ListWorkgroups entry endpoint port was 35053, expected 5439`
raised at `check_redshift_serverless_listing_tracks_namespace_and_workgroup_lifecycle.py:136`, assertion `wg_entry["endpoint"]["port"] == 5439`.

Expected (AWS): HTTP 200, `workgroups[<created workgroup>].endpoint.port` = 5439 — the documented default for a workgroup created with no explicit `port`; with an explicit `port` the same member equals that requested value.
Actual (emulator): HTTP 200, `workgroups[...].endpoint.port` = 35053, the emulator's ephemeral listener port for that boot (value varies per boot; it is not a requirement that it be 35053 specifically — the requirement is that it be the workgroup's stored port).

Every other assertion in the check passed: status 200, no error code, and `workgroupId`, `workgroupArn`, `baseCapacity` (32), `trackName` ('current') and `status` ('AVAILABLE') on the listing entry all agree with `GetWorkgroup`. The divergence is confined to the single body member `endpoint.port`.

Model citations: `com.amazonaws.redshiftserverless#Endpoint$port` — "The port that Amazon Redshift Serverless listens on."; `com.amazonaws.redshiftserverless#Workgroup$port` / `CreateWorkgroupRequest$port` — "The custom port to use when connecting to a workgroup. Valid port ranges are 5431-5455 and 8191-8215. The default is 5439."

## Steps to Reproduce
1. Boot the emulator and replay behavioral check `redshift-serverless.listing-tracks-namespace-and-workgroup-lifecycle`.
2. Or by hand against the emulator's redshift-serverless endpoint:
   a. `CreateNamespace(namespaceName=<ns>, dbName='dev')`.
   b. `CreateWorkgroup(workgroupName=<wg>, namespaceName=<ns>, baseCapacity=32, publiclyAccessible=false)` with NO `port` member.
   c. Poll `GetWorkgroup(workgroupName=<wg>)` until `workgroup.status == 'AVAILABLE'`.
   d. Page `ListWorkgroups` (following `nextToken`) and locate the entry whose `workgroupName` is `<wg>`.
3. Inspect `endpoint.port` on that listing entry.
4. Observed: the emulator's ephemeral listener port (35053 in this run), which changes on each boot and falls outside the modelled 5431-5455 / 8191-8215 ranges. Expected: 5439.
5. Repeat with `CreateWorkgroup(..., port=5441)` and expect `ListWorkgroups` to report `endpoint.port` = 5441.
