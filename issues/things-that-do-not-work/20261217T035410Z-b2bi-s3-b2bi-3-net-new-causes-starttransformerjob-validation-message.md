Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: b2bi__s3.start-transformer-job-without-output-location-rejected b2bi__s3.transformer-job-acknowledgement-keys-name-input-timestamp-and-type b2bi__s3.transformer-job-acknowledgements-land-under-output-ack-prefix
Issue-Key: b2bi__s3.start-transformer-job-without-output-location-rejected|run#18|AssertionError|assert message == (
Issue-Key: b2bi__s3.transformer-job-acknowledgement-keys-name-input-timestamp-and-type|run#24|AssertionError|assert named, f"the transformed document is named {output_name!r}"
Issue-Key: b2bi__s3.transformer-job-acknowledgements-land-under-output-ack-prefix|_poll#27|AssertionError|raise AssertionError(f"{what} not reached within {budget_s:.0f}s; last read {value!r}")
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.b2bi#B2BI com.amazonaws.s3#AmazonS3
Issue-Commit: 52bd24759de4ffb5143a7c74fcd8724d6d6a62e2

# b2bi: 3 net-new causes — StartTransformerJob validation message, transformed-document naming, and missing X12 acknowledgements

> _Note: this issue was identified against the code base at commit `52bd24759de4ffb5143a7c74fcd8724d6d6a62e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartTransformerJob

## Description
Three independent defects in the B2BI transformer-job pipeline, all reached through StartTransformerJob writing into S3.

Cause 1 of 3: StartTransformerJob called without `outputLocation` is refused with the wrong validation sentence.
AWS: Smithy — StartTransformerJob input member `outputLocation` (S3Location) is not modelled @required, so the refusal comes from the service's runtime validation and is a `ValidationException` whose message is AWS's standard Coral validation sentence for a null member: `1 validation error detected: Value at '<member>' failed to satisfy constraint: Member must not be null`. Fixed text: `1 validation error detected: Value at '` / `' failed to satisfy constraint: Member must not be null`; the only variable part is the member path, here `outputLocation`.
Emulator: answers ValidationException with `1 validation error detected: Value null at 'outputLocation' failed to satisfy constraint: Member must not be null` — it injects the literal token `null` after `Value`, which AWS only does for a member that HAS a (printable) value.
Why: a client that matches the refusal sentence (or a test fixture asserting it) sees a message AWS never emits for a null member.
Fix: StartTransformerJob's input validation / its validation-message formatter.
Traces: b2bi__s3.start-transformer-job-without-output-location-rejected.

Cause 2 of 3: the transformed document is written under a generated opaque name instead of AWS's derived name.
AWS: recorded behavior only — a succeeded transformer job names its output object `<input file name>.<UTC timestamp with milliseconds>.<output format>`, i.e. the input key's last path segment, then a `yyyy-MM-ddTHH:mm:ss.SSSZ` stamp, then the output format suffix (`json` for a JSONATA mapping), all under the job's `outputLocation` key prefix.
Emulator: names the object a bare 24-hex-character token plus `.json` (one run produced `38c80d5501f928c53e1a4e1f0.json`; the hex is per-run, the SHAPE — no input name, no timestamp — is the defect).
Why: a consumer that correlates an output object back to the interchange it came from, or that sorts deliveries by the embedded timestamp, cannot do either.
Fix: the transformer-job runner's output-key construction.
Traces: b2bi__s3.transformer-job-acknowledgement-keys-name-input-timestamp-and-type.

Cause 3 of 3: a succeeded transformer job writes no X12 acknowledgements.
AWS: recorded behavior only — alongside the transformed document, the job writes two acknowledgement objects under `<outputLocation key>ACK/`: the functional acknowledgement `<output document name>.997` and the interchange acknowledgement `<output document name>.TA1`. Their envelopes travel back (the 997's ISA swaps the interchange's sender and receiver) and carry AK1/AK2 segments naming the acknowledged group and transaction set, and a TA1 naming the interchange control number, date, time and acknowledgement code.
Emulator: the ACK prefix stays empty for the whole budget (`last read []`); neither the .997 nor the .TA1 object is ever created.
Why: an EDI partner that waits on the functional acknowledgement to confirm receipt never gets one and treats every interchange as unacknowledged.
Fix: the transformer-job runner's acknowledgement generation and its S3 delivery.
Traces: b2bi__s3.transformer-job-acknowledgements-land-under-output-ack-prefix (and the same ACK prefix is asserted by the naming check above).

## Evidence
Cause 1 — expected `1 validation error detected: Value at 'outputLocation' failed to satisfy constraint: Member must not be null`; got `1 validation error detected: Value null at 'outputLocation' failed to satisfy constraint: Member must not be null`.
Cause 2 — expected an object matching `<input file>\.\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z\.json`; got `38c80d5501f928c53e1a4e1f0.json`.
Cause 3 — expected keys `<prefix>ACK/<output name>.997` and `<prefix>ACK/<output name>.TA1`; the prefix listed `[]` for the whole poll budget.

## Steps to Reproduce
1. Create a bucket and upload one X12 4010 850 interchange at `inbound/po-7731.x12`.
2. CreateTransformer (inputConversion X12 / X12_850 / VERSION_4010, mapping JSONATA `$`), then UpdateTransformer status=active.
3. Call StartTransformerJob with only `inputFile` (no `outputLocation`) and read the ValidationException message — cause 1.
4. Call StartTransformerJob again with `outputLocation={bucketName, key: 'converted/'}`, poll GetTransformerJob to `succeeded`, and read `outputFiles[0].key` — cause 2.
5. List `converted/ACK/` — cause 3.
