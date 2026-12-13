Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-application-unarchive-returns-to-active-listing
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-application-unarchive-returns-to-active-listing mgn-network-migration-definition-listed-with-staged-execution mgn-network-migration-execution-job-listings-before-code-generation
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|UnarchiveApplication|2xx->4xx|$.applicationAggregatedStatus
Issue-Key: mgn|UnarchiveApplication|2xx->4xx|$.applicationID
Issue-Key: mgn|UnarchiveApplication|2xx->4xx|$.arn
Issue-Key: mgn|UnarchiveApplication|2xx->4xx|$.creationDateTime
Issue-Key: mgn|UnarchiveApplication|2xx->4xx|$.description
Issue-Key: mgn|UnarchiveApplication|2xx->4xx|$.isArchived
Issue-Key: mgn|UnarchiveApplication|2xx->4xx|$.lastModifiedDateTime
Issue-Key: mgn|UnarchiveApplication|2xx->4xx|$.name
Issue-Key: mgn|UnarchiveApplication|2xx->4xx|$.tags
Issue-Key: mgn|UnarchiveApplication|2xx->4xx|status
Issue-Key: mgn|CreateNetworkMigrationDefinition|2xx->2xx|$.targetDeployment
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: 209e7d1293d56764a2411ad959f1dc4cec3dba52

# mgn UnarchiveApplication 404s on an archived application and CreateNetworkMigrationDefinition fabricates targetDeployment

> _Note: this issue was identified against the code base at commit `209e7d1293d56764a2411ad959f1dc4cec3dba52`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UnarchiveApplication

## Description
Two mgn response-fidelity defects found by replaying the simparity-wire-aws-v1 wire corpus. This is ONE bundle of 2 causes; BOTH must be closed before this issue is submitted.

Cause 1 of 2 — UnarchiveApplication answers 404 for an application that exists in the archived state, instead of 200 with the Application body.
AWS: Smithy: UnarchiveApplication, @http POST /UnarchiveApplication method POST code 200, input applicationID (required, ApplicationID @length 21/21, @pattern ^app-[0-9a-zA-Z]{17}$), output shape Application with members applicationID, arn, name, description, isArchived, applicationAggregatedStatus, creationDateTime, lastModifiedDateTime, tags, waveID; modeled errors ResourceNotFoundException @httpError 404 ("Resource not found exception"), ServiceQuotaExceededException 402, UninitializedAccountException 400. ResourceNotFoundException applies only to an applicationID that does not exist in the account; an application that was just created and archived is an existing resource, so the call must succeed. Recorded behavior: 200 with the full Application body — the same applicationID and arn the create returned, the application's name and description, isArchived false, an applicationAggregatedStatus of healthStatus HEALTHY / progressStatus NOT_STARTED / totalSourceServers 0, creationDateTime and lastModifiedDateTime as ISO8601DatetimeString, and the tags map supplied at create.
Emulator: answers 404 and serves no Application body at all — every output member (applicationID, arn, name, description, isArchived, applicationAggregatedStatus, creationDateTime, lastModifiedDateTime, tags) is absent. Hypothesis: the archive transition removes the record from the application store (or the unarchive lookup consults only the non-archived index), so the archived application is not resolvable by its id.
Why: a client that archives an application and later restores it gets a not-found on an applicationID it legitimately holds and that the service itself issued; the archive/unarchive lifecycle is unusable and a caller concludes the application was destroyed by archiving.
Fix: the UnarchiveApplication handler's application lookup and its state transition (resolve the application by applicationID regardless of its archived flag, clear the flag in place, and serialize the stored Application) — see the application state module and the UnarchiveApplication handler in the mgn service crate.
NOTE on related open issues: 20261209T172621Z-mgn-unarchive-and-delete-lose-or-retain-application.md covers the POST-CONDITION reads of this same fixture (task#7 ListApplications and task#10 ArchiveApplication) and does NOT cover this cause, which is the UnarchiveApplication call itself (task#2) refusing with 404.
Traces: mgn-application-unarchive-returns-to-active-listing#task#2.

Cause 2 of 2 — CreateNetworkMigrationDefinition emits a targetDeployment value the request never supplied.
AWS: Smithy: CreateNetworkMigrationDefinition, @http POST /network-migration/CreateNetworkMigrationDefinition code 201, output shape NetworkMigrationDefinition; member targetDeployment targets the TargetDeployment enum with values SINGLE_ACCOUNT and MULTI_ACCOUNT. targetDeployment is an OPTIONAL input member and carries NO @default, so it is echoed in the create response only when the request sets it and is otherwise absent from the serialized body. Recorded behavior: for a create that omits targetDeployment, the 201 body contains no targetDeployment member.
Emulator: returns 201 but adds targetDeployment with the value 'SINGLE_ACCOUNT' — a member the request did not carry and the model does not default.
Why: a client reading back the definition it just created sees a deployment mode it never chose. Code that branches on whether targetDeployment is set (single-account vs multi-account provisioning, or a round-trip that re-submits the read-back definition) takes the wrong branch and silently pins the definition to single-account deployment.
Fix: the CreateNetworkMigrationDefinition handler/serializer must carry targetDeployment through as an optional value and omit it from the response when the input left it unset, rather than substituting an enum member.
Traces: mgn-network-migration-definition-listed-with-staged-execution#task#3, and the same cluster at mgn-network-migration-execution-job-listings-before-code-generation#setup#3.

Ids, ARNs, names and timestamps in the recordings are per-run values and are not part of either requirement; the requirements are the status codes, the presence of the Application body, and the absence of an unrequested targetDeployment.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up: true, no bootstrap signal).

Cause 1 — mgn-application-unarchive-returns-to-active-listing, step task#2, UnarchiveApplication:
  status: expected 200, got 404
  $.applicationID: missing (expected the app-... id the create returned, got None)
  $.arn: missing (expected the application ARN, got None)
  $.name: missing (expected the application's name, got None)
  $.description: missing (expected the application's description, got None)
  $.isArchived: missing (expected False, got None)
  $.applicationAggregatedStatus: missing (expected {lastUpdateDateTime, healthStatus 'HEALTHY', progressStatus 'NOT_STARTED', totalSourceServers 0}, got None)
  $.creationDateTime: missing; $.lastModifiedDateTime: missing
  $.tags: missing (expected the tag map supplied at create, got None)
  divergence_key: service=mgn|UnarchiveApplication|status=200->404|keys=$.applicationAggregatedStatus,$.applicationID,$.arn,$.creationDateTime,$.description,$.isArchived,$.lastModifiedDateTime,$.name,$.tags,status

Cause 2 — mgn-network-migration-definition-listed-with-staged-execution, step task#3, CreateNetworkMigrationDefinition (201 vs 201):
  $.targetDeployment: type_mismatch (expected None — member absent, got 'SINGLE_ACCOUNT')
  divergence_key: service=mgn|CreateNetworkMigrationDefinition|status=201->201|keys=$.targetDeployment
  cluster also covers mgn-network-migration-execution-job-listings-before-code-generation#setup#3

## Steps to Reproduce
1. git clone the repository and build the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 wire corpus against it.
3. Cause 1 — fixture mgn-application-unarchive-returns-to-active-listing, step task#2: POST /CreateApplication, POST /ArchiveApplication for that applicationID, then POST /UnarchiveApplication with the same applicationID. The emulator answers 404 with no body; AWS answers 200 with the full Application body and isArchived false.
4. Cause 2 — fixture mgn-network-migration-definition-listed-with-staged-execution, step task#3: POST /network-migration/CreateNetworkMigrationDefinition with name, targetS3Configuration and targetNetwork set and targetDeployment OMITTED. The 201 body contains targetDeployment 'SINGLE_ACCOUNT'; AWS omits the member. Same at mgn-network-migration-execution-job-listings-before-code-generation#setup#3.
5. Re-replay every fixture#step listed under Traces/trace_ids to confirm both causes are closed.
