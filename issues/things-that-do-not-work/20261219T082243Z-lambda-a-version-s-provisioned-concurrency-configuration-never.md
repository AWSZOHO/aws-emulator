Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.provisioned-concurrency-invocation-reports-no-init-duration
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.provisioned-concurrency-invocation-reports-no-init-duration|_invoke_tail#6|Timeout|resp = lam.invoke(FunctionName=target, LogType="Tail", Payload=b"{}")
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 39c6c33ab6f1a7c36812924e2efa6f0ce75350c8

# lambda: a version's provisioned-concurrency configuration never becomes usable, so the provisioned-invocation REPORT/INIT_REPORT accounting reaches no verdict

> _Note: this issue was identified against the code base at commit `39c6c33ab6f1a7c36812924e2efa6f0ce75350c8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutProvisionedConcurrencyConfig

## Description
Cause 1 of 1: the provisioned-concurrency lifecycle of a published version does not progress, so the scenario that pins how a provisioned invocation accounts for its init is killed at the harness cap with no verdict.

AWS: PutProvisionedConcurrencyConfig(FunctionName, Qualifier=<version>, ProvisionedConcurrentExecutions=1) is accepted and the configuration moves from Status IN_PROGRESS to Status READY within seconds-to-minutes; once READY, GetProvisionedConcurrencyConfig reports AvailableProvisionedConcurrentExecutions equal to the requested count. An Invoke of that qualified version is then served by an environment that was initialised OUT OF BAND, so its tail log carries exactly one 'REPORT RequestId:' line with NO 'Init Duration' field, plus a separate 'INIT_REPORT' line that does carry an Init Duration. An unprovisioned $LATEST invocation, by contrast, charges the init to the invocation itself (Init Duration on the REPORT line) on its cold run and to nothing on a warm reuse. (recorded behavior only for the log-line layout; Smithy models PutProvisionedConcurrencyConfig/GetProvisionedConcurrencyConfig with a Status member whose terminal success value is READY, so the state progression is modeled and the log accounting is recorded.)

Emulator: the check reaches no verdict — it is killed at its 60 s cap. Its only unbounded wait is the GetProvisionedConcurrencyConfig poll for Status == 'READY' (a 420 s budget in the check, far beyond the cap), so the scenario cannot finish unless the emulator reports READY promptly. Hypothesis: PutProvisionedConcurrencyConfig is accepted but the configuration never leaves its initial status, so the poll spins until the cap; the assertions on AvailableProvisionedConcurrentExecutions, on the provisioned invocation's REPORT line carrying no Init Duration, on the separate INIT_REPORT line, and on the warm $LATEST REPORT are never evaluated.

Why: provisioned concurrency is unusable. A client cannot wait for a version to become READY, cannot confirm capacity is available, and cannot distinguish a provisioned invocation (init charged out of band, reported on INIT_REPORT) from a cold one (init charged to the invocation's REPORT line) — the exact accounting that makes provisioned concurrency worth configuring.

Fix: the provisioned-concurrency state machine behind PutProvisionedConcurrencyConfig/GetProvisionedConcurrencyConfig (it must reach Status READY and report AvailableProvisionedConcurrentExecutions), and the invoke path's log accounting for a provisioned environment (a REPORT line without Init Duration plus an INIT_REPORT line that has one).

Traces: lambda.provisioned-concurrency-invocation-reports-no-init-duration.

## Evidence
Expected: PutProvisionedConcurrencyConfig accepted; GetProvisionedConcurrencyConfig reports Status 'READY' with AvailableProvisionedConcurrentExecutions == 1; Invoke(LogType='Tail') of the qualified version yields exactly one 'REPORT RequestId:' line with no 'Init Duration', and an 'INIT_REPORT' line that does carry 'Init Duration'; a second $LATEST invocation's REPORT also carries no 'Init Duration'.

Actual (replay of lambda.provisioned-concurrency-invocation-reports-no-init-duration):
  Error: Check timed out after 60.0s

No assertion was reached, so no response shape was observed; the failure is that the scenario never completes. The in-check assertion that would have fired next is 'provisioned concurrency never became READY within 420s'. The 60 s figure is the harness cap, not a requirement.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and point a lambda client at it.
2. CreateFunction with Runtime python3.12 and a handler whose module scope does measurable work; wait for it to go Active.
3. PublishVersion, and wait for the qualified version to go Active.
4. PutProvisionedConcurrencyConfig(FunctionName, Qualifier=<version>, ProvisionedConcurrentExecutions=1).
5. Poll GetProvisionedConcurrencyConfig(FunctionName, Qualifier=<version>): AWS reaches Status 'READY' with AvailableProvisionedConcurrentExecutions == 1; observe what the emulator reports and whether it ever leaves its initial status.
6. Once READY, Invoke(FunctionName=<fn>:<version>, LogType='Tail') and decode LogResult: AWS's single REPORT line carries no 'Init Duration' and a separate INIT_REPORT line carries one.
7. Invoke $LATEST twice and confirm the first REPORT carries an Init Duration and the second does not.
