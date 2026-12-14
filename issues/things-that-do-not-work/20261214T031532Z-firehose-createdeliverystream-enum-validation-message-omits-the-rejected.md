Issue-Source: trace-sweep-divergence
Issue-Trace: firehose-kfi-traj-kinesis-source-mistakes
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: firehose-kfi-traj-kinesis-source-mistakes
Issue-Shape-Id: com.amazonaws.firehose#Firehose_20150804
Issue-Key: firehose|CreateDeliveryStream|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.firehose#Firehose_20150804
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804
Issue-Commit: 25c0b49c2726aa6cb7ddae79f8421ff3a85e20fb

# firehose CreateDeliveryStream enum-validation message omits the rejected value ("Value at 'deliveryStreamType'" instead of "Value '<x>' at 'deliveryStreamType'")

> _Note: this issue was identified against the code base at commit `25c0b49c2726aa6cb7ddae79f8421ff3a85e20fb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeliveryStream

## Description
One net-new root cause in the firehose service: the request-validation message CreateDeliveryStream returns when DeliveryStreamType carries a value outside the modeled enum is missing the rejected value, so the message is structurally not AWS's validation-framework template. firehose is bootstrapped (get_bootstrap_status reports service-com-amazonaws-firehose-firehose-20150804 and nothing pending), so this is a fidelity finding, not a bootstrap gap.

Cause 1 of 1: the enum-constraint validation message drops the "Value '<rejected value>' " clause.
AWS: Smithy: CreateDeliveryStream.DeliveryStreamType targets com.amazonaws.firehose#DeliveryStreamType, an enum whose values are exactly [DirectPut, KinesisStreamAsSource, MSKAsSource, DatabaseAsSource]; the operation models InvalidArgumentException (client, HTTP 400, doc "The specified input parameter has a value that is not valid.") among its errors. The model does not fix the message text, so the text is recorded behavior: the recorded response for a CreateDeliveryStream whose deliveryStreamType is outside that set is HTTP 400 carrying the AWS validation-framework message template `1 validation error detected: Value '<rejectedValue>' at 'deliveryStreamType' failed to satisfy constraint: Member must satisfy enum value set: [DirectPut, KinesisStreamAsSource, MSKAsSource, DatabaseAsSource]`. Fixed text: "1 validation error detected: Value ", " at '", "' failed to satisfy constraint: Member must satisfy enum value set: [DirectPut, KinesisStreamAsSource, MSKAsSource, DatabaseAsSource]". Variable parts: the rejected value, quoted, taken verbatim from the request's deliveryStreamType, and the member name (here deliveryStreamType) — both come from the request, never from a recording. This is why the recorded message is held as a SHAPED value in the fixture (the replay report renders it as '<shaped-not-asserted>'): the per-run rejected value occupies a slot in the template, and the emulator's string has no such slot at all, so the shaped comparison reports value_mismatch rather than a literal text difference.
Emulator: the same request is refused with the right status (400) and the right error class (the response's error code/type matched — the only diverging key in the cluster is $.message), but the message reads `1 validation error detected: Value at 'deliveryStreamType' failed to satisfy constraint: Member must satisfy enum value set: [DirectPut, KinesisStreamAsSource, MSKAsSource, DatabaseAsSource]` — i.e. the words "Value at '<member>'" with the quoted rejected value and the space before "at" omitted. The member name and the enum value set are rendered correctly. Hypothesis: the validation path formats the message from the member path only and never interpolates the offending input value.
Why: AWS's validation message is the only place the request-side cause is reported — a client (or an operator reading a CLI error, or a test that string-matches the documented validation wording) cannot tell WHICH value was rejected from the emulator's message, and a client that parses the standard "Value 'x' at 'field' failed to satisfy constraint" shape to recover the offending field/value pair gets no value back. Because the message is produced by the shared enum-constraint formatter, every operation and member validated the same way reports the same truncated text, so the divergence is systemic rather than confined to deliveryStreamType.
Fix: the firehose CreateDeliveryStream input validation (the shared enum-constraint message formatter it calls) must render "Value '{value}' at '{member}' failed to satisfy constraint: Member must satisfy enum value set: [...]", interpolating the rejected value from the request exactly as AWS's validation framework does.
Traces: firehose-kfi-traj-kinesis-source-mistakes#task#10.

## Evidence
Replay of fixture firehose-kfi-traj-kinesis-source-mistakes, step task#10 (CreateDeliveryStream): expected HTTP 400 / actual HTTP 400 — status and error code agree; the single diverging key is $.message.
  divergence_key: service=firehose|CreateDeliveryStream|status=400->400|keys=$.message
  detail: "$.message: value_mismatch (expected '<shaped-not-asserted>', got \"1 validation error detected: Value at 'deliveryStreamType' failed to satisfy constraint: Member must satisfy enum value set: [DirectPut, KinesisStreamAsSource, MSKAsSource, DatabaseAsSource]\")"
Expected (AWS) message template: "1 validation error detected: Value '<rejectedValue>' at 'deliveryStreamType' failed to satisfy constraint: Member must satisfy enum value set: [DirectPut, KinesisStreamAsSource, MSKAsSource, DatabaseAsSource]" — the recorded value is held shaped in the fixture precisely because '<rejectedValue>' is a per-request variable slot.
Actual emulator message: "1 validation error detected: Value at 'deliveryStreamType' failed to satisfy constraint: Member must satisfy enum value set: [DirectPut, KinesisStreamAsSource, MSKAsSource, DatabaseAsSource]".
Diverging part: the fixed text "Value " + quoted rejected value + " at" is rendered as "Value at" — the request-derived value is absent. The enum value set and the member name are correct and match the Smithy enum (DirectPut, KinesisStreamAsSource, MSKAsSource, DatabaseAsSource).
Context for a fixer: open issue 20261028T075033Z-firehose-3-net-new-root-causes-the-resourcenotfoundexception.md collects other firehose error-MESSAGE fidelity defects (ResourceNotFoundException wording, InvalidKMSResourceException text, StopDeliveryStreamEncryption clause) but carries neither this replay key nor the enum-validation formatter, and the replay report did not mark this cluster OWNED.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and point a botocore/aws-cli firehose client at its data listener.
2. Call CreateDeliveryStream with a valid DeliveryStreamName and a DeliveryStreamType value that is NOT in the modeled enum (e.g. DeliveryStreamType='KinesisAsSource' while attempting a Kinesis-sourced stream, as fixture firehose-kfi-traj-kinesis-source-mistakes does at task#10).
3. Read the HTTP status and the response body's `message`: the status is 400 and the error class is correct, but the message is "1 validation error detected: Value at 'deliveryStreamType' failed to satisfy constraint: Member must satisfy enum value set: [DirectPut, KinesisStreamAsSource, MSKAsSource, DatabaseAsSource]" — AWS instead reports "... Value '<the value you sent>' at 'deliveryStreamType' failed to satisfy constraint: ...".
4. Or replay the wire corpus and re-run fixture firehose-kfi-traj-kinesis-source-mistakes step task#10.
