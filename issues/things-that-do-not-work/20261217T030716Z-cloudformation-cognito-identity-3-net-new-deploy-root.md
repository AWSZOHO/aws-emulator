Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__cognito-identity.deploy-identity-pool-getatt-name-is-service-set-and-template-name-ignored cloudformation__cognito-identity.deploy-role-attachment-id-is-service-set-and-colliding-template-id-rejected cloudformation__cognito-identity.deploy-identity-pool-name-off-pattern-rejected
Issue-Key: cloudformation__cognito-identity.deploy-identity-pool-getatt-name-is-service-set-and-template-name-ignored|run#16|AssertionError|assert got == want, f"named pool GetAtt Name/name/guest/tags {got!r}, expected {want!r}"
Issue-Key: cloudformation__cognito-identity.deploy-role-attachment-id-is-service-set-and-colliding-template-id-rejected|run#17|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: cloudformation__cognito-identity.deploy-identity-pool-name-off-pattern-rejected|run#12|AssertionError|assert got == want, f"the refused pool's handler reason is {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Commit: 3788fd3a40633bb321950c4849a397654842048a

# cloudformation__cognito-identity: 3 net-new deploy root causes — template IdentityPoolTags dropped, a free IdentityPoolRoleAttachment Id fails the create, and the resource failure reason omits the service suffix

> _Note: this issue was identified against the code base at commit `3788fd3a40633bb321950c4849a397654842048a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
This issue bundles 3 net-new root causes, all in CloudFormation's provisioning of AWS::Cognito::IdentityPool / AWS::Cognito::IdentityPoolRoleAttachment resources. Each cause is numbered and carries its own failing check ids; all three must be closed before submitting.

Cause 1 of 3: the template's IdentityPoolTags property is dropped when the pool resource is created.
AWS: AWS::Cognito::IdentityPool carries an IdentityPoolTags property that is passed to CreateIdentityPool (Smithy: CreateIdentityPool input member IdentityPoolTags, target IdentityPoolTagsType, a map; DescribeIdentityPool output returns the same member). After the stack creates, DescribeIdentityPool on the pool reports the union of the tags the template declared and the tags CloudFormation propagates to the resource (the stack-level tag plus aws:cloudformation:logical-id / :stack-id / :stack-name).
Emulator: only the propagated CloudFormation tags and the stack tag come back; every tag key the template's IdentityPoolTags declared is absent from DescribeIdentityPool's IdentityPoolTags. In the replay the pool declared one template tag and DescribeIdentityPool returned only aws:cloudformation:logical-id, aws:cloudformation:stack-id, aws:cloudformation:stack-name and the propagated stack tag — the template-declared key was missing entirely. (The tag keys/values and the stack id in the replay are per-run values; the requirement is that every template-declared tag key is present with the value the template gave it.)
Why: a client that tags identity pools through its template to drive cost allocation, ABAC on cognito-identity:ResourceTag, or resource discovery finds the pool untagged, so tag-conditioned policies deny and tag-based lookups return nothing.
Fix: the CloudFormation resource provider for AWS::Cognito::IdentityPool — its property mapping must forward IdentityPoolTags into the CreateIdentityPool call and merge, not replace, the propagated stack tags.
Traces: cloudformation__cognito-identity.deploy-identity-pool-getatt-name-is-service-set-and-template-name-ignored.

Cause 2 of 3: an AWS::Cognito::IdentityPoolRoleAttachment whose template sets an Id that names nothing fails to create, rolling the stack back.
AWS: the attachment's physical/GetAtt Id is service-set — it is always the id of the pool named by IdentityPoolId. An Id the template supplies that does not name an existing attachment is accepted: the stack reaches CREATE_COMPLETE, Ref and Fn::GetAtt Id both report the pool id, and GetIdentityPoolRoles reports the roles the template set. Only an Id that collides with an attachment another stack already holds fails that resource, and then with a reason naming the colliding id (recorded behavior only; the Smithy model has no CloudFormation binding).
Emulator: with a non-colliding Id in the template the Attachment resource goes CREATE_FAILED and the stack ends ROLLBACK_COMPLETE (replay event rows: Pool CREATE_COMPLETE, GuestRole CREATE_COMPLETE, Attachment CREATE_FAILED, then DELETE_COMPLETE of all three and ROLLBACK_COMPLETE), so the pool and role are destroyed and the check never reaches the collision case.
Why: any template that carries an Id on its role attachment — the common shape produced by exporting or hand-writing a stack — cannot be deployed at all against the emulator; the whole stack rolls back instead of creating the pool.
Fix: the CloudFormation resource provider for AWS::Cognito::IdentityPoolRoleAttachment — Id must be treated as service-set (ignored on create, reported from the pool id) and rejected only when it collides with an existing attachment.
Traces: cloudformation__cognito-identity.deploy-role-attachment-id-is-service-set-and-colliding-template-id-rejected.

Cause 3 of 3: a resource failure's ResourceStatusReason omits the service/status/request-id suffix AWS appends.
AWS: when the underlying service refuses a resource's create, the DescribeStackEvents ResourceStatusReason is the service's own error message followed by the SDK's call context. For an identity pool whose name violates the modeled pattern the reason is, in fixed text: "1 validation error detected: Value '<identityPoolName>' at 'identityPoolName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\w\s+=,.@-]+ (Service: CognitoIdentity, Status Code: 400, Request ID: <request id>) (SDK Attempt Count: <n>)". The variable parts are the offending name taken from the request, the request id and the attempt count; the fixed parts are the validation sentence, the pattern (Smithy: CreateIdentityPool.IdentityPoolName @pattern [\w\s+=,.@-]+) and the entire " (Service: CognitoIdentity, Status Code: 400, Request ID: ...) (SDK Attempt Count: ...)" suffix.
Emulator: the reason stops after the pattern — "...Member must satisfy regular expression pattern: [\w\s+=,.@-]+" — with no Service/Status Code/Request ID/SDK Attempt Count suffix. The error code reported alongside it (InvalidRequest) matches.
Why: tooling that parses stack-event reasons to recover the failing service, HTTP status or request id (for support escalation or retry classification) finds none of them, and reason comparisons against AWS fail.
Fix: the CloudFormation stack-event recorder — the resource-failure reason must wrap the downstream service error with its service name, status code, request id and attempt count.
Traces: cloudformation__cognito-identity.deploy-identity-pool-name-off-pattern-rejected.

## Evidence
Replay of simparity-behavioral-aws-v1 (390/435 passed; cloudformation__cognito-identity 1/4):
- [mismatch] deploy-identity-pool-getatt-name-is-service-set-and-template-name-ignored: "named pool GetAtt Name/name/guest/tags" — got tags {aws:cloudformation:logical-id, aws:cloudformation:stack-id, aws:cloudformation:stack-name, <stack tag>}, expected the same plus the template-declared IdentityPoolTags key. GetAtt Name, the held name and AllowUnauthenticatedIdentities all matched.
- [mismatch] deploy-role-attachment-id-is-service-set-and-colliding-template-id-rejected: AssertionError "stack with a free template Id ended 'ROLLBACK_COMPLETE': [('Pool','CREATE_COMPLETE'), ('GuestRole','CREATE_COMPLETE'), ('Attachment','CREATE_FAILED'), ('Attachment','DELETE_COMPLETE'), ('GuestRole','DELETE_COMPLETE'), ('Pool','DELETE_COMPLETE'), (<stack>,'ROLLBACK_COMPLETE')]"; expected CREATE_COMPLETE. The control stack with no Id in the template passed.
- [mismatch] deploy-identity-pool-name-off-pattern-rejected: handler reason was ("1 validation error detected: Value '<name>' at 'identityPoolName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\w\\s+=,.@-]+", 'InvalidRequest'), expected the same message with " (Service: CognitoIdentity, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" appended.
Smithy (com.amazonaws.cognitoidentity): CreateIdentityPool.IdentityPoolName @pattern [\w\s+=,.@-]+; CreateIdentityPool/DescribeIdentityPool carry IdentityPoolTags. CloudFormation resource semantics are recorded behavior only.

## Steps to Reproduce
1. Replay cloudformation__cognito-identity.deploy-identity-pool-getatt-name-is-service-set-and-template-name-ignored: deploy a stack with an AWS::Cognito::IdentityPool whose Properties set IdentityPoolName and IdentityPoolTags, then call DescribeIdentityPool on the Ref and compare IdentityPoolTags.
2. Replay cloudformation__cognito-identity.deploy-role-attachment-id-is-service-set-and-colliding-template-id-rejected: deploy a stack whose AWS::Cognito::IdentityPoolRoleAttachment Properties include an Id that names no existing attachment; the stack must reach CREATE_COMPLETE and Fn::GetAtt Id must be the pool id.
3. Replay cloudformation__cognito-identity.deploy-identity-pool-name-off-pattern-rejected: deploy an AWS::Cognito::IdentityPool with an IdentityPoolName containing a character outside [\w\s+=,.@-], then read the Attachment/Pool CREATE_FAILED event's ResourceStatusReason.
