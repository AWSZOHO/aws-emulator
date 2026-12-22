Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore-control.code-interpreter-keeps-execution-role-through-ready bedrock-agentcore-control.create-code-interpreter-client-token-replay-has-no-second-effect bedrock-agentcore-control.list-code-interpreters-items-match-get bedrock-agentcore-control.list-code-interpreters-next-token-walks-every-custom-interpreter
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|ListCodeInterpreters|NotImplemented
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: 29e468c2b9da7f676a8117659c50c6683c4dfb0b

# Implement bedrock-agentcore-control ListCodeInterpreters: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `29e468c2b9da7f676a8117659c50c6683c4dfb0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCodeInterpreters

## Description
`ListCodeInterpreters` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/src/ops/list_code_interpreters.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

4 recorded unit(s) fail on their `ListCodeInterpreters` call, so each one unblocks only when `ListCodeInterpreters` works: `bedrock-agentcore-control.code-interpreter-keeps-execution-role-through-ready`, `bedrock-agentcore-control.create-code-interpreter-client-token-replay-has-no-second-effect`, `bedrock-agentcore-control.list-code-interpreters-items-match-get`, `bedrock-agentcore-control.list-code-interpreters-next-token-walks-every-custom-interpreter`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/src/ops/list_code_interpreters.rs`. Replaying the corpus, the emulator refused the `ListCodeInterpreters` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListCodeInterpreters operation: operation ListCodeInterpreters is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the bedrock-agentcore-control emulator
Call ListCodeInterpreters and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
