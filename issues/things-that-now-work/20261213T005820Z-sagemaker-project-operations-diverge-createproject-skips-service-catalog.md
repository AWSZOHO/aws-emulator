Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-create-project-invalid-product-error
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-create-project-invalid-product-error sagemaker-create-project-invalid-service-catalog-product sagemaker-project-error-paths sagemaker-project-s3-template-lifecycle
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|CreateProject|4xx->2xx|$.__type
Issue-Key: sagemaker|CreateProject|4xx->2xx|$.message
Issue-Key: sagemaker|CreateProject|4xx->2xx|status
Issue-Key: sagemaker|DescribeProject|2xx->2xx|$.TemplateProviderDetails[*].CfnTemplateProviderDetail.StackDetail.Id
Issue-Key: sagemaker|DescribeProject|2xx->2xx|$.TemplateProviderDetails[*].CfnTemplateProviderDetail.StackDetail.Name
Issue-Key: sagemaker|DescribeProject|2xx->2xx|$.TemplateProviderDetails[*].CfnTemplateProviderDetail.StackDetail.StatusMessage
Issue-Key: sagemaker|DescribeProject|2xx->2xx|$
Issue-Key: sagemaker|DescribeProject|2xx->2xx|$.ProjectStatus
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 463efd2bd0c6e5178c289af27f6eb5bb6819360a

# SageMaker Project operations diverge: CreateProject skips Service Catalog product validation, stack detail and delete status wrong

> _Note: this issue was identified against the code base at commit `463efd2bd0c6e5178c289af27f6eb5bb6819360a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProject

## Description
Three net-new root causes in the emulator's SageMaker Project surface (create-time validation, the CloudFormation template-provider projection, and the delete transition). All three are sagemaker and none is claimed by an existing open issue: the related open issues 20261210T034307Z-sagemaker-stop-and-delete-transitions-leave-the-resource.md (other resource types) and 20261212T205511Z-sagemaker-listprojects-stub.md (ListProjects) do NOT cover these clusters — the replay reports them unowned.

Cause 1 of 3: CreateProject accepts a ServiceCatalogProvisioningDetails.ProductId that does not exist.
AWS: CreateProject provisions the named Service Catalog product; ServiceCatalogProvisioningDetails.ProductId is a required member (Smithy: CreateProject.ServiceCatalogProvisioningDetails -> ServiceCatalogProvisioningDetails.ProductId, required, @length 1..100, @pattern ^[a-zA-Z0-9_\-]*$, doc "The ID of the product to provision"). The modeled error list for CreateProject carries only ResourceLimitExceeded, so for an unresolvable product the requirement is the recorded wire response: HTTP 400 with error code ValidationException (JSON body member __type) and message "Product <ProductId> does not exist or access was denied". Fixed text of that message is "Product " ... " does not exist or access was denied"; the only variable part is the ProductId copied from the request (the recording happens to carry prod-0000000000000 — that value is not part of the requirement).
Emulator: returns HTTP 200 and creates the project. The response body carries no __type and no message, i.e. the request is accepted outright.
Why: a client that mistypes or lacks access to a Service Catalog product is told the project was created. Error handling that keys on ValidationException never runs, the client proceeds to DescribeProject/wait on a project that in AWS would never have existed, and a provisioning misconfiguration is silently masked instead of surfaced at create time.
Fix: CreateProject's handler validation — resolve ServiceCatalogProvisioningDetails.ProductId against Service Catalog state before minting the project and refuse with the 400 ValidationException above when it does not resolve.
Traces: sagemaker-create-project-invalid-product-error#task#1 (also sagemaker-create-project-invalid-service-catalog-product#task#1, sagemaker-project-error-paths#task#1).

Cause 2 of 3: DescribeProject's TemplateProviderDetails[].CfnTemplateProviderDetail.StackDetail projects an emulator-shaped stack name and a raw CloudFormation status.
AWS: Smithy: DescribeProject.TemplateProviderDetails -> CfnTemplateProviderDetail.StackDetail -> CfnStackDetail with Name (@length 1..128, @pattern ^[A-Za-z][A-Za-z0-9-]{0,127}$, "The name of the CloudFormation stack"), Id (@pattern ^arn:aws[a-z\-]*:cloudformation:...:stack/[a-zA-Z][a-zA-Z0-9-]{0,127}/.*$) and required StatusMessage ("A human-readable message about the stack's current status"). The model does not fix the naming or the status vocabulary, so recorded behavior only: AWS names the provisioned stack "SP-<accountId>-<ProjectId>-<TemplateName>" (fixed text "SP-", then the account id, the project's ProjectId and the template provider's TemplateName, all taken from state/request), and reports StatusMessage in the project lifecycle vocabulary of ProjectStatus (Smithy enum ProjectStatus: Pending, CreateInProgress, CreateCompleted, ... DeleteCompleted) — "CreateCompleted" once the template's stack is provisioned. StackDetail.Id is the CloudFormation stack ARN for that same stack, so its stack-name segment is the SP-prefixed name.
Emulator: StackDetail.Name is "sagemaker-<ProjectId>-<TemplateName>" (recorded run: sagemaker-p-5b68a4604040-handle-stack) and StackDetail.StatusMessage is the raw CloudFormation status token "CREATE_COMPLETE" instead of "CreateCompleted"; StackDetail.Id consequently embeds the sagemaker- prefixed stack name.
Why: a client that locates or describes the project's provisioned stack by the name/ARN SageMaker reports (DescribeStacks, tag or name conventions keyed on the SP- prefix) looks up a stack name AWS never uses, and a client branching on StatusMessage against the project-status vocabulary never matches the CloudFormation-style token.
Fix: the DescribeProject serializer/projection for CfnStackDetail (and the project state that records the provisioned stack's name) — mint the stack name with the SP-<accountId>-<ProjectId>-<TemplateName> form, derive Id from it, and map the stack's status into the ProjectStatus wording.
Traces: sagemaker-project-s3-template-lifecycle#task#4.

Cause 3 of 3: DeleteProject does not transition the project, so DescribeProject keeps reporting the created project forever.
AWS: Smithy: DeleteProject (input ProjectName required, output Unit, error ConflictException) and DescribeProject.ProjectStatus (required, enum ProjectStatus including DeleteInProgress and DeleteCompleted). After a successful DeleteProject the project moves to DeleteInProgress and then to the terminal DeleteCompleted, and the template provider's StackDetail.StatusMessage follows to "DeleteCompleted" (recorded behavior for the stack message wording).
Emulator: after DeleteProject returns, DescribeProject still answers HTTP 200 with ProjectStatus "CreateCompleted" and StackDetail.StatusMessage "CREATE_COMPLETE"; the replay's poll for DeleteCompleted ran out at the 180s cap with the status never leaving CreateCompleted.
Why: any client that deletes a project and waits for DeleteCompleted (the documented terminal delete state) waits forever, and a client that re-creates the project under the same name sees the stale, still-created project instead of a clean slate.
Fix: DeleteProject's handler and the project state it mutates — record the delete transition (DeleteInProgress -> DeleteCompleted) and propagate it to the DescribeProject projection, including the template provider's StackDetail status.
Traces: sagemaker-project-s3-template-lifecycle#task#8.

## Evidence
Replay of trace set simparity-wire-aws-v1 (196 fixtures, 1715 steps, 79 divergence clusters; these three clusters carry an empty stub_path and an empty owned_by).

Cause 1 — cluster service=sagemaker|CreateProject|status=400->200, fixture sagemaker-create-project-invalid-product-error step task#1 (affected_count 3: sagemaker-create-project-invalid-product-error#task#1, sagemaker-create-project-invalid-service-catalog-product#task#1, sagemaker-project-error-paths#task#1):
  expected status 400, actual status 200
  $.__type: missing (expected 'ValidationException', got None)
  $.message: missing (expected 'Product prod-0000000000000 does not exist or access was denied', got None)

Cause 2 — cluster service=sagemaker|DescribeProject|status=200->200, fixture sagemaker-project-s3-template-lifecycle step task#4:
  $.TemplateProviderDetails[0].CfnTemplateProviderDetail.StackDetail.Name: value_mismatch (expected 'SP-000000000000-p-5b68a4604040-handle-stack', got 'sagemaker-p-5b68a4604040-handle-stack')
  $.TemplateProviderDetails[0].CfnTemplateProviderDetail.StackDetail.StatusMessage: value_mismatch (expected 'CreateCompleted', got 'CREATE_COMPLETE')
  $.TemplateProviderDetails[0].CfnTemplateProviderDetail.StackDetail.Id: value_mismatch (the emulator's stack ARN embeds the sagemaker- prefixed stack name)

Cause 3 — cluster service=sagemaker|DescribeProject|status=200->200, fixture sagemaker-project-s3-template-lifecycle step task#8:
  $.ProjectStatus: value_mismatch (expected 'DeleteCompleted', got 'CreateCompleted')
  $.ProjectStatus poll: '$: poll capped at 180s' — status never left CreateCompleted after the project was deleted
  $.TemplateProviderDetails[0].CfnTemplateProviderDetail.StackDetail.StatusMessage: value_mismatch (expected 'DeleteCompleted', got 'CREATE_COMPLETE')

Smithy model consulted: services/service-com-amazonaws-sagemaker-sagemaker/smithy-model — CreateProject (input ServiceCatalogProvisioningDetails, errors [ResourceLimitExceeded]), DescribeProject (output ProjectStatus required enum, TemplateProviderDetails), DeleteProject (errors [ConflictException]), shapes ProjectStatus, CfnStackDetail, CfnTemplateProviderDetail, ServiceCatalogProvisioningDetails.

## Steps to Reproduce
Cause 1: replay fixture sagemaker-create-project-invalid-product-error, step task#1 — call CreateProject with ServiceCatalogProvisioningDetails.ProductId set to a product id that does not exist in Service Catalog. Expect HTTP 400 with __type 'ValidationException' and message 'Product <ProductId> does not exist or access was denied'; the emulator answers HTTP 200 and creates the project. Same cluster: sagemaker-create-project-invalid-service-catalog-product#task#1, sagemaker-project-error-paths#task#1.

Cause 2: replay fixture sagemaker-project-s3-template-lifecycle, step task#4 — CreateProject with a TemplateProviders entry pointing at an S3 CloudFormation template, then DescribeProject. Inspect TemplateProviderDetails[0].CfnTemplateProviderDetail.StackDetail: Name should be SP-<accountId>-<ProjectId>-<TemplateName> and StatusMessage should be 'CreateCompleted'; the emulator returns 'sagemaker-<ProjectId>-<TemplateName>' and 'CREATE_COMPLETE'.

Cause 3: replay fixture sagemaker-project-s3-template-lifecycle, step task#8 — after the project is created, call DeleteProject and then poll DescribeProject for ProjectStatus 'DeleteCompleted'. The emulator keeps answering ProjectStatus 'CreateCompleted' (and StackDetail.StatusMessage 'CREATE_COMPLETE') until the 180s poll cap.
