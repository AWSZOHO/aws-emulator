Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appflow__s3.describe-connector-entity-rejected-until-bucket-grants-appflow
Issue-Key: appflow__s3.describe-connector-entity-rejected-until-bucket-grants-appflow|run#17|AssertionError|assert got == _DENIED, f"a bucket that grants AppFlow nothing gave {got!r}, expected {_DENIED!r}"
Issue-Finder-Service: com.amazonaws.appflow#SandstoneConfigurationServiceLambda
Issue-Trace-Services: com.amazonaws.appflow#SandstoneConfigurationServiceLambda com.amazonaws.s3#AmazonS3
Issue-Commit: cfa1fbcd4a08f417dd8f60cc3b0897aad458f307

# Implement appflow DescribeConnectorEntity: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `cfa1fbcd4a08f417dd8f60cc3b0897aad458f307`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectorEntity

## Description
`DescribeConnectorEntity` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-appflow-sandstoneconfigurationservicelambda/src/ops/describe_connector_entity.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `DescribeConnectorEntity` call, so each one unblocks only when `DescribeConnectorEntity` works: `appflow__s3.describe-connector-entity-rejected-until-bucket-grants-appflow`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-appflow-sandstoneconfigurationservicelambda/src/ops/describe_connector_entity.rs`. Replaying the corpus, the emulator refused the `DescribeConnectorEntity` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_appflow__s3_describe_connector_entity_rejected_until_bucket_grants_appflow.py", line 76, in run
    assert got == _DENIED, f"a bucket that grants AppFlow nothing gave {got!r}, expected {_DENIED!r}"
           ^^^^^^^^^^^^^^
AssertionError: a bucket that grants AppFlow nothing gave ('NotImplemented', 'operation DescribeConnectorEntity is scaffolded but not implemented in this emulator'), expected ('ConnectorServerException', 'Error while communicating to connector: Failed to retrieve data from s3. Status Code: 403, Error Code: AccessDenied')

## Steps to Reproduce
Boot the appflow emulator
Call DescribeConnectorEntity and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
