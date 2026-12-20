Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apiportal.product-sharing-policy-put-replaces-and-reads-back apiportal.sharing-policy-invalid-document-rejected-keeps-replaced-policy
Issue-Shape-Id: com.amazonaws.apiportal#APIPortalControlService
Issue-Key: apiportal.product-sharing-policy-put-replaces-and-reads-back|run#10|AssertionError|assert got == ("ResourceNotFoundException", "Sharing policy does not exist"), (
Issue-Key: apiportal.sharing-policy-invalid-document-rejected-keeps-replaced-policy|run#13|AssertionError|assert code_msg == ("ResourceNotFoundException", "Sharing policy does not exist"), (
Issue-Finder-Service: com.amazonaws.apiportal#APIPortalControlService
Issue-Trace-Services: com.amazonaws.apiportal#APIPortalControlService
Issue-Commit: cfa1fbcd4a08f417dd8f60cc3b0897aad458f307

# Implement apiportal GetProductSharingPolicy: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `cfa1fbcd4a08f417dd8f60cc3b0897aad458f307`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProductSharingPolicy

## Description
`GetProductSharingPolicy` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-apiportal-apiportalcontrolservice/src/ops/get_product_sharing_policy.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

2 recorded unit(s) fail on their `GetProductSharingPolicy` call, so each one unblocks only when `GetProductSharingPolicy` works: `apiportal.product-sharing-policy-put-replaces-and-reads-back`, `apiportal.sharing-policy-invalid-document-rejected-keeps-replaced-policy`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-apiportal-apiportalcontrolservice/src/ops/get_product_sharing_policy.rs`. Replaying the corpus, the emulator refused the `GetProductSharingPolicy` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_apiportal_product_sharing_policy_put_replaces_and_reads_back.py", line 65, in run
    assert got == ("ResourceNotFoundException", "Sharing policy does not exist"), (
           ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
AssertionError: a new product's sharing policy read answered ('NotImplemented', 'operation GetProductSharingPolicy is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the apiportal emulator
Call GetProductSharingPolicy and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
