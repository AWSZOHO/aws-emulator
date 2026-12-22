Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore-control__kms.delete-payment-manager-succeeds-while-key-denies-its-context bedrock-agentcore-control__kms.payment-manager-customer-key-fields-read-back-in-clear bedrock-agentcore-control__kms.update-payment-manager-adds-cmk-fields-stay-readable bedrock-agentcore-control__kms.update-payment-manager-adds-customer-key
Issue-Key: bedrock-agentcore-control|ListPaymentManagers|NotImplemented
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl com.amazonaws.kms#TrentService
Issue-Commit: 7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e

# Implement bedrock-agentcore-control ListPaymentManagers: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPaymentManagers

## Description
`ListPaymentManagers` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/src/ops/list_payment_managers.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

4 recorded unit(s) fail on their `ListPaymentManagers` call, so each one unblocks only when `ListPaymentManagers` works: `bedrock-agentcore-control__kms.delete-payment-manager-succeeds-while-key-denies-its-context`, `bedrock-agentcore-control__kms.payment-manager-customer-key-fields-read-back-in-clear`, `bedrock-agentcore-control__kms.update-payment-manager-adds-cmk-fields-stay-readable`, `bedrock-agentcore-control__kms.update-payment-manager-adds-customer-key`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/src/ops/list_payment_managers.rs`. Replaying the corpus, the emulator refused the `ListPaymentManagers` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListPaymentManagers operation: operation ListPaymentManagers is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the bedrock-agentcore-control emulator
Call ListPaymentManagers and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
