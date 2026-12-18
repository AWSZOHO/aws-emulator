Issue-Source: trace-sweep-divergence
Issue-Trace: lam-err-create-function-service-limits
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lam-err-create-function-service-limits lam-err-update-function-configuration-service-limits
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|CreateFunction|4xx->4xx|$.message
Issue-Key: lambda|CreateFunction|2xx->4xx|$.Architectures
Issue-Key: lambda|CreateFunction|2xx->4xx|$.CodeSha256
Issue-Key: lambda|CreateFunction|2xx->4xx|$.CodeSize
Issue-Key: lambda|CreateFunction|2xx->4xx|$.Description
Issue-Key: lambda|CreateFunction|2xx->4xx|$.EphemeralStorage
Issue-Key: lambda|CreateFunction|2xx->4xx|$.FunctionArn
Issue-Key: lambda|CreateFunction|2xx->4xx|$.FunctionName
Issue-Key: lambda|CreateFunction|2xx->4xx|$.Handler
Issue-Key: lambda|CreateFunction|2xx->4xx|$.LastModified
Issue-Key: lambda|CreateFunction|2xx->4xx|$.LoggingConfig
Issue-Key: lambda|CreateFunction|2xx->4xx|$.MemorySize
Issue-Key: lambda|CreateFunction|2xx->4xx|$.PackageType
Issue-Key: lambda|CreateFunction|2xx->4xx|$.RevisionId
Issue-Key: lambda|CreateFunction|2xx->4xx|$.Role
Issue-Key: lambda|CreateFunction|2xx->4xx|$.Runtime
Issue-Key: lambda|CreateFunction|2xx->4xx|$.RuntimeVersionConfig
Issue-Key: lambda|CreateFunction|2xx->4xx|$.SnapStart
Issue-Key: lambda|CreateFunction|2xx->4xx|$.State
Issue-Key: lambda|CreateFunction|2xx->4xx|$.StateReason
Issue-Key: lambda|CreateFunction|2xx->4xx|$.StateReasonCode
Issue-Key: lambda|CreateFunction|2xx->4xx|$.Timeout
Issue-Key: lambda|CreateFunction|2xx->4xx|$.TracingConfig
Issue-Key: lambda|CreateFunction|2xx->4xx|$.Version
Issue-Key: lambda|CreateFunction|2xx->4xx|status
Issue-Key: lambda|GetFunctionConfiguration|2xx->2xx|$.Description
Issue-Key: lambda|GetFunctionConfiguration|2xx->2xx|$.MemorySize
Issue-Key: lambda|GetFunctionConfiguration|2xx->2xx|$.Timeout
Issue-Key: lambda|UpdateFunctionConfiguration|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 49ff730c72ffea7905532e411e5c1b1c4093decd

# Lambda enforces an 1800-second Timeout ceiling where AWS enforces 900 (4 causes)

> _Note: this issue was identified against the code base at commit `49ff730c72ffea7905532e411e5c1b1c4093decd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFunction

## Description
The emulator's Lambda function-configuration validation uses 1800 seconds as the Timeout upper bound where AWS uses 900, so it both words its refusal with the wrong limit and ACCEPTS timeouts between 901 and 1800 that AWS refuses. The accepted function then persists and poisons the rest of the fixture. Four causes, all in the same Timeout bound.

Cause 1 of 4: CreateFunction refusal text names the wrong ceiling.
  AWS: Smithy: CreateFunctionRequest.Timeout targets Timeout with @range {min:1,max:5400}; the model's structural bound is not the service limit, and the recording shows the service limit enforced on top of it — a CreateFunction with Timeout 5400 is refused 400 with message "Value '5400' at 'timeout' failed to satisfy constraint: Member must have value less than or equal to 900". Fixed text: "Value '" + "' at 'timeout' failed to satisfy constraint: Member must have value less than or equal to 900"; the only variable part is the submitted timeout value taken from the request. The limit 900 is fixed text of this error class, not a per-run value.
  Emulator: same 400 and same template, but the limit is rendered as 1800: "Value '5400' at 'timeout' failed to satisfy constraint: Member must have value less than or equal to 1800".
  Why: a client that parses the ceiling out of the message (or shows it to an operator) is told it may configure timeouts up to 30 minutes; on AWS every value above 900 is rejected.
  Fix: the shared Timeout bound in the CreateFunction request validation and the formatter that renders the "failed to satisfy constraint" message.
  Traces: lam-err-create-function-service-limits#task#1.

Cause 2 of 4: the positive-control CreateFunction is refused 409 because an earlier over-ceiling create was accepted.
  AWS: Smithy: CreateFunction POST /2015-03-31/functions, success 201 returning FunctionConfiguration; ResourceConflictException (409) is reserved for a name already in use. In the recording the over-ceiling create (Timeout 901) is refused 400 and therefore creates nothing, so the following create of the same function name with Timeout 900 / MemorySize 3008 succeeds 201 with State Pending, StateReasonCode Creating and the request's Description.
  Emulator: having accepted the Timeout 901 create, the name is already taken, so this request is refused 409 and none of the FunctionConfiguration members (FunctionName, FunctionArn, Runtime, Role, Handler, Timeout, MemorySize, Description, State, StateReason, StateReasonCode, LoggingConfig, EphemeralStorage, Architectures, RuntimeVersionConfig, ...) is returned at all.
  Why: a client whose earlier out-of-range create was (wrongly) accepted cannot create the function it is entitled to create, and sees a conflict for a name AWS considers free.
  Fix: same Timeout bound in CreateFunction validation — refusing the 901 create removes the conflict.
  Traces: lam-err-create-function-service-limits#task#4.

Cause 3 of 4: GetFunctionConfiguration reports the configuration of the function AWS never created.
  AWS: Smithy: GetFunctionConfiguration returns FunctionConfiguration; after the positive control the function's Timeout is the accepted 900, MemorySize 3008 and Description the one supplied on the create.
  Emulator: reports Timeout 901, MemorySize 128 and an empty Description — the state left behind by the create AWS refused.
  Why: a client reads back a configuration that cannot exist on AWS, so timeout-dependent behaviour (and any read-modify-write of the configuration) diverges from the first read onward.
  Fix: follows from the bound; the function state should never hold a Timeout above the ceiling.
  Traces: lam-err-create-function-service-limits#task#101 (and task#5 in the same cluster).

Cause 4 of 4: UpdateFunctionConfiguration refusal text names the wrong ceiling.
  AWS: Smithy: UpdateFunctionConfigurationRequest.Timeout, same @range {min:1,max:5400} and the same service limit; recorded refusal is 400 with "Value '5400' at 'timeout' failed to satisfy constraint: Member must have value less than or equal to 900".
  Emulator: "... less than or equal to 1800".
  Why: as cause 1, on the update path.
  Fix: the UpdateFunctionConfiguration validation shares the same bound/message formatter.
  Traces: lam-err-update-function-configuration-service-limits#task#4.

No open issue covers the Timeout ceiling; the open lambda timeout issues concern invoke-time timeout report text, not the configuration bound.

## Evidence
lam-err-create-function-service-limits#task#1 (CreateFunction, 400 vs 400): $.message expected "Value '5400' at 'timeout' failed to satisfy constraint: Member must have value less than or equal to 900", got "... less than or equal to 1800".
lam-err-create-function-service-limits#task#4 (CreateFunction): status expected 201, got 409; the whole FunctionConfiguration body is missing (FunctionName, FunctionArn, Timeout 900, MemorySize 3008, Description, State 'Pending', StateReasonCode 'Creating', ...).
lam-err-create-function-service-limits#task#101 (GetFunctionConfiguration, 200 vs 200): $.Timeout expected 900, got 901; $.MemorySize expected 3008, got 128; $.Description expected the probe description, got ''.
lam-err-update-function-configuration-service-limits#task#4 (UpdateFunctionConfiguration, 400 vs 400): $.message expected "... less than or equal to 900", got "... less than or equal to 1800".
Model citation: smithy_query operation=CreateFunction,UpdateFunctionConfiguration on services/service-com-amazonaws-lambda-awsgirapiservice/smithy-model/com-amazonaws-lambda-awsgirapiservice.json — Timeout @range {min:1,max:5400}; CreateFunction http 201, errors include InvalidParameterValueException (400) and ResourceConflictException (409).

## Steps to Reproduce
1. Replay fixture lam-err-create-function-service-limits against the emulator.
2. Step task#1: CreateFunction with Timeout 5400 — observe the 400 message quotes 1800 instead of 900.
3. Step task#3/task#4: a CreateFunction with Timeout 901 is accepted (AWS refuses 400), so the following create of the same name returns 409 instead of 201.
4. Step task#101: GetFunctionConfiguration returns Timeout 901 / MemorySize 128 / empty Description.
5. Replay lam-err-update-function-configuration-service-limits step task#4: UpdateFunctionConfiguration with Timeout 5400 — the 400 message again quotes 1800.
