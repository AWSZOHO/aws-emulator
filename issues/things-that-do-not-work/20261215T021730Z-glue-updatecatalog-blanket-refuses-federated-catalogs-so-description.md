Issue-Source: trace-sweep-divergence
Issue-Trace: glue-federated-catalog-update-description
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-federated-catalog-update-description
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|UpdateCatalog|4xx->4xx|$.Message
Issue-Key: glue|UpdateCatalog|2xx->4xx|$
Issue-Key: glue|UpdateCatalog|2xx->4xx|status
Issue-Key: glue|GetCatalog|2xx->2xx|$.Catalog.Description
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: ccafe23ef3dab5a06045416aa2d5c4b5cf396939

# glue UpdateCatalog blanket-refuses federated catalogs, so description updates never apply (3 causes)

> _Note: this issue was identified against the code base at commit `ccafe23ef3dab5a06045416aa2d5c4b5cf396939`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateCatalog

## Description
Three net-new divergences, all on the same fault: the emulator's UpdateCatalog handler short-circuits every update of a catalog that carries a FederatedCatalog with one hard-coded refusal, 400 InvalidInputException / 'Update on FederateCatalog is not allowed.'. That single refusal both replaces the real Lake-Formation-permissions validation message AWS returns for a bad CatalogInput and rejects updates AWS accepts, which in turn leaves the stored catalog unchanged so the subsequent read serves stale data. All three causes are in service 'glue'.

Cause 1 of 3: UpdateCatalog refusal message for an invalid CreateDatabaseDefaultPermissions on a federated catalog.
  AWS: recorded behavior only (the Smithy model constrains CatalogInput.CreateDatabaseDefaultPermissions only as a PrincipalPermissionsList and models InvalidInputException httpError 400 on UpdateCatalog; it does not state the rule in prose). The recording shows AWS refusing the update with HTTP 400, __type InvalidInputException, and the message 'Create Database Default must be empty list or IAM_ALLOWED_PRINCIPALS with ALL permission'. That whole sentence is fixed text for this error class — it interpolates nothing from the request or from state. The rule it reports is about the CatalogInput's default-permissions members, i.e. for a federated catalog CreateDatabaseDefaultPermissions must be either an empty list or exactly the IAM_ALLOWED_PRINCIPALS principal with ALL permission; it is NOT a refusal of federated updates as such.
  Emulator: HTTP 400 with the message 'Update on FederateCatalog is not allowed.' (status and error class match; the message text diverges entirely, and it even misspells the entity as 'FederateCatalog').
  Why: a client that parses or matches on the refusal text — or a human operator reading it — is told that federated catalogs cannot be updated at all, when AWS is in fact telling it that one member of its CatalogInput carries a default-permissions value Lake Formation does not accept. The caller retries nothing and never corrects CreateDatabaseDefaultPermissions, because the emulator's wording points at the wrong cause.
  Fix: the UpdateCatalog handler's input validation for glue — validate CatalogInput.CreateDatabaseDefaultPermissions (empty list, or IAM_ALLOWED_PRINCIPALS with ALL) and emit AWS's fixed sentence for that violation, instead of answering one catch-all refusal keyed on the catalog being federated.
  Traces: glue-federated-catalog-update-description#task#3 (UpdateCatalog, expected 400 'Create Database Default must be empty list or IAM_ALLOWED_PRINCIPALS with ALL permission', got 400 'Update on FederateCatalog is not allowed.').

Cause 2 of 3: a well-formed UpdateCatalog on a federated catalog is refused instead of applied.
  AWS: Smithy: UpdateCatalog takes CatalogId (required) + CatalogInput (required) and returns UpdateCatalogResponse, which has NO members — a successful update is HTTP 200 with an empty JSON body {}. CatalogInput.Description is a modeled, updatable member (DescriptionString, @length 0..2048), and CatalogInput.FederatedCatalog is itself a modeled member of the update input, so a catalog pointing at a federated source is explicitly updatable. UpdateCatalog's modeled errors (AccessDenied, ConcurrentModification, EntityNotFound, FederationSource, GlueEncryption, InternalService, InvalidInput, OperationTimeout) contain no 'federated catalogs are read-only' case. The recording confirms it: the same call succeeds with 200 and an empty body.
  Emulator: HTTP 400 with body {"__type": "InvalidInputException", "Message": "Update on FederateCatalog is not allowed."} — an error where AWS returns 200 {}.
  Why: a client can never change any property of a federated catalog — description, parameters, catalog properties, sync configuration. Every such call fails with a client-side 400, so provisioning flows (Terraform/CloudFormation-style converge loops, console edits) that update a Redshift-federated catalog abort and report an un-retryable input error on a request AWS accepts.
  Fix: the UpdateCatalog handler for glue — remove the unconditional refusal on catalogs that carry FederatedCatalog and let the update proceed through normal validation, returning 200 with an empty body.
  Traces: glue-federated-catalog-update-description#task#5 (UpdateCatalog, expected 200 with body {}, got 400 InvalidInputException 'Update on FederateCatalog is not allowed.').

Cause 3 of 3: GetCatalog serves the pre-update Description because UpdateCatalog never mutated catalog state.
  AWS: Smithy: GetCatalog returns Catalog, whose Description member is the catalog's current description; UpdateCatalog's CatalogInput.Description replaces it, and Catalog.UpdateTime records that the catalog was last updated. After a successful UpdateCatalog that sets a new description, a subsequent GetCatalog reports the NEW description. The recording shows exactly that: GetCatalog returns Catalog.Description 'second description' after the second update.
  Emulator: GetCatalog answers 200 but with Catalog.Description still carrying the first, pre-update description (the recording's values were 'second description' expected vs 'first description' served) — the handler never wrote the new value into catalog state.
  Why: read-after-write is broken for federated catalogs. A client that updates a catalog and then reads it back to confirm sees its own write missing, so a converge loop either loops forever re-applying the same change or reports permanent drift.
  Fix: the UpdateCatalog handler's state write for glue — persist CatalogInput's members (Description and the rest) onto the stored catalog and refresh UpdateTime, so GetCatalog reflects the update. This is downstream of cause 2, but it is a distinct state-layer defect and has its own replay step: do not close it without re-running that step.

No open issue covers any of these three — the replay reported no owning issue for them, and the nearest open glue catalog issue (20261201T021023Z-glue-createcatalog-duplicate-name-alreadyexistsexception-message-carries-a--r2.md) is about CreateCatalog's AlreadyExistsException text, not UpdateCatalog on federated catalogs.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 2169/2385 steps passed).

Cause 1 — fixture glue-federated-catalog-update-description, step task#3, operation UpdateCatalog, verdict mismatch, expected_status 400 / actual_status 400:
  $.Message: value_mismatch (expected 'Create Database Default must be empty list or IAM_ALLOWED_PRINCIPALS with ALL permission', got 'Update on FederateCatalog is not allowed.')

Cause 2 — fixture glue-federated-catalog-update-description, step task#5, operation UpdateCatalog, verdict mismatch, expected_status 200 / actual_status 400:
  status: expected 200, got 400
  $: value_mismatch (expected {}, got {'__type': 'InvalidInputException', 'Message': 'Update on FederateCatalog is not allowed.'})

Cause 3 — fixture glue-federated-catalog-update-description, step task#6, operation GetCatalog, verdict mismatch, expected_status 200 / actual_status 200:
  $.Catalog.Description: value_mismatch (expected 'second description', got 'first description')

Model evidence (services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json):
  - UpdateCatalog: input {CatalogId (required), CatalogInput (required)}, output shape UpdateCatalogResponse with no members (200, empty body); errors include InvalidInputException (httpError 400) but no federated-read-only error.
  - CatalogInput members include Description (DescriptionString, length 0..2048), FederatedCatalog, Parameters, CatalogProperties, CreateTableDefaultPermissions, CreateDatabaseDefaultPermissions (PrincipalPermissionsList).
  - Catalog (GetCatalog output) members include Description and UpdateTime.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay fixture glue-federated-catalog-update-description.
3. Step task#3 — UpdateCatalog on the federated catalog with a CatalogInput whose CreateDatabaseDefaultPermissions is neither an empty list nor IAM_ALLOWED_PRINCIPALS/ALL: observe HTTP 400 with Message 'Update on FederateCatalog is not allowed.' where AWS returns 400 InvalidInputException 'Create Database Default must be empty list or IAM_ALLOWED_PRINCIPALS with ALL permission'.
4. Step task#5 — UpdateCatalog on the same federated catalog with a well-formed CatalogInput that sets a new Description: observe HTTP 400 {"__type":"InvalidInputException","Message":"Update on FederateCatalog is not allowed."} where AWS returns HTTP 200 with an empty body {}.
5. Step task#6 — GetCatalog on that CatalogId: observe Catalog.Description still holding the description set before step task#5, where AWS returns the description that step set.
6. Re-replay glue-federated-catalog-update-description#task#3, #task#5 and #task#6 to confirm all three causes are closed.
