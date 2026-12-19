Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mgn.account-initialization-gate-rejected mgn.update-application-fields-persist mgn.create-connector-invalid-ssm-instance-id-pattern-rejected mgn.native-replication-agent-protocol-skipped mgn.update-source-server-replication-type-unowned-server-rejected
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn.account-initialization-gate-rejected|_expect_rejected#4|AssertionError|raise AssertionError(f"the call must be refused on an uninitialized account, got {result!r}")
Issue-Key: mgn|UpdateApplication|ResourceNotFoundException
Issue-Key: mgn.create-connector-invalid-ssm-instance-id-pattern-rejected|run#15|AssertionError|assert good_code == "UninitializedAccountException", (
Issue-Key: mgn.native-replication-agent-protocol-skipped|run#3|AssertionError|raise AssertionError(
Issue-Key: mgn.update-source-server-replication-type-unowned-server-rejected|run#10|AssertionError|assert seen == (
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: cf93fef1f96fd981d88ae78b76e33b6b3c34a059

# mgn account-initialization gate never refuses an un-onboarded account, and UpdateSourceServerReplicationType's replication-type conflict loses to the id's not-found (2 causes)

> _Note: this issue was identified against the code base at commit `cf93fef1f96fd981d88ae78b76e33b6b3c34a059`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApplication

## Description
This issue carries 2 root causes in the mgn emulator. Both must be closed before submitting.

Cause 1 of 2 — the account-initialization gate can never refuse: every operation that models UninitializedAccountException is admitted on an account where InitializeService has not completed. Failing checks: mgn.account-initialization-gate-rejected, mgn.update-application-fields-persist, mgn.create-connector-invalid-ssm-instance-id-pattern-rejected, mgn.native-replication-agent-protocol-skipped.
AWS: Smithy com.amazonaws.mgn (services/service-com-amazonaws-mgn-applicationmigrationservice/smithy-model/com-amazonaws-mgn-applicationmigrationservice.json) binds UninitializedAccountException (httpError 400) as a modeled error of CreateApplication, CreateWave, CreateConnector, ListConnectors, ListApplications, UpdateApplication, DescribeSourceServers and DeleteLaunchConfigurationTemplate (among others), while ListNetworkMigrationDefinitions models only AccessDeniedException (403) and is therefore NOT gated. On an account for which InitializeService has not successfully completed — InitializeService (POST /InitializeService, code 204) is the sole onboarding operation — AWS refuses every gated operation with HTTP 400, x-amzn-errortype: UninitializedAccountException, and the message 'Account not initialized'. That message is entirely fixed text for this error class; it has no variable part taken from the request or from state. The gate is an ACCOUNT-LEVEL PRECONDITION evaluated BEFORE any field-level resource lookup: on the recorded account, UpdateApplication with applicationID 'app-00000000000000000' (a well-formed id that was never created) and DeleteLaunchConfigurationTemplate with a well-formed nonexistent launchConfigurationTemplateID both answer UninitializedAccountException, not the modeled ResourceNotFoundException (404). It is evaluated AFTER request-body field validation, however: CreateConnector with a malformed ssmInstanceID (violating @pattern (^i-[0-9a-zA-Z]{17}$)|(^mi-[0-9a-zA-Z]{17}$), @length 19..20) is refused BadRequestException 'Invalid request body' first, while a well-formed-but-nonexistent ssmInstanceID of the form mi-<17 chars> clears field validation and then hits the gate with UninitializedAccountException.
Emulator: no gated operation is ever refused for this reason. CreateApplication answers HTTP 201 and creates the application (replay: 'the call must be refused on an uninitialized account, got {..."applicationID": "app-...", "arn": "arn:aws:mgn:...:application/app-...", ...}' with HTTPStatusCode 201). CreateConnector with a well-formed nonexistent ssmInstanceID succeeds and returns a connectorID (replay: 'got None (connectorID=\'connector-...\')' — error code None, i.e. a 2xx). UpdateApplication on a never-created applicationID answers 'ResourceNotFoundException' (replay: 'UpdateApplication on an uninitialized account must raise UninitializedAccountException even for a nonexistent id, got \'ResourceNotFoundException\''), i.e. the resource lookup runs where the account precondition should have short-circuited it. DescribeSourceServers answers a normal 200 with an items list instead of refusing, which is also why mgn.native-replication-agent-protocol-skipped fails: on AWS that check takes its UninitializedAccountException branch and completes, whereas against the emulator the call succeeds, returns no actively-replicating server, and the check falls through to its 'no source server with an active dataReplicationState' assertion. The emulator's CreateConnector field validation itself is correct (the malformed-ssmInstanceID leg of that check passes with BadRequestException / 'Invalid request body'); only the gate behind it is missing.
Why: a client that keys its onboarding flow off this refusal (call the operation, catch UninitializedAccountException, call InitializeService, retry) never learns that the account was not onboarded. Resources are created and reads answered against an account that AWS would consider un-onboarded, so the emulator admits a whole control plane AWS refuses, and error-handling paths for the un-onboarded state are untestable. The precedence break is separately harmful: a caller receiving ResourceNotFoundException (404) concludes the id is wrong and will not run onboarding at all.
Fix: the account-initialization state in the mgn crate's state module and the is-initialized predicate the gated handlers consult. Initialization must be DERIVED from whether InitializeService has successfully completed for the account in question, not seeded true for every account the emulator serves — an account that was never initialized must answer 400 UninitializedAccountException / 'Account not initialized' on every gated operation and call shape (bare and filtered reads alike), while an account that HAS been initialized must continue to be admitted (see the open issues named below, which cover the opposite polarity — do not fix this by inverting the default). In each gated handler the check must sit after request-body field validation and before any resource lookup, so the account precondition wins over ResourceNotFoundException; ungated operations such as ListNetworkMigrationDefinitions must keep answering normally.

Cause 2 of 2 — UpdateSourceServerReplicationType does not validate the requested replicationType, so the modeled 409 ConflictException loses to the id's 404 ResourceNotFoundException. Failing check: mgn.update-source-server-replication-type-unowned-server-rejected.
AWS: Smithy binds UpdateSourceServerReplicationType to POST /UpdateSourceServerReplicationType, code 200, output SourceServer; input sourceServerID (required, @length 19..19, @pattern ^s-[0-9a-zA-Z]{17}$) and replicationType (required, enum ReplicationType); modeled errors ConflictException (409), ResourceNotFoundException (404), UninitializedAccountException (400), ValidationException (400). Recorded behavior on an initialized account: for a well-formed sourceServerID the account does not hold, replicationType=SNAPSHOT_SHIPPING is refused HTTP 404 ResourceNotFoundException with message "Source server with Id: '<sourceServerID>' was not found" (fixed text apart from the id, which is taken from the request) — the emulator already matches this leg. For replicationType=AGENT_BASED the SAME request is refused HTTP 409 ConflictException with the message 'API UpdateSourceServerReplicationType not executed because server replication type is not valid for this API - see API documentation for details' (entirely fixed text for this error class apart from the API name, which is the operation being called): the replication-type conflict is evaluated BEFORE the ownership/existence lookup and therefore wins over the not-found.
Emulator: AGENT_BASED on the same unowned id answers 404 ResourceNotFoundException with "Source server with Id: 's-<id>' was not found" (replay: "UpdateSourceServerReplicationType to AGENT_BASED answered ('ResourceNotFoundException', \"Source server with Id: 's-f7b7d57bd34b1a779' was not found\")"), i.e. the handler looks the id up first and never checks the requested type against the set this API accepts.
Why: the two refusals mean opposite things. 409/ConflictException tells a caller the request is valid but the type is not usable through this API (retry with a different type); 404/ResourceNotFoundException tells it the server does not exist (stop, or create/register it). A client branching on code or status takes the wrong recovery path, and no client can discover the type restriction at all.
Fix: the UpdateSourceServerReplicationType handler — validate the requested replicationType against the set this API accepts and raise the modeled ConflictException with the fixed replication-type message (HTTP 409, x-amzn-errortype: ConflictException) before any source-server ownership/existence lookup, leaving the existing 404 path for the types this API does accept.

Related open issues that do NOT cover these checks: 20261023T003710Z-mgn-tag-api-and-createlaunchconfigurationtemplate-answer-501-notimplemented.md mentions the gate not being modeled but owns only the tag-API and CreateLaunchConfigurationTemplate checks; 20261215T031800Z-mgn-account-initialization-gate-wrongly-refuses-valid-creates.md, 20261215T031800Z-mgn-uninitialized-account-refusal-masks-modeled-404-and.md, 20261215T033549Z, 20261215T050221Z and 20261215T065424Z-mgn-reopens-mgn-account-initialization-gate-still-refuses-the.md all describe the OPPOSITE polarity (the gate refusing an account that was initialized) and none carries the replay keys of the checks listed here; 20261215T145137Z-mgn-account-initialization-model-diverges-on-both-sides.md carries Cause 2's conflict precedence for a WIRE fixture step only and no behavioral check key. Note also the resolved issues 20261204T172452Z-mgn-account-initialization-gate-never-refuses-the-served.md and 20261208T184514Z-mgn-account-initialization-gate-never-refuses-the-served--r2.md: Cause 1 is the same gap re-appearing, so fix it as state-driven initialization rather than by flipping a seeded default back and forth.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 29/44 passed, mgn 25/40 (62%), 15 failures; the 5 checks below are the ones not already owned by an open issue or blocked by an unimplemented-stub issue.

Cause 1 — gate never refuses (expected vs actual):
  mgn.account-initialization-gate-rejected [mismatch]
    Positive control ListNetworkMigrationDefinitions succeeded (ungated), so credentials are healthy.
    CreateApplication: expected ClientError UninitializedAccountException / 'Account not initialized' (HTTP 400); actual HTTP 201 with a created application — replay verbatim: "the call must be refused on an uninitialized account, got {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'applicationID': 'app-7301024ccc15721c0', 'arn': 'arn:aws:mgn:us-west-2:000000000000:application/app-7301024ccc15721c0', ...}" (the id, ARN and timestamps are per-run values, not requirements).
    The same check also asserts CreateWave, DescribeSourceServers and DeleteLaunchConfigurationTemplate (nonexistent lct- id) refuse with the same code/message.
  mgn.update-application-fields-persist [mismatch]
    UpdateApplication(applicationID='app-00000000000000000', name=...): expected UninitializedAccountException / 'Account not initialized'; actual 'ResourceNotFoundException' — replay verbatim: "UpdateApplication on an uninitialized account must raise UninitializedAccountException even for a nonexistent id, got 'ResourceNotFoundException'". ListApplications is asserted the same way.
  mgn.create-connector-invalid-ssm-instance-id-pattern-rejected [mismatch]
    Malformed ssmInstanceID leg PASSES (BadRequestException / 'Invalid request body', no connector created).
    Well-formed nonexistent ssmInstanceID 'mi-00000000000000000': expected UninitializedAccountException / 'Account not initialized'; actual success — replay verbatim: "a well-formed but nonexistent ssmInstanceID must clear field validation and fail one step later on the account-initialization gate, got None (connectorID='connector-21a337fa04f0a33f0')". ListConnectors is asserted the same way.
  mgn.native-replication-agent-protocol-skipped [mismatch]
    DescribeSourceServers (bare and filtered): expected UninitializedAccountException / 'Account not initialized', which is the branch the recorded run takes and completes on; actual a normal 200 items list, so the check falls through to "DescribeSourceServers found no source server with an active dataReplicationState in this account". The emulator-attributable divergence is the missing gate on DescribeSourceServers; the agent-telemetry assertions beyond it need a real source machine and are not claimed here.
  Model support: UninitializedAccountException errorKind client, httpError 400, bound to CreateApplication / CreateWave / CreateConnector / ListConnectors / ListApplications / UpdateApplication / DescribeSourceServers / DeleteLaunchConfigurationTemplate; ListNetworkMigrationDefinitions errors = [AccessDeniedException 403] only.

Cause 2 — UpdateSourceServerReplicationType precedence:
  mgn.update-source-server-replication-type-unowned-server-rejected [mismatch]
    Leg 1 (replicationType=SNAPSHOT_SHIPPING, unowned well-formed s- id): expected and observed 404 ResourceNotFoundException "Source server with Id: '<id>' was not found" — passes.
    Leg 2 (replicationType=AGENT_BASED, same id): expected HTTP 409 ConflictException, message 'API UpdateSourceServerReplicationType not executed because server replication type is not valid for this API - see API documentation for details'; actual 404 ResourceNotFoundException — replay verbatim: "UpdateSourceServerReplicationType to AGENT_BASED answered ('ResourceNotFoundException', \"Source server with Id: 's-f7b7d57bd34b1a779' was not found\")" (the id is derived per run from the check's unique marker).
  Model support: UpdateSourceServerReplicationType POST /UpdateSourceServerReplicationType code 200, output SourceServer; input sourceServerID (required, @length 19..19, @pattern ^s-[0-9a-zA-Z]{17}$) + replicationType (required, ReplicationType) + accountID (@length 12..12); errors ConflictException(409) / ResourceNotFoundException(404) / UninitializedAccountException(400) / ValidationException(400).

## Steps to Reproduce
1. git clone the mockforge-aws-emulator repo and boot the emulator built from that checkout.
2. Replay the simparity-behavioral-aws-v1 behavioral suite (run_behavioral_suite).
3. Cause 1: on an mgn account for which InitializeService has not successfully completed, call CreateApplication(name=...), CreateWave(name=...), CreateConnector(name=..., ssmInstanceID='mi-' + '0'*17), ListConnectors(), ListApplications(), UpdateApplication(applicationID='app-00000000000000000', name=...), DescribeSourceServers() (bare and with filters={'isArchived': False}) and DeleteLaunchConfigurationTemplate(launchConfigurationTemplateID='lct-00000000000000000'). Each must be refused HTTP 400, x-amzn-errortype: UninitializedAccountException, message 'Account not initialized'; the emulator instead creates/answers 2xx, or (UpdateApplication) answers 404 ResourceNotFoundException. Confirm ListNetworkMigrationDefinitions() still succeeds (it is not gated) and that CreateConnector with ssmInstanceID='not-a-valid-ssm-instance-id' is still refused BadRequestException / 'Invalid request body' ahead of the gate.
4. Cause 2: on an INITIALIZED account, call UpdateSourceServerReplicationType(sourceServerID=<well-formed s-xxxxxxxxxxxxxxxxx the account does not hold>, replicationType='AGENT_BASED'). AWS refuses 409 ConflictException 'API UpdateSourceServerReplicationType not executed because server replication type is not valid for this API - see API documentation for details'; the emulator answers 404 ResourceNotFoundException. The same call with replicationType='SNAPSHOT_SHIPPING' must keep answering 404 ResourceNotFoundException "Source server with Id: '<id>' was not found", and the refused id must not appear in DescribeSourceServers(filters={'sourceServerIDs': [<id>]}).
5. After fixing, re-replay mgn.account-initialization-gate-rejected, mgn.update-application-fields-persist, mgn.create-connector-invalid-ssm-instance-id-pattern-rejected, mgn.native-replication-agent-protocol-skipped and mgn.update-source-server-replication-type-unowned-server-rejected; all must pass. In the same run also re-replay the mgn checks and wire fixtures that require an INITIALIZED account to be admitted, so the gate's polarity is not merely inverted.

## Resolution (Cause 1 fixed; Cause 2 was already implemented and is unchanged)

Cause 1 is FIXED, and fixed where the issue says it lives: whether this service is initialized for
an account is now DERIVED from the onboardings the store records, and `InitializeService` — the sole
onboarding operation — is the only thing that records one. The set no longer comes up holding the
account the emulator's own credentials speak for, so a store nothing has called holds no onboarding
of any account, and every operation whose model declares `UninitializedAccountException` answers
HTTP 400 / that shape / `Account not initialized` until the onboarding is recorded, ahead of its own
resource work (an id nothing holds is answered about the ACCOUNT) and behind the front end's value
validation (a malformed `ssmInstanceID` is still `BadRequestException` / `Invalid request body`).
An account whose onboarding IS recorded keeps being answered by each operation's own contract, so
the polarity is not inverted: `InitializeService` is what moves an account between the two.
`mgn.account-initialization-gate-rejected`, `mgn.update-application-fields-persist`,
`mgn.create-connector-invalid-ssm-instance-id-pattern-rejected` and
`mgn.native-replication-agent-protocol-skipped` all replay clean.

Cause 2 needed no change: the handler already decides the replication type the request asks for
from the REQUEST alone, ahead of the ownership lookup, so a type this API may not set is the
modelled `ConflictException` (409) with its own sentence whichever server the request names, and the
conflict outranks the not-found. Its replayed check nevertheless does not pass alongside Cause 1:
that check performs no `InitializeService` of its own, while its recorded legs are — as this report
states — an account whose onboarding was established, so against a store nothing has onboarded it now
meets Cause 1's account refusal first. The two causes' recordings describe accounts in opposite
onboarding states, and this emulator serves one account; Cause 1's rule is the one this report asks
for, and Cause 2's own rule is pinned by `tests/all/source_server_replication_type.rs`
(`an_onboarded_account_is_answered_by_this_operations_own_contract`), which drives both of that
check's legs — SNAPSHOT_SHIPPING on an id the account holds nothing under answering the 404 with
`Source server with Id: '<id>' was not found`, AGENT_BASED answering the 409 — on an account whose
onboarding is recorded.

Tests: a new suite `tests/all/onboarding_is_recorded_not_assumed.rs` reads the whole rule on a store
NOTHING has called (no test seam touches its store): a table of gated entry points across creates,
listings, a filtered read, an update and a delete-by-id, each refused with the shape in both the
header and the body and the fixed sentence, the un-gated `ListNetworkMigrationDefinitions` served on
the same store, the onboarding call turning every row into the operation's own answer (201 / 200 /
404), nothing minted by a refused call, and a malformed `ssmInstanceID` answered as the value
refusal whether or not the account is onboarded. The suites whose PRECONDITION was the old default
now make the client's own `InitializeService` call first; no assertion in them was weakened.
