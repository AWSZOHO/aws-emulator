Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatchomni.delete-experiment-is-rejected-while-a-reported-run-is-running cloudwatchomni.deleting-an-experiment-removes-its-runs-but-keeps-their-log-records cloudwatchomni.reported-run-scores-cases-by-its-rule-and-ends-with-a-verdict cloudwatchomni.run-batch-naming-an-undeclared-evaluator-is-rejected-whole cloudwatchomni.create-omni-slo-rejects-a-period-query-without-the-interval-placeholder cloudwatchomni.list-omni-slos-filters-and-sorts-by-name-within-a-space cloudwatchomni.space-data-credentials-permit-only-the-requested-actions
Issue-Shape-Id: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Key: sagemaker|CreateExperiment|UnknownOperationError
Issue-Key: cloudwatchomni.create-omni-slo-rejects-a-period-query-without-the-interval-placeholder|_refused#14|AssertionError|raise AssertionError(f"expected the request to be refused, it succeeded: {answer!r}")
Issue-Key: cloudwatchomni.list-omni-slos-filters-and-sorts-by-name-within-a-space|run#19|AssertionError|assert item["objective"] == stored, f"summary objective {item['objective']!r}"
Issue-Key: cloudwatchomni.space-data-credentials-permit-only-the-requested-actions|run#9|AssertionError|assert caller["Arn"].startswith(expected_prefix), (
Issue-Finder-Service: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Trace-Services: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Commit: f4ab4d6cbe62f713104fdd698632d9378d48e43d

# cloudwatchomni: CreateExperiment is not routed at all, plus three SLO/space-data fidelity defects (4 causes)

> _Note: this issue was identified against the code base at commit `f4ab4d6cbe62f713104fdd698632d9378d48e43d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateExperiment

## Description
Four distinct root causes in the cloudwatchomni emulator, all grounded in failing behavioral checks. Each must be closed before this issue is done.

Cause 1 of 4: CreateExperiment is not dispatched — the operation is missing from the service's operation table, so every call is answered as an unknown operation.
AWS: CreateExperiment is a modeled operation of this service (Smithy: CreateExperiment, input CreateExperimentInput {clientToken, name, description, target (required), experimentType (required), experimentConfig (required), tags}, output CreateExperimentOutput {experiment: ExperimentDetails, required}; errors AccessDeniedException 403, ConflictException 409, InternalServerException 500, ServiceQuotaExceededException 402, ThrottlingException 429, ValidationException 400; @idempotent). A well-formed request is accepted with HTTP 200 and the created experiment, and a bad or unauthorized one is refused with one of the modeled errors.
Emulator: every CreateExperiment call is refused with error code `UnknownOperationError` and the message `operation not found: CreateExperiment` (fixed text `operation not found: ` followed by the operation name taken from the request's target/operation header). This is NOT the scaffold stub channel — a scaffolded operation answers HTTP 501 `NotImplemented` with `operation CreateExperiment is scaffolded but not implemented in this emulator`; there is no handler file for it at all (no `create_experiment.rs` beside the other op handlers), so it never reaches the stub path and the report does not mark it as an already-filed stub.
Why: the whole experiments/runs surface is unreachable. A client cannot create an experiment, so nothing that depends on one (DeleteExperiment conflict while a run is running, run scoring and verdicts, batch rejection of an undeclared evaluator, cascade of runs on experiment delete) can be exercised; and `UnknownOperationError` makes an SDK report the API itself as nonexistent rather than returning a modeled, retry-classified error.
Fix: the operation's handler and its registration in the generated operation dispatch table for services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend (src/ops/, which has no create_experiment.rs).
Traces: cloudwatchomni.delete-experiment-is-rejected-while-a-reported-run-is-running, cloudwatchomni.deleting-an-experiment-removes-its-runs-but-keeps-their-log-records, cloudwatchomni.reported-run-scores-cases-by-its-rule-and-ends-with-a-verdict, cloudwatchomni.run-batch-naming-an-undeclared-evaluator-is-rejected-whole.

Cause 2 of 4: CreateOmniSlo accepts a time-slice SLI whose period query fixes its own range instead of using the $__interval placeholder.
AWS: recorded behavior only — the model constrains AlertRuleQuery.expression only by @length 1..10000 and SliPeriods documents the query as "evaluated once per period over that period's data only", so the range must come from the period, not the expression. The recording shows the request refused with HTTP 400 `ValidationException` and the message `sli.periods.query.expression must contain $__interval`; the fixed text is the whole sentence and the variable part is the member path of the offending expression (`sli.periods.query.expression`). Nothing is created by the refused call.
Emulator: the call succeeds with HTTP 200 and stores the SLO with the fixed-range expression verbatim (e.g. a periods query of the form `avg(rate(<metric>[5m]))` is accepted and read back unchanged, with a fresh sloId, revision 1 and an sloArn).
Why: a client that relies on the service to reject a self-ranged period query gets an SLO that silently double-counts or misaligns its evaluation window, and sees no validation error where AWS refuses the request outright; it also leaves a resource behind that AWS would never have created.
Fix: CreateOmniSlo's input validation (the handler's checks on sli.periods.query.expression) in services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend.
Traces: cloudwatchomni.create-omni-slo-rejects-a-period-query-without-the-interval-placeholder.

Cause 3 of 4: a calendar SLO time window submitted without timeZone is not defaulted to UTC, so the stored/returned objective omits the member.
AWS: Smithy: SloCalendarWindow.timeZone — "The IANA time zone that defines the period boundaries, such as Europe/London. Defaults to UTC." A CreateOmniSlo whose objective.timeWindow.calendar omits timeZone is stored with timeZone `UTC`, and every read of that SLO (including the ListOmniSlos summary) reports the objective with timeZone present.
Emulator: the objective comes back without a timeZone member at all — the ListOmniSlos summary reports objective `{'target': <target>, 'timeWindow': {'calendar': {'unit': <unit>, 'weekStartDay': <day>}}}` where AWS reports the same structure plus `'timeZone': 'UTC'`.
Why: a client reading the SLO back cannot tell which time zone bounds its calendar periods and must guess; code that keys on objective equality (drift detection, reconciliation against a desired state) sees the stored objective differ from the documented default and reports spurious drift.
Fix: the default materialization for SloCalendarWindow.timeZone in CreateOmniSlo's handler/state write, so every reader (GetOmniSlo and the ListOmniSlos summary serializer) returns it.
Traces: cloudwatchomni.list-omni-slos-filters-and-sorts-by-name-within-a-space.

Cause 4 of 4: GetSpaceDataAccess hands back credentials that do not act as the space's data access role.
AWS: Smithy: GetSpaceDataAccess (input spaceId, targetScopes required 1..10, durationSeconds 900..3600) returns `credentials: AwsCredentials` (sensitive, required). Recorded behavior: those credentials are a session of the space's dataAccessRoleArn narrowed by a session policy to the requested actions, so `sts:GetCallerIdentity` signed with them returns an Arn of the form `arn:aws:sts::<account>:assumed-role/<data access role name>/<session name>` — the account comes from the caller's account and the role name from the space's dataAccessRoleArn.
Emulator: GetCallerIdentity with the returned credentials answers an ARN with a single path segment that does not start with `arn:aws:sts::<account>:assumed-role/<role>/` — i.e. the credentials still identify the original caller rather than an assumed session of the space's data access role.
Why: a client cannot scope data-plane access through the space's role: calls made with these credentials are authorized as the caller, so the session-policy narrowing the request asked for (allow only the named actions; deny the others the role itself permits) is not in force, and any check or application that reads back the caller identity to confirm it is operating as the data access role fails.
Fix: GetSpaceDataAccess's handler — it must mint a role-session credential set for the space's dataAccessRoleArn (and the STS identity resolution for that session) rather than echoing caller credentials.
Traces: cloudwatchomni.space-data-credentials-permit-only-the-requested-actions.

## Evidence
Cause 1: botocore.exceptions.ClientError: An error occurred (UnknownOperationError) when calling the CreateExperiment operation: operation not found: CreateExperiment — expected HTTP 200 with the created experiment (or a modeled AccessDeniedException/ValidationException/ConflictException). 4 checks never got past their first CreateExperiment call.
Cause 2: expected (ValidationException, 'sli.periods.query.expression must contain $__interval'); got HTTP 200 and a created SLO whose sli reads back `{'periods': {'periodMinutes': <n>, 'query': {'language': 'PROMQL', 'expression': '<fixed-range expression>'}, 'bad': {'comparator': 'GTE', 'threshold': <t>}}}`.
Cause 3: expected summary objective `{'target': <t>, 'timeWindow': {'calendar': {'unit': 'WEEK', 'weekStartDay': 'SUNDAY', 'timeZone': 'UTC'}}}`; got `{'target': 99.0, 'timeWindow': {'calendar': {'unit': 'WEEK', 'weekStartDay': 'SUNDAY'}}}` (timeZone missing).
Cause 4: AssertionError: the credentials do not act as the space's data access role; caller ARN has 1 path segments and starts with the expected prefix `arn:aws:sts::<account>:assumed-role/<role>/`: False.

## Steps to Reproduce
1. Cause 1: call CreateExperiment with a valid name/experimentType/target/experimentConfig — the call is answered UnknownOperationError 'operation not found: CreateExperiment' instead of creating the experiment.
2. Cause 2: create a domain and a space, then CreateOmniSlo with sli={'periods': {'periodMinutes': 1, 'query': {'language': 'PROMQL', 'expression': 'avg(rate(queue_wait_seconds_sum[5m]))'}, 'bad': {'comparator': 'GTE', 'threshold': 2.0}}} — it is accepted (200) instead of refused with ValidationException 'sli.periods.query.expression must contain $__interval'.
3. Cause 3: CreateOmniSlo with objective={'target': 99.0, 'timeWindow': {'calendar': {'unit': 'WEEK', 'weekStartDay': 'SUNDAY'}}} (no timeZone), then ListOmniSlos for the space — the summary objective omits timeZone instead of reporting 'UTC'.
4. Cause 4: create a data access role, a domain and a space using it, call GetSpaceDataAccess(spaceId=..., targetScopes=[{'actions': ['cloudwatch:GetMetricData']}], durationSeconds=900), then sts:GetCallerIdentity with the returned credentials — the Arn is not arn:aws:sts::<account>:assumed-role/<role>/<session>.
Replay: the check ids in trace_ids.
