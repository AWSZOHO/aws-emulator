Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm.inventory-lifecycle-management-on-with-inventory-off-rejected
Issue-Shape-Id: com.amazonaws.acm#CertificateManager
Issue-Key: acm.inventory-lifecycle-management-on-with-inventory-off-rejected|run#4|AssertionError|assert got == ("ValidationException", _NO_IDS, 400), (
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager
Issue-Commit: a80e86e12bb3322867a16210bf12d283f7edec71

# Implement acm PutInventoryConfiguration: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `a80e86e12bb3322867a16210bf12d283f7edec71`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutInventoryConfiguration

## Description
`PutInventoryConfiguration` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-acm-certificatemanager/src/ops/put_inventory_configuration.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `PutInventoryConfiguration` call, so each one unblocks only when `PutInventoryConfiguration` works: `acm.inventory-lifecycle-management-on-with-inventory-off-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-acm-certificatemanager/src/ops/put_inventory_configuration.rs`. Replaying the corpus, the emulator refused the `PutInventoryConfiguration` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_acm_inventory_lifecycle_management_on_with_inventory_off_rejected.py", line 47, in run
    assert got == ("ValidationException", _NO_IDS, 400), (
           ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
AssertionError: inventory DISABLED with LifecycleManagement {'Status': 'DISABLED'} and an empty INCLUDE scope answered ('NotImplemented', 'operation PutInventoryConfiguration is scaffolded but not implemented in this emulator', 501), expected ValidationException '/AccountScope: OrganizationalUnitIds or AccountIds is required when Mode is INCLUDE or EXCLUDE' alone with HTTP 400

## Steps to Reproduce
Boot the acm emulator
Call PutInventoryConfiguration and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
