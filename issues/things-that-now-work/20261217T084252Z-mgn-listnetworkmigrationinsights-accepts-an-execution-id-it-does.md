Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mgn.network-migration-insights-scoped-to-own-execution mgn.remote-source-action-unreserved-parameter-name-rejected
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn.network-migration-insights-scoped-to-own-execution|_error_of#8|AssertionError|raise AssertionError(f"the call was accepted where a refusal was expected: {answer!r}")
Issue-Key: mgn.remote-source-action-unreserved-parameter-name-rejected|_refused#8|AssertionError|raise AssertionError(f"expected the create to be refused, it answered {answer!r}")
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: e3e4fd13815d43cc5c2c25857ff3cbbed237ee7c

# mgn: ListNetworkMigrationInsights accepts an execution id it does not own and CreateRemoteSourceAction skips the reserved SSM-parameter-prefix check (2 causes)

> _Note: this issue was identified against the code base at commit `e3e4fd13815d43cc5c2c25857ff3cbbed237ee7c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListNetworkMigrationInsights

## Description
Two root causes, both on operations that answer (no stub, no account-gate refusal) but admit a request AWS refuses. Each is described by an existing open wire issue in the same area, which the behavioral replay confirms is still live: cause 1 is cause 1 of 20261217T044818Z-mgn-resource-not-found-handling-is-wrong-missing.md, and cause 2 is cause 1 of 20261217T044818Z-mgn-createremotesourceaction-skips-ssm-parameter-validation-then-refuses.md. Neither check was marked owned or already-filed by the replay report, so they are filed here with those issues named; a fixer closing either of those should re-replay the checks in trace_ids.

Cause 1 of 2: ListNetworkMigrationInsights does not scope networkMigrationExecutionID to the definition named in the request (failing check mgn.network-migration-insights-scoped-to-own-execution).
AWS: Smithy: ListNetworkMigrationInsights, POST /network-migration/ListNetworkMigrationInsights, http code 200; input networkMigrationDefinitionID required @length 21 @pattern ^nmd-[0-9a-zA-Z]{17}$ and networkMigrationExecutionID @length 36 @pattern ^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$; bound errors ResourceNotFoundException (httpError 404), ValidationException (400), AccessDeniedException (403), ThrottlingException (429). An execution id that exists but belongs to a DIFFERENT definition is not found under the definition named in the request: the response is HTTP 404 ResourceNotFoundException with message "NetworkMigrationExecution with Id: '<executionId>' was not found" - fixed text "NetworkMigrationExecution with Id: '" + "' was not found", the quoted value being the networkMigrationExecutionID from the request - alongside resourceType 'NetworkMigrationExecution' and resourceId set to that id. Likewise, once the definition itself has been deleted, listing its insights answers 404 ResourceNotFoundException with message "NetworkMigrationDefinition with Id: '<definitionId>' was not found" (same fixed text pattern, definition id from the request).
Emulator: answers HTTP 200 with body {"items": []} for the foreign execution id - no refusal at all, and none of message/resourceId/resourceType/__type present.
Why: insight listings are the client's only scoping guarantee here. A caller that passes a stale, mistyped or cross-definition execution id is told the lookup succeeded and reads an empty insight set as "this execution produced no insights", instead of getting ResourceNotFoundException. Error handling, retries and any tenancy assumption built on per-definition ownership silently never fire.
Fix: the ListNetworkMigrationInsights handler must resolve networkMigrationExecutionID against the definition named by networkMigrationDefinitionID (and resolve the definition itself) and raise the modeled ResourceNotFoundException with the resource display name and the request's id before building a page.

Cause 2 of 2: CreateRemoteSourceAction accepts an ssmParameterName that lacks the service-reserved prefix (failing check mgn.remote-source-action-unreserved-parameter-name-rejected).
AWS: Smithy: CreateRemoteSourceAction, POST /CreateRemoteSourceAction, http code 201; ssmParameterName required @length 1..1011 @pattern ^([A-Za-z0-9_\.-])+$; bound errors ValidationException (httpError 400), ConflictException (409), ServiceQuotaExceededException (402), UninitializedAccountException (400). Beyond the pattern, the parameter must be one the service manages: a name that does not start with 'ManagedByAWSApplicationMigrationService-' is refused with HTTP 400 ValidationException carrying reason 'FIELD_VALIDATION_FAILED', fieldList [{name: 'ssmParameterName', message: "must start with 'ManagedByAWSApplicationMigrationService-'"}] and message "Invalid SSM parameter name '<ssmParameterName>'. The SSM parameter of a remote source action must have a name that starts with 'ManagedByAWSApplicationMigrationService-'" - everything there is fixed text except the quoted parameter name, which is echoed from the request - and nothing is created, so the refused name does not appear in ListRemoteSourceActions. The same request with the prefix present is accepted (201, ssmParameterName echoed, the action listable by its remoteSourceActionID).
Emulator: answers HTTP 201 and creates the action, echoing name, ssmParameterName, timeoutSeconds and tags; reason, fieldList and the validation message are absent entirely.
Why: the reserved-prefix contract is the service's guarantee that a remote source action points at a parameter MGN can read. A client that mis-names its parameter is told the action exists; the failure only surfaces much later when the action is invoked and the parameter cannot be resolved, and the bogus action is left in state where a caller must discover and delete it.
Fix: CreateRemoteSourceAction's input validation must reject a non-prefixed ssmParameterName with the modeled ValidationException (reason FIELD_VALIDATION_FAILED plus the ssmParameterName fieldList entry and the message above) before any remote-source-action state is written.

Traces: the two failing checks listed in trace_ids.

## Evidence
Cause 1 - mgn.network-migration-insights-scoped-to-own-execution: after creating two network-migration definitions on the same logical model and taking each one's single execution id, ListNetworkMigrationInsights(networkMigrationDefinitionID=<first definition>, networkMigrationExecutionID=<second definition's execution>) was expected to raise ResourceNotFoundException with message "NetworkMigrationExecution with Id: '<execution>' was not found". The check failed with: AssertionError: the call was accepted where a refusal was expected: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '12', ...}}, 'items': []}. (The same check also asserts the deleted-definition 404 "NetworkMigrationDefinition with Id: '<definition>' was not found", which is never reached.)

Cause 2 - mgn.remote-source-action-unreserved-parameter-name-rejected: an SSM parameter was put under a name WITHOUT the 'ManagedByAWSApplicationMigrationService-' prefix, then CreateRemoteSourceAction(name=..., ssmParameterName=<unprefixed>, timeoutSeconds=120, tags=...) was expected to be refused with 400 ValidationException, reason 'FIELD_VALIDATION_FAILED', fieldList [('ssmParameterName', "must start with 'ManagedByAWSApplicationMigrationService-'")] and message "Invalid SSM parameter name '<name>'. The SSM parameter of a remote source action must have a name that starts with 'ManagedByAWSApplicationMigrationService-'". The check failed with: AssertionError: expected the create to be refused, it answered {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'remoteSourceActionID': 'rsa-...', 'arn': 'arn:aws:mgn:<region>:<account>:remote-source-action/rsa-...', 'name': '<requested name>', 'ssmParameterName': '<unprefixed parameter>', 'timeoutSeconds': 120, 'tags': {...}} - i.e. 201 Created with the action persisted.

(Generated ids, names, region, account and timestamps in the quoted bodies are this run's values; the requirements are the HTTP statuses, the error codes ResourceNotFoundException / ValidationException, the fixed message text, and the id or parameter name taken from the request.)

## Steps to Reproduce
Cause 1:
1. Create two network-migration definitions (CreateNetworkMigrationDefinition) over the same S3 logical model, each with its own target CIDRs, and read each one's single execution id from ListNetworkMigrationExecutions.
2. Call ListNetworkMigrationInsights with networkMigrationDefinitionID = the first definition and networkMigrationExecutionID = the SECOND definition's execution id. Observe HTTP 200 {"items": []} instead of 404 ResourceNotFoundException "NetworkMigrationExecution with Id: '<executionId>' was not found".
3. DeleteNetworkMigrationDefinition on the first definition, wait until GetNetworkMigrationDefinition answers ResourceNotFoundException, then call ListNetworkMigrationInsights(networkMigrationDefinitionID = the deleted definition): it must answer 404 with "NetworkMigrationDefinition with Id: '<definitionId>' was not found".
Replay check mgn.network-migration-insights-scoped-to-own-execution.

Cause 2:
1. ssm PutParameter a String parameter whose Name does NOT start with 'ManagedByAWSApplicationMigrationService-'.
2. POST /CreateRemoteSourceAction with a fresh name, that ssmParameterName, timeoutSeconds 120 and a tags map. Observe HTTP 201 with the action created instead of 400 ValidationException (reason FIELD_VALIDATION_FAILED, fieldList [{name: 'ssmParameterName', message: "must start with 'ManagedByAWSApplicationMigrationService-'"}]).
3. ListRemoteSourceActions across all pages: the refused name must not appear, but the emulator lists the created action.
4. Control: the same request with the parameter name under the reserved prefix must be accepted (201, ssmParameterName echoed) and listable by its remoteSourceActionID.
Replay check mgn.remote-source-action-unreserved-parameter-name-rejected.
