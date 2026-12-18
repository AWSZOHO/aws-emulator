Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3control.directory-bucket-access-point-listing-excludes-general-purpose
Issue-Shape-Id: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Key: s3-control|ListAccessPointsForDirectoryBuckets|NotImplemented
Issue-Finder-Service: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Trace-Services: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Commit: f639c1c7e9cdee69828e396867706878a68cef13

# Implement s3control ListAccessPointsForDirectoryBuckets: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `f639c1c7e9cdee69828e396867706878a68cef13`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAccessPointsForDirectoryBuckets

## Description
`ListAccessPointsForDirectoryBuckets` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-s3control-awss3controlservicev20180820/src/ops/list_access_points_for_directory_buckets.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `ListAccessPointsForDirectoryBuckets` call, so each one unblocks only when `ListAccessPointsForDirectoryBuckets` works: `s3control.directory-bucket-access-point-listing-excludes-general-purpose`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-s3control-awss3controlservicev20180820/src/ops/list_access_points_for_directory_buckets.rs`. Replaying the corpus, the emulator refused the `ListAccessPointsForDirectoryBuckets` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1094, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListAccessPointsForDirectoryBuckets operation: operation ListAccessPointsForDirectoryBuckets is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the s3control emulator
Call ListAccessPointsForDirectoryBuckets and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
