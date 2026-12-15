Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__cloudformation.deploy-cfn-acme-endpoint-authorization-behavior-replacement-rejected
Issue-Key: acm__cloudformation.deploy-cfn-acme-endpoint-authorization-behavior-replacement-rejected|run#24|AssertionError|assert (change["Action"], change["Replacement"]) == ("Modify", "True"), (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 12692c06ef0fa50321a50f93f8ac8ab8060a7be7

# ACM CloudFormation: a change to the create-only AuthorizationBehavior of AWS::CertificateManager::AcmeEndpoint is planned as an in-place Modify instead of a replacement

> _Note: this issue was identified against the code base at commit `12692c06ef0fa50321a50f93f8ac8ab8060a7be7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChangeSet

## Description
Cause 1 of 1: CloudFormation's change set for AWS::CertificateManager::AcmeEndpoint classifies a change to the resource's create-only `AuthorizationBehavior` property as an in-place modification rather than a replacement.

AWS: recorded behavior only (this is a CloudFormation resource-schema property, not a Smithy member; the ACM model's AcmeEndpoint carries AuthorizationBehavior and Contact, and CreateAcmeEndpoint is the only call that can set AuthorizationBehavior). For a live AcmeEndpoint whose AuthorizationBehavior changes in the template, DescribeChangeSet reports the resource change with Action='Modify' and Replacement='True', and its Details carry exactly one Properties target, `AuthorizationBehavior`, with Target.RequiresRecreation='Always'. The mutable neighbour proves the contrast: a `Contact` change is reported Action='Modify', Replacement='False', with the single Properties target `Contact` and RequiresRecreation='Never'. Executing the AuthorizationBehavior change set therefore re-creates the endpoint, and when the new value is outside the AuthorizationBehavior enum the replacement fails on the same refusal a direct CreateAcmeEndpoint returns (HTTP 400, error code ValidationException, handler error code InvalidRequest), the stack reaches UPDATE_ROLLBACK_COMPLETE and the original endpoint survives untouched with the same physical id, Status ACTIVE and its original AuthorizationBehavior/Contact.

Emulator: the same change set is planned as Action='Modify' with Replacement='False', i.e. the emulator treats AuthorizationBehavior as a mutable, update-in-place property. Because the plan never calls for a re-create, none of the downstream behaviour can occur: no CreateAcmeEndpoint is attempted during execution, so the out-of-enum value is never refused by the service, the endpoint is never reported UPDATE_FAILED with the handler reason naming CreateAcmeEndpoint / 400 / ValidationException / InvalidRequest, and the stack does not roll back.

Why: a client that previews a change set before executing it is told a create-only property will be edited in place. It will execute an update AWS would classify as a replacement — so it is not warned that the endpoint ARN will change (or, for a value the service refuses, that the stack will roll back), and any downstream consumer keyed on the plan's Replacement flag or on the Details' RequiresRecreation value draws the wrong conclusion. In this emulator the illegal value is additionally accepted silently, so state the service would never hold is written.

Fix: the AWS::CertificateManager::AcmeEndpoint resource provider's property schema and the change-set classifier that derives Replacement / Details[].Target.RequiresRecreation from it — AuthorizationBehavior must be create-only (RequiresRecreation 'Always', Replacement 'True'); and the replacement's create action must surface CreateAcmeEndpoint's own ValidationException refusal as the resource's UPDATE_FAILED reason so the stack rolls back with the original endpoint intact.

Traces: acm__cloudformation.deploy-cfn-acme-endpoint-authorization-behavior-replacement-rejected

## Evidence
acm__cloudformation.deploy-cfn-acme-endpoint-authorization-behavior-replacement-rejected, at the point where the template's AuthorizationBehavior is changed to a value outside its enum:

  assert (change["Action"], change["Replacement"]) == ("Modify", "True")
  AssertionError: an AuthorizationBehavior change was planned as Action='Modify' Replacement='False'

Expected: Action='Modify', Replacement='True', and _property_targets(change) == {'AuthorizationBehavior': 'Always'}.
Actual: Action='Modify', Replacement='False'.

The control case in the same check passes: a Contact-only change is planned Action='Modify' Replacement='False' with targets {'Contact': 'Never'} and executes to UPDATE_COMPLETE on the same physical id, so the classifier is reachable and simply has AuthorizationBehavior on the wrong side of it. A direct CreateAcmeEndpoint with the out-of-enum value is correctly refused ('ValidationException', with the enum refusal message) and leaves no endpoint behind, which is why the only divergence is the plan's replacement classification and everything the plan's execution would have produced.

## Steps to Reproduce
1. CreateStack with a single AWS::CertificateManager::AcmeEndpoint whose AuthorizationBehavior is PRE_APPROVED and Contact is NOT_REQUIRED; wait for CREATE_COMPLETE and note the resource's PhysicalResourceId (an acme-endpoint ARN).
2. CreateChangeSet for the same stack with Contact changed to REQUIRED, then DescribeChangeSet: Action='Modify', Replacement='False', Details Properties target {'Contact': 'Never'} — this part matches AWS.
3. Execute it (UPDATE_COMPLETE, same physical id), then CreateChangeSet with AuthorizationBehavior changed to a value outside the AcmeEndpoint AuthorizationBehavior enum and DescribeChangeSet again.
4. AWS reports Action='Modify', Replacement='True' with Details Properties target {'AuthorizationBehavior': 'Always'}; the emulator reports Replacement='False' with no AuthorizationBehavior recreation target.
5. Execute that change set: AWS fails the endpoint's update once (UPDATE_FAILED whose reason names CreateAcmeEndpoint, HTTP 400, ValidationException and handler code InvalidRequest), rolls the stack back to UPDATE_ROLLBACK_COMPLETE without deleting the original endpoint, and DescribeAcmeEndpoint still reads Status=ACTIVE, AuthorizationBehavior=PRE_APPROVED, Contact=REQUIRED with the unchanged EndpointUrl.
