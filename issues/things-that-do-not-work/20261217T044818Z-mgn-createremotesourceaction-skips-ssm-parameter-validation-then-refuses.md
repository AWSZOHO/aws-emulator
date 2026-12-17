Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-remote-source-action-job-unknown-connector-rejected
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-remote-source-action-job-unknown-connector-rejected mgn-remote-source-action-lifecycle mgn-remote-source-action-reserved-parameter-and-job-filter mgn-remote-source-action-bounds mgn-remote-source-action-paging
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|CreateRemoteSourceAction|4xx->2xx|$.__type
Issue-Key: mgn|CreateRemoteSourceAction|4xx->2xx|$.fieldList
Issue-Key: mgn|CreateRemoteSourceAction|4xx->2xx|$.message
Issue-Key: mgn|CreateRemoteSourceAction|4xx->2xx|$.reason
Issue-Key: mgn|CreateRemoteSourceAction|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: mgn|CreateRemoteSourceAction|4xx->2xx|status
Issue-Key: mgn|CreateRemoteSourceAction|2xx->4xx|$.arn
Issue-Key: mgn|CreateRemoteSourceAction|2xx->4xx|$.description
Issue-Key: mgn|CreateRemoteSourceAction|2xx->4xx|$.name
Issue-Key: mgn|CreateRemoteSourceAction|2xx->4xx|$.operatingSystem
Issue-Key: mgn|CreateRemoteSourceAction|2xx->4xx|$.remoteSourceActionID
Issue-Key: mgn|CreateRemoteSourceAction|2xx->4xx|$.ssmParameterName
Issue-Key: mgn|CreateRemoteSourceAction|2xx->4xx|$.timeoutSeconds
Issue-Key: mgn|CreateRemoteSourceAction|2xx->4xx|status
Issue-Key: mgn|CreateRemoteSourceAction|2xx->4xx|$.tags
Issue-Key: mgn|CreateRemoteSourceAction|2xx->2xx|$.tags
Issue-Key: mgn|CreateRemoteSourceAction|2xx->2xx|$.timeoutSeconds
Issue-Key: mgn|ListRemoteSourceActions|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:remote-source-action/rsa-1dac7e35dc1368c50"].timeoutSeconds
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: 70c477954bbe0e2ee4d32a8b98e986d734ac867f

# mgn CreateRemoteSourceAction skips SSM-parameter validation, then refuses valid creates with 409 and loses timeoutSeconds/tags (6 causes)

> _Note: this issue was identified against the code base at commit `70c477954bbe0e2ee4d32a8b98e986d734ac867f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRemoteSourceAction

## Description
Six net-new causes in mgn's remote-source-action create/read path. No open mgn issue covers these operations (20261214T141406Z-mgn-updateconnector-performs-no-validation-or-name-conflict.md is the same class of defect but on Connectors, not remote source actions).

Cause 1 of 6 - CreateRemoteSourceAction accepts an ssmParameterName that does not carry the service-reserved prefix (fixture mgn-remote-source-action-job-unknown-connector-rejected, step task#2).
AWS: Smithy: CreateRemoteSourceAction binds ValidationException (httpError 400) and its input member ssmParameterName is required, @length 1..1011, @pattern ^([A-Za-z0-9_\.-])+$. Beyond the pattern the service requires the parameter to be one it manages: the recorded response for a name without that prefix is HTTP 400, __type 'com.amazon.mgn#ValidationException', x-amzn-errortype 'ValidationException', reason 'FIELD_VALIDATION_FAILED', fieldList [{name: 'ssmParameterName', message: "must start with 'ManagedByAWSApplicationMigrationService-'"}] and message "Invalid SSM parameter name '<ssmParameterName>'. The SSM parameter of a remote source action must have a name that starts with 'ManagedByAWSApplicationMigrationService-'" - all of that is fixed text except the quoted parameter name, which is echoed from the request.
Emulator: answers HTTP 201 and creates the action; message/reason/fieldList/__type are all absent.
Why: a client that mis-names its parameter is told the action was created, and the action it gets back can never resolve a parameter the service would manage - the failure surfaces much later at invocation time instead of at create time, and nothing validates the reserved-prefix contract.
Fix: CreateRemoteSourceAction's input validation must reject a non-prefixed ssmParameterName with the modeled ValidationException (reason FIELD_VALIDATION_FAILED and the ssmParameterName fieldList entry) before any state is written.

Cause 2 of 6 - a valid CreateRemoteSourceAction is refused with 409 ConflictException (fixture mgn-remote-source-action-job-unknown-connector-rejected, step task#3).
AWS: Smithy: CreateRemoteSourceAction is http code 201 and binds ConflictException (409) only for a genuine conflict with existing state. The recorded response for this create - a fresh name, a properly prefixed ssmParameterName, timeoutSeconds 60, operatingSystem 'linux' - is 201 with remoteSourceActionID (^rsa-[0-9a-zA-Z]{17}$), arn, and the name/description/ssmParameterName/timeoutSeconds/operatingSystem echoed from the request.
Emulator: answers HTTP 409 and returns no created resource at all (remoteSourceActionID, arn, name, description, ssmParameterName, timeoutSeconds, operatingSystem all absent).
Why: the operation is unusable - a caller cannot create a remote source action, and every later step that needs one fails too.
Hypothesis: the emulator treats some attribute of the record cause 1 wrongly persisted (the create at task#2 that should have been rejected) as conflicting with this request; fixing cause 1 may not by itself fix the over-eager conflict check, so both need re-replaying.
Fix: CreateRemoteSourceAction's handler/state conflict check - it must only raise ConflictException for an actual duplicate of an existing remote source action.

Cause 3 of 6 - the same wrongly-refused valid create in the reserved-parameter fixture (fixture mgn-remote-source-action-reserved-parameter-and-job-filter, step task#3).
AWS: as cause 2 - recorded 201 carrying remoteSourceActionID, arn, name, description, ssmParameterName, timeoutSeconds (300 here) and operatingSystem 'linux' echoed from the request, plus the request's tags map returned as given.
Emulator: HTTP 409 with no created resource and no tags.
Why: as cause 2, and additionally the tagged-create path is never exercised.
Fix: as cause 2.

Cause 4 of 6 - CreateRemoteSourceAction fabricates an empty tags map when the request carried no tags (fixture mgn-remote-source-action-bounds, step task#2).
AWS: Smithy: CreateRemoteSourceActionResponse member tags targets TagsMap (@length 0..50, @sensitive) and is not required. Recorded behavior: a create with no tags in the request returns a response with no tags member at all.
Emulator: returns "tags": {} .
Why: clients that distinguish "no tags" from "an empty tag set" (round-tripping a create response into an update, or comparing resources) see a member the service did not send; for a @sensitive member this also changes what gets logged/redacted.
Fix: the CreateRemoteSourceAction serializer must omit tags when the resource has none rather than emitting an empty map.

Cause 5 of 6 - CreateRemoteSourceAction drops timeoutSeconds from its response (fixture mgn-remote-source-action-paging, step task#3).
AWS: Smithy: input and output member timeoutSeconds targets RemoteSourceActionTimeoutSeconds, @range 60..5400. Recorded behavior: a create that supplies timeoutSeconds returns that same value in the response (1800 in this recording).
Emulator: timeoutSeconds is missing from the 201 body (and tags is again an empty map, as in cause 4).
Why: the caller cannot read back the timeout it just set, and a client that round-trips the create response loses the configured timeout.
Fix: CreateRemoteSourceAction must persist timeoutSeconds into the remote-source-action state and serialize it in the response.

Cause 6 of 6 - ListRemoteSourceActions omits timeoutSeconds for the listed action (fixture mgn-remote-source-action-paging, step task#5).
AWS: Smithy: ListRemoteSourceActions returns items of RemoteSourceActionsList whose entries carry timeoutSeconds (@range 60..5400). Recorded behavior: the listed item for an action created with a timeout reports that timeout.
Emulator: the matching item (keyed by its arn) has no timeoutSeconds member.
Why: the listing cannot be used to read remote-source-action configuration; a client paging actions sees them as having no timeout.
Fix: whichever of the remote-source-action state write (cause 5) or the ListRemoteSourceActions serializer loses the field - both read paths must carry it.

Traces: mgn-remote-source-action-job-unknown-connector-rejected#task#2 and #task#3; mgn-remote-source-action-reserved-parameter-and-job-filter#task#3; mgn-remote-source-action-bounds#task#2; mgn-remote-source-action-paging#task#3 and #task#5.

## Evidence
Cause 1 - CreateRemoteSourceAction, mgn-remote-source-action-job-unknown-connector-rejected#task#2 (cluster also covers mgn-remote-source-action-lifecycle#task#8 and mgn-remote-source-action-reserved-parameter-and-job-filter#task#2): expected 400, got 201; $.message missing (expected "Invalid SSM parameter name 'sim2real-probe-mgn-rsa-param-4d7ddf829d'. The SSM parameter of a remote source action must have a name that starts with 'ManagedByAWSApplicationMigrationService-'"), $.reason missing (expected 'FIELD_VALIDATION_FAILED'), $.fieldList missing (expected [{'name': 'ssmParameterName', 'message': "must start with 'ManagedByAWSApplicationMigrationService-'"}]), $.__type missing (expected 'com.amazon.mgn#ValidationException'), $headers.x-amzn-errortype missing.
Cause 2 - CreateRemoteSourceAction, mgn-remote-source-action-job-unknown-connector-rejected#task#3: expected 201, got 409; $.remoteSourceActionID, $.arn, $.name, $.description, $.ssmParameterName, $.timeoutSeconds (60), $.operatingSystem ('linux') all missing from the response.
Cause 3 - CreateRemoteSourceAction, mgn-remote-source-action-reserved-parameter-and-job-filter#task#3: expected 201, got 409; the same output members missing plus $.tags (expected the request's tag map).
Cause 4 - CreateRemoteSourceAction, mgn-remote-source-action-bounds#task#2 (cluster also covers mgn-remote-source-action-paging#task#2): status 201 matches; $.tags type_mismatch - expected absent, got {}.
Cause 5 - CreateRemoteSourceAction, mgn-remote-source-action-paging#task#3: status 201 matches; $.timeoutSeconds missing (expected 1800), $.tags type_mismatch (expected absent, got {}).
Cause 6 - ListRemoteSourceActions, mgn-remote-source-action-paging#task#5: status 200 matches; $.items[arn="arn:aws:mgn:us-west-2:000000000000:remote-source-action/rsa-1dac7e35dc1368c50"].timeoutSeconds missing (expected 1800).
(The quoted parameter names, ids, arn and timeout numbers are this recording's values; the requirement is the fixed message text plus the request-derived parameter name, and that the request's timeoutSeconds/tags be echoed exactly.)

## Steps to Reproduce
1. POST /CreateRemoteSourceAction with a required ssmParameterName that does NOT start with 'ManagedByAWSApplicationMigrationService-' (fixture mgn-remote-source-action-job-unknown-connector-rejected, step task#2) - the emulator answers 201 and creates the action instead of 400 ValidationException with reason FIELD_VALIDATION_FAILED.
2. In the same fixture, step task#3, POST /CreateRemoteSourceAction with a fresh name and a properly prefixed ssmParameterName - the emulator answers 409 ConflictException instead of 201. Same at mgn-remote-source-action-reserved-parameter-and-job-filter#task#3.
3. POST /CreateRemoteSourceAction with no tags member (mgn-remote-source-action-bounds#task#2) - the response carries "tags": {}.
4. POST /CreateRemoteSourceAction with timeoutSeconds 1800 (mgn-remote-source-action-paging#task#3) - timeoutSeconds is absent from the 201 body.
5. POST /ListRemoteSourceActions (mgn-remote-source-action-paging#task#5) - the item for that action has no timeoutSeconds.
