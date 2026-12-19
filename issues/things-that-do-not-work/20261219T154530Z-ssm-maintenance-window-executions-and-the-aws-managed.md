Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-maintenance-window-execution-cancelled-while-running
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-maintenance-window-execution-cancelled-while-running ssm-catalog-list-documents
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|DescribeMaintenanceWindowExecutions|2xx->2xx|$.WindowExecutions[*].StatusDetails
Issue-Key: ssm|DescribeMaintenanceWindowExecutions|2xx->2xx|$.WindowExecutions[*].WindowExecutionId
Issue-Key: ssm|DescribeMaintenanceWindowExecutions|2xx->2xx|$.WindowExecutions
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallDistributorPackageOnAzure"].CloudProviders[*]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallDistributorPackageOnGcp"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallDistributorPackageOnGcp-VerifyInstallation"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallSSMAgentOnAzure"].CloudProviders[*]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallSSMAgentOnGCP"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallSSMAgentOnGCP-ApplyOSPolicy"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallSSMAgentOnGCP-SetupAndActivation"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallSSMAgentOnGCP-VerifyVMStatus"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSConformancePacks-SecurityAndGovernanceBestPracticesforAIMLSupportingInfrastructure"].DocumentVersion
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSConformancePacks-SecurityAndGovernanceBestPracticesforAmazonBedrock"].DocumentVersion
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSConformancePacks-SecurityAndGovernanceBestPracticesforAmazonSageMakerAI"].DocumentVersion
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSConformancePacks-SecurityAndGovernanceBestPracticesforSelfHostedAIML"].DocumentVersion
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-AWS-Managed-Microsoft-AD"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-AWS-Managed-Microsoft-AD-Existing-VPC"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-AWS-VPC"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-AmazonEKS"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-AmazonEKS-Existing-VPC"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-Microsoft-AD-Extend-OnPrem"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-Microsoft-AD-Extend-OnPrem-Existing-VPC"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-Microsoft-AD-SelfManaged"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-Microsoft-AD-SelfManaged-Existing-VPC"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-Microsoft-Exchange"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-Microsoft-IIS"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-Microsoft-IIS-Existing-VPC"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-Microsoft-RdGateway"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-Microsoft-RdGateway-Domain-Joined"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-Microsoft-RdGateway-Existing-VPC"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSRefactorSpaces-CreateResources"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSSupport-CollectEKSLinuxNodeStatistics"].DocumentVersion
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSSupport-TroubleshootMSKClusterConnection"].DocumentVersion
Issue-Related: 20261114T164648Z-ssm-2-net-new-causes-sendautomationsignal-stopstep-precondition.md
Issue-Related: 20261125T060148Z-ssm-seeded-patch-and-document-reference-catalogs-are.md
Issue-Related: 20261216T152251Z-ssm-reference-catalogs-are-synthesized-so-patch-inventory.md
Issue-Related: 20261219T095403Z-ssm-association-document-and-parameter-reads-serve-bodies.md
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: a21b051c1de14de3855045ef93d9836f72d1a3fc

# SSM maintenance-window executions and the AWS-managed document catalog do not reproduce recorded AWS state

> _Note: this issue was identified against the code base at commit `a21b051c1de14de3855045ef93d9836f72d1a3fc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeMaintenanceWindowExecutions

## Description
3 net-new causes sharing one fault: the state SSM serves back is generated by the emulator rather than tracking what AWS records — a maintenance-window execution's lifecycle is not driven by the window's schedule or by cancellation, and the AWS-managed document catalog is synthesized instead of carrying the real catalog's metadata. Each cause is independent and must be closed separately.

Cause 1 of 3 — cancelling a running maintenance-window execution leaves it SUCCESS (fixture ssm-maintenance-window-execution-cancelled-while-running, step task#8).
AWS: Smithy: MaintenanceWindowExecution.Status targets MaintenanceWindowExecutionStatus, whose values include CANCELLING and CANCELLED, and MaintenanceWindowExecution.StatusDetails (@length 0..250) is documented as "The details explaining the status". Recorded behavior: a window execution that is cancelled while running settles at Status 'CANCELLED' with StatusDetails 'The orchestration has been cancelled.' — that sentence is fixed text, not a per-run value.
Emulator: the same execution is reported Status 'SUCCESS' with StatusDetails absent; the poll fails because 'SUCCESS' is in the step's fail_on set after 28 attempts.
Why: a client that cancels a window execution is told the orchestration completed successfully, so it records the window's tasks as having run when AWS would have reported them cancelled — the cancel request has no observable effect on served state.
Fix: the maintenance-window execution state machine behind StopMaintenanceWindowExecution / DescribeMaintenanceWindowExecutions — a cancel must move the execution through CANCELLING to CANCELLED and set StatusDetails, instead of letting it settle at SUCCESS.

Cause 2 of 3 — a triggered maintenance window produces no window execution within the recorded budget (fixture ssm-maintenance-window-execution-cancelled-while-running, step setup#6).
AWS: Smithy: DescribeMaintenanceWindowExecutions.WindowExecutions returns MaintenanceWindowExecution entries, each with WindowId and WindowExecutionId; the operation models no client error. Recorded behavior: once the window has fired, DescribeMaintenanceWindowExecutions for that WindowId lists one execution carrying that WindowId and a generated WindowExecutionId.
Emulator: 200 with WindowExecutions: [] for the whole poll — 0 items after 37 attempts, capped at 180 s.
Why: a client waiting for its window to start can never observe the execution AWS creates, so every maintenance-window flow that begins by discovering its WindowExecutionId stalls. (The WindowExecutionId value itself is a generated per-run id and is not a requirement; the requirement is that one execution for the window is listed.)
Fix: the maintenance-window scheduler/state that creates a window execution when a window fires, and the DescribeMaintenanceWindowExecutions read over it.

Cause 3 of 3 — ListDocuments serves a synthesized AWS-managed document catalog (fixture ssm-catalog-list-documents, step task#1).
AWS: recorded behavior only — ListDocuments returns the AWS-owned documents with the catalog's own per-document metadata: distinct CreatedDate timestamps per document (each document has its own fixed creation date, e.g. AWS-ApplyChefRecipes and AWS-ApplyPatchBaseline do not share one), DocumentFormat 'YAML' for the many YAML-authored runbooks, document-specific SchemaVersion (AWS-ApplyPatchBaseline is '1.2', not '2.2'), and the Categories, TargetType, CloudProviders, PlatformTypes, Author, Description, DocumentType and ReviewStatus members that DocumentIdentifier models. The catalog's membership is also fixed — documents such as AWS-ConfigureS3BucketPublicAccessBlock, AWS-InstallDistributorPackageOnGcp and the AWS-InstallSSMAgentOnGCP* family are present.
Emulator: every AWS-owned document is reported with the same single CreatedDate constant (1451606400) and DocumentFormat 'JSON'; Categories and TargetType are omitted entirely; several documents carry the wrong SchemaVersion or DocumentType, and some documents are absent from the catalog altogether.
Why: a client that selects or filters AWS-managed documents by format, category, target type, schema version or creation date — or that simply expects a given AWS runbook to exist — gets answers derived from a placeholder catalog, so document discovery and any automation keyed on these fields behaves differently than on AWS. The constant CreatedDate is not a per-run timestamp; each AWS document's creation date is a stable catalog fact.
Fix: the AWS-managed document catalog seed that backs ListDocuments (and the DocumentIdentifier projection that drops Categories/TargetType).

Related but NOT covering these: open issues 20261216T152251Z-ssm-reference-catalogs-are-synthesized-so-patch-inventory.md and 20261219T095403Z-ssm-aws-managed-catalogs-served-by-the-emulator.md describe the same family of catalog faults; the replay reports this ListDocuments cluster as unowned by any open issue.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (493 fixtures, 2874 steps, 93.4%), 3 unowned divergence clusters, service=ssm, stub_path empty, owned_by empty.

- DescribeMaintenanceWindowExecutions, ssm-maintenance-window-execution-cancelled-while-running#task#8: $.WindowExecutions[0].Status expected 'CANCELLED', got 'SUCCESS' (poll: 'SUCCESS' is in fail_on after 28 attempts); $.WindowExecutions[0].StatusDetails expected 'The orchestration has been cancelled.', got missing.
- DescribeMaintenanceWindowExecutions, ssm-maintenance-window-execution-cancelled-while-running#setup#6: expected {'WindowExecutions': [{WindowExecutionId: <shaped-not-asserted>, WindowId: <the window>}]}, got {'WindowExecutions': []}; poll: 0 items, not 1, after 37 attempts, capped at 180 s.
- ListDocuments, ssm-catalog-list-documents#task#1: 200 vs 200 but hundreds of member mismatches on the AWS-owned catalog, e.g. AWS-AddOpsItemDedupStringToEventBridgeRule.DocumentFormat expected 'YAML' got 'JSON'; AWS-ApplyChefRecipes.CreatedDate expected 1583276574.685 got 1451606400; AWS-ApplyDSCMofs.CreatedDate expected 1540919130.126 got 1451606400; AWS-ApplyPatchBaseline.SchemaVersion expected '1.2' got '2.2'; AWS-ArchiveEBSVolumeSnapshots.Categories expected ['InstanceManagement'] got missing; AWS-ArchiveEBSVolumeSnapshots.TargetType expected '/AWS::EC2::Volume' got missing; AWS-InstallAmazonECSAgent.DocumentType and .SchemaVersion mismatched; whole entries (AWS-ConfigureS3BucketPublicAccessBlock, AWS-InstallDistributorPackageOnGcp, AWS-InstallSSMAgentOnGCP and its sub-documents) absent from the emulator's catalog.

(The recorded WindowExecutionId and WindowId values are generated per run and are not requirements; the requirements are that one execution is listed for the window and that its Status/StatusDetails follow the cancel.)

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Representative: fixture ssm-maintenance-window-execution-cancelled-while-running, step task#8 — DescribeMaintenanceWindowExecutions reports the cancelled execution as SUCCESS with no StatusDetails instead of CANCELLED / 'The orchestration has been cancelled.'
4. Replay the other bundled causes listed in trace_ids:
   - ssm-maintenance-window-execution-cancelled-while-running#setup#6 — DescribeMaintenanceWindowExecutions must list one execution for the window instead of staying empty for the 180 s poll.
   - ssm-catalog-list-documents#task#1 — ListDocuments must return the recorded AWS-managed catalog's per-document CreatedDate, DocumentFormat, SchemaVersion, Categories, TargetType and membership.
5. All three clusters must pass before this issue is closed.
