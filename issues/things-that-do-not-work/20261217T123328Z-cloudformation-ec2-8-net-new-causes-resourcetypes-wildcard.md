Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ec2.deploy-ec2-resource-types-service-wildcard-rejected cloudformation__ec2.deploy-ec2-vpc-security-group-nonexistent-source-group-rolls-back-vpc-rejected cloudformation__ec2.deploy-launch-template-unknown-property-rejected-by-validation-unless-disabled cloudformation__ec2.deploy-second-subnet-route-table-association-for-one-subnet-takes-it-over cloudformation__ec2.deploy-subnet-route-table-association-across-vpcs-rejected-and-rolled-back cloudformation__ec2.deploy-vpc-source-ip-deny-rejects-direct-call-not-stack-provisioning cloudformation__ec2.deploy-wait-condition-withholds-a-security-group-until-its-presigned-url-is-signaled cloudformation__ec2.drift-flags-an-equal-but-not-identical-ipv6-ingress-source
Issue-Key: cloudformation__ec2.deploy-ec2-resource-types-service-wildcard-rejected|_expect_error#14|AssertionError|raise AssertionError(f"expected {code} but the call succeeded: {result!r}")
Issue-Key: cloudformation__ec2.deploy-ec2-vpc-security-group-nonexistent-source-group-rolls-back-vpc-rejected|run#22|AssertionError|assert status == "ROLLBACK_COMPLETE", f"stack naming a missing source group ended {status!r}"
Issue-Key: cloudformation__ec2.deploy-launch-template-unknown-property-rejected-by-validation-unless-disabled|run#19|AssertionError|assert findings == [(_LOGICAL, _TYPE, "PROPERTY_VALIDATION", "FAILED", "FAIL",
Issue-Key: cloudformation__ec2.deploy-second-subnet-route-table-association-for-one-subnet-takes-it-over|run#15|AssertionError|assert (status, rows) == (
Issue-Key: cloudformation__ec2.deploy-subnet-route-table-association-across-vpcs-rejected-and-rolled-back|run#26|AssertionError|assert got == want, f"handler code and EC2 refusal read {got!r}, expected {want!r}"
Issue-Key: cloudformation__ec2.deploy-vpc-source-ip-deny-rejects-direct-call-not-stack-provisioning|run#23|AssertionError|assert parts is not None, f"direct CreateVpc refusal: unexpected message {message!r}"
Issue-Key: cloudformation__ec2.deploy-wait-condition-withholds-a-security-group-until-its-presigned-url-is-signaled|run#21|AssertionError|assert bucket == f"cloudformation-waitcondition-{ctx.region}", (
Issue-Key: cloudformation__ec2.drift-flags-an-equal-but-not-identical-ipv6-ingress-source|run#25|AssertionError|assert summary == ("DETECTION_COMPLETE", "DRIFTED", 1), f"detection summary {summary!r}"
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ec2#AmazonEC2
Issue-Commit: bc483ce7861669408562360f07004edd83f75a05

# CloudFormation/EC2: 8 net-new causes — ResourceTypes wildcard accepted, rollback failures, missing template validation, route-table association semantics, EC2 refusal wording, wait-condition URL and ingress drift

> _Note: this issue was identified against the code base at commit `bc483ce7861669408562360f07004edd83f75a05`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Eight net-new root causes on CloudFormation's EC2 surface, each grounded in a failing behavioral check of this suite. All eight must be closed before submitting.

Cause 1 of 8: CreateStack accepts a service wildcard in ResourceTypes.
AWS: ResourceTypes entries must be full type names; a wildcard is refused with ValidationError whose message is exactly `Resource type values containing wildcards (e.g., 'AWS::S3::*') are not supported. Please specify the full resource type (e.g., 'AWS::S3::Bucket').` and no stack is created (DescribeStacks then answers `Stack with id <name> does not exist`).
Emulator: CreateStack with ResourceTypes=["AWS::EC2::*"] succeeds and returns a StackId.
Why: a deployment scoped by a wildcard silently gains permission to create every type of that service, which is exactly what the refusal exists to prevent.
Fix: ResourceTypes validation in the CreateStack handler.
Traces: cloudformation__ec2.deploy-ec2-resource-types-service-wildcard-rejected

Cause 2 of 8: a stack naming a nonexistent source security group ends ROLLBACK_FAILED instead of ROLLBACK_COMPLETE.
AWS: the SecurityGroup create fails, the rollback deletes what was built and the stack settles ROLLBACK_COMPLETE.
Emulator: the stack ends `ROLLBACK_FAILED`, leaving the stack unusable.
Why: a client must delete and recreate (or call ContinueUpdateRollback) after a plain create failure that AWS rolls back cleanly.
Fix: the rollback path of the EC2 security-group/VPC provisioners (delete of partially created resources).
Traces: cloudformation__ec2.deploy-ec2-vpc-security-group-nonexistent-source-group-rolls-back-vpc-rejected

Cause 3 of 8: template validation does not flag an unknown property on AWS::EC2::LaunchTemplate.
AWS: with validation enabled, CreateStack reports a property-validation error for a property the resource schema does not declare; with validation disabled the error is deferred to provisioning.
Emulator: the validated create reports no validation errors at all (`[]`).
Why: typos in template properties are accepted, and the "disable validation" switch has no observable effect.
Fix: schema-based property validation for EC2 resource types in the create/change-set path.
Traces: cloudformation__ec2.deploy-launch-template-unknown-property-rejected-by-validation-unless-disabled

Cause 4 of 8: a second SubnetRouteTableAssociation for the same subnet fails instead of taking the subnet over.
AWS: associating a second route table with a subnet replaces the existing association; the stack reaches CREATE_COMPLETE with both logical resources CREATE_COMPLETE.
Emulator: the stack ends `ROLLBACK_COMPLETE` with rows [('Association1','CREATE_COMPLETE'), ('Association2','CREATE_FAILED'), ('Association2','DELETE_COMPLETE'), ('Association1','DELETE_COMPLETE')].
Why: templates that re-point a subnet's route table cannot deploy.
Fix: AssociateRouteTable semantics in EC2 state (replace the subnet's current association) and the AWS::EC2::SubnetRouteTableAssociation provisioner.
Traces: cloudformation__ec2.deploy-second-subnet-route-table-association-for-one-subnet-takes-it-over

Cause 5 of 8: an EC2 refusal surfaced in a resource status reason uses the legacy SDK rendering and the wrong handler code.
AWS: the CREATE_FAILED reason renders the service error as `<message> (Service: Ec2, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)` and the HandlerErrorCode for a cross-VPC association is GeneralServiceException. The message's fixed text here is "route table <route-table-id> and subnet <subnet-id> belong to different networks", with the ids taken from the request.
Emulator: the reason is `... (Service: Ec2; Status Code: 400; Error Code: InvalidParameterValue; Request ID: <id>; Proxy: null)` and the handler code is InvalidRequest.
Why: clients and tools that parse the handler error code or the service-error tail to classify a failure get a different classification than AWS gives.
Fix: the service-error-to-ResourceStatusReason formatter and the handler-error-code mapping used by the EC2 resource provisioners.
Traces: cloudformation__ec2.deploy-subnet-route-table-association-across-vpcs-rejected-and-rolled-back

Cause 6 of 8: an EC2 UnauthorizedOperation message omits the authorization-details tail.
AWS: the denial message ends with ` Go to <url> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <authorization-id>. Encoded authorization failure message: <encoded>` after the "User: <arn> is not authorized to perform: ec2:CreateVpc with an explicit deny in an identity-based policy" sentence.
Emulator: the message stops at `... with an explicit deny in an identity-based policy` — no url, authorization id or encoded failure message.
Why: a client cannot decode the authorization failure (sts decode-authorization-message) or follow the documented diagnosis path.
Fix: the EC2 authorization-denial message serializer.
Traces: cloudformation__ec2.deploy-vpc-source-ip-deny-rejects-direct-call-not-stack-provisioning

Cause 7 of 8: the WaitConditionHandle presigned URL is not a cloudformation-waitcondition bucket URL.
AWS: the handle's Ref is a presigned S3 URL whose bucket is `cloudformation-waitcondition-<region>`.
Emulator: the URL's bucket segment is the URL-encoded stack ARN (`arn%3Aaws%3Acloudformation%3A<region>%3A<account>%3Astack`).
Why: anything that parses the handle URL (cfn-signal, the documented curl form, bucket-scoped policies) does not recognise it.
Fix: WaitConditionHandle URL minting in the AWS::CloudFormation::WaitConditionHandle provisioner.
Traces: cloudformation__ec2.deploy-wait-condition-withholds-a-security-group-until-its-presigned-url-is-signaled

Cause 8 of 8: drift detection reports IN_SYNC for an equal-but-not-identical IPv6 ingress source.
AWS: an ingress rule whose IPv6 source is written differently than the live value is reported as MODIFIED, with the property difference listed; the detection summary is not IN_SYNC.
Emulator: the summary is `('DETECTION_COMPLETE', 'IN_SYNC', 0)` — no drifted resources.
Why: real configuration drift is invisible to a client auditing a stack.
Fix: drift comparison for AWS::EC2::SecurityGroup ingress rules (normalisation must not erase a difference AWS reports).
Traces: cloudformation__ec2.drift-flags-an-equal-but-not-identical-ipv6-ingress-source

## Evidence
Failing checks under the suite's `### cloudformation__ec2` heading, none marked ALREADY FILED or OWNED:
1. `AssertionError: expected ValidationError but the call succeeded: 'arn:aws:cloudformation:<region>:<account>:stack/<name>/<id>'` (expected message: "Resource type values containing wildcards (e.g., 'AWS::S3::*') are not supported. Please specify the full resource type (e.g., 'AWS::S3::Bucket').").
2. `AssertionError: stack naming a missing source group ended 'ROLLBACK_FAILED'`.
3. `AssertionError: the validated create's validation errors were []`.
4. `AssertionError: the two-association stack ended 'ROLLBACK_COMPLETE' with association events [('Association1','CREATE_COMPLETE'), ('Association2','CREATE_FAILED'), ('Association2','DELETE_COMPLETE'), ('Association1','DELETE_COMPLETE')]`.
5. `AssertionError: handler code and EC2 refusal read ('InvalidRequest', 'route table <route-table-id> and subnet <subnet-id> belong to different networks (Service: Ec2; Status Code: 400; Error Code: InvalidParameterValue; Request ID: <id>; Proxy: null)'), expected ('GeneralServiceException', 'route table <route-table-id> and subnet <subnet-id> belong to different networks (Service: Ec2, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)')`.
6. `AssertionError: direct CreateVpc refusal: unexpected message 'You are not authorized to perform this operation. User: arn:aws:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: ec2:CreateVpc with an explicit deny in an identity-based policy'` (the check requires the GetRequestAuthorizationDetails / Encoded authorization failure message tail).
7. `AssertionError: handle URL bucket 'arn%3Aaws%3Acloudformation%3A<region>%3A<account>%3Astack', expected cloudformation-waitcondition-<region>`.
8. `AssertionError: detection summary ('DETECTION_COMPLETE', 'IN_SYNC', 0)`.
Stack names, account ids, resource ids and request ids are per-run values; the fixed text and classifications are the requirement.

## Steps to Reproduce
Boot the emulator and replay the suite. Individually:
1. CreateStack with ResourceTypes=["AWS::EC2::*"] -> expect ValidationError and no stack.
2. CreateStack with a SecurityGroup ingress naming a nonexistent SourceSecurityGroupId -> expect ROLLBACK_COMPLETE.
3. CreateStack (validation enabled) with an undeclared property on AWS::EC2::LaunchTemplate -> expect a property-validation error.
4. CreateStack with two AWS::EC2::SubnetRouteTableAssociation resources for the same subnet -> expect CREATE_COMPLETE.
5. CreateStack associating a route table with a subnet in another VPC -> expect HandlerErrorCode GeneralServiceException and the '(Service: Ec2, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)' tail.
6. Call CreateVpc directly under a role denied by a source-IP condition -> expect the authorization-id / encoded-authorization-failure tail.
7. Deploy a stack with AWS::CloudFormation::WaitConditionHandle and read its Ref -> expect a cloudformation-waitcondition-<region> presigned URL.
8. Change a security group's IPv6 ingress source out of band to an equal-but-differently-written value, then DetectStackDrift -> expect MODIFIED, not IN_SYNC.
