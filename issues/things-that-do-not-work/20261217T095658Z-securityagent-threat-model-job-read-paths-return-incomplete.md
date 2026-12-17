Issue-Source: trace-sweep-divergence
Issue-Trace: securityagent-threat-model-job-tasks
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: securityagent-threat-model-job-tasks securityagent-threat-lifecycle securityagent-threat-model-job-lifecycle
Issue-Shape-Id: com.amazonaws.securityagent#SecurityAgent
Issue-Key: securityagent|BatchGetThreatModelJobs|2xx->2xx|$.threatModelJobs[*].agentInstanceId
Issue-Key: securityagent|BatchGetThreatModelJobs|2xx->2xx|$.threatModelJobs[*].documentLocations
Issue-Key: securityagent|BatchGetThreatModelJobs|2xx->2xx|$.threatModelJobs[*].documents
Issue-Key: securityagent|BatchGetThreatModelJobs|2xx->2xx|$.threatModelJobs[*].integratedRepositories
Issue-Key: securityagent|BatchGetThreatModelJobs|2xx->2xx|$.threatModelJobs[*].log
Issue-Key: securityagent|BatchGetThreatModelJobs|2xx->2xx|$.threatModelJobs[*].ownerId
Issue-Key: securityagent|BatchGetThreatModelJobs|2xx->2xx|$.threatModelJobs[*].scopeDocs[*].location
Issue-Key: securityagent|BatchGetThreatModelJobs|2xx->2xx|$.threatModelJobs[*].scopeDocs[*].purpose
Issue-Key: securityagent|BatchGetThreatModelJobs|2xx->2xx|$.threatModelJobs[*].serviceRole
Issue-Key: securityagent|BatchGetThreatModelJobs|2xx->2xx|$.threatModelJobs[*].sourceCode
Issue-Key: securityagent|BatchGetThreatModelJobs|2xx->2xx|$.threatModelJobs[*].steps
Issue-Key: securityagent|StartThreatModelJob|2xx->2xx|$.agentInstanceId
Issue-Key: securityagent|StartThreatModelJob|2xx->2xx|$.title
Issue-Key: securityagent|BatchGetThreatModelJobs|2xx->2xx|$.threatModelJobs[*].errorInformation
Issue-Key: securityagent|BatchGetThreatModelJobs|2xx->2xx|$.threatModelJobs[*].executionContext
Issue-Key: securityagent|BatchGetThreatModelJobs|2xx->2xx|$.threatModelJobs[*].status
Issue-Key: securityagent|BatchGetThreatModelJobs|2xx->2xx|$.threatModelJobs[*].title
Issue-Finder-Service: com.amazonaws.securityagent#SecurityAgent
Issue-Trace-Services: com.amazonaws.securityagent#SecurityAgent
Issue-Commit: f71385f58a415852cf9644ec9744d8ec25543057

# securityagent threat-model job read paths return incomplete and stale job records

> _Note: this issue was identified against the code base at commit `f71385f58a415852cf9644ec9744d8ec25543057`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetThreatModelJobs

## Description
This bundle carries 5 distinct causes in the securityagent threat-model job surface. All five are net-new: none is marked owned by an open issue and none is blocked by an unimplemented-operation stub. Close all 5 before submitting.

Cause 1 of 5: BatchGetThreatModelJobs projects only a fragment of the ThreatModelJob record.
AWS: Smithy model services/service-com-amazonaws-securityagent-securityagent/smithy-model/com-amazonaws-securityagent-securityagent.json defines BatchGetThreatModelJobs -> BatchGetThreatModelJobsOutput { threatModelJobs: ThreatModelJobList, notFound: ThreatModelJobIdList }, and shape ThreatModelJob carries sourceCode (SourceCodeRepositoryList), integratedRepositories (IntegratedRepositoryList), documents (DocumentList) and scopeDocs (DocumentList). The members ownerId, agentInstanceId, serviceRole, log, steps and documentLocations are not in this on-disk model copy: for those, recorded behavior only — the recorded AWS response returns each of them on every job, with ownerId set to the caller's account id, agentInstanceId set to the agent instance backing the job's agent space, serviceRole set to the IAM role ARN the job was started with, log set to the job's CloudWatch log configuration, and scopeDocs entries carrying both purpose and location {bucket,key} exactly as supplied to CreateThreatModel. The list-typed members are present and empty, not absent, when the job has no such inputs.
Emulator: the response omits all of them. Replay reports $.threatModelJobs[0].ownerId, .agentInstanceId, .serviceRole, .log, .scopeDocs[0].purpose, .scopeDocs[0].location, .sourceCode, .integratedRepositories, .documents, .steps and .documentLocations as missing (expected a value or [], got None) while status stays 200.
Why: a client reading a job record cannot resolve the account that owns it, the agent instance executing it, the role it assumes, where its logs go, or which scope documents it was scoped to. SDK deserializers surface absent list members as null rather than empty, so iteration over sourceCode/documents/steps throws instead of yielding nothing.
Fix: the BatchGetThreatModelJobs handler's response serializer — it must project every modeled ThreatModelJob member from the stored job, emitting empty lists for empty collections rather than suppressing the member.
Traces: securityagent-threat-model-job-tasks#task#9 (representative, Issue-Trace/Issue-Step above).

Cause 2 of 5: StartThreatModelJob omits agentInstanceId from its response.
AWS: Smithy StartThreatModelJobOutput in this model copy lists title, status (JobStatus), createdAt, updatedAt, threatModelId, threatModelJobId (required) and agentSpaceId; agentInstanceId is not in the on-disk copy, so recorded behavior only — the recorded response returns agentInstanceId naming the agent instance of the agent space the job was started in, the same value the corresponding CreateThreatModel and BatchGetThreatModelJobs responses carry for that space.
Emulator: the 200 response omits it — $.agentInstanceId: missing (expected the agent-instance id of the job's space, got None).
Why: a caller that starts a job and then wants to address the executing instance (to poll it, or to correlate the job with the instance's logs) has no instance id in the start response and must re-read the threat model to find one.
Fix: the StartThreatModelJob handler's response construction — resolve the agent instance from the job's agentSpaceId in state and emit agentInstanceId.
Traces: securityagent-threat-lifecycle#setup#7 (cluster also covers securityagent-threat-model-job-tasks#task#8).

Cause 3 of 5: threat-model updates are not reflected in the job records that follow them; StartThreatModelJob and BatchGetThreatModelJobs serve the pre-update title.
AWS: Smithy UpdateThreatModel accepts title and description and returns them, and ThreatModelJob.title is documented as "The title of the threat model job". In the recording, a threat model is updated (new title, new description) and the job started afterwards carries the updated title; BatchGetThreatModels likewise returns the updated title and description.
Emulator: after UpdateThreatModel, StartThreatModelJob returns $.title with the pre-update title (value_mismatch: expected the updated title, got the original one), and the same stale title appears on the job record read back by BatchGetThreatModelJobs. The paired BatchGetThreatModels divergence shows description stale too. Hypothesis: UpdateThreatModel mutates a copy, or the job snapshots the title at CreateThreatModel time and never re-reads it.
Why: a client that renames or re-scopes a threat model and then starts a job sees the old identity on the job, so job listings and reports attribute work to a name that no longer exists.
Fix: the UpdateThreatModel handler's state write and the job record's title resolution — the update must persist to the stored threat model and the job must take its title from the current model.
Traces: securityagent-threat-model-job-lifecycle#task#11 (StartThreatModelJob), and the same staleness on the job record in securityagent-threat-model-job-lifecycle#task#14.

Cause 4 of 5: a stopped job is reported COMPLETED and carries no errorInformation.
AWS: Smithy JobStatus enum includes STOPPING and STOPPED, with STOPPED documented as "job was stopped by the user", and ThreatModelJob.errorInformation targets ErrorInformation { code: ErrorCode, message } whose code documentation lists STOPPED_BY_USER. The recorded response for a job stopped by the user is status STOPPED with errorInformation {code: "STOPPED_BY_USER", message: "The job has been stopped"} — that code and that message text are fixed for this class, with no variable parts.
Emulator: BatchGetThreatModelJobs reports $.threatModelJobs[0].status as COMPLETED where STOPPED is expected, and the fixture's poll fails because COMPLETED is a terminal fail_on value reached after 2 attempts; $.threatModelJobs[0].errorInformation is missing entirely (expected {code: STOPPED_BY_USER, message: "The job has been stopped"}, got None). Note the open issue 20261217T090110Z-securityagent-stopthreatmodeljob-stub.md covers StopThreatModelJob being an unimplemented scaffold stub; that issue does not cover the read path, which is what these steps exercise — the job must land in STOPPED and expose STOPPED_BY_USER once the stop is honored, and the omitted errorInformation is a projection defect in its own right.
Why: a client polling for a stop to take effect never observes STOPPED, and instead sees a success terminal state, so it reports a cancelled analysis as a finished one and consumes results that were never produced.
Fix: the threat-model job state machine (the stop transition that must drive IN_PROGRESS -> STOPPING -> STOPPED) plus the BatchGetThreatModelJobs serializer's errorInformation projection.
Traces: securityagent-threat-lifecycle#setup#9.

Cause 5 of 5: the same stopped-job read on the job-lifecycle fixture, where the record additionally omits serviceRole, log, executionContext and agentInstanceId and carries the stale title from Cause 3.
AWS: as in Causes 1, 3 and 4 — status STOPPED with errorInformation {code: "STOPPED_BY_USER", message: "The job has been stopped"}, serviceRole as the IAM role ARN the job was started with, log as the job's CloudWatch log configuration, and the updated title.
Emulator: $.threatModelJobs[0].status COMPLETED instead of STOPPED (poll fails after 2 attempts), and .ownerId, .serviceRole, .log, .agentInstanceId, .errorInformation, .sourceCode, .integratedRepositories, .documents, .scopeDocs[0].location, .steps, .executionContext and .documentLocations all missing, with .title stale.
Why: same client impact as Causes 1, 3 and 4, reached through the job-lifecycle path (create space -> create model -> update -> start -> stop -> read), which is the path a fixer should re-replay to confirm all of them together.
Fix: same components as Causes 1, 3 and 4.
Traces: securityagent-threat-model-job-lifecycle#task#14.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 250 steps, 186 passed, score 74.4%). All five causes replay with HTTP status 200 where the recording also returns 200, so these are body-shape and state divergences, not status divergences.

Cause 1 — securityagent-threat-model-job-tasks#task#9, BatchGetThreatModelJobs:
  $.threatModelJobs[0].ownerId: missing (expected the caller account id, got None)
  $.threatModelJobs[0].sourceCode / .integratedRepositories / .documents / .steps / .documentLocations: missing (expected [], got None)
  $.threatModelJobs[0].scopeDocs[0].purpose: missing (expected a purpose string, got None)
  $.threatModelJobs[0].scopeDocs[0].location: missing (expected {bucket, key} as supplied to CreateThreatModel, got None)
  $.threatModelJobs[0].serviceRole: missing (expected the job's IAM role ARN, got None)
  $.threatModelJobs[0].log: missing (expected {logGroup: <the job's log group>}, got None)
  $.threatModelJobs[0].agentInstanceId: missing (expected the space's agent instance id, got None)

Cause 2 — securityagent-threat-lifecycle#setup#7, StartThreatModelJob (cluster also affects securityagent-threat-model-job-tasks#task#8):
  $.agentInstanceId: missing (expected the agent instance id of the job's agent space, got None)

Cause 3 — securityagent-threat-model-job-lifecycle#task#11, StartThreatModelJob, after UpdateThreatModel changed title and description:
  $.title: value_mismatch (expected the updated title, got the pre-update title)
  $.agentInstanceId: missing (expected the space's agent instance id, got None)
  paired read BatchGetThreatModels on the same fixture: $.threatModels[0].title and $.threatModels[0].description both still the pre-update values

Cause 4 — securityagent-threat-lifecycle#setup#9, BatchGetThreatModelJobs after a user stop:
  $.threatModelJobs[0].status: value_mismatch (expected 'STOPPED', got 'COMPLETED')
  $.threatModelJobs[0].status: poll: 'COMPLETED' is in fail_on after 2 attempt(s)
  $.threatModelJobs[0].errorInformation: missing (expected {'code': 'STOPPED_BY_USER', 'message': 'The job has been stopped'}, got None)
  plus ownerId, serviceRole, log, agentInstanceId, scopeDocs[0].purpose, scopeDocs[0].location, sourceCode, integratedRepositories, documents, steps, executionContext, documentLocations all missing

Cause 5 — securityagent-threat-model-job-lifecycle#task#14, BatchGetThreatModelJobs after a user stop:
  $.threatModelJobs[0].status: value_mismatch (expected 'STOPPED', got 'COMPLETED'); poll fails after 2 attempt(s)
  $.threatModelJobs[0].title: value_mismatch (expected the updated title, got the pre-update title)
  $.threatModelJobs[0].errorInformation: missing (expected {'code': 'STOPPED_BY_USER', 'message': 'The job has been stopped'}, got None)
  $.threatModelJobs[0].ownerId / .serviceRole / .log / .agentInstanceId / .scopeDocs[0].location / .sourceCode / .integratedRepositories / .documents / .steps / .executionContext / .documentLocations: missing

Fixed text vs variable parts of the one message asserted here: in errorInformation, the code 'STOPPED_BY_USER' and the message 'The job has been stopped' are both fixed text for the user-stop class — there are no request- or state-derived substitutions in it. Every id, bucket name, log-group name, role ARN, account id and timestamp quoted above is a per-run value that fills the record's template; the requirement is that the member is present and resolved from the request and the emulator's state, not that it equals a recorded literal.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus), which drives the securityagent fixtures below.
3. Cause 1: replay securityagent-threat-model-job-tasks and inspect step task#9 — CreateAgentSpace, CreateThreatModel with scopeDocs and a serviceRole, StartThreatModelJob, then BatchGetThreatModelJobs on the returned threatModelJobId. Compare the single ThreatModelJob in threatModelJobs against the recorded one: ownerId, agentInstanceId, serviceRole, log, scopeDocs[0].purpose/location and the list members are absent.
4. Cause 2: replay securityagent-threat-lifecycle step setup#7 — StartThreatModelJob for a model in a freshly created agent space; the 200 response has no agentInstanceId.
5. Cause 3: replay securityagent-threat-model-job-lifecycle step task#11 — CreateThreatModel, UpdateThreatModel with a new title and description, then StartThreatModelJob; the start response's title is the pre-update one, and the BatchGetThreatModels read in the same fixture still shows the pre-update title and description.
6. Causes 4 and 5: replay securityagent-threat-lifecycle step setup#9 and securityagent-threat-model-job-lifecycle step task#14 — start a job, call StopThreatModelJob, then poll BatchGetThreatModelJobs for status STOPPED. The job reports COMPLETED (a fail_on terminal state, so the poll aborts after 2 attempts) and carries no errorInformation; it should report STOPPED with errorInformation {code: STOPPED_BY_USER, message: "The job has been stopped"}.
7. Re-replay all five fixture steps after the fix; every one must pass.
