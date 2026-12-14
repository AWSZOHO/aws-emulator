Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.timeout-bounds-rejected-and-accepted lambda.durable-config-defaults-and-partial-update
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.timeout-bounds-rejected-and-accepted|_error#25|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {str(result)[:400]}")
Issue-Key: lambda.durable-config-defaults-and-partial-update|run#8|AssertionError|assert created["Timeout"] == 900, (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 8c7245300d368b2fc08d76fc4e46db1f75021ca8

# lambda: 2 net-new causes from the 1800-second Timeout constant — CreateFunction accepts Timeout=901 instead of refusing it, and a durable function's own Timeout defaults to 1800 instead of 900

> _Note: this issue was identified against the code base at commit `8c7245300d368b2fc08d76fc4e46db1f75021ca8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFunction

## Description
This issue carries 2 net-new root causes for the `lambda` group, grounded in 2 failing behavioural checks that the replay marked neither ALREADY FILED nor OWNED by an open issue. Both are the same wrong constant — the emulator's Lambda function-configuration code treats 1800 seconds as the Timeout service limit where AWS uses 900 — but they are two separately observable defects in two different components (the request validator, and the DurableConfig create-time default), and a fix must close both.

Why this is not already covered: open issue 20261214T112034Z-lambda-enforces-an-1800-second-timeout-ceiling-where.md ("Lambda enforces an 1800-second Timeout ceiling where AWS enforces 900 (4 causes)") describes the same 1800-vs-900 constant, but it is a WIRE issue whose Issue-Keys and Issue-Trace-Ids are all fixture steps of lam-err-create-function-service-limits / lam-err-update-function-configuration-service-limits; it carries neither behavioural replay key below, so these two checks would otherwise be closed unrun, and cause 2 (the durable default) is not described by it at all. Resolved issue 20261209T162038Z-lambda-createfunction-caps-timeout-at-900-seconds-instead.md ("Lambda CreateFunction caps Timeout at 900 seconds instead of AWS's ceiling") raised the bound in the opposite direction and does not cover these failures; a resolved issue never covers a failure.

Cause 1 of 2: CreateFunction accepts a Timeout one second past the 900-second ceiling and creates the function.
  AWS: Smithy: CreateFunction POST /2015-03-31/functions, success 201 returning FunctionConfiguration; CreateFunctionRequest.Timeout targets com.amazonaws.lambda#Timeout with @range {min:1, max:5400}. The model's structural bound is not the service limit — the service limit of 900 seconds (15 minutes) is enforced on top of it, exactly as the sibling floor refusal already shows. A CreateFunction whose Timeout is 901 is refused 400 with error code ValidationException and message "Value '901' at 'timeout' failed to satisfy constraint: Member must have value less than or equal to 900". Fixed text of this error class: "Value '" ... "' at 'timeout' failed to satisfy constraint: Member must have value less than or equal to 900" — note that AWS's ceiling refusal, unlike the floor refusal, carries NO "N validation error(s) detected: " prefix. The only variable part is the submitted timeout value, taken verbatim from the request; the limit 900 and the member path 'timeout' are fixed text, not per-run values. (For contrast, the floor refusal the emulator already gets right is "1 validation error detected: Value '<submitted>' at 'timeout' failed to satisfy constraint: Member must have value greater than or equal to 1".) Because the create is refused, nothing is created: a following GetFunctionConfiguration on that name is refused 404 ResourceNotFoundException.
  Emulator: the call succeeds. HTTP 201 with a full FunctionConfiguration body for the requested function name — no ValidationException, no refusal of any kind. The check's `_error()` helper reports: "AssertionError: expected the call to be refused, but it succeeded: {'ResponseMetadata': {... 'HTTPStatusCode': 201 ...}, 'FunctionName': <the requested name>, 'FunctionArn': 'arn:aws:lambda:<region>:<account>:function:<name>' ...}". The ceiling the emulator enforces is 1800, so every Timeout in 901..1800 is admitted. The function then persists with an out-of-range Timeout, so the name is taken and the configuration reads back a value that cannot exist on AWS. The floor leg of the same check (Timeout=0) passes, so only the upper bound is wrong.
  Why: a client that configures a function with a Timeout above AWS's 15-minute cap is told it succeeded. On AWS that call is refused, so the client's error path is never exercised against the emulator and the function it believes exists cannot be created on AWS at all; any later read-modify-write of the configuration carries an out-of-range Timeout, and a deploy pipeline validated only against the emulator ships a template AWS rejects.
  Fix: the shared Timeout service-limit bound used by the CreateFunction request validation (and by UpdateFunctionConfiguration, which the check also exercises on the same function after the create leg) in the lambda service crate (services/service-com-amazonaws-lambda-awsgirapiservice) — the ceiling must be 900, and the message formatter for the over-ceiling case must emit the un-prefixed "Value '<submitted>' at 'timeout' failed to satisfy constraint: Member must have value less than or equal to 900" form while the under-floor case keeps its "1 validation error detected: " prefix.
  Traces: lambda.timeout-bounds-rejected-and-accepted.

Cause 2 of 2: a durable function created without an explicit Timeout defaults its own Timeout to 1800 instead of 900.
  AWS: Smithy: CreateFunctionRequest.DurableConfig targets com.amazonaws.lambda#DurableConfig {ExecutionTimeout @range {min:1, max:31622400}, RetentionPeriodInDays @range {min:1, max:90}, KMSKeyArn}; the model states no default for the function's own Timeout, so this is recorded behavior only: a durable function created with DurableConfig={"ExecutionTimeout": <n>} and no Timeout member comes back from CreateFunction (201) with Timeout = 900, the per-invocation cap, and with DurableConfig.RetentionPeriodInDays defaulted to 14 and ExecutionTimeout echoing the supplied value. The 900 here is the same fixed service limit as in cause 1 — the default is the cap, not a per-run value.
  Emulator: CreateFunction returns Timeout 1800 for that function. The check reports: "AssertionError: a durable function's own Timeout should default to the 900s (15 minute) cap, got 1800". The DurableConfig members themselves (ExecutionTimeout echoed, RetentionPeriodInDays defaulted to 14) are asserted before this line and pass, so the divergence is confined to the function's own Timeout default.
  Why: a client that creates a durable function and relies on the per-invocation cap gets a function whose handler is allowed to run twice as long as AWS permits; code that reads Timeout back to size its own client-side deadlines, its retry budget or its step granularity is calibrated against 1800 and will be cut off at 900 on AWS. Because the check stops at this assertion, the rest of the durable-config contract it covers (a partial DurableConfig update keeping unsupplied members, and a non-durable function reporting DurableConfig as absent rather than {}) is left unverified behind it.
  Fix: the DurableConfig branch of the CreateFunction handler in the lambda service crate — the default it applies to the function's own Timeout when the request omits it must be the 900-second cap, taken from the same corrected constant cause 1 fixes rather than an independent 1800.
  Traces: lambda.durable-config-defaults-and-partial-update.

## Evidence
Behavioral replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 3400/3955 checks passed (86.0%); 379 mismatched, 176 errored. Of the 530 listed failures, 525 were marked ALREADY FILED or OWNED by an open issue; these 2 are among the 5 that were not.

Verbatim from the replay report, section `### lambda`:

  #### [mismatch] lambda.timeout-bounds-rejected-and-accepted
  Error: File "check_lambda_timeout_bounds_rejected_and_accepted.py", line 80, in run
      code, msg = _error(lambda: _create_call(lam_noval, above_name, role_arn, Timeout=high))
  File "check_lambda_timeout_bounds_rejected_and_accepted.py", line 132, in _error
      raise AssertionError(f"expected the call to be refused, but it succeeded: {str(result)[:400]}")
  AssertionError: expected the call to be refused, but it succeeded: {'ResponseMetadata': {'RequestId': ..., 'HTTPStatusCode': 201, 'HTTPHeaders': {'content-type': 'application/json', ...}, 'RetryAttempts': 0}, 'FunctionName': 'sim2real-behav-timeout-high-<suffix>', 'FunctionArn': 'arn:aws:lambda:us-west-2: ...

  (the check's own constants: _MIN = 1, _MAX = 900, high = _MAX + 1 = 901; the request id, name suffix and date in the quoted body are per-run values and are not part of the requirement)

  Expected at that step: ClientError with Code == "ValidationException" and Message == "Value '901' at 'timeout' failed to satisfy constraint: Member must have value less than or equal to 900", followed by GetFunctionConfiguration on the same name refused ResourceNotFoundException because a refused create leaves no function.
  Actual: HTTP 201 and a FunctionConfiguration body; the function exists.
  The same check's floor leg passes: Timeout=0 is refused ValidationException with "1 validation error detected: Value '0' at 'timeout' failed to satisfy constraint: Member must have value greater than or equal to 1", and GetFunctionConfiguration on that name is ResourceNotFoundException.

  #### [mismatch] lambda.durable-config-defaults-and-partial-update
  Error: File "run.py", line 461, in <lambda>
      body = calls.in_phase(calls.BODY, lambda: fn(ctx))
  File "check_lambda_durable_config_defaults_and_partial_update.py", line 108, in run
      assert created["Timeout"] == 900, (
  AssertionError: a durable function's own Timeout should default to the 900s (15 minute) cap, got 1800

  The preceding assertions in the same check pass: created["DurableConfig"]["ExecutionTimeout"] == 3600 (echoed from the request) and created["DurableConfig"]["RetentionPeriodInDays"] == 14 (defaulted).

Model citation: smithy_query operation=CreateFunction,UpdateFunctionConfiguration and shape=Timeout,DurableConfig on services/service-com-amazonaws-lambda-awsgirapiservice/smithy-model/com-amazonaws-lambda-awsgirapiservice.json — Timeout is an integer with @range {min:1, max:5400}; CreateFunction is POST /2015-03-31/functions with success code 201 and errors InvalidParameterValueException (400), ResourceConflictException (409), ResourceNotFoundException (404); UpdateFunctionConfiguration is PUT /2015-03-31/functions/{FunctionName}/configuration with success code 200 and the same Timeout bound; DurableConfig members are ExecutionTimeout @range {min:1, max:31622400}, RetentionPeriodInDays @range {min:1, max:90} and KMSKeyArn, and the model declares no default for either member or for the function's own Timeout.

Related but not covering: open issue 20261214T112034Z-lambda-enforces-an-1800-second-timeout-ceiling-where.md reports the same 1800 constant from the wire corpus (fixtures lam-err-create-function-service-limits, lam-err-update-function-configuration-service-limits) and carries neither behavioural replay key; it also says nothing about the durable-function Timeout default.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running the two check ids in trace_ids.

Cause 1 — lambda.timeout-bounds-rejected-and-accepted:
2. CreateRole with a lambda.amazonaws.com trust policy and take its Arn.
3. CreateFunction(FunctionName=<a>, Runtime=python3.x, Role=<role arn>, Handler=index.handler, Code={ZipFile: <a zip holding index.py>}, Timeout=1) — accepted, Timeout echoes 1; wait for State=Active, then UpdateFunctionConfiguration(FunctionName=<a>, Timeout=900) — accepted, Timeout echoes 900.
4. With botocore parameter validation disabled (Config(parameter_validation=False)) so the value reaches the service, CreateFunction(FunctionName=<b>, ..., Timeout=0). Observe the correct refusal: 400 ValidationException "1 validation error detected: Value '0' at 'timeout' failed to satisfy constraint: Member must have value greater than or equal to 1", and GetFunctionConfiguration(FunctionName=<b>) refused ResourceNotFoundException.
5. Same client, CreateFunction(FunctionName=<c>, ..., Timeout=901). Observe HTTP 201 and a FunctionConfiguration body instead of 400 ValidationException "Value '901' at 'timeout' failed to satisfy constraint: Member must have value less than or equal to 900"; GetFunctionConfiguration(FunctionName=<c>) then returns a configuration for a function AWS would never have created. Repeat with any Timeout in 901..1800 for the same result, and with 1801 to see the emulator's own (wrongly worded) ceiling refusal.
6. Same client, UpdateFunctionConfiguration(FunctionName=<a>, Timeout=901): expect the same un-prefixed ValidationException and an unchanged stored Timeout of 900.

Cause 2 — lambda.durable-config-defaults-and-partial-update:
7. CreateRole as above and attach arn:aws:iam::aws:policy/service-role/AWSLambdaBasicDurableExecutionRolePolicy.
8. CreateFunction(FunctionName=<d>, Runtime=python3.13, Role=<role arn>, Handler=index.handler, Code={ZipFile: ...}, MemorySize=256, DurableConfig={"ExecutionTimeout": 3600}) with NO Timeout member.
9. Read the 201 response: DurableConfig.ExecutionTimeout is 3600 and DurableConfig.RetentionPeriodInDays is 14 (both correct), but Timeout is 1800 instead of the 900-second cap.
10. Continuing past that point also exercises the rest of the check, which the assertion currently blocks: UpdateFunctionConfiguration(FunctionName=<d>, DurableConfig={"RetentionPeriodInDays": 7}) must leave ExecutionTimeout at 3600, and a function created with no DurableConfig must report DurableConfig as absent (None), not {}.
