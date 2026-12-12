Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__transfer.deploy-transfer-as2-server-and-agreement-round-trip-and-delete
Issue-Key: cloudformation__transfer.deploy-transfer-as2-server-and-agreement-round-trip-and-delete|run#21|AssertionError|assert listed == [agreement_id], f"ListAgreements {listed!r} for {agreement_id!r}"
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.transfer#TransferService
Issue-Commit: 4684d15d6d3b5d41a8af578aa1599e233e8c3c8e

# AWS::Transfer::Agreement is never created in Transfer state: ListAgreements is empty and GetAtt AgreementId returns a CloudFormation-style name instead of an a-<17 hex> id

> _Note: this issue was identified against the code base at commit `4684d15d6d3b5d41a8af578aa1599e233e8c3c8e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAgreement

## Description
One net-new root cause (Cause 1 of 1), grounded in the failing check cloudformation__transfer.deploy-transfer-as2-server-and-agreement-round-trip-and-delete.

Cause 1 of 1: a stack-declared AWS::Transfer::Agreement reaches CREATE_COMPLETE without any agreement existing in Transfer, and the identifier CloudFormation publishes for it is a CloudFormation-minted resource name rather than a Transfer AgreementId. Failing check id: cloudformation__transfer.deploy-transfer-as2-server-and-agreement-round-trip-and-delete.

AWS: provisioning AWS::Transfer::Agreement calls Transfer CreateAgreement, whose output member AgreementId is REQUIRED and is constrained by the Transfer Smithy model to length exactly 19 with pattern ^a-([0-9a-f]{17})$ (Smithy: CreateAgreement input ServerId ^s-([0-9a-f]{17})$, LocalProfileId/PartnerProfileId ^p-([0-9a-f]{17})$, AccessRole ^arn:.*role/\S+$; output AgreementId ^a-([0-9a-f]{17})$). Because the agreement is real service state, the read paths see it: ListAgreements(ServerId=<the server's id>) — modelled output member Agreements is required and the operation is paginated on NextToken — lists exactly the agreements that exist under that server, so an agreement just created under it appears there with its AgreementId; DescribeAgreement(AgreementId, ServerId) returns the Agreement with Arn, ServerId, LocalProfileId, PartnerProfileId, AccessRole and BaseDirectory echoing what was created, and its tags are listable by that Arn. The resource's Ref is the composite 'AgreementId|ServerId' and Fn::GetAtt AgreementId / Arn carry the service-minted id and ARN. Only after the agreement is deleted does DescribeAgreement refuse, with ResourceNotFoundException and the message 'Unknown agreement' (fixed text; no request-supplied values in it).

Emulator: the stack reaches CREATE_COMPLETE and publishes outputs, but Transfer holds no agreement. The replay's read-back of the newly created agreement fails with 'AssertionError: ListAgreements [] for <agreement id>': ListAgreements(ServerId=<server minted by the same stack>) returns an empty Agreements list while the stack reports the agreement as created. The value the stack publishes as Fn::GetAtt AgreementId is a CloudFormation physical-resource name of the shape <stack-name>-<logical-id>-<12 hex> (the recorded run shows 'sim2real-cfnas2-1afae4f26237-Agreement-779A4891907F'; the stack name, logical id 'Agreement' and the suffix are per-run values, the SHAPE is the defect) — a string that can never satisfy the modelled AgreementId pattern ^a-([0-9a-f]{17})$ or its length of 19, so it is not usable as an AgreementId in any subsequent Transfer call. The same run's later steps (Ref must be 'AgreementId|ServerId', DescribeAgreement echoing the created properties, tags on the agreement Arn, and the post-update refusal ResourceNotFoundException / 'Unknown agreement') are unreachable behind this first divergence. Note that the server and both AS2 profiles in the same stack DO read back through ListServers/DescribeServer and DescribeProfile, so this is specific to the Agreement resource, not to the stack as a whole.

Why: a client that deploys an AS2 partnership by template and then drives Transfer with the stack's outputs is broken twice over. Its ListAgreements inventory of the server is empty, so any reconciliation concludes the agreement was never provisioned and tries to create it again; and the id it carries from Fn::GetAtt AgreementId (or from Ref, split on '|') is rejected by every Transfer API that validates AgreementId against ^a-([0-9a-f]{17})$, so DescribeAgreement, UpdateAgreement, DeleteAgreement and tagging by the published Arn all fail against a stack the emulator reported as CREATE_COMPLETE. Deletion/rollback paths are equally unverifiable, since nothing in Transfer state exists to remove.

Fix: the AWS::Transfer::Agreement resource provider in the CloudFormation resource-type registry/handler layer must create the agreement through Transfer's CreateAgreement path (so it lands in the same Transfer state ListAgreements/DescribeAgreement read), take the AgreementId the service mints as the resource's physical id, and derive Ref ('<AgreementId>|<ServerId>') and the GetAtt AgreementId/Arn attributes from it; the id minting must come from Transfer's agreement id generator (a-<17 lowercase hex>), not from CloudFormation's generic physical-name generator. The agreement's delete path must likewise remove it from Transfer state so a dropped resource answers DescribeAgreement with ResourceNotFoundException / 'Unknown agreement'.

Related but NOT covering this: the open issues 20261117T135333Z-cloudformation-iam-transfer-aws-transfer-user-is-never-created-in-transfer.md and 20261117T184012Z-cloudformation-transfer-2-net-new-causes-for-aws-transfer-user.md describe the same shape of defect for AWS::Transfer::User; neither names AWS::Transfer::Agreement, CreateAgreement or ListAgreements, and this check is not carried by either, so it is filed here as its own work item.

## Evidence
Failing check (verdict: mismatch): cloudformation__transfer.deploy-transfer-as2-server-and-agreement-round-trip-and-delete

Expected (real AWS): after the stack reaches CREATE_COMPLETE, ListAgreements(ServerId=<stack's ServerId>) lists exactly the stack's agreement, i.e. Agreements == [{AgreementId: 'a-<17 lowercase hex>', ...}]; Fn::GetAtt Agreement.AgreementId is that same a-<17 hex> id (Smithy: CreateAgreement output AgreementId, length 19, pattern ^a-([0-9a-f]{17})$); Ref Agreement == '<AgreementId>|<ServerId>'; DescribeAgreement(AgreementId, ServerId) returns Arn/ServerId/LocalProfileId/PartnerProfileId/AccessRole/BaseDirectory equal to the stack's outputs; after the update that drops the Agreement, DescribeAgreement is refused with code ResourceNotFoundException and message 'Unknown agreement' while DescribeServer still answers.

Actual (emulator): stack status CREATE_COMPLETE, outputs published, but
  AssertionError: ListAgreements [] for 'sim2real-cfnas2-1afae4f26237-Agreement-779A4891907F'
(raised at check line 337: assert listed == [agreement_id] over paginate(transfer, 'list_agreements', 'Agreements', ServerId=server_id)).
Two divergences are visible in that one line: (a) Agreements is [] for a server whose stack just created an agreement; (b) the published Fn::GetAtt AgreementId is 'sim2real-cfnas2-1afae4f26237-Agreement-779A4891907F' — a CloudFormation <stack>-<logical-id>-<12 hex> physical name (the stack name and hex suffix are per-run values; the shape is what diverges), 51 characters long and not matching ^a-([0-9a-f]{17})$.
The server and profiles from the same stack read back correctly (ListServers/DescribeServer/DescribeProfile assertions passed before this one), so the gap is specific to the Agreement resource.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite.
2. Replay the single check cloudformation__transfer.deploy-transfer-as2-server-and-agreement-round-trip-and-delete.
   Equivalent by hand:
   a. CreateStack with an AS2 estate: an AWS::Transfer::Server (Protocols AS2, VPC endpoint), two AWS::Transfer::Profile resources (LOCAL and PARTNER), an access role and bucket, plus an AWS::Transfer::Agreement whose ServerId/LocalProfileId/PartnerProfileId come from Fn::GetAtt on those resources, with BaseDirectory '/<bucket>/as2-inbox' and two tags. Export Outputs AgreementRef (Ref), AgreementId and AgreementArn (Fn::GetAtt).
   b. Wait for CREATE_COMPLETE, read the stack outputs.
   c. Call transfer ListAgreements(ServerId=<ServerId output>) and page it.
3. Observe Agreements == [] even though the stack reports the agreement created, and that the AgreementId output is '<stack>-Agreement-<12 hex>' rather than an a-<17 lowercase hex> id.
4. Follow-ups that cannot be reached until this is fixed: Ref must equal '<AgreementId>|<ServerId>'; DescribeAgreement(AgreementId, ServerId) must echo Arn/ServerId/LocalProfileId/PartnerProfileId/AccessRole/BaseDirectory; ListTagsForResource on the agreement Arn must return its two tags; after an UpdateStack that removes the Agreement, DescribeAgreement must be refused with ResourceNotFoundException / 'Unknown agreement' while DescribeServer still answers.
