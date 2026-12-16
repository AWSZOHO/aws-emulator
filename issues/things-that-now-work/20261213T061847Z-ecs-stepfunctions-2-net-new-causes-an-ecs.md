Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__stepfunctions.ecs-run-task-sync-resolves-task-token-into-container-env ecs__stepfunctions.ecs-run-task-sync-without-run-task-permission-denied-and-no-task-created
Issue-Key: ecs__stepfunctions.ecs-run-task-sync-resolves-task-token-into-container-env|run#21|AssertionError|assert len(submitted) == 1, f"expected exactly one TaskSubmitted event, got {submitted!r}"
Issue-Key: ecs__stepfunctions.ecs-run-task-sync-without-run-task-permission-denied-and-no-task-created|run#17|AssertionError|assert masked_cause == expected_cause, (
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 09b9c2ca35590c8622a5e56d48ed2bb4adfb5890

# ecs__stepfunctions: 2 net-new causes — an ecs:runTask.sync task never records TaskSubmitted, and the IAM denial of ecs:RunTask carries Status Code: 403 instead of 400

> _Note: this issue was identified against the code base at commit `09b9c2ca35590c8622a5e56d48ed2bb4adfb5890`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Two independent defects on the Step Functions `arn:aws:states:::ecs:runTask.sync` service integration and on the ECS authorization refusal it surfaces. Both are grounded in the two failing checks the suite lists under `### ecs__stepfunctions`; neither is marked ALREADY FILED or OWNED, and no open issue carries either (the closest open ECS/SFN issues — e.g. 20261118T053334Z-ec2-ecs-logs-2-net-new-causes-a-7de377.md on RunTask's configuredAtLaunch message, and 20261119T173202Z-cloudformation-ecs-a-stack-event-resourcestatusreason-carrying-an.md on the SDK error envelope in a CFN stack-event reason — concern different surfaces and do not cover these).

Cause 1 of 2: a successfully scheduled `ecs:runTask.sync` task never produces a TaskSubmitted history event.
AWS: Smithy (sfn) models HistoryEventType with the members TaskScheduled, TaskStarted, TaskSubmitted, TaskSubmitFailed, TaskSucceeded/TaskFailed, and TaskSubmittedEventDetails with required `resourceType` and `resource` plus `output` (SensitiveData, @length 0..262144). For a `.sync` service integration AWS appends exactly one TaskSubmitted event once the underlying call (here ECS RunTask) returns, and its `output` is the JSON RunTask response — a `Tasks` array whose single element carries `TaskArn` — before the task's own completion is awaited. Recorded behavior: the check reads TaskSubmitted's `taskSubmittedEventDetails.output`, parses `Tasks`, and then independently confirms with ecs:DescribeTasks that the real task carries the resolved token, so on AWS TaskSubmitted is present and names a task ECS knows.
Emulator: TaskScheduled is recorded correctly (resourceType/resource = ('ecs','runTask.sync'), and `$$.Task.Token` is resolved into the ContainerOverrides environment entry, so those assertions pass), but polling GetExecutionHistory for up to 60s for any of TaskSubmitted/TaskSubmitFailed/TaskFailed/TaskTimedOut/ExecutionSucceeded/ExecutionFailed/ExecutionAborted/ExecutionTimedOut returns a history containing NO TaskSubmitted event at all: `AssertionError: expected exactly one TaskSubmitted event, got []`. The scheduled ECS task is therefore never reported as submitted, and no TaskArn is ever published to the execution history.
Why: a client that drives work through `ecs:runTask.sync` reads the submitted task's ARN out of TaskSubmitted — that is the only place Step Functions publishes the identity of the task it started — and uses it to describe, stop, or correlate the task. With no TaskSubmitted event the task is unaddressable from the execution, `.sync` completion cannot be tied to an ECS task, and any consumer polling history for TaskSubmitted hangs or gives up.
Fix: the Step Functions `.sync` service-integration task runner for the ecs:runTask resource — the step that invokes ECS RunTask and appends the submission event to the execution history (history-event emission for the ecs integration), not the parameter resolver, which is already correct.
Traces: ecs__stepfunctions.ecs-run-task-sync-resolves-task-token-into-container-env.

Cause 2 of 2: the ECS authorization refusal of `ecs:RunTask` reports HTTP 403 in its SDK error envelope where AWS reports 400, so the Step Functions Cause text diverges.
AWS: recorded behavior — a Step Functions execution whose role lacks ecs:RunTask on the named task definition ends FAILED with error `ECS.AccessDeniedException` and Cause exactly: `User: arn:aws:sts::<account>:assumed-role/<role-name>/<session> is not authorized to perform: ecs:RunTask on resource: <task-definition-arn> because no identity-based policy allows the ecs:RunTask action (Service: AmazonECS; Status Code: 400; Error Code: AccessDeniedException; Request ID: <request-id>; Proxy: null)`. Fixed text: `User: `, ` is not authorized to perform: ecs:RunTask on resource: `, ` because no identity-based policy allows the ecs:RunTask action (Service: AmazonECS; Status Code: 400; Error Code: AccessDeniedException; Request ID: `, `; Proxy: null)`. Variable parts taken from the request/state: the account id, the assumed-role name and session name, the task-definition ARN, and the request id. `Status Code: 400` and `Error Code: AccessDeniedException` are fixed requirements of this error class, not per-run values. (Smithy models ECS's own AccessDeniedException shape on RunTask with httpError 403; Hypothesis: that shape is the service-authored denial, while the IAM-layer authorization failure ECS returns for a missing identity-based grant is a 400 — the recording is authoritative here and shows 400.)
Emulator: the execution does end FAILED with error `ECS.AccessDeniedException` and the whole message matches, except the envelope reads `Status Code: 403` instead of `Status Code: 400`. After masking the per-run request id and session name, the only remaining difference is that status: expected `...(Service: AmazonECS; Status Code: 400; Error Code: AccessDeniedException; Request ID: <request-id>; Proxy: null)`, got `...(Service: AmazonECS; Status Code: 403; Error Code: AccessDeniedException; Request ID: <request-id>; Proxy: null)`. So the denied RunTask is answered with HTTP 403 rather than 400.
Why: callers and operators match on the SDK error envelope a `.sync` Cause carries (and on the HTTP status of the denied ECS call) to tell an authorization failure apart from a throttle or a server fault; a 403 where AWS gives 400 breaks Cause-string matching, retry classification built on status families, and any log/alarm pattern keyed on `Status Code: 400` for ECS AccessDeniedException.
Fix: the ECS RunTask handler's authorization refusal path — the HTTP status it attaches to the IAM-denial AccessDeniedException (and consequently the envelope the Step Functions `.sync` integration renders into the execution Cause).
Traces: ecs__stepfunctions.ecs-run-task-sync-without-run-task-permission-denied-and-no-task-created (the positive control in the same check — the identical definition under a role that does carry ecs:RunTask — is only reached after this assertion, so it is not what fails).

## Evidence
Cause 1 — check ecs__stepfunctions.ecs-run-task-sync-resolves-task-token-into-container-env, line 303:
  assert len(submitted) == 1, f"expected exactly one TaskSubmitted event, got {submitted!r}"
  AssertionError: expected exactly one TaskSubmitted event, got []
Earlier assertions in the same check pass, so the emulator does record TaskScheduled with resourceType/resource ('ecs','runTask.sync') and a resolved, non-literal TASK_TOKEN in the resolved parameters. Expected: exactly one TaskSubmitted event whose taskSubmittedEventDetails.output parses to {"Tasks":[{"TaskArn": ...}]}. Actual: no TaskSubmitted event within the 60s poll window.

Cause 2 — check ecs__stepfunctions.ecs-run-task-sync-without-run-task-permission-denied-and-no-task-created, line 223:
  AssertionError: the Cause must be ECS's exact AccessDeniedException for this role and task definition;
  expected 'User: arn:aws:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: ecs:RunTask on resource: <task-definition-arn> because no identity-based policy allows the ecs:RunTask action (Service: AmazonECS; Status Code: 400; Error Code: AccessDeniedException; Request ID: <request-id>; Proxy: null)'
  got  'User: arn:aws:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: ecs:RunTask on resource: <task-definition-arn> because no identity-based policy allows the ecs:RunTask action (Service: AmazonECS; Status Code: 403; Error Code: AccessDeniedException; Request ID: <request-id>; Proxy: null)'
Status/error of the execution itself match (FAILED, error ECS.AccessDeniedException), and the check masks Request ID and the assumed-role session; the sole divergence is Status Code 403 vs AWS's 400.

## Steps to Reproduce
Cause 1:
1. ecs:CreateCluster, then ecs:RegisterTaskDefinition for a FARGATE/awsvpc family with one container named "worker".
2. iam:CreateRole trusting states.amazonaws.com, with ecs:RunTask on the task definition (condition ecs:cluster = the cluster), plus ecs:StopTask/ecs:DescribeTasks and the events:PutRule/PutTargets/DescribeRule grants on StepFunctionsGetEventsForECSTaskRule.
3. states:CreateStateMachine (STANDARD) with one Task state, Resource arn:aws:states:::ecs:runTask.sync, Parameters naming the cluster, task definition, LaunchType FARGATE, an AwsvpcConfiguration, and Overrides.ContainerOverrides[0].Environment = [{"Name":"TASK_TOKEN","Value.$":"$$.Task.Token"}].
4. states:StartExecution with input {} and poll states:GetExecutionHistory until TaskScheduled appears (it does, with the token resolved).
5. Keep polling GetExecutionHistory for up to 60s: no TaskSubmitted event is ever appended, so the submitted task's TaskArn is never published. Expected exactly one TaskSubmitted event whose output carries Tasks[0].TaskArn.

Cause 2:
1. Same cluster and FARGATE task definition.
2. iam:CreateRole trusting states.amazonaws.com with ecs:StopTask/ecs:DescribeTasks and the events grants but WITHOUT ecs:RunTask.
3. states:CreateStateMachine with the same ecs:runTask.sync Task state (no Overrides needed) under that role, and StartExecution with input {}.
4. Poll states:DescribeExecution to the terminal state: status FAILED and error ECS.AccessDeniedException, as expected.
5. Read `cause`: its SDK envelope reads "(Service: AmazonECS; Status Code: 403; ...)" where AWS reads "(Service: AmazonECS; Status Code: 400; ...)".
