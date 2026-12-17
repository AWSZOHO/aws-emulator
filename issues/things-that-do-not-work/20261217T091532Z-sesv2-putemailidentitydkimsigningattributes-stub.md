Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sesv2.byodkim-external-signing-attributes-rejected sesv2.dkim-signing-hosted-zone-agrees-across-create-get-and-key-update
Issue-Shape-Id: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Key: sesv2|PutEmailIdentityDkimSigningAttributes|NotImplemented
Issue-Related: 20261025T214303Z-ses-putemailidentitydkimsigningattributes-stub.md
Issue-Finder-Service: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Trace-Services: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Commit: e33768e7f8137b1a53394767b796b5d654444831

# Implement sesv2 PutEmailIdentityDkimSigningAttributes: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `e33768e7f8137b1a53394767b796b5d654444831`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEmailIdentityDkimSigningAttributes

## Description
`PutEmailIdentityDkimSigningAttributes` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-sesv2-simpleemailservice-v2/src/ops/put_email_identity_dkim_signing_attributes.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

2 recorded unit(s) fail on their `PutEmailIdentityDkimSigningAttributes` call, so each one unblocks only when `PutEmailIdentityDkimSigningAttributes` works: `sesv2.byodkim-external-signing-attributes-rejected`, `sesv2.dkim-signing-hosted-zone-agrees-across-create-get-and-key-update`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-sesv2-simpleemailservice-v2/src/ops/put_email_identity_dkim_signing_attributes.rs`. Replaying the corpus, the emulator refused the `PutEmailIdentityDkimSigningAttributes` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_sesv2_byodkim_external_signing_attributes_rejected.py", line 55, in run
    assert code_key == 'BadRequestException', (
           ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
AssertionError: a non-RSA BYODKIM private key must be refused with BadRequestException, got 'NotImplemented': 'operation PutEmailIdentityDkimSigningAttributes is scaffolded but not implemented in this emulator'

## Steps to Reproduce
Boot the sesv2 emulator
Call PutEmailIdentityDkimSigningAttributes and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
