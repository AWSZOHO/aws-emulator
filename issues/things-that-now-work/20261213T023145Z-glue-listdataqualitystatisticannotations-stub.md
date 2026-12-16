Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.statistic-annotation-batch-across-two-statistics-rejected
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|ListDataQualityStatisticAnnotations|NotImplemented
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 5316cc3317dcafe2be10e6b348de68deda499c18

# Implement glue ListDataQualityStatisticAnnotations: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `5316cc3317dcafe2be10e6b348de68deda499c18`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDataQualityStatisticAnnotations

## Description
`ListDataQualityStatisticAnnotations` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-glue-awsglue/src/ops/list_data_quality_statistic_annotations.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `ListDataQualityStatisticAnnotations` call, so each one unblocks only when `ListDataQualityStatisticAnnotations` works: `glue.statistic-annotation-batch-across-two-statistics-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-glue-awsglue/src/ops/list_data_quality_statistic_annotations.rs`. Replaying the corpus, the emulator refused the `ListDataQualityStatisticAnnotations` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1094, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListDataQualityStatisticAnnotations operation: operation ListDataQualityStatisticAnnotations is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the glue emulator
Call ListDataQualityStatisticAnnotations and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal

## Resolution

IMPLEMENTED, alongside `BatchPutDataQualityStatisticAnnotation`
(`20261213T023145Z-glue-batchputdataqualitystatisticannotation-stub.md`): this listing is the
reader that batch write round-trips through, so the two could not be proved apart.

`src/ops/list_data_quality_statistic_annotations.rs` now reports the account's annotated
statistic datapoints — each one's `ProfileId`, `StatisticId`, the instant its statistic was
recorded and the `TimestampedInclusionAnnotation` the datapoint carries — narrowed by the
`ProfileId`, `StatisticId` and `TimestampFilter` the request names, ordered newest recorded
first, one `MaxResults`-sized page at a time behind an opaque `NextToken`, with an id outside
the grammar the service mints one with refused as the modelled `InvalidInputException`. The
SCAFFOLDED marker is deleted. The annotations it reports come from the per-datapoint store
`src/state/data_quality_statistic_annotations.rs`, and the suite
`tests/all/data_quality_statistic_annotations.rs` drives the listing end to end (its filters,
paging over page sizes 1..3, and the malformed-id and forged-token refusals).

Its recorded unit `glue.statistic-annotation-batch-across-two-statistics-rejected` was not
replayed by that fixer (it names no key that fixer owned), but the refusal it turns on — a
batch whose entries span two statistics — is implemented and tested as part of the batch write.

