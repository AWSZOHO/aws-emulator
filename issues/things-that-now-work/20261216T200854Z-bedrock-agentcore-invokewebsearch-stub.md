Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__iam.invoke-web-search-explicit-deny-beside-allow-refused bedrock-agentcore__iam.invoke-web-search-grant-for-other-region-denied-wildcard-region-allowed bedrock-agentcore__iam.invoke-web-search-role-without-grant-denied-until-granted
Issue-Key: bedrock-agentcore__iam.invoke-web-search-explicit-deny-beside-allow-refused|run#19|AssertionError|assert (code, message) == ("AccessDeniedException", "the request is not authorized"), (
Issue-Key: bedrock-agentcore__iam.invoke-web-search-grant-for-other-region-denied-wildcard-region-allowed|run#19|AssertionError|assert (code, message) == ("AccessDeniedException", "the request is not authorized"), (
Issue-Key: bedrock-agentcore|InvokeWebSearch|NotImplemented
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# Implement bedrock-agentcore InvokeWebSearch: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InvokeWebSearch

## Description
`InvokeWebSearch` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/src/ops/invoke_web_search.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

3 recorded unit(s) fail on their `InvokeWebSearch` call, so each one unblocks only when `InvokeWebSearch` works: `bedrock-agentcore__iam.invoke-web-search-explicit-deny-beside-allow-refused`, `bedrock-agentcore__iam.invoke-web-search-grant-for-other-region-denied-wildcard-region-allowed`, `bedrock-agentcore__iam.invoke-web-search-role-without-grant-denied-until-granted`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/src/ops/invoke_web_search.rs`. Replaying the corpus, the emulator refused the `InvokeWebSearch` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_bedrock_agentcore__iam_invoke_web_search_explicit_deny_beside_allow_refused.py", line 110, in run
    assert (code, message) == ("AccessDeniedException", "the request is not authorized"), (
           ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
AssertionError: the explicit Deny should refuse the search despite the Allow; got 'NotImplemented' 'operation InvokeWebSearch is scaffolded but not implemented in this emulator'

## Steps to Reproduce
Boot the bedrock-agentcore emulator
Call InvokeWebSearch and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
