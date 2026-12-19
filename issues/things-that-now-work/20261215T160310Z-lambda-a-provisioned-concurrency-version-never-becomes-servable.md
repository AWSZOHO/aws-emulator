Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.provisioned-concurrency-invocation-reports-no-init-duration
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.provisioned-concurrency-invocation-reports-no-init-duration|_invoke_tail#6|Timeout|resp = lam.invoke(FunctionName=target, LogType="Tail", Payload=b"{}")
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 147b0ce8fe1e93c125edebc4bb663f8d67e13537

# lambda: a provisioned-concurrency version never becomes servable within the replay budget — the READY/INIT_REPORT leg of PutProvisionedConcurrencyConfig reaches no verdict

> _Note: this issue was identified against the code base at commit `147b0ce8fe1e93c125edebc4bb663f8d67e13537`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutProvisionedConcurrencyConfig

## Description
Cause 1 of 1: a function version given provisioned concurrency never reaches a state in which the check can invoke it, so the whole provisioned-concurrency leg of Lambda's invoke accounting is unreachable. The check runs to the harness wall and is killed.

AWS: Smithy (com.amazonaws.lambda) — PutProvisionedConcurrencyConfig (PUT /2019-09-30/functions/{FunctionName}/provisioned-concurrency, success code 202; input FunctionName, Qualifier, ProvisionedConcurrentExecutions @range min 1) allocates the requested environments asynchronously. GetProvisionedConcurrencyConfig (GET, 200) then reports Status, a ProvisionedConcurrencyStatusEnum whose modelled values are exactly IN_PROGRESS | READY | FAILED, together with RequestedProvisionedConcurrentExecutions, AllocatedProvisionedConcurrentExecutions and AvailableProvisionedConcurrentExecutions. On AWS the config leaves IN_PROGRESS and settles on Status=READY with AvailableProvisionedConcurrentExecutions equal to the requested count; from then on an Invoke of that qualifier is served by an environment initialised out of band, so its tail log carries an INIT_REPORT line bearing Init Duration and a REPORT line that carries NO Init Duration, while a cold $LATEST invoke's REPORT does carry Init Duration and a warm one does not. The per-invocation accounting (one REPORT line per invocation, INIT_REPORT only where the init happened out of band) is recorded behavior; the Status/Available members and their value set are from the model.

Emulator: the check never gets an answer at all. Replaying lambda.provisioned-concurrency-invocation-reports-no-init-duration ends with 'Check timed out after 60.0s' — the flow (CreateFunction, wait Active, cold Invoke with LogType=Tail, PublishVersion, PutProvisionedConcurrencyConfig, poll GetProvisionedConcurrencyConfig for Status=READY, Invoke the qualifier) does not complete inside the replay budget, so none of the three REPORT/INIT_REPORT comparisons is ever evaluated. Hypothesis: the poll for Status=READY is the step that does not progress — the emulator either keeps the config at IN_PROGRESS, or reports READY without AvailableProvisionedConcurrentExecutions, so the readiness loop spins until the harness kills it. Neither the model nor the recording states which; what the recording shows is only that the flow never finishes.

Why: a client that provisions concurrency and then waits for Status=READY before shifting traffic (the documented and SDK-waiter-shaped pattern) blocks forever against this emulator, and anything that reads provisioned-invocation latency accounting out of the tail log — an INIT_REPORT line with Init Duration, and a REPORT line without one — sees nothing to read.

Fix: the Lambda provisioned-concurrency state machine (PutProvisionedConcurrencyConfig / GetProvisionedConcurrencyConfig handlers and the state they share) must settle a requested config at Status=READY with Allocated/Available equal to the request, and the invoke-report emitter must attribute the init of a provisioned environment to its own INIT_REPORT line instead of to the invocation's REPORT line.

Traces: the single failing check below; re-replay it to confirm the fix.

## Evidence
Expected (AWS): PutProvisionedConcurrencyConfig returns 202; GetProvisionedConcurrencyConfig then reports Status=IN_PROGRESS and finally Status=READY with AvailableProvisionedConcurrentExecutions == the requested count (here 1). A subsequent Invoke(FunctionName='<fn>:<version>', LogType='Tail') returns StatusCode 200 with no FunctionError, and its tail holds exactly one 'REPORT RequestId: ...' line WITHOUT 'Init Duration' plus an 'INIT_REPORT ...' line WITH 'Init Duration'. The control legs: the first-ever $LATEST invoke's REPORT line carries 'Init Duration'; a second, warm $LATEST invoke's REPORT line does not.

Actual (emulator): [mismatch] lambda.provisioned-concurrency-invocation-reports-no-init-duration — 'Error: Check timed out after 60.0s'. No status, no Status value and no tail log were produced; the flow is still inside the GetProvisionedConcurrencyConfig readiness poll (the check allows that poll 420 s) when the replay budget ends.

## Steps to Reproduce
1. CreateFunction (python3.12, Handler index.handler, MemorySize 512, Timeout 60) with a module scope that does measurable work, and wait for State=Active.
2. Invoke $LATEST with LogType='Tail' and confirm the REPORT line carries 'Init Duration' (cold control leg).
3. PublishVersion, wait for the qualified version to be Active.
4. PutProvisionedConcurrencyConfig(FunctionName=fn, Qualifier=version, ProvisionedConcurrentExecutions=1).
5. Poll GetProvisionedConcurrencyConfig(FunctionName=fn, Qualifier=version) for Status=='READY' and AvailableProvisionedConcurrentExecutions==1 — against the emulator this never settles, and the check is killed at the 60 s wall.
6. Had it settled: Invoke '<fn>:<version>' with LogType='Tail' and assert exactly one REPORT line without 'Init Duration' plus an INIT_REPORT line with 'Init Duration'; then invoke $LATEST again (warm) and assert its REPORT line carries no 'Init Duration'.
