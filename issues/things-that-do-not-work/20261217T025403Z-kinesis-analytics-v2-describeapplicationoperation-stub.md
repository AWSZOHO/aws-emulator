Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesisanalyticsv2__kms.running-application-key-change-restarts-it-behind-a-system-snapshot-under-the-old-key kinesisanalyticsv2__kms.snapshot-export-under-a-customer-managed-key-encrypts-every-exported-object kinesisanalyticsv2__kms.snapshot-imported-with-a-customer-managed-key-is-encrypted-under-that-key
Issue-Key: kinesis-analytics-v2|DescribeApplicationOperation|NotImplemented
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.kinesisanalyticsv2#KinesisAnalytics_20180523 com.amazonaws.kms#TrentService
Issue-Commit: 7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e

# Implement kinesis-analytics-v2 DescribeApplicationOperation: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeApplicationOperation

## Description
`DescribeApplicationOperation` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-kinesisanalyticsv2-kinesisanalytics-20180523/src/ops/describe_application_operation.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

3 recorded unit(s) fail on their `DescribeApplicationOperation` call, so each one unblocks only when `DescribeApplicationOperation` works: `kinesisanalyticsv2__kms.running-application-key-change-restarts-it-behind-a-system-snapshot-under-the-old-key`, `kinesisanalyticsv2__kms.snapshot-export-under-a-customer-managed-key-encrypts-every-exported-object`, `kinesisanalyticsv2__kms.snapshot-imported-with-a-customer-managed-key-is-encrypted-under-that-key`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-kinesisanalyticsv2-kinesisanalytics-20180523/src/ops/describe_application_operation.rs`. Replaying the corpus, the emulator refused the `DescribeApplicationOperation` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the DescribeApplicationOperation operation: operation DescribeApplicationOperation is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the kinesis-analytics-v2 emulator
Call DescribeApplicationOperation and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
