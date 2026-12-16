Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: connect.attached-file-upload-serves-bytes-then-deleted-file-refused connect.current-metric-data-pages-every-queued-queue-once connect.current-metric-data-sort-follows-tasks-just-queued
Issue-Shape-Id: com.amazonaws.connect#AmazonConnectService
Issue-Key: connect.attached-file-upload-serves-bytes-then-deleted-file-refused|run#17|AssertionError|assert re.fullmatch(r"[0-9a-f]{64}", association_id), (
Issue-Key: connect.current-metric-data-pages-every-queued-queue-once|run#24|Timeout|pages = _pages(connect, request)
Issue-Key: connect.current-metric-data-sort-follows-tasks-just-queued|_until_ranked#26|Timeout|got = _ranked(connect, base, order)
Issue-Finder-Service: com.amazonaws.connect#AmazonConnectService
Issue-Trace-Services: com.amazonaws.connect#AmazonConnectService
Issue-Commit: 90ab7802670ab9777e8814960e23f76c9aff07da

# connect: 2 net-new causes — AssociateInstanceStorageConfig mints a UUID AssociationId instead of AWS's 64-hex token, and the GetCurrentMetricData real-time walk never reports queued tasks

> _Note: this issue was identified against the code base at commit `90ab7802670ab9777e8814960e23f76c9aff07da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCurrentMetricData

## Description
Two net-new root causes in the Amazon Connect emulator, both grounded in failing behavioral checks. Cause 1 of 2 and Cause 2 of 2 below; each must be closed before submitting.

Cause 1 of 2: AssociateInstanceStorageConfig returns an AssociationId in the wrong token shape.
AWS: Smithy constrains only the length — AssociateInstanceStorageConfig output member AssociationId targets com.amazonaws.connect#AssociationId, a string with @length min 1 / max 100, so the model says nothing about its alphabet. Recorded behavior only: real Amazon Connect mints the instance-storage-config AssociationId as a 64-character lowercase hexadecimal token (regex [0-9a-f]{64}), which is a different id family from the UUIDv4 ids Connect uses for InstanceId, QueueId, HoursOfOperationId, ContactFlowId and FileId (regex [0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}).
Emulator: AssociateInstanceStorageConfig answers 200 with an AssociationId in the UUID shape instead — the replay observed a value of the form xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx (36 characters, four hyphens) where a 64-character hex token is required. The concrete value in the run is a per-run generated id and is not itself the requirement; the shape is.
Why: a client that validates, parses, indexes or round-trips the storage-config association id against Connect's documented token family — or that distinguishes a storage association id from a Connect resource UUID by its shape — rejects or mis-routes the emulator's id, and any fixture or test recorded against real Connect stops matching. The association id is also the handle passed back to DisassociateInstanceStorageConfig and compared against ListInstanceStorageConfigs entries, so its shape leaks into every downstream storage-config call.
Fix: the id-minting in the AssociateInstanceStorageConfig handler/state for instance storage configs — it must mint a 64-char lowercase-hex token rather than reuse the crate's generic UUID generator.
Traces: connect.attached-file-upload-serves-bytes-then-deleted-file-refused (assertion "storage AssociationId has shape '<uuid>'").

Cause 2 of 2: the real-time metric walk over queued task contacts never reaches the state AWS produces, so both GetCurrentMetricData checks exhaust their budget without a verdict.
AWS: Smithy: GetCurrentMetricData is POST /metrics/current/{InstanceId}, @paginated with inputToken/outputToken NextToken and pageSize MaxResults (MaxResult100, @range 1..100); output carries MetricResults, NextToken, DataSnapshotTime and ApproximateTotalCount. Recorded behavior only for the semantics the checks assert: with three queues that each hold one task contact started by StartTaskContact, Filters {Queues:[...], Channels:[TASK]}, Groupings [QUEUE] and CurrentMetrics [{Name: CONTACTS_IN_QUEUE, Unit: COUNT}], AWS serves one queue per page at MaxResults=1, follows NextToken until it is absent on the final page, lists each queue exactly once with Dimensions.Queue.{Id,Arn} matching the created queue, and reports CONTACTS_IN_QUEUE = 1.0 for each queue shortly after the transfer; at MaxResults=100 the same data arrives as a single page with no NextToken.
Emulator: that state is never reached. Both checks are killed at the 60 s check budget while polling GetCurrentMetricData ("Check timed out after 60.0s"); no page set satisfying the above is ever served. Hypothesis: the emulator either never attributes a StartTaskContact contact to its queue in the current-metric snapshot (so CONTACTS_IN_QUEUE stays 0 and the settle loop spins), or never terminates its NextToken chain, so the walk does not finish. The suite's other Connect checks create an instance, hours of operation, queues, flows and task contacts well inside the same budget, so instance bring-up is not what is consuming it.
Why: a client cannot observe a contact it has just queued through the real-time metrics API at all — dashboards, routing-health polls and autoscaling logic built on GetCurrentMetricData see an empty or non-terminating result where production reports the queued contacts, and the sort-order contract on top of it is equally unobservable.
Fix: the GetCurrentMetricData handler — the current-metric snapshot computation that must count queued contacts per queue grouping, and its NextToken paging over the grouped results.
Traces: connect.current-metric-data-pages-every-queued-queue-once, connect.current-metric-data-sort-follows-tasks-just-queued.

## Evidence
Cause 1: AssertionError: storage AssociationId has shape 'd2946025-a759-444d-983b-5364e178c6e7' — the check asserts re.fullmatch(r"[0-9a-f]{64}", association_id) on the AssociationId returned by associate_instance_storage_config(ResourceType="ATTACHMENTS", StorageConfig={StorageType:S3, S3Config:{...}}). Expected: a 64-character lowercase hex token. Actual: a 36-character UUID.

Cause 2: Error: Check timed out after 60.0s, for both connect.current-metric-data-pages-every-queued-queue-once and connect.current-metric-data-sort-follows-tasks-just-queued. Expected (per the check bodies): page sizes [1,1,1] at MaxResults=1 with no NextToken on the last page, each of the three queues listed once with Collections[0].Metric == {"Name":"CONTACTS_IN_QUEUE","Unit":"COUNT"} and Value 1.0, and a single untokened page at MaxResults=100. Actual: the settle loop around GetCurrentMetricData never satisfies that condition and the check is killed at its budget, so no assertion past the walk is ever reached.

## Steps to Reproduce
Cause 1:
1. CreateInstance (IdentityManagementType=CONNECT_MANAGED) and wait for InstanceStatus ACTIVE.
2. AssociateInstanceStorageConfig(InstanceId=<id>, ResourceType="ATTACHMENTS", StorageConfig={"StorageType":"S3","S3Config":{"BucketName":<bucket>,"BucketPrefix":"attachments"}}, ClientToken=<uuid>).
3. Inspect the returned AssociationId: AWS gives a 64-character lowercase hex token; the emulator gives a UUID.

Cause 2:
1. CreateInstance (CONNECT_MANAGED, InboundCallsEnabled=true) and wait for ACTIVE.
2. CreateHoursOfOperation (always-open, UTC), then CreateQueue three times against it.
3. For each queue, CreateContactFlow transferring to that queue and StartTaskContact on the flow.
4. Call GetCurrentMetricData(InstanceId, Filters={Queues:[q1,q2,q3], Channels:["TASK"]}, Groupings=["QUEUE"], CurrentMetrics=[{Name:"CONTACTS_IN_QUEUE",Unit:"COUNT"}], MaxResults=1) and follow NextToken to the end.
5. AWS returns three single-queue pages, each queue once, each with CONTACTS_IN_QUEUE 1.0, and the last page without NextToken; the emulator never produces that result and the caller polls until its budget expires.
