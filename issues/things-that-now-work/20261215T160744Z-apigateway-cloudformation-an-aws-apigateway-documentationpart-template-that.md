Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cloudformation.deploy-documentation-part-template-setting-read-only-id-rejected
Issue-Key: apigateway__cloudformation.deploy-documentation-part-template-setting-read-only-id-rejected|run#19|AssertionError|assert st == "ROLLBACK_COMPLETE", f"stack setting DocumentationPartId ended {st!r}: {rows!r}"
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 6a619d85a5c62e4447350e4820719477b7bd53de

# apigateway__cloudformation: an AWS::ApiGateway::DocumentationPart template that sets the read-only DocumentationPartId is accepted and the stack reaches CREATE_COMPLETE instead of failing the resource and rolling back

> _Note: this issue was identified against the code base at commit `6a619d85a5c62e4447350e4820719477b7bd53de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: the CloudFormation AWS::ApiGateway::DocumentationPart resource handler does not reject a template that sets DocumentationPartId, a read-only attribute of that resource type; the resource is created and the stack completes where AWS fails the resource and rolls the stack back.
Failing check id for this cause: apigateway__cloudformation.deploy-documentation-part-template-setting-read-only-id-rejected.

AWS: recorded behavior only — a CloudFormation resource schema is not described by any Smithy model (the apigateway model covers CreateDocumentationPart/GetDocumentationPart; DocumentationPart.id is output-only there, which is the same read-only contract). DocumentationPartId is a read-only attribute of AWS::ApiGateway::DocumentationPart: it is published for Fn::GetAtt (the control stack of this same check reads it successfully and the id matches ^[a-z0-9]{6}$) and must not be settable. CreateStack itself is ACCEPTED for a template that sets it; the refusal happens in the resource handler: the Doc resource goes CREATE_IN_PROGRESS -> CREATE_FAILED with a ResourceStatusReason carrying 'HandlerErrorCode: InvalidRequest' and naming the read-only property DocumentationPartId ('HandlerErrorCode: InvalidRequest' and the property name are the fixed parts; the surrounding sentence frames them), the stack rolls back to ROLLBACK_COMPLETE, the sibling Api resource that had reached CREATE_COMPLETE is taken back to DELETE_COMPLETE, the rolled-back stack publishes NO Outputs, and GetRestApi on the rolled-back API's physical id answers NotFoundException 'Invalid API identifier specified <account>:<api id>' ('Invalid API identifier specified ' is fixed text; the account and api id come from the request).
Emulator: the same stack reaches CREATE_COMPLETE — 'AssertionError: stack setting DocumentationPartId ended \'CREATE_COMPLETE\'' — with the Doc resource's recorded events going CREATE_IN_PROGRESS -> 'Resource creation Initiated' -> CREATE_COMPLETE and the stack event trail ending in CREATE_COMPLETE. The read-only property is silently ignored (or honoured) instead of refused, so the whole rollback contract the check grades afterwards (Doc CREATE_FAILED with HandlerErrorCode: InvalidRequest, Api taken to DELETE_COMPLETE, no Outputs on the rolled-back stack, NotFoundException from GetRestApi on the rolled-back api id) is never reached and remains unverified on the emulator.
Why: a template author who mistakenly sets a read-only identifier gets a stack that reports success while the deployed documentation part does not carry the id they asked for, and the stack's state diverges from what the template says. The read-only classification is also what makes drift detection and resource import correct, so accepting the property makes an invalid template indistinguishable from a valid one.
Fix: the CloudFormation AWS::ApiGateway::DocumentationPart resource handler's property validation — classify DocumentationPartId as read-only and fail the resource with HandlerErrorCode: InvalidRequest naming that property, letting the stack's normal rollback path delete the already-created sibling resources and suppress Outputs.
Traces: apigateway__cloudformation.deploy-documentation-part-template-setting-read-only-id-rejected.

## Evidence
Behavioral suite: '### apigateway__cloudformation' 47/51 (92%); [mismatch] apigateway__cloudformation.deploy-documentation-part-template-setting-read-only-id-rejected, check line 112 — 'AssertionError: stack setting DocumentationPartId ended \'CREATE_COMPLETE\': [(\'<stack>\', \'CREATE_IN_PROGRESS\', \'User Initiated\'), (\'Api\', \'CREATE_IN_PROGRESS\', None), (\'Api\', \'CREATE_IN_PROGRESS\', \'Resource creation Initiated\'), (\'Api\', \'CREATE_COMPLETE\', None), (\'Doc\', \'CREATE_IN_PROGRESS\', None), (\'Doc\', \'CREATE_IN_PROGRESS\', \'Resource creation Initiated\'), (\'Doc\', \'CREATE_COMPLETE\', None), (\'<stack>\', \'CREATE_COMPLETE\', None)]'. Expected ROLLBACK_COMPLETE with the Doc resource CREATE_FAILED. Not marked 'ALREADY FILED' or 'OWNED by'.

The control leg of the same check passed: the identical template WITHOUT DocumentationPartId reached CREATE_COMPLETE, Ref of the RestApi was a 10-char api id, Fn::GetAtt ['Doc','DocumentationPartId'] was a 6-char part id, and GetDocumentationPart read back location.type 'API' with the template's properties — so the resource type works and only the read-only-property refusal is missing.

Stack names, api ids and part ids are per-run values; the requirement is the CREATE_FAILED verdict with 'HandlerErrorCode: InvalidRequest' naming DocumentationPartId and the resulting ROLLBACK_COMPLETE.

## Steps to Reproduce
1. git_clone(), then run_behavioral_suite().
2. CreateStack with a template whose Resources are an AWS::ApiGateway::RestApi ('Api', REGIONAL) and an AWS::ApiGateway::DocumentationPart ('Doc') with Properties {RestApiId: {Ref: Api}, Location: {Type: API}, Properties: '{"description": "<text>"}'} and Outputs {ApiId: {Ref: Api}, PartAttr: {Fn::GetAtt: [Doc, DocumentationPartId]}} — this control stack reaches CREATE_COMPLETE on both AWS and the emulator.
3. CreateStack the same template with the extra Doc property DocumentationPartId: '<any id>'.
4. Poll DescribeStacks: the emulator ends CREATE_COMPLETE with Doc CREATE_COMPLETE. Expected: Doc CREATE_FAILED whose reason carries 'HandlerErrorCode: InvalidRequest' and names DocumentationPartId, stack ROLLBACK_COMPLETE, Api taken to DELETE_COMPLETE, no Outputs, and GetRestApi on the rolled-back api id answering NotFoundException 'Invalid API identifier specified <account>:<api>'.
