Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemaker.list-model-monitor-executions-of-unknown-config-ignores-unissued-next-token
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker.list-model-monitor-executions-of-unknown-config-ignores-unissued-next-token|run#5|AssertionError|code == "ResourceNotFound"
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 13c2401b214af345850673f5aff6c95fe05295cb

# Implement sagemaker GetModelMonitorConfig: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `13c2401b214af345850673f5aff6c95fe05295cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetModelMonitorConfig

## Description
`GetModelMonitorConfig` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-sagemaker-sagemaker/src/ops/get_model_monitor_config.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `GetModelMonitorConfig` call, so each one unblocks only when `GetModelMonitorConfig` works: `sagemaker.list-model-monitor-executions-of-unknown-config-ignores-unissued-next-token`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-sagemaker-sagemaker/src/ops/get_model_monitor_config.rs`. Replaying the corpus, the emulator refused the `GetModelMonitorConfig` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_sagemaker_list_model_monitor_executions_of_unknown_config_ignores_unissued_next_token.py", line 45, in run
    code == "ResourceNotFound"
AssertionError: reading a configuration that was never created gave ('NotImplemented', 'operation GetModelMonitorConfig is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the sagemaker emulator
Call GetModelMonitorConfig and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
