Issue-Source: trace-sweep-divergence
Issue-Trace: glue-batch-get-workflows-names-count-bounds
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-batch-get-workflows-names-count-bounds glue-lineage-run-event-builds-dataset-graph glue-registry-name-and-description-length-edges glue-batch-get-crawlers-name-count-edge
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|BatchGetWorkflows|4xx->4xx|$.Message
Issue-Key: glue|BatchGetWorkflows|4xx->4xx|$.__type
Issue-Key: glue|GetLineageNode|4xx->4xx|$.Message
Issue-Key: glue|GetLineageNode|4xx->4xx|$.__type
Issue-Key: glue|CreateRegistry|4xx->4xx|$.Message
Issue-Key: glue|CreateRegistry|4xx->4xx|$.__type
Issue-Key: glue|BatchGetCrawlers|4xx->2xx|$.Message
Issue-Key: glue|BatchGetCrawlers|4xx->2xx|$.__type
Issue-Key: glue|BatchGetCrawlers|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 37838d1d7c19bfe5900471b47dd8b6091afd3f83

# Glue input-bound refusals answer an unmodeled ValidationException or no refusal at all

> _Note: this issue was identified against the code base at commit `37838d1d7c19bfe5900471b47dd8b6091afd3f83`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetWorkflows

## Description
Four net-new causes in which Glue's own input-bound checks are either answered with the wrong error class or skipped entirely. AWS answers these with InvalidInputException -- which IS bound to each of these operations in the Smithy model -- and puts the explanation in the capitalised `Message` member. The emulator instead answers an unmodeled ValidationException whose body carries no `Message` at all, or (cause 4) returns a success.

Cause 1 of 4: BatchGetWorkflows with no workflow names.
AWS: Smithy -- BatchGetWorkflows.Names is @required, targets WorkflowNames with @length min 1 / max 25; the operation's modelled errors are InternalServiceException, InvalidInputException and OperationTimeoutException -- ValidationException is NOT among them. The recording pins HTTP 400 with `__type` = "InvalidInputException" and `Message` = "WorkflowNames are required for batchGetWorkflows" (fixed text; no variable parts).
Emulator: HTTP 400 with `__type` = "ValidationException" and no `Message` member.
Why: a client catching InvalidInputException (the only input error Glue models here) sees an unknown error type and falls through to its generic/retry path, and it gets no message to log or surface.
Fix: BatchGetWorkflows' input validation in the glue service crate -- raise the modelled InvalidInputException carrying Glue's Message, not a generic ValidationException.
Traces: glue-batch-get-workflows-names-count-bounds#task#4.

Cause 2 of 4: GetLineageNode with no identifier.
AWS: recorded behavior only for the message; the model binds InvalidInputException to the Glue lineage reads. The recording pins HTTP 400 with `__type` = "InvalidInputException" and `Message` = "identifier is required" (fixed text).
Emulator: HTTP 400 with `__type` = "ValidationException" and no `Message`.
Why: same as cause 1 -- the error class a client matches on is wrong and the explanation is absent.
Fix: GetLineageNode's input validation. Note the separate open issue 20261216T225108Z-glue-getlineagenode-stub.md ("Implement glue GetLineageNode: unimplemented scaffold stub") covers the operation being a scaffold; this cluster is a distinct, net-new wire divergence (the operation does answer 400 here) and came back with an empty owned_by/stub_path.
Traces: glue-lineage-run-event-builds-dataset-graph#task#11.

Cause 3 of 4: CreateRegistry with an out-of-range Description.
AWS: Smithy -- CreateRegistry.Description targets DescriptionString @length min 0 / max 2048; the operation's modelled errors are AccessDeniedException, AlreadyExistsException, ConcurrentModificationException, InternalServiceException, InvalidInputException and ResourceNumberLimitExceededException -- no ValidationException. The recording pins HTTP 400 with `__type` = "InvalidInputException" and `Message` = "The resource name contains too many or too few characters. Parameter Name: description" -- fixed text except for the parameter name after "Parameter Name: ", which is the offending input member.
Emulator: HTTP 400 with `__type` = "ValidationException" and no `Message`.
Why: the Schema Registry refusal is unparseable -- the caller learns neither that it was a character-count problem nor which parameter caused it.
Fix: CreateRegistry's input validation / error mapping.
Traces: glue-registry-name-and-description-length-edges#task#2.

Cause 4 of 4: BatchGetCrawlers with more crawler names than Glue accepts.
AWS: Smithy -- BatchGetCrawlers.CrawlerNames is @required targeting CrawlerNameList (@length 0..100 in the model), and InvalidInputException is modelled (httpError 400). Recorded behavior only for the effective ceiling: AWS refuses a request naming more than 25 crawlers with HTTP 400, `__type` = "InvalidInputException" and `Message` = "Number of requested crawlers must be between 1 and 25" (fixed text; the 1 and 25 are the service's own bounds, not request values).
Emulator: HTTP 200 -- no refusal at all; `__type` and `Message` are absent.
Why: this is the worst of the four. A client that batches crawler lookups gets a success for a request AWS rejects, so the over-sized batch is silently treated as served and the code path that splits the batch is never taken; against real AWS the same call fails.
Fix: BatchGetCrawlers' handler/validation -- enforce the 1..25 request-count bound and raise InvalidInputException with that message.
Traces: glue-batch-get-crawlers-name-count-edge#task#2 (cluster also covers glue-batch-get-crawlers-name-count-edge#task#3).

Related open issues that do NOT own these replay keys (all four clusters came back with an empty owned_by): 20261209T190429Z-glue-input-validation-refusals-answer-validationexception-instead-of.md and 20261217T130719Z-glue-enum-and-length-refusals-answer-an-unmodeled.md describe the same ValidationException-for-InvalidInputException substitution on other operations.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout.

- glue-batch-get-workflows-names-count-bounds#task#4 (BatchGetWorkflows): expected 400 / actual 400; `$.__type` value_mismatch (expected 'InvalidInputException', got 'ValidationException'); `$.Message` missing (expected 'WorkflowNames are required for batchGetWorkflows', got None).
- glue-lineage-run-event-builds-dataset-graph#task#11 (GetLineageNode): expected 400 / actual 400; `$.__type` value_mismatch (expected 'InvalidInputException', got 'ValidationException'); `$.Message` missing (expected 'identifier is required', got None).
- glue-registry-name-and-description-length-edges#task#2 (CreateRegistry): expected 400 / actual 400; `$.__type` value_mismatch (expected 'InvalidInputException', got 'ValidationException'); `$.Message` missing (expected 'The resource name contains too many or too few characters. Parameter Name: description', got None).
- glue-batch-get-crawlers-name-count-edge#task#2 (BatchGetCrawlers): expected 400, actual 200; `$.__type` missing (expected 'InvalidInputException'); `$.Message` missing (expected 'Number of requested crawlers must be between 1 and 25'). Cluster affected_count 2 (also #task#3).

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Call glue BatchGetWorkflows with an empty/absent Names list -> emulator answers 400 ValidationException with no Message instead of 400 InvalidInputException / Message 'WorkflowNames are required for batchGetWorkflows'.
3. Call glue GetLineageNode without an identifier -> 400 ValidationException instead of 400 InvalidInputException / Message 'identifier is required'.
4. Call glue CreateRegistry with a Description outside 0..2048 -> 400 ValidationException instead of 400 InvalidInputException / Message 'The resource name contains too many or too few characters. Parameter Name: description'.
5. Call glue BatchGetCrawlers with more than 25 CrawlerNames -> emulator answers 200 instead of 400 InvalidInputException / Message 'Number of requested crawlers must be between 1 and 25'.
6. Equivalent replay: replay_wire_corpus and inspect glue-batch-get-workflows-names-count-bounds#task#4, glue-lineage-run-event-builds-dataset-graph#task#11, glue-registry-name-and-description-length-edges#task#2 and glue-batch-get-crawlers-name-count-edge#task#2.
