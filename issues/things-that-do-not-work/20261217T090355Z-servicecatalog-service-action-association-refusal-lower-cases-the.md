Issue-Source: trace-sweep-divergence
Issue-Trace: servicecatalog-service-action-artifact-association
Issue-Step: task#13
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: servicecatalog-service-action-artifact-association
Issue-Shape-Id: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Key: servicecatalog|DisassociateServiceActionFromProvisioningArtifact|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Trace-Services: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Commit: e33768e7f8137b1a53394767b796b5d654444831

# servicecatalog service-action association refusal lower-cases the resource-kind words in its InvalidParametersException message

> _Note: this issue was identified against the code base at commit `e33768e7f8137b1a53394767b796b5d654444831`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DisassociateServiceActionFromProvisioningArtifact

## Description
Cause 1 of 1: the "service action is not associated" refusal that DisassociateServiceActionFromProvisioningArtifact serves for a (ServiceActionId, ProductId, ProvisioningArtifactId) triple that has no association is worded with lower-cased resource-kind words, so the message text does not match AWS's.

AWS: Smithy (servicecatalog DisassociateServiceActionFromProvisioningArtifact) takes ProductId, ProvisioningArtifactId and ServiceActionId (all required, Id, @length 1..100, @pattern ^[a-zA-Z0-9_\-]*$) and models InvalidParametersException (client, httpError 400) and ResourceNotFoundException (client, 400). The model does not state the message text, so the wording is recorded behavior only: for a triple with no association the recording shows 400 with the message "Service action <serviceActionId> is not associated with Product <productId> and ProvisioningArtifact <provisioningArtifactId>". Fixed text: "Service action ", " is not associated with Product " and " and ProvisioningArtifact " — note the capitalised "Product" and "ProvisioningArtifact". Variable parts: the three ids, taken verbatim from the request.

Emulator: the status (400) and the error type are right, but the message is rendered as "Service action <serviceActionId> is not associated with product <productId> and provisioningArtifact <provisioningArtifactId>" — "Product" lower-cased to "product" and "ProvisioningArtifact" lower-cased (member-style) to "provisioningArtifact".

Why: a client (or a test) that matches this refusal on its message text — the only thing distinguishing it from the other InvalidParametersException cases this operation serves, since they all share one error code and status — does not match, so the not-associated condition is misclassified as an unrelated parameter error. It also teaches callers the wrong message to expect from AWS.

Fix: the DisassociateServiceActionFromProvisioningArtifact handler's refusal path for a missing association must emit AWS's fixed text with the resource-kind words capitalised, interpolating the three ids from the request; the surrounding status and error code already match. The open issue 20261029T191224Z-servicecatalog-service-catalog-portfolio-and-product-operations-diverge-from.md covers portfolio/product error messages and does NOT carry this operation's replay key, so this one is net-new.

Traces: servicecatalog-service-action-artifact-association#task#13 (disassociate of a never-associated service action).

## Evidence
Fixture servicecatalog-service-action-artifact-association, step task#13, operation DisassociateServiceActionFromProvisioningArtifact, expected status 400 / actual status 400:
  $.Message: value_mismatch
    expected: 'Service action act-hay7zyadcw5xr is not associated with Product prod-wdpeovajetgou and ProvisioningArtifact pa-rvsemhlntkbh7'
    actual:   'Service action act-hay7zyadcw5xr is not associated with product prod-wdpeovajetgou and provisioningArtifact pa-rvsemhlntkbh7'

The act-/prod-/pa- ids are this recording's request values filling the template; the fixed text that must match AWS is "Service action <id> is not associated with Product <id> and ProvisioningArtifact <id>", with "Product" and "ProvisioningArtifact" capitalised exactly as shown.

Smithy cited: DisassociateServiceActionFromProvisioningArtifact inputs ProductId/ProvisioningArtifactId/ServiceActionId (required, Id, @length 1..100, @pattern ^[a-zA-Z0-9_\-]*$); errors InvalidParametersException (400), ResourceNotFoundException (400).

## Steps to Reproduce
1. Replay fixture servicecatalog-service-action-artifact-association against the emulator (replay_wire_corpus).
2. The fixture creates a service action, a product and a provisioning artifact, and at step task#13 calls DisassociateServiceActionFromProvisioningArtifact for a (ServiceActionId, ProductId, ProvisioningArtifactId) triple that is not associated.
3. Observe the 400 response's Message: the resource-kind words are 'product' and 'provisioningArtifact' instead of AWS's 'Product' and 'ProvisioningArtifact'.
