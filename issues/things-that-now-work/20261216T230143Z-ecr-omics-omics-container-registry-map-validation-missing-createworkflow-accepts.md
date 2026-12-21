Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__omics.create-workflow-map-destination-outside-ecr-rejected ecr__omics.create-workflow-version-with-only-a-container-registry-map-rejected
Issue-Key: ecr__omics.create-workflow-map-destination-outside-ecr-rejected|_refused#13|AssertionError|raise AssertionError(f"the request was expected to be refused but was accepted: {answer!r}")
Issue-Key: ecr__omics.create-workflow-version-with-only-a-container-registry-map-rejected|_refusal#13|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.omics#Omics
Issue-Trace-Services: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.omics#Omics
Issue-Commit: 8835da7893412b2914409d308a74c9408138da0f

# omics container-registry-map validation missing: CreateWorkflow accepts a non-ECR destination image and CreateWorkflowVersion accepts a map with no definition source

> _Note: this issue was identified against the code base at commit `8835da7893412b2914409d308a74c9408138da0f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWorkflow

## Description
HealthOmics request validation around containerRegistryMap is absent: two request classes AWS refuses with 400 ValidationException are accepted with HTTP 201 and a created resource. Two causes.

Cause 1 of 2: CreateWorkflow accepts an image mapping whose destinationImage is not a private ECR URI.
AWS: Smithy: CreateWorkflow (POST /workflow, success code 201) takes containerRegistryMap targeting ContainerRegistryMap and models ValidationException with httpError 400. A destinationImage must be a private-ECR image URI; a public-registry URI is refused with HTTP 400, error code ValidationException and the message "Invalid ECR URI format for destination image in <sourceImage> mapping: '<destinationImage>'. Destination image must be in the format: '<account-id>.dkr.ecr.<region>.amazonaws.com/<repository>[:<tag>][@<digest-algorithm>:<digest>]'". Fixed text: "Invalid ECR URI format for destination image in ", " mapping: ", ". Destination image must be in the format: " and the literal format template "<account-id>.dkr.ecr.<region>.amazonaws.com/<repository>[:<tag>][@<digest-algorithm>:<digest>]" (that template is literal placeholder text, not values from the request). Variable parts: the mapping's sourceImage and the rejected destinationImage, both taken from the request. Nothing is created.
Emulator: answers HTTP 201 and creates the workflow (status CREATING, an id and arn are issued) for a mapping whose destinationImage is a public registry image URI; no error is raised at all.
Why: a client that mistypes or pastes a public image URI into imageMappings gets a workflow the real service would never have created; the mis-specified mapping only surfaces much later (or never), and the client's ValidationException handling never runs. Resources also leak, since the refused request is supposed to create nothing.
Fix: CreateWorkflow input validation (the containerRegistryMap validation path of the operation's handler) - validate each imageMappings[].destinationImage against the private-ECR URI form and raise ValidationException (400) with the message above before any workflow state is written.
Traces: ecr__omics.create-workflow-map-destination-outside-ecr-rejected.

Cause 2 of 2: CreateWorkflowVersion accepts a version that carries only a containerRegistryMap and no definition source.
AWS: Smithy: CreateWorkflowVersion (POST /workflow/{workflowId}/version, success code 201) declares the mutually optional definition sources definitionZip, definitionUri and definitionRepository alongside containerRegistryMap, and models ValidationException with httpError 400. A request providing a containerRegistryMap but none of those definition sources is refused with HTTP 400, code ValidationException and the message "A definition source is required. Provide either a definition URI, definition ZIP, or definition repository, and try again." - the entire message is fixed text for this error class, with no variable parts. No version is created or listed.
Emulator: answers HTTP 201, returns an arn/workflowId/versionName with status CREATING, and creates the version.
Why: a caller that omits the definition believes a usable workflow version exists; the version can never run, and code paths that depend on the refusal (retry with a definition attached) never execute. ListWorkflowVersions then reports a version AWS would not have.
Fix: CreateWorkflowVersion input validation - require at least one definition source (definitionZip, definitionUri or definitionRepository) and raise ValidationException (400) with that fixed message before creating version state.
Traces: ecr__omics.create-workflow-version-with-only-a-container-registry-map-rejected.

Neither cause is covered by the open issue 20261209T095419Z-omics-validation-and-not-found-paths-accept-invalid.md, which concerns ListReadSets/StartReferenceImportJob/TagResource/ListShares/ListReferenceStores and not the workflow-creation operations.

## Evidence
Cause 1: CreateWorkflow with containerRegistryMap={"imageMappings":[{"sourceImage":"public.ecr.aws/amazonlinux/amazonlinux:2023-minimal","destinationImage":"public.ecr.aws/amazonlinux/amazonlinux:2023-minimal"}]}. Expected: HTTP 400, ("ValidationException", "Invalid ECR URI format for destination image in public.ecr.aws/amazonlinux/amazonlinux:2023-minimal mapping: 'public.ecr.aws/amazonlinux/amazonlinux:2023-minimal'. Destination image must be in the format: '<account-id>.dkr.ecr.<region>.amazonaws.com/<repository>[:<tag>][@<digest-algorithm>:<digest>]'"). Actual: HTTP 201 with a created workflow body ({'id': ..., 'arn': 'arn:aws:omics:<region>:<account>:workflow/<id>', 'status': 'CREATING', 'uuid': ...}); harness reports "the request was expected to be refused but was accepted".

Cause 2: CreateWorkflowVersion(workflowId=<active workflow>, versionName=<name>, containerRegistryMap=<valid ECR map>, requestId=<token>) with no definitionZip/definitionUri/definitionRepository. Expected: HTTP 400, ("ValidationException", "A definition source is required. Provide either a definition URI, definition ZIP, or definition repository, and try again."). Actual: HTTP 201 with {'arn': 'arn:aws:omics:<region>:<account>:workflow/<id>/version/<versionName>', 'workflowId': <id>, 'versionName': <name>, 'status': 'CREATING', 'uuid': ...}; harness reports "expected the call to be refused, but it succeeded".

## Steps to Reproduce
1. Replay check ecr__omics.create-workflow-map-destination-outside-ecr-rejected: create an ECR repository, CreateWorkflow once with a destinationImage inside that repository (control, must reach ACTIVE), then CreateWorkflow with destinationImage set to the public source image - the emulator answers 201 instead of 400 ValidationException, and ListWorkflows(name=...) shows the leaked workflow.
2. Replay check ecr__omics.create-workflow-version-with-only-a-container-registry-map-rejected: create a workflow with a definitionZip and wait for ACTIVE, then call CreateWorkflowVersion with only containerRegistryMap and requestId - the emulator answers 201 instead of 400 ValidationException, and the version appears in ListWorkflowVersions.
