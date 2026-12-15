Issue-Source: trace-sweep-divergence
Issue-Trace: servicecatalog-service-action-batch-association
Issue-Step: task#13
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: servicecatalog-service-action-batch-association
Issue-Shape-Id: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Key: servicecatalog|BatchAssociateServiceActionWithProvisioningArtifact|2xx->2xx|$.FailedServiceActionAssociations[*].ErrorMessage
Issue-Key: servicecatalog|DeleteServiceAction|4xx->4xx|$.Message
Issue-Key: servicecatalog|BatchDisassociateServiceActionFromProvisioningArtifact|2xx->2xx|$.FailedServiceActionAssociations[*].ErrorMessage
Issue-Finder-Service: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Trace-Services: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Commit: 35cb5231bf37e9c527a3a6abebc1bb7417fcfd2b

# servicecatalog: service-action association and deletion refusals use non-AWS message text and misclassify an unknown action

> _Note: this issue was identified against the code base at commit `35cb5231bf37e9c527a3a6abebc1bb7417fcfd2b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchAssociateServiceActionWithProvisioningArtifact

## Description
THREE net-new root causes in the emulated AWS Service Catalog service (sdkId servicecatalog), all on the self-service-action <-> provisioning-artifact association surface. They share one component: the association/disassociation/delete refusals the service's state layer mints (crate::state::associate_service_action_with_artifact and its disassociate/delete siblings), whose text and whose classification are then handed straight to the wire by the batch and single-triple handlers. All three MUST be closed before this issue is submitted.

Cause 1 of 3: BatchAssociateServiceActionWithProvisioningArtifact reports an already-existing association with a message that omits the product.
AWS: Smithy (services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/smithy-model/com-amazonaws-servicecatalog-aws242servicecatalogservice.json): BatchAssociateServiceActionWithProvisioningArtifact takes a required ServiceActionAssociations list (len 1..50) of (ServiceActionId, ProductId, ProvisioningArtifactId) triples and answers 200 with FailedServiceActionAssociations; an entry that cannot be associated is reported per-entry with ErrorCode + ErrorMessage rather than failing the call. The recording shows AWS answering HTTP 200 with the per-entry ErrorMessage "Service action <serviceActionId> is already associated with product <productId> and provisioningArtifact <provisioningArtifactId>". Fixed text: "Service action ", " is already associated with product ", " and provisioningArtifact " — note AWS's camelCase "provisioningArtifact", not "provisioning artifact". Variable parts: the three ids, taken verbatim from the request entry. All three ids of the triple that was refused appear, because the association is keyed on all three.
Emulator: answers 200 with ErrorMessage "Service action <serviceActionId> is already associated with provisioning artifact <provisioningArtifactId>" — the product id is dropped and the last phrase is spelled "provisioning artifact". Replay: expected "Service action act-hay7zyadcw5xr is already associated with product prod-wdpeovajetgou and provisioningArtifact pa-rvsemhlntkbh7", got "Service action act-hay7zyadcw5xr is already associated with provisioning artifact pa-rvsemhlntkbh7" (the act-/prod-/pa- values are one run's ids; the requirement is the template, filled from the request entry).
Why: FailedServiceActionAssociations is the ONLY channel a batch caller has for a partial failure — the call itself is a 200. A client that reconciles the failed entries, or that surfaces the message to an operator, cannot tell WHICH product the clashing association belongs to, because one action can be associated with the same provisioning-artifact id across several products. Error text that drops a key component of the identity makes a per-entry failure unactionable.
Fix: the refusal message built by the shared association helper in the service's state module, which the batch handler forwards verbatim into FailedServiceActionAssociation.error_message — the message must name the product, the provisioning artifact and the action, in AWS's wording.
Traces: servicecatalog-service-action-batch-association#task#13 (BatchAssociateServiceActionWithProvisioningArtifact). Source: services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/src/ops/batch_associate_service_action_with_provisioning_artifact.rs lines 152-167 (refusal.message copied straight into error_message).

Cause 2 of 3: DeleteServiceAction refuses an in-use action with non-AWS message text.
AWS: Smithy: DeleteServiceAction takes a required Id and models InvalidParametersException | ResourceInUseException | ResourceNotFoundException, all HTTP 400. The recording shows AWS refusing the delete of a service action that still has provisioning-artifact associations with HTTP 400 and the message "Action <serviceActionId> still has associated ProvisioningArtifacts". Fixed text: "Action " + " still has associated ProvisioningArtifacts"; the single variable part is the Id from the request. The error type matched on replay, so only the message diverges.
Emulator: answers HTTP 400 with "Service action <serviceActionId> is associated with one or more provisioning artifacts" — different wording for the same error class. Replay: expected "Action act-hay7zyadcw5xr still has associated ProvisioningArtifacts", got "Service action act-hay7zyadcw5xr is associated with one or more provisioning artifacts".
Why: the message is part of the error contract. Clients and test suites that match on AWS's refusal text (and operators reading it) see text no AWS region ever produces, so error-path assertions written against AWS fail against the emulator even though the status and the error type are right.
Fix: the in-use refusal in the DeleteServiceAction handler / the state helper it calls — emit AWS's text for the ResourceInUseException class, with the action id as its only substituted value.
Traces: servicecatalog-service-action-batch-association#task#14 (DeleteServiceAction).

Cause 3 of 3: BatchDisassociateServiceActionFromProvisioningArtifact reports a NON-EXISTENT service action as merely not-associated.
AWS: Smithy: BatchDisassociateServiceActionFromProvisioningArtifact takes the same required triple list and answers 200 with FailedServiceActionAssociations. The recording shows that when the entry's ServiceActionId does not identify any service action in the account, AWS reports the per-entry ErrorMessage "Service action <serviceActionId> not found" — i.e. the entry is refused because the ACTION does not exist, which is checked before, and reported differently from, the absence of an association. Fixed text: "Service action " + " not found"; the variable part is the ServiceActionId from the request entry.
Emulator: answers 200 but reports "Service action <serviceActionId> is not associated with provisioning artifact <provisioningArtifactId>" — it skips the existence check entirely and classifies an unknown action as an absent association. Replay: expected "Service action act-zzzzzzzzzzzzz not found", got "Service action act-zzzzzzzzzzzzz is not associated with provisioning artifact pa-rvsemhlntkbh7".
Why: these are two different faults with two different remedies. A client that batch-disassociates and inspects the failed entries cannot distinguish "you named an action that does not exist" (a typo / a stale id, which retrying never fixes) from "that association was already gone" (benign, idempotent). Reconciliation loops treat the second as success and so silently swallow a bad id.
Fix: the per-entry refusal path for disassociation in the service's state module — resolve the service action first and refuse a missing one as not-found, keeping the not-associated refusal for an existing action that has no association with the given artifact; the batch handler then forwards whichever refusal applies.
Traces: servicecatalog-service-action-batch-association#task#18 (BatchDisassociateServiceActionFromProvisioningArtifact).

Related, not covering: the open issue 20261209T145314Z-servicecatalog-service-catalog-error-paths-skip-duplicate-in-use.md covers other Service Catalog error-path text (duplicate, in-use and page-size validation on the portfolio/product/provisioned-product surface) and owns the replay keys of those clusters; none of the three clusters above is owned by it or by any other open issue, and the service-action association surface is not among its causes.

## Evidence
Wire corpus replay of simparity-wire-aws-v1 against the emulator built from this checkout (435 steps, 383 passed, score 88%, emulator_up true). Three servicecatalog clusters below are net-new: each reports stub_path "" and owned_by [].

[mismatch] servicecatalog-service-action-batch-association#task#13 — BatchAssociateServiceActionWithProvisioningArtifact, status 200 expected and 200 received:
  $.FailedServiceActionAssociations[0].ErrorMessage: value_mismatch
    expected 'Service action act-hay7zyadcw5xr is already associated with product prod-wdpeovajetgou and provisioningArtifact pa-rvsemhlntkbh7'
    actual   'Service action act-hay7zyadcw5xr is already associated with provisioning artifact pa-rvsemhlntkbh7'
  (ProductId absent; "provisioningArtifact" rendered as "provisioning artifact".)

[mismatch] servicecatalog-service-action-batch-association#task#14 — DeleteServiceAction, status 400 expected and 400 received:
  $.Message: value_mismatch
    expected 'Action act-hay7zyadcw5xr still has associated ProvisioningArtifacts'
    actual   'Service action act-hay7zyadcw5xr is associated with one or more provisioning artifacts'

[mismatch] servicecatalog-service-action-batch-association#task#18 — BatchDisassociateServiceActionFromProvisioningArtifact, status 200 expected and 200 received:
  $.FailedServiceActionAssociations[0].ErrorMessage: value_mismatch
    expected 'Service action act-zzzzzzzzzzzzz not found'
    actual   'Service action act-zzzzzzzzzzzzz is not associated with provisioning artifact pa-rvsemhlntkbh7'
  (act-zzzzzzzzzzzzz is an id the fixture never created, so AWS refuses on existence, not on association.)

Model evidence (smithy_query query=operation, model_path=services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/smithy-model/com-amazonaws-servicecatalog-aws242servicecatalogservice.json):
  BatchAssociateServiceActionWithProvisioningArtifact / BatchDisassociateServiceActionFromProvisioningArtifact: input ServiceActionAssociations (required, len 1..50), output FailedServiceActionAssociations (len 0..50), error InvalidParametersException (client, HTTP 400).
  DeleteServiceAction: input Id (required, len 1..100, pattern ^[a-zA-Z0-9_\-]*$), IdempotencyToken (@idempotencyToken); errors InvalidParametersException | ResourceInUseException | ResourceNotFoundException, all client/HTTP 400.

Source evidence: services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/src/ops/batch_associate_service_action_with_provisioning_artifact.rs lines 152-167 — every per-entry failure is `refusal.message` from `state.associate_service_action_with_artifact(product_id, provisioning_artifact_id, service_action_id)`, so the three messages above are produced in the state module and reach the wire unmodified.

Note: the ids act-hay7zyadcw5xr, prod-wdpeovajetgou, pa-rvsemhlntkbh7 and act-zzzzzzzzzzzzz are one recording's values filling the message templates; they are not part of the requirement.

## Steps to Reproduce
1. git_clone() and boot the emulator built from the checkout (servicecatalog is bootstrapped: service-com-amazonaws-servicecatalog-aws242servicecatalogservice is in get_bootstrap_status().bootstrapped).
2. Set up the surface: CreateProduct (CLOUD_FORMATION_TEMPLATE with one provisioning artifact) and CreateServiceAction (SSM_AUTOMATION definition), noting the ProductId, ProvisioningArtifactId and ServiceActionId.
3. Cause 1: call BatchAssociateServiceActionWithProvisioningArtifact with that (ServiceActionId, ProductId, ProvisioningArtifactId) triple, then call it AGAIN with the same triple. The second call answers 200; read FailedServiceActionAssociations[0].ErrorMessage. AWS: 'Service action <actionId> is already associated with product <productId> and provisioningArtifact <artifactId>'. Emulator: the product id is missing and the phrase is 'provisioning artifact'.
4. Cause 2: with that association in place, call DeleteServiceAction(Id=<actionId>). Expect HTTP 400 and Message 'Action <actionId> still has associated ProvisioningArtifacts'; the emulator answers 'Service action <actionId> is associated with one or more provisioning artifacts'.
5. Cause 3: call BatchDisassociateServiceActionFromProvisioningArtifact with an entry whose ServiceActionId does not exist in the account (e.g. act-zzzzzzzzzzzzz) and a real ProductId/ProvisioningArtifactId. The call answers 200; read FailedServiceActionAssociations[0].ErrorMessage. AWS: 'Service action <actionId> not found'. Emulator: 'Service action <actionId> is not associated with provisioning artifact <artifactId>'.
6. Regression guard: an EXISTING action that simply has no association with the given artifact must keep producing the not-associated refusal; only a non-existent action becomes not-found.
7. Re-replay the wire fixture steps servicecatalog-service-action-batch-association#task#13, #task#14 and #task#18 to confirm the fix; all three must pass.
