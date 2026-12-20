Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-delete-job-never-started-rejected
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-delete-job-never-started-rejected mgn-describe-job-log-items-never-started-job-rejected mgn-describe-jobs-filters mgn-disconnect-from-service-absent-source-server-rejected mgn-finalize-cutover-absent-source-server-rejected mgn-retry-data-replication-absent-source-server-rejected mgn-source-servers-of-new-application-none mgn-remote-source-action-reserved-parameter-and-job-filter mgn-source-server-config-error-paths
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|DescribeJobs|2xx->4xx|$.items
Issue-Key: mgn|DescribeJobs|2xx->4xx|status
Issue-Key: mgn|DescribeSourceServers|2xx->4xx|$.items
Issue-Key: mgn|DescribeSourceServers|2xx->4xx|status
Issue-Key: mgn|ListRemoteSourceActionJobs|2xx->4xx|$.items
Issue-Key: mgn|ListRemoteSourceActionJobs|2xx->4xx|status
Issue-Key: mgn|ListSourceServerActions|4xx->4xx|$.__type
Issue-Key: mgn|ListSourceServerActions|4xx->4xx|$.message
Issue-Key: mgn|ListSourceServerActions|4xx->4xx|$.resourceId
Issue-Key: mgn|ListSourceServerActions|4xx->4xx|$.resourceType
Issue-Key: mgn|ListSourceServerActions|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|ListSourceServerActions|4xx->4xx|status
Issue-Key: mgn|RemoveSourceServerAction|4xx->4xx|$.__type
Issue-Key: mgn|RemoveSourceServerAction|4xx->4xx|$.message
Issue-Key: mgn|RemoveSourceServerAction|4xx->4xx|$.resourceId
Issue-Key: mgn|RemoveSourceServerAction|4xx->4xx|$.resourceType
Issue-Key: mgn|RemoveSourceServerAction|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|RemoveSourceServerAction|4xx->4xx|status
Issue-Key: mgn|UpdateSourceServerReplicationType|4xx->4xx|$.__type
Issue-Key: mgn|UpdateSourceServerReplicationType|4xx->4xx|$.message
Issue-Key: mgn|UpdateSourceServerReplicationType|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: mgn|UpdateSourceServerReplicationType|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: 4cffea2a6c250934251e949fbd074d5e4bee2737

# mgn list and read operations return 400 instead of empty pages or modeled refusals (6 causes)

> _Note: this issue was identified against the code base at commit `4cffea2a6c250934251e949fbd074d5e4bee2737`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeJobs

## Description
Six net-new causes in the mgn (ApplicationMigrationService) crate: paginated reads that must answer an EMPTY page, plus two refusals that must carry a different modeled error. Each must be closed separately; all six share ONE mechanism.

SHARED MECHANISM: each handler reads the account-initialization gate crate::state::is_initialized (services/service-com-amazonaws-mgn-applicationmigrationservice/src/state.rs:557) before anything else, and the emulator's own account is outside the initialized set unless an InitializeService concluded in the same session (state.rs:638 initialize_account, account_key state.rs:1883). Every call therefore answers HTTP 400 with __type 'com.amazon.mgn#UninitializedAccountException', x-amzn-errortype 'UninitializedAccountException' and the fixed message 'Account not initialized' (state.rs:2020/2029). The recorded account is onboarded, so AWS runs the operation. UninitializedAccountException must remain answerable - the fix is that the account this emulator serves be initialized for a caller acting on it, so these operations reach their own logic. Related open issues, neither owning these clusters: 20261023T003710Z-mgn-tag-api-and-createlaunchconfigurationtemplate-answer-501-notimplemented.md (cause 3) and 20261217T104942Z-mgn-initializeservice-answers-204-instead-of-the-recorded.md.

Cause 1 of 6: DescribeJobs answers 400 instead of an empty page (fixture mgn-delete-job-never-started-rejected, step task#1).
AWS: Smithy com.amazonaws.mgn#DescribeJobs binds POST /DescribeJobs with success code 200, output items (JobsList) + nextToken, is @readonly/@paginated, and models UninitializedAccountException (400) and ValidationException (400). Recorded: an account holding no matching jobs answers 200 with items: [] - an empty list, NOT an error and NOT an omitted member.
Emulator: HTTP 400 UninitializedAccountException; $.items absent.
Why: a client listing jobs to decide whether anything is running receives a modeled 400 instead of an empty list, so every job-polling loop fails at its first call and paging cannot be exercised.
Fix: the account-initialization state plus the DescribeJobs handler's gate; an account with no jobs must serialize items as an empty list.
Traces: mgn-delete-job-never-started-rejected#task#1 (cluster also covers mgn-describe-job-log-items-never-started-job-rejected#task#1, mgn-describe-jobs-filters#task#1 and #task#2).

Cause 2 of 6: DescribeSourceServers answers 400 instead of an empty page (fixture mgn-disconnect-from-service-absent-source-server-rejected, step task#1).
AWS: Smithy DescribeSourceServers binds POST /DescribeSourceServers (success 200, @readonly, @paginated), output items (SourceServersList) + nextToken, errors UninitializedAccountException (400) and ValidationException (400). Recorded: an account with no source servers answers 200 with items: [].
Emulator: HTTP 400 UninitializedAccountException; $.items absent.
Why: source-server discovery is the first call of nearly every MGN workflow; a 400 here makes the whole migration surface unreachable for a client.
Fix: as cause 1, in the DescribeSourceServers handler.
Traces: mgn-disconnect-from-service-absent-source-server-rejected#task#1 (cluster also covers mgn-finalize-cutover-absent-source-server-rejected#task#1, mgn-retry-data-replication-absent-source-server-rejected#task#1, mgn-source-servers-of-new-application-none#task#3).

Cause 3 of 6: ListRemoteSourceActionJobs answers 400 instead of an empty page (fixture mgn-remote-source-action-reserved-parameter-and-job-filter, step task#5).
AWS: Smithy ListRemoteSourceActionJobs binds POST /ListRemoteSourceActionJobs (success 200, @readonly, @paginated), output items (RemoteSourceActionJobsList) + nextToken, errors UninitializedAccountException (400), ValidationException (400). Recorded: a filter matching no job answers 200 with items: [].
Emulator: HTTP 400 UninitializedAccountException; $.items absent.
Why: a client cannot distinguish 'no job matches this filter' from a request-level failure.
Fix: as cause 1, in the ListRemoteSourceActionJobs handler.
Traces: mgn-remote-source-action-reserved-parameter-and-job-filter#task#5.

Cause 4 of 6: ListSourceServerActions on an unknown sourceServerID answers the gate instead of the modeled 404 (fixture mgn-source-server-config-error-paths, step task#17).
AWS: Smithy ListSourceServerActions binds POST /ListSourceServerActions (success 200, required sourceServerID ^s-[0-9a-zA-Z]{17}$) and models exactly ResourceNotFoundException (404) and UninitializedAccountException (400). Recorded: HTTP 404, x-amzn-errortype 'ResourceNotFoundException', __type 'com.amazon.mgn#ResourceNotFoundException', resourceType 'Source server', resourceId = the requested sourceServerID, message "Source server with Id: '<sourceServerID>' was not found" - fixed text around the quoted id, the id taken from the request.
Emulator: HTTP 400, x-amzn-errortype 'UninitializedAccountException', message 'Account not initialized', no resourceId/resourceType.
Why: the two errors this operation models are the only signals a client has; collapsing the not-found one onto the account one hides which source server was missing.
Fix: as cause 1 in the ListSourceServerActions handler, then the source-server lookup must emit the modeled 404.
Traces: mgn-source-server-config-error-paths#task#17.

Cause 5 of 6: RemoveSourceServerAction on an unknown sourceServerID answers the gate instead of the modeled 404 (same fixture, step task#18).
AWS: Smithy RemoveSourceServerAction binds POST /RemoveSourceServerAction with success code 204 and models ResourceNotFoundException (404), UninitializedAccountException (400) and ValidationException (400). Recorded: HTTP 404 with x-amzn-errortype 'ResourceNotFoundException', resourceType 'Source server', resourceId = the requested sourceServerID, message "Source server with Id: '<sourceServerID>' was not found".
Emulator: HTTP 400 'Account not initialized' with x-amzn-errortype 'UninitializedAccountException'.
Why: as cause 4 - a delete against a server that does not exist is reported as an account problem.
Fix: as cause 4, in the RemoveSourceServerAction handler. NOTE: 20261209T094515Z-mgn-removesourceserveraction-stub.md is an open stub issue for this operation; the replay shows the handler now answering the account gate rather than 501, so this refusal path is net-new work on top of it.
Traces: mgn-source-server-config-error-paths#task#18.

Cause 6 of 6: UpdateSourceServerReplicationType answers the gate instead of the modeled ConflictException (same fixture, step task#7).
AWS: Smithy UpdateSourceServerReplicationType binds POST /UpdateSourceServerReplicationType (success 200) and models ConflictException (409), ResourceNotFoundException (404), UninitializedAccountException (400) and ValidationException (400). Recorded: a source server whose replication type cannot be changed through this API is refused HTTP 409 with x-amzn-errortype 'ConflictException', __type 'com.amazon.mgn#ConflictException' and the message 'API UpdateSourceServerReplicationType not executed because server replication type is not valid for this API - see API documentation for details' - the whole sentence is fixed text apart from the API name, which is this operation's name.
Emulator: HTTP 400, x-amzn-errortype 'UninitializedAccountException', message 'Account not initialized'.
Why: a client that retries or branches on 409/ConflictException to detect an incompatible replication type sees a 400 account error instead, so the state precondition is invisible.
Fix: as cause 1 in the UpdateSourceServerReplicationType handler, then its replication-type precondition must answer the modeled ConflictException.
Traces: mgn-source-server-config-error-paths#task#7.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (emulator up; 182/428 steps passed).

1. DescribeJobs, mgn-delete-job-never-started-rejected#task#1: expected 200, got 400; $.items expected [], missing (4 steps in cluster).
2. DescribeSourceServers, mgn-disconnect-from-service-absent-source-server-rejected#task#1: expected 200, got 400; $.items expected [], missing (4 steps in cluster).
3. ListRemoteSourceActionJobs, mgn-remote-source-action-reserved-parameter-and-job-filter#task#5: expected 200, got 400; $.items expected [], missing.
4. ListSourceServerActions, mgn-source-server-config-error-paths#task#17: expected 404, got 400. $.message expected "Source server with Id: 's-0123456789abcdef0' was not found", got 'Account not initialized'; $.resourceId ('s-0123456789abcdef0') and $.resourceType ('Source server') missing; $.__type expected 'com.amazon.mgn#ResourceNotFoundException', got 'com.amazon.mgn#UninitializedAccountException'; $headers.x-amzn-errortype expected 'ResourceNotFoundException', got 'UninitializedAccountException'.
5. RemoveSourceServerAction, mgn-source-server-config-error-paths#task#18: expected 404, got 400; identical substitution to row 4.
6. UpdateSourceServerReplicationType, mgn-source-server-config-error-paths#task#7: expected 409, got 400. $.message expected 'API UpdateSourceServerReplicationType not executed because server replication type is not valid for this API - see API documentation for details', got 'Account not initialized'; $.__type expected 'com.amazon.mgn#ConflictException', got 'com.amazon.mgn#UninitializedAccountException'; $headers.x-amzn-errortype expected 'ConflictException', got 'UninitializedAccountException'.

(The source-server id in rows 4 and 5 is that run's value filling the message template.)

Code: the gate pattern is identical in every handler - see services/service-com-amazonaws-mgn-applicationmigrationservice/src/ops/create_application.rs:191; crate::state::is_initialized state.rs:557, crate::state::uninitialized_account state.rs:2020, UNINITIALIZED_ACCOUNT_MESSAGE state.rs:2029.

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1, or just the four fixtures named under Traces.
3. Against a freshly booted emulator, POST /DescribeJobs with no filters: the emulator answers 400 UninitializedAccountException 'Account not initialized'; the recording answers 200 with items: [].
4. Same for /DescribeSourceServers and /ListRemoteSourceActionJobs.
5. POST /ListSourceServerActions and /RemoveSourceServerAction with sourceServerID 's-0123456789abcdef0' (well-formed, nonexistent): the recording answers 404 ResourceNotFoundException naming the source server; the emulator answers 400 'Account not initialized'.
6. POST /UpdateSourceServerReplicationType for a source server whose replication type this API may not change: the recording answers 409 ConflictException with the fixed 'API UpdateSourceServerReplicationType not executed because ...' message; the emulator answers 400 'Account not initialized'.
7. Re-replay all six fixture#step bindings listed under Traces; all must pass before closing.
