Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cleanrooms__cloudformation.deploy-cfn-cleanrooms-analysis-template-round-trip-update-and-delete cleanrooms__cloudformation.deploy-cfn-cleanrooms-configured-table-association-round-trip-update-and-delete
Issue-Key: cleanrooms__cloudformation|ListTagsForResource|ValidationException
Issue-Finder-Service: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Trace-Services: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 39abbcd1be6cd93157b8bb0e4b4a85f765819659

# cleanrooms ListTagsForResource refuses membership-scoped child ARNs with a 100-character length constraint AWS does not enforce

> _Note: this issue was identified against the code base at commit `39abbcd1be6cd93157b8bb0e4b4a85f765819659`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
REOPENS 20261022T200707Z-cleanrooms-listtagsforresource-stub.md: its fix left the call refused.

This issue has ONE cause.

Cause 1 of 1: ListTagsForResource rejects every membership-scoped child resource ARN because the modeled 100-character cap on resourceArn is enforced as a hard input constraint.
  AWS: Smithy: ListTagsForResource is GET /tags/{resourceArn}; its required input member resourceArn targets CleanroomsArn with @length max 100 and pattern ^arn:aws:cleanrooms:[\w]{2}-[\w]{4,9}-[\d]:[\d]{12}:[\d\w/-]+$, and the operation declares ResourceNotFoundException (404) and ValidationException (400); the output member tags is required. Recorded behavior: AWS accepts ARNs LONGER than 100 characters for membership-scoped child resources and answers 200 with the resource's tag map. A Clean Rooms analysis template ARN (arn:aws:cleanrooms:<region>:<account>:membership/<36-char uuid>/analysistemplate/<36-char uuid>) and a configured table association ARN (.../membership/<uuid>/configuredtableassociation/<uuid>) are ~110-125 characters, and AWS returns their tags — including the aws:cloudformation:stack-name / stack-id / logical-id tags CloudFormation applies plus the template's own tags. The modeled cap is therefore not a service-enforced constraint for these ARNs; what AWS refuses with ValidationException is a malformed or unresolvable ARN, not a long one.
  Emulator: HTTP 400 ValidationException, "The following request parameter is invalid: Value '<resourceArn>' at 'resourceArn' failed to satisfy constraint: Member must have length less than or equal to 100." The refusal is produced by the framework's modeled-constraint validation BEFORE the handler runs (the handler in services/service-com-amazonaws-cleanrooms-awsbastioncontrolplaneservicelambda/src/ops/list_tags_for_resource.rs is implemented and never sees the request); the fixed text of the emulator's message is AWS-shaped, but the refusal itself is the defect — AWS answers 200 here.
  Why: tags of any membership-scoped child resource (analysis template, configured table association, privacy budget template, ID namespace association, protected job output) are unreadable. A client cannot verify or reconcile tags on resources it created, and a CloudFormation-managed Clean Rooms estate cannot be checked for the aws:cloudformation:* tags CFN stamps on every resource — every tag read on such a resource fails instead of returning a map.
  Fix: the input-validation stage for ListTagsForResource's resourceArn (the generated input schema named by LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA in src/ops/list_tags_for_resource.rs) must not enforce the stale 100-character cap on this member; ARN resolution is already the handler's job (st::resource_type_of_arn for a well-formed ARN naming no resource kind -> ValidationException, st::holds_resource_at_arn for an ARN holding no resource -> the tagging plane's not-found), so a long but resolvable ARN must reach the handler and come back 200 with its tags.
  Traces: cleanrooms__cloudformation.deploy-cfn-cleanrooms-analysis-template-round-trip-update-and-delete, cleanrooms__cloudformation.deploy-cfn-cleanrooms-configured-table-association-round-trip-update-and-delete.

## Evidence
Replay of the behavioral suite simparity-behavioral-aws-v1 against the emulator built and booted from this checkout. Both failures are the SAME refusal raised on a call the recording answers 200 to.

1) [error] cleanrooms__cloudformation.deploy-cfn-cleanrooms-analysis-template-round-trip-update-and-delete — after the stack deployed and GetAnalysisTemplate was verified, the check calls cr.list_tags_for_resource(resourceArn=tpl["arn"]) expecting the tag map {"sim2real": <stack>, "sim2real-analysis": <label>, "aws:cloudformation:stack-name": <stack>, "aws:cloudformation:stack-id": <stack id>, "aws:cloudformation:logical-id": "Analysis"} and gets:
  botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the ListTagsForResource operation: The following request parameter is invalid: Value 'arn:aws:cleanrooms:us-west-2:000000000000:membership/a25fb5c5-5ce5-4721-a5a3-67108ecde54a/analysistemplate/216aceaf-1b4d-4802-86a5-a012708323c1' at 'resourceArn' failed to satisfy constraint: Member must have length less than or equal to 100.

2) [error] cleanrooms__cloudformation.deploy-cfn-cleanrooms-configured-table-association-round-trip-update-and-delete — same refusal for the association ARN:
  botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the ListTagsForResource operation: The following request parameter is invalid: Value 'arn:aws:cleanrooms:us-west-2:000000000000:membership/a083e270-cf98-4c18-9367-9416802d87a6/configuredtableassociation/9a3a5b24-cbbb-4565-826d-9311bd581cea' at 'resourceArn' failed to satisfy constraint: Member must have length less than or equal to 100.

The region, account id and uuids above are this run's values; the requirement is that a well-formed, resolvable membership-scoped child ARN of any length is answered 200 with its tag map rather than refused on length.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite simparity-behavioral-aws-v1.
2. Create a collaboration and membership, then an analysis template in that membership (or deploy an AWS::CleanRooms::AnalysisTemplate / AWS::CleanRooms::ConfiguredTableAssociation via CloudFormation with tags).
3. Call cleanrooms ListTagsForResource (GET /tags/{resourceArn}) with the returned ARN, e.g. arn:aws:cleanrooms:<region>:<account>:membership/<uuid>/analysistemplate/<uuid> (>100 characters): AWS returns 200 with the resource's tags, the emulator returns 400 ValidationException naming the 100-character length constraint.
4. Re-replay cleanrooms__cloudformation.deploy-cfn-cleanrooms-analysis-template-round-trip-update-and-delete and cleanrooms__cloudformation.deploy-cfn-cleanrooms-configured-table-association-round-trip-update-and-delete.
