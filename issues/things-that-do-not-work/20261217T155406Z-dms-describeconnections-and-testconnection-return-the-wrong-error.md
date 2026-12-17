Issue-Source: trace-sweep-divergence
Issue-Trace: endpoint-connections-filter
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: endpoint-connections-filter event-subscription-certificate-and-account-reads endpoint-schema-work-needs-a-replication-instance test-connection-own-endpoint-refused-without-replication-instance
Issue-Shape-Id: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Key: dms|DescribeConnections|4xx->4xx|$.__type
Issue-Key: dms|DescribeConnections|4xx->4xx|$.message
Issue-Key: dms|DescribeConnections|4xx->2xx|$.__type
Issue-Key: dms|DescribeConnections|4xx->2xx|$.message
Issue-Key: dms|DescribeConnections|4xx->2xx|status
Issue-Key: dms|TestConnection|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Trace-Services: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Commit: e2e201b53a6b34437484373e0bef44ff2a2a8349

# dms DescribeConnections and TestConnection return the wrong error code, message and (for an empty filter match) no error at all

> _Note: this issue was identified against the code base at commit `e2e201b53a6b34437484373e0bef44ff2a2a8349`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnections

## Description
Three net-new causes on the dms connection surface (DescribeConnections, TestConnection). All three concern the FAILURE path: the emulator either refuses a request with an error class/message AWS DMS does not use for that condition, or does not refuse it at all. A client that routes on the error code, matches the message, or relies on an empty filter match being an error sees a different API than AWS's.

Cause 1 of 3: DescribeConnections rejects an out-of-range MaxRecords with the wrong error code and a reworded message.
  AWS: recorded behavior only for the wording — the Smithy model (dms, awsJson1_1, API version 2016-01-01) gives DescribeConnections input {Filters: FilterList, MaxRecords: IntegerOptional, Marker: String} with only ResourceNotFoundFault modeled, and puts no @range on MaxRecords, so the 20-100 bound and its message are not modeled. The recording shows HTTP 400 with `__type` "InvalidParameterValueException" and message "Invalid value for max records. Must be between 20 and 100". That message is entirely fixed text in AWS's own phrasing (it names the bound but interpolates nothing from the request), so it is reproduced verbatim; the supplied MaxRecords value does NOT appear in it.
  Emulator: HTTP 400 (status matches) but `__type` "ValidationException" and a message of its own construction, "MaxRecords <value> is outside the supported range 20-100" (the recording shows "MaxRecords 19 is outside the supported range 20-100"; 19 is the request's MaxRecords filling the emulator's own template). Both the error code and the whole message template are invented.
  Why: a client that catches InvalidParameterValueException to correct an argument instead sees ValidationException, which dms does not define at all — error-code branching, retry classification and SDK error-shape deserialization all diverge, and any assertion or log scraper matching AWS's message text fails.
  Fix: DescribeConnections' input validation in the dms handler — the MaxRecords bound check must raise the InvalidParameterValueException shape with AWS's fixed text rather than a generic ValidationException with a locally worded message.
  Traces: endpoint-connections-filter#task#4 and #task#6.

Cause 2 of 3: DescribeConnections with a filter that matches no endpoint answers 200 with an empty list instead of raising ResourceNotFoundFault.
  AWS: DescribeConnections models ResourceNotFoundFault (client, HTTP 400, doc "The resource could not be found.") and the recording shows that AWS DMS uses it for a filter value that names no endpoint: HTTP 400, `__type` "ResourceNotFoundFault", message "No Endpoints found using provided filter." — entirely fixed text, interpolating nothing from the request or state. (The general rule the recording exhibits: a DescribeConnections Filters value that selects nothing is an error, not an empty page.)
  Emulator: HTTP 200 with a success body — no `__type` and no message at all; the unmatched filter is treated as a normal empty result set.
  Why: a client that distinguishes "this endpoint/identifier does not exist" (400 ResourceNotFoundFault) from "this endpoint exists but has no connections" (200, empty Connections) cannot tell the two apart. Polling and provisioning logic that waits for a connection, and negative tests that assert the not-found refusal, both silently pass against a resource that was never created.
  Fix: DescribeConnections' handler/filter-evaluation in the dms service — after applying Filters, an empty match on an endpoint-selecting filter must raise ResourceNotFoundFault with AWS's fixed message instead of serializing an empty Connections list.
  Traces: endpoint-connections-filter#task#10 and event-subscription-certificate-and-account-reads#task#17.

Cause 3 of 3: TestConnection's unknown-replication-instance refusal uses an invented message template.
  AWS: TestConnection input {ReplicationInstanceArn required, EndpointArn required}, errors AccessDeniedFault|InvalidResourceStateFault|KMSKeyNotAccessibleFault|ResourceNotFoundFault|ResourceQuotaExceededFault. For a ReplicationInstanceArn that names no replication instance, the recording shows HTTP 400, `__type` ResourceNotFoundFault, message "Can't find replication instance." — entirely fixed text, with NO interpolation of the ARN (recorded behavior only for the wording; the model states the error class but not the template).
  Emulator: same status and same `__type`, but the message is its own sentence naming the ARN, of the form "ReplicationInstanceArn <arn> does not name a replication instance in this account" (the recording's arn:aws:dms:us-west-2:000000000000:rep:sim2real-probe-dms-rep-e4e809f2 is one run's request value filling the emulator's template, not part of any requirement). AWS's message has no variable part, so interpolating the ARN is itself part of the divergence.
  Why: the error message is part of the contract; a client, test assertion or operator matching AWS's "Can't find replication instance." never matches the emulator's sentence, and the emulator additionally leaks a request value into a message AWS keeps constant.
  Fix: the message template used when TestConnection raises ResourceNotFoundFault for an unresolvable ReplicationInstanceArn, in that operation's handler/error construction in the dms service — the status and error code are already right; only the fixed text needs to read "Can't find replication instance." with no interpolation.
  Traces: endpoint-schema-work-needs-a-replication-instance#task#6 and test-connection-own-endpoint-refused-without-replication-instance#task#4.

None of the three causes is covered by an open issue: the open dms issues cover the DescribeEndpointSettings stub (20261209T104126Z), the stale static catalog describes (20261213T045949Z), the certificate error code/message defects (20261216T142341Z), the DescribeSchemas/DescribeRefreshSchemasStatus 501s and the in-use DeleteCertificate refusal (20261217T105628Z), and two cloudformation__dms resource-propagation issues — none touch DescribeConnections or TestConnection.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 52 fixtures replayed, 445 steps, 274 passed, score 61.6%).

Cause 1 — fixture endpoint-connections-filter, step task#4 (also task#6), operation DescribeConnections, verdict mismatch, expected_status 400 / actual_status 400:
  $.__type:  expected 'InvalidParameterValueException', got 'ValidationException'
  $.message: expected 'Invalid value for max records. Must be between 20 and 100', got 'MaxRecords 19 is outside the supported range 20-100'
  (fixed text = the whole expected sentence; '19' is the request's MaxRecords appearing only in the emulator's own template)

Cause 2 — fixture endpoint-connections-filter, step task#10 (also event-subscription-certificate-and-account-reads#task#17), operation DescribeConnections, verdict mismatch, expected_status 400 / actual_status 200:
  status:    expected 400, got 200
  $.__type:  expected 'ResourceNotFoundFault', got None (absent)
  $.message: expected 'No Endpoints found using provided filter.', got None (absent)

Cause 3 — fixture endpoint-schema-work-needs-a-replication-instance, step task#6 (also test-connection-own-endpoint-refused-without-replication-instance#task#4), operation TestConnection, verdict mismatch, expected_status 400 / actual_status 400:
  $.message: expected "Can't find replication instance.", got 'ReplicationInstanceArn arn:aws:dms:us-west-2:000000000000:rep:sim2real-probe-dms-rep-e4e809f2 does not name a replication instance in this account'
  $.__type matched (ResourceNotFoundFault), so only the message template diverges; the ARN shown is one run's request value.

Smithy citations (services/service-com-amazonaws-databasemigrationservice-amazondmsv20160101/smithy-model/com-amazonaws-databasemigrationservice-amazondmsv20160101.json): DescribeConnections input DescribeConnectionsMessage {Filters: FilterList, MaxRecords: IntegerOptional (no @range), Marker: String}, output DescribeConnectionsResponse {Marker, Connections}, errors [ResourceNotFoundFault (client, httpError 400)], paginated {inputToken Marker, outputToken Marker, pageSize MaxRecords}; TestConnection input {ReplicationInstanceArn required, EndpointArn required}, errors [AccessDeniedFault, InvalidResourceStateFault, KMSKeyNotAccessibleFault, ResourceNotFoundFault, ResourceQuotaExceededFault]; ResourceNotFoundFault doc "The resource could not be found."; no InvalidParameterValueException or ValidationException shape is defined in the dms model.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Cause 1: replay fixture endpoint-connections-filter step task#4 (and task#6) — POST an awsJson1_1 DescribeConnections request (X-Amz-Target AmazonDMSv20160101.DescribeConnections) with MaxRecords below 20 (the recording uses 19). Observe the 400 body carries `__type` ValidationException and 'MaxRecords 19 is outside the supported range 20-100' instead of `__type` InvalidParameterValueException and 'Invalid value for max records. Must be between 20 and 100'.
4. Cause 2: replay fixture endpoint-connections-filter step task#10 (and event-subscription-certificate-and-account-reads step task#17) — call DescribeConnections with a Filters entry whose value matches no endpoint in emulator state. Observe HTTP 200 with an empty Connections list instead of HTTP 400 `__type` ResourceNotFoundFault with message 'No Endpoints found using provided filter.'.
5. Cause 3: replay fixture endpoint-schema-work-needs-a-replication-instance step task#6 (and test-connection-own-endpoint-refused-without-replication-instance step task#4) — call TestConnection with a ReplicationInstanceArn that names no replication instance in state. Observe the 400 ResourceNotFoundFault message naming the ARN instead of the fixed "Can't find replication instance.".
6. Re-replay all five steps after the fix; each must match status, `__type` and message.
