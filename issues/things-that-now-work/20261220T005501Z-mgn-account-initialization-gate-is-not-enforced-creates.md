Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mgn.account-initialization-gate-rejected mgn.create-connector-invalid-ssm-instance-id-pattern-rejected mgn.native-replication-agent-protocol-skipped mgn.update-application-fields-persist
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn.account-initialization-gate-rejected|_expect_rejected#4|AssertionError|raise AssertionError(f"the call must be refused on an uninitialized account, got {result!r}")
Issue-Key: mgn.create-connector-invalid-ssm-instance-id-pattern-rejected|run#15|AssertionError|assert good_code == "UninitializedAccountException", (
Issue-Key: mgn.native-replication-agent-protocol-skipped|run#3|AssertionError|raise AssertionError(
Issue-Key: mgn|UpdateApplication|ResourceNotFoundException
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: 550983187a45fb03508b6e3ee009fa32df94f3ad

# mgn account-initialization gate is not enforced: creates, reads and id-bearing operations all answer success or a 404 instead of the modeled 400 UninitializedAccountException (3 causes)

> _Note: this issue was identified against the code base at commit `550983187a45fb03508b6e3ee009fa32df94f3ad`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApplication

## Description
Three net-new root causes in the mgn (ApplicationMigrationService) crate, all on the account-initialization gate, each of which must be closed separately. In the recorded environment Application Migration Service was never initialized for the account (InitializeService is refused because the execution role cannot create the service-linked role), so every operation that models UninitializedAccountException refuses with it; the emulator instead serves those operations as if the account were initialized. The gate must be driven by the emulator's own account-initialization state (uninitialized until InitializeService completes successfully), not hardcoded open and not hardcoded shut — see the related open issues at the end.

Cause 1 of 3: create operations do not consult the account-initialization gate and create the resource instead.
AWS: Smithy (com.amazonaws.mgn) models UninitializedAccountException (httpError 400) on CreateApplication, CreateWave and CreateConnector (CreateApplication/CreateWave errors: ConflictException 409, ServiceQuotaExceededException 402, UninitializedAccountException 400; CreateConnector errors: UninitializedAccountException 400, ValidationException 400). Recorded behavior: on an account where initialization never completed, each of these creates is refused with HTTP 400, error code UninitializedAccountException and message 'Account not initialized' — the whole message is fixed text, it carries no variable part taken from the request. The gate is an account-level precondition, so it is evaluated after request-shape validation (a malformed ssmInstanceID is still refused first with BadRequestException 'Invalid request body', which the emulator already does correctly) but ahead of any business outcome.
Emulator: CreateApplication answers HTTP 201 with a freshly minted application (replay detail: "AssertionError: the call must be refused on an uninitialized account, got {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'applicationID': 'app-...', 'arn': 'arn:aws:mgn:...:application/app-...', ...}"), and CreateConnector with a well-formed, nonexistent ssmInstanceID ('mi-' + 17 chars) answers 201 with a connectorID (replay detail: "a well-formed but nonexistent ssmInstanceID must clear field validation and fail one step later on the account-initialization gate, got None (connectorID='connector-...')"). CreateWave was not reached in the first check because CreateApplication aborted it, but it shares the handler-level gate omission.
Why: a client that bootstraps MGN by calling InitializeService and keying its error handling on UninitializedAccountException never sees the gate; it believes the account is onboarded, creates applications/waves/connectors that AWS would never have created, and its initialize-then-retry path is dead code. Worse, the emulator mints ids and ARNs for resources real MGN refuses, so later calls diverge from the first call onward.
Fix: the account-initialization gate in the create handlers (create_application, create_wave, create_connector) of the mgn crate, evaluated after input-shape validation and before any state mutation, returning the modeled UninitializedAccountException (400, 'Account not initialized') while the account is uninitialized.
Traces: mgn.account-initialization-gate-rejected, mgn.create-connector-invalid-ssm-instance-id-pattern-rejected.

Cause 2 of 3: read/list operations do not consult the gate either, so they answer 200 pages on an uninitialized account.
AWS: Smithy models UninitializedAccountException (400) on DescribeSourceServers (errors: UninitializedAccountException 400, ValidationException 400), ListConnectors (same) and ListApplications (UninitializedAccountException is its ONLY modeled error) — the gate is part of the read contract, for the bare call and for any filtered/paginated call shape alike. Recorded behavior: on the uninitialized account each read is refused with HTTP 400, code UninitializedAccountException, message 'Account not initialized'. The gate is per-operation, not global: ListNetworkMigrationDefinitions models only AccessDeniedException (403) and must keep succeeding with a normal items list — the emulator already gets that positive control right.
Emulator: DescribeSourceServers succeeds (bare call returns an items list with no actively replicating server rather than refusing), so does ListConnectors and ListApplications. Replay details: "MGN's native data plane is ... DescribeSourceServers found no source server with an active dataReplicationState in this account" (the check only reaches that branch because the call did not refuse), and in the gate check the DescribeSourceServers assertion is reached only after the create assertions.
Why: a read that should refuse returns an empty-but-successful page, which a client reads as 'the account is onboarded and simply has no source servers'. The absence of migration state becomes indistinguishable from an un-onboarded account, so no caller can detect that initialization is still required.
Fix: the same gate check in the read handlers (describe_source_servers, list_connectors, list_applications and the other read ops that model UninitializedAccountException), applied to every call shape including filtered and paginated requests; leave operations that do not model the error (e.g. ListNetworkMigrationDefinitions) ungated.
Traces: mgn.native-replication-agent-protocol-skipped, mgn.account-initialization-gate-rejected, mgn.create-connector-invalid-ssm-instance-id-pattern-rejected, mgn.update-application-fields-persist.

Cause 3 of 3: on id-bearing operations the not-found check runs ahead of the gate, so an unknown id answers 404 ResourceNotFoundException where the account-level precondition must win.
AWS: Smithy models both errors on UpdateApplication (ConflictException 409, ResourceNotFoundException 404, UninitializedAccountException 400) and on DeleteLaunchConfigurationTemplate (ConflictException 409, ResourceNotFoundException 404, UninitializedAccountException 400). Recorded behavior: on the uninitialized account both are refused with HTTP 400 UninitializedAccountException 'Account not initialized' EVEN for an id that was never created — the account precondition is evaluated before resource lookup, because on an uninitialized account there is no resource namespace to look in.
Emulator: UpdateApplication(applicationID='app-00000000000000000') answers ResourceNotFoundException instead (replay detail: "AssertionError: UpdateApplication on an uninitialized account must raise UninitializedAccountException even for a nonexistent id, got 'ResourceNotFoundException'"); DeleteLaunchConfigurationTemplate with a well-formed nonexistent lct- id is in the same check and shares the ordering defect.
Why: the precedence is itself observable contract. A client that distinguishes 'account not onboarded' (retry after InitializeService) from 'resource gone' (stop) takes the wrong branch: it concludes the application was deleted when in fact MGN was never initialized, so it never initializes and every subsequent call keeps failing for a reason it has already ruled out.
Fix: handler-level ordering in update_application, delete_launch_configuration_template and the other id-bearing handlers that model both errors — evaluate the account-initialization gate before the resource lookup, so UninitializedAccountException (400) wins over ResourceNotFoundException (404) while the account is uninitialized.
Traces: mgn.update-application-fields-persist, mgn.account-initialization-gate-rejected.

Related open issues (none of them carries these replay keys, so this issue is filed separately): 20261023T003710Z-mgn-tag-api-and-createlaunchconfigurationtemplate-answer-501-notimplemented.md describes the gate as 'not modeled' but its replay key for mgn.update-application-fields-persist is the InitializeService assertion, which now passes — the check has advanced to the gate assertions reported here. In the opposite direction, 20261219T192130Z-mgn-account-initialization-gate-refuses-every-create-the.md, 20261219T192130Z-mgn-answers-uninitializedaccountexception-where-the-recorded-service-answers.md and 20261219T205745Z-mgn-s3-mgn-every-application-migration-service-operation-is-refused.md report the gate refusing an account the wire corpus records as initialized. The two directions are consistent only if the gate is derived from the account's actual initialization state: fixing this issue by refusing unconditionally would re-break those, and fixing those by seeding the account initialized re-breaks this one.

## Evidence
Behavioral suite simparity-behavioral-aws-v1, service mgn (31/42 passed). Four failing checks, all on the account-initialization gate; the emulator serves the mgn API (the crate is bootstrapped and answers 201/200), so these are fidelity divergences, not a bootstrap gap.

[mismatch] mgn.account-initialization-gate-rejected
  AssertionError: the call must be refused on an uninitialized account, got {'ResponseMetadata': {'HTTPStatusCode': 201, 'HTTPHeaders': {'content-type': 'application/json', ...}}, 'applicationID': 'app-<17>', 'arn': 'arn:aws:mgn:<region>:<account>:application/app-<17>', 'name': 'sim2real-mgn-gate-app-<suffix>', 'applicationAggregatedStatus': {...}, 'creationDateTime': '<ts>', 'lastModifiedDateTime': '<ts>', 'tags': {}}
  Expected (recorded AWS): HTTP 400, Error.Code 'UninitializedAccountException', Error.Message 'Account not initialized' (entire message is fixed text) for CreateApplication, CreateWave, DescribeSourceServers and DeleteLaunchConfigurationTemplate(launchConfigurationTemplateID='lct-<17>', nonexistent).
  Actual (emulator):       CreateApplication -> HTTP 201 with a created application. Positive control ListNetworkMigrationDefinitions correctly succeeded with an items list (so credentials/account are healthy and the gate is not simply 'everything refuses').
  Ids, ARNs, names and timestamps above are per-run values, not requirements.

[mismatch] mgn.create-connector-invalid-ssm-instance-id-pattern-rejected
  AssertionError: a well-formed but nonexistent ssmInstanceID must clear field validation and fail one step later on the account-initialization gate, got None (connectorID='connector-<17>')
  Expected (recorded AWS): CreateConnector(name=<ok>, ssmInstanceID='mi-00000000000000000') -> HTTP 400 UninitializedAccountException 'Account not initialized'; ListConnectors -> the same refusal.
  Actual (emulator):       HTTP 201 with a connectorID; no error. The preceding malformed-ssmInstanceID assertion PASSED (emulator correctly answers BadRequestException 'Invalid request body'), which is what proves the field-validation step is fine and only the account gate is missing.

[mismatch] mgn.native-replication-agent-protocol-skipped
  AssertionError: ... DescribeSourceServers found no source server with an active dataReplicationState in this account ...
  Expected (recorded AWS): DescribeSourceServers (bare) and DescribeSourceServers(filters={'isArchived': False}) both -> HTTP 400 UninitializedAccountException 'Account not initialized'; the check then completes on that branch.
  Actual (emulator):       both call shapes succeed with a 200 items page, so the check falls through to its data-plane branch. Only the refusal branch is emulator-attributable; the agent/data-plane assertions beyond it require a real source machine.

[mismatch] mgn.update-application-fields-persist
  AssertionError: UpdateApplication on an uninitialized account must raise UninitializedAccountException even for a nonexistent id, got 'ResourceNotFoundException'
  Expected (recorded AWS): UpdateApplication(applicationID='app-00000000000000000', name=<any>) -> HTTP 400 UninitializedAccountException 'Account not initialized'; ListApplications -> the same refusal.
  Actual (emulator):       HTTP 404 ResourceNotFoundException (not-found check ordered ahead of the account gate).

Model support (services/service-com-amazonaws-mgn-applicationmigrationservice/smithy-model/com-amazonaws-mgn-applicationmigrationservice.json):
  CreateApplication: POST /CreateApplication, success 201; errors ConflictException(409), ServiceQuotaExceededException(402), UninitializedAccountException(400).
  CreateWave: POST /CreateWave, success 201; same error set.
  CreateConnector: POST /CreateConnector, success 201; errors UninitializedAccountException(400), ValidationException(400); ssmInstanceID @pattern (^i-[0-9a-zA-Z]{17}$)|(^mi-[0-9a-zA-Z]{17}$), @length 19..20, required.
  DescribeSourceServers: POST /DescribeSourceServers, 200; errors UninitializedAccountException(400), ValidationException(400).
  ListConnectors: POST /ListConnectors, 200; errors UninitializedAccountException(400), ValidationException(400).
  ListApplications: POST /ListApplications, 200; errors [UninitializedAccountException(400)] ONLY.
  UpdateApplication: POST /UpdateApplication, 200; errors ConflictException(409), ResourceNotFoundException(404), UninitializedAccountException(400).
  DeleteLaunchConfigurationTemplate: POST /DeleteLaunchConfigurationTemplate, 204; errors ConflictException(409), ResourceNotFoundException(404), UninitializedAccountException(400).
  ListNetworkMigrationDefinitions: POST /network-migration/ListNetworkMigrationDefinitions, 200; errors [AccessDeniedException(403)] only — NOT gated, and correctly ungated today.

## Steps to Reproduce
1. git clone the mockforge-aws-emulator repo and boot the emulator built from that checkout.
2. Replay the behavioral suite simparity-behavioral-aws-v1, or just the four checks listed below.
3. Cause 1: on an account whose MGN initialization has not completed, call CreateApplication(name=<unique>) and CreateConnector(name=<unique>, ssmInstanceID='mi-00000000000000000'). The emulator answers HTTP 201 with a created resource; AWS answers HTTP 400 UninitializedAccountException 'Account not initialized'. Also check CreateWave(name=<unique>), which shares the handler-level omission.
4. Cause 2: call DescribeSourceServers() and DescribeSourceServers(filters={'isArchived': False}), ListConnectors() and ListApplications(). The emulator answers 200 pages; AWS answers HTTP 400 UninitializedAccountException 'Account not initialized' for every call shape. Confirm ListNetworkMigrationDefinitions() still succeeds — it is not gated and must stay that way.
5. Cause 3: call UpdateApplication(applicationID='app-00000000000000000', name='unreachable') and DeleteLaunchConfigurationTemplate(launchConfigurationTemplateID='lct-00000000000000000'). The emulator answers 404 ResourceNotFoundException; AWS answers HTTP 400 UninitializedAccountException 'Account not initialized', because the account precondition is evaluated before the resource lookup.
6. Re-replay mgn.account-initialization-gate-rejected, mgn.create-connector-invalid-ssm-instance-id-pattern-rejected, mgn.native-replication-agent-protocol-skipped and mgn.update-application-fields-persist after the fix; ALL THREE causes must be closed before submitting, and the wire-corpus issues that report the gate refusing an INITIALIZED account must stay fixed (the gate must follow account state, not a constant).

## Resolution (all three causes closed by one root cause: the gate's STATE source)

The handler-level work causes 1, 2 and 3 describe was already in the tree and did not change: every
create reads the gate before it mints anything (`create_application.rs`, `create_wave.rs`,
`create_connector.rs`), every gated listing and read reads it ahead of its filter and page handling
so the refusal holds for every call shape (`list_applications.rs`, `list_connectors.rs`,
`describe_source_servers.rs`), and every id-bearing handler reads it ahead of its own lookup, so the
account precondition outranks the per-resource not-found (`update_application.rs`,
`delete_launch_configuration_template.rs`). An operation whose model declares no
`UninitializedAccountException` — `ListNetworkMigrationDefinitions` among them — stays ungated.

What was wrong was the STATE the gate reads: `InitializedAccounts::default()` seeded the set with the
account this emulator presents credentials for, so that account was initialized from the moment the
store came up, whatever had or had not been called — the gate was hardcoded open for it. It now
comes up holding NO account: an account is initialized for this service only once `InitializeService`
has concluded for it, which is what the model and the service's documentation make that operation
for, so a store holding no application, no source server and no connector holds no onboarding
either. `InitializeService` remains the sole writer and still answers the modelled `ValidationException`
for an onboarding it could not establish, so the gate follows account state in both directions.

Tests: a new suite `tests/all/only_the_onboarding_call_records_an_onboarding.rs` reads the RECORD out
of the store after each kind of call (an un-gated operation served, five gated calls refused, a create
the front end refuses on a member value), asserting that none of them onboards the account and that
the onboarding call is what turns the same probe into the operation's own answer;
`onboarding_is_recorded_not_assumed.rs` now reads a store nothing has called as onboarding no account
at all. The suites whose PRECONDITION was the old default make the client's own `InitializeService`
call first; no assertion in them was weakened.
