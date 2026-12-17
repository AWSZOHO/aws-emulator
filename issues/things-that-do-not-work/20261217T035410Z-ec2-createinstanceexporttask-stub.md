Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__s3.instance-export-to-an-owner-enforced-bucket-without-the-export-grant-rejected
Issue-Key: ec2__s3.instance-export-to-an-owner-enforced-bucket-without-the-export-grant-rejected|run#20|AssertionError|assert refused == want, f"export to a bucket without the grant answered {refused!r}, want {want!r}"
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.s3#AmazonS3
Issue-Commit: 52bd24759de4ffb5143a7c74fcd8724d6d6a62e2

# Implement ec2 CreateInstanceExportTask: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `52bd24759de4ffb5143a7c74fcd8724d6d6a62e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateInstanceExportTask

## Description
`CreateInstanceExportTask` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-ec2-amazonec2/src/ops/create_instance_export_task.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `CreateInstanceExportTask` call, so each one unblocks only when `CreateInstanceExportTask` works: `ec2__s3.instance-export-to-an-owner-enforced-bucket-without-the-export-grant-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-ec2-amazonec2/src/ops/create_instance_export_task.rs`. Replaying the corpus, the emulator refused the `CreateInstanceExportTask` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_ec2__s3_instance_export_to_an_owner_enforced_bucket_without_the_export_grant_rejected.py", line 243, in run
    assert refused == want, f"export to a bucket without the grant answered {refused!r}, want {want!r}"
           ^^^^^^^^^^^^^^^
AssertionError: export to a bucket without the grant answered ('NotImplemented', 'operation CreateInstanceExportTask is scaffolded but not implemented in this emulator'), want ('AuthFailure', 'Bucket must be owned by the same S3 account and READ_ACL and WRITE permissions are required on the destination bucket. Please refer to the API documentation for details.')

## Steps to Reproduce
Boot the ec2 emulator
Call CreateInstanceExportTask and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
