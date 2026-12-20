Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appflow.custom-connector-profile-describe-reflects-create-members appflow.register-connector-repeated-client-token-returns-same-registration appflow.register-connector-reused-client-token-with-changed-input-rejected appflow.update-connector-profile-repeated-client-token-applies-once
Issue-Shape-Id: com.amazonaws.appflow#SandstoneConfigurationServiceLambda
Issue-Key: appflow|RegisterConnector|NotImplemented
Issue-Finder-Service: com.amazonaws.appflow#SandstoneConfigurationServiceLambda
Issue-Trace-Services: com.amazonaws.appflow#SandstoneConfigurationServiceLambda
Issue-Commit: cfa1fbcd4a08f417dd8f60cc3b0897aad458f307

# Implement appflow RegisterConnector: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `cfa1fbcd4a08f417dd8f60cc3b0897aad458f307`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterConnector

## Description
`RegisterConnector` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-appflow-sandstoneconfigurationservicelambda/src/ops/register_connector.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

4 recorded unit(s) fail on their `RegisterConnector` call, so each one unblocks only when `RegisterConnector` works: `appflow.custom-connector-profile-describe-reflects-create-members`, `appflow.register-connector-repeated-client-token-returns-same-registration`, `appflow.register-connector-reused-client-token-with-changed-input-rejected`, `appflow.update-connector-profile-repeated-client-token-applies-once`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-appflow-sandstoneconfigurationservicelambda/src/ops/register_connector.rs`. Replaying the corpus, the emulator refused the `RegisterConnector` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the RegisterConnector operation: operation RegisterConnector is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the appflow emulator
Call RegisterConnector and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
