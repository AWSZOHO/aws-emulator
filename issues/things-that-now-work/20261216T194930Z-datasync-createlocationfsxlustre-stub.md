Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: datasync__ec2__fsx.lustre-location-default-root-and-source-mount-path-scope-transfer
Issue-Key: datasync|CreateLocationFsxLustre|NotImplemented
Issue-Finder-Service: com.amazonaws.fsx#AWSSimbaAPIService_v20180301
Issue-Trace-Services: com.amazonaws.datasync#FmrsService com.amazonaws.ec2#AmazonEC2 com.amazonaws.fsx#AWSSimbaAPIService_v20180301
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# Implement datasync CreateLocationFsxLustre: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLocationFsxLustre

## Description
`CreateLocationFsxLustre` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-datasync-fmrsservice/src/ops/create_location_fsx_lustre.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `CreateLocationFsxLustre` call, so each one unblocks only when `CreateLocationFsxLustre` works: `datasync__ec2__fsx.lustre-location-default-root-and-source-mount-path-scope-transfer`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-datasync-fmrsservice/src/ops/create_location_fsx_lustre.rs`. Replaying the corpus, the emulator refused the `CreateLocationFsxLustre` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the CreateLocationFsxLustre operation: operation CreateLocationFsxLustre is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the datasync emulator
Call CreateLocationFsxLustre and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
