Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: marketplace-catalog.batch-describe-entities-invalid-entity-id-pattern-rejected marketplace-catalog.batch-describe-entities-partial-errors
Issue-Shape-Id: com.amazonaws.marketplacecatalog#AWSMPSeymour
Issue-Key: marketplace-catalog|BatchDescribeEntities|ValidationException
Issue-Finder-Service: com.amazonaws.marketplacecatalog#AWSMPSeymour
Issue-Trace-Services: com.amazonaws.marketplacecatalog#AWSMPSeymour
Issue-Commit: 8a26d9cee238bf0c403eb859fbc390fc764ae7e7

# BatchDescribeEntities refuses the whole call with a 422 ValidationException for a malformed EntityId instead of reporting it per item in Errors

> _Note: this issue was identified against the code base at commit `8a26d9cee238bf0c403eb859fbc390fc764ae7e7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchDescribeEntities

## Description
Cause 1 of 1: BatchDescribeEntities treats an entry whose EntityId falls outside the modeled EntityId pattern as a request-level fault, so the entire batch is refused and the per-item Errors channel is never populated. Failing checks: marketplace-catalog.batch-describe-entities-invalid-entity-id-pattern-rejected, marketplace-catalog.batch-describe-entities-partial-errors.

AWS: BatchDescribeEntities is a batch read whose response carries two maps — EntityDetails and Errors (Smithy: BatchDescribeEntitiesResponse$EntityDetails -> EntityDetails map, $Errors -> Errors map of EntityId -> BatchDescribeErrorDetail{ErrorCode, ErrorMessage}); input is EntityRequestList @length(min:1,max:20) of EntityRequest{Catalog required, EntityId required @length(1..255) @pattern("^[a-zA-Z0-9][.a-zA-Z0-9/-]+[a-zA-Z0-9]$")}; modeled errors are AccessDeniedException(403), InternalServiceException(500), ThrottlingException(429), ValidationException(422). Recorded behavior shows AWS answering HTTP 200 and classifying each entry individually: an EntityId outside that pattern comes back as an Errors entry keyed by the submitted id with ErrorCode "ValidationException" and ErrorMessage whose fixed text is "Requested entity id '<EntityId>' is invalid. It should match with <pattern>." — the quoted id is the value taken verbatim from the request entry and <pattern> is the modeled EntityId pattern ^[a-zA-Z0-9][.a-zA-Z0-9/-]+[a-zA-Z0-9]$ — while a well-formed id the catalog does not hold comes back in the same map with ErrorCode "ResourceNotFoundException" and ErrorMessage "Requested entity '<EntityId>' does not exist." (fixed text with the requested id substituted). Both kinds of entry are absent from EntityDetails, and other entries in the same call are still resolved. So the two negative classes are distinguishable per item, and neither aborts the request.

Emulator: the handler walks EntityRequestList before reading any entity and, on the first entry whose id fails the pattern test, returns the modeled top-level ValidationException (HTTP 422). botocore therefore raises: "An error occurred (ValidationException) when calling the BatchDescribeEntities operation: [Requested entity id 'bad entity id!' is invalid. It should match with ^[a-zA-Z0-9][.a-zA-Z0-9/-]+[a-zA-Z0-9]$.]" instead of a 200 whose Errors map holds that message. Because the refusal is request-level, a mixed batch (one well-formed-but-missing id plus one malformed id) returns no EntityDetails and no Errors at all, so the missing-id entry's ResourceNotFoundException is lost too and the two classes cannot be told apart.

Why: a client that submits a batch with one bad id loses every other entry in the call — all good entries go unresolved and no partial results are available — and a client that inspects resp["Errors"][id]["ErrorCode"] to distinguish "malformed id" from "id does not exist" gets an exception on the request instead of either, breaking batch retry/classification logic that AWS supports.

Fix: the BatchDescribeEntities handler's pre-loop validation — the per-entry EntityId pattern decision belongs in the per-entry classification loop, emitting a BatchDescribeErrorDetail with ErrorCode "ValidationException" and the invalid-entity-id message keyed under the submitted id, rather than returning the operation's top-level ValidationException. The ResourceNotFoundException branch already in the per-entry loop is the pattern to follow; the response serializer must be able to key Errors by an id the EntityId key shape does not admit, since AWS echoes the submitted value as the key.

Traces: marketplace-catalog.batch-describe-entities-invalid-entity-id-pattern-rejected (malformed id alone — expects an Errors entry, gets a 422), marketplace-catalog.batch-describe-entities-partial-errors (missing id + malformed id in one call — expects both reported in Errors, gets a 422 and no partial results). Code citation: services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/ops/batch_describe_entities.rs lines 181-191 (the pre-read loop returning ValidationException via crate::state::invalid_entity_id) vs lines 233-251 (the per-entry Errors branch).

## Evidence
Check batch-describe-entities-invalid-entity-id-pattern-rejected:
  Request: BatchDescribeEntities(EntityRequestList=[{Catalog: "AWSMarketplace", EntityId: "bad entity id!"}])
  Expected (AWS, recorded): HTTP 200, EntityDetails absent for that id, Errors = {"bad entity id!": {ErrorCode: "ValidationException", ErrorMessage: "Requested entity id 'bad entity id!' is invalid. It should match with ^[a-zA-Z0-9][.a-zA-Z0-9/-]+[a-zA-Z0-9]$."}}
  Actual (emulator): HTTP 422 top-level ValidationException — botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the BatchDescribeEntities operation: [Requested entity id 'bad entity id!' is invalid. It should match with ^[a-zA-Z0-9][.a-zA-Z0-9/-]+[a-zA-Z0-9]$.]

Check batch-describe-entities-partial-errors:
  Request: BatchDescribeEntities(EntityRequestList=[{Catalog: "AWSMarketplace", EntityId: "<well-formed prod-… id not in the catalog>"}, {Catalog: "AWSMarketplace", EntityId: "bad entity id!"}])
  Expected (AWS, recorded): HTTP 200; neither id in EntityDetails; Errors[<missing id>] = {ErrorCode: "ResourceNotFoundException", ErrorMessage: "Requested entity '<missing id>' does not exist."} and Errors["bad entity id!"] = {ErrorCode: "ValidationException", ErrorMessage: "Requested entity id 'bad entity id!' is invalid. It should match with ^[a-zA-Z0-9][.a-zA-Z0-9/-]+[a-zA-Z0-9]$."}
  Actual (emulator): same HTTP 422 ValidationException; no EntityDetails and no Errors returned, so the missing-id entry is never reported.

Message-text note: in both cases the fixed text ("Requested entity id '", "' is invalid. It should match with ", "Requested entity '", "' does not exist.") and the pattern literal are requirements; the quoted ids are values taken from the request (the prod-… id is generated per run and is not part of the template). The emulator's message text matches AWS — only its placement (request-level error body instead of the per-item Errors map) and the HTTP status (422 instead of 200) diverge.

## Steps to Reproduce
1. Boot the emulator and point a botocore client at it: mp = boto3.client("marketplace-catalog", region_name="us-east-1", endpoint_url=<emulator>).
2. mp.batch_describe_entities(EntityRequestList=[{"Catalog": "AWSMarketplace", "EntityId": "bad entity id!"}]) — observe a raised ValidationException (HTTP 422) instead of a 200 whose Errors map contains the entry keyed by "bad entity id!" with ErrorCode "ValidationException".
3. mp.batch_describe_entities(EntityRequestList=[{"Catalog": "AWSMarketplace", "EntityId": "prod-doesnotexist0001"}, {"Catalog": "AWSMarketplace", "EntityId": "bad entity id!"}]) — observe the same request-level ValidationException; expected is HTTP 200 with Errors holding ResourceNotFoundException for the first id and ValidationException for the second, and EntityDetails holding neither.
4. Re-replay checks marketplace-catalog.batch-describe-entities-invalid-entity-id-pattern-rejected and marketplace-catalog.batch-describe-entities-partial-errors to confirm the fix.
