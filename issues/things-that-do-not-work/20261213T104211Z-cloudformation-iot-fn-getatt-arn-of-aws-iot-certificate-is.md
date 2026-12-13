Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__iot.deploy-iot-thing-principal-attachment-second-thing-for-exclusive-certificate-rejected
Issue-Key: iot|ListPrincipalThingsV2|ResourceNotFoundException
Issue-Finder-Service: com.amazonaws.iot#AWSIotService
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.iot#AWSIotService
Issue-Commit: b3e2943444b657bb99430454546d82ec36537829

# Fn::GetAtt Arn of AWS::IoT::Certificate is a bogus ARN (generated stack-resource name, resource segment 'certificate/'), so IoT refuses it as a principal

> _Note: this issue was identified against the code base at commit `b3e2943444b657bb99430454546d82ec36537829`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: the `Arn` attribute CloudFormation exposes for an `AWS::IoT::Certificate` resource is not an IoT certificate ARN, so every IoT call that takes that ARN as a principal is refused. Failing check: cloudformation__iot.deploy-iot-thing-principal-attachment-second-thing-for-exclusive-certificate-rejected.

AWS: an IoT certificate ARN is `arn:<partition>:iot:<region>:<account>:cert/<certificateId>` — the resource segment is `cert`, and `<certificateId>` is the IoT-minted certificate id. Smithy (com-amazonaws-iot-awsiotservice): DescribeCertificate.certificateId is @length(min 64, max 64) with @pattern `^(0x)?[a-fA-F0-9]+$`, i.e. the 64-character lowercase-hex SHA-256 of the certificate; that same id is the ARN's resource part. `Fn::GetAtt [<logical id>, "Arn"]` on AWS::IoT::Certificate resolves to exactly that ARN, and ListPrincipalThingsV2 (`GET /principals/things-v2`, `principal` required, carried in the `x-amzn-principal` header) accepts it and returns one principalThingObjects entry per attached thing (thingName + thingPrincipalType). AttachThingPrincipal/AttachPolicy/ListThingPrincipalsV2 take the same ARN form.

Emulator: the GetAtt-resolved value (surfaced here through the stack Output `KeyArn`) is `arn:aws:iot:<region>:<account>:certificate/<generated-stack-resource-name>` — two divergences in one value: (a) the resource segment is `certificate/` instead of `cert/`, and (b) the resource id is the CloudFormation-generated resource name (of the form `<stack-name>-<logical-id>-<suffix>`, e.g. `sim2real-tpa2-ok-d1f783bf7eb7-Key-0128762350CD`) instead of the 64-hex certificate id. Passing that ARN to ListPrincipalThingsV2 is then refused with HTTP 404 and error code `ResourceNotFoundException`, message `Failed to list things for principal <principal> because the principal does not exist in your account` — fixed text `Failed to list things for principal ` ... ` because the principal does not exist in your account`, with `<principal>` being the ARN copied from the request. The stack's own AWS::IoT::ThingPrincipalAttachment resources reached CREATE_COMPLETE with that same ARN, so the attachments exist in the emulator's state but are unreachable through the published ARN.

This is the ARN-shaped face of the already-open issue 20261111T111216Z-cloudformation-iot-aws-iot-certificate-physical-resource-id-is-a.md (the physical resource id / Ref being a generated name); that issue carries only the DescribeStackResources check's replay key and does not cover the `Arn` attribute, the `certificate/` vs `cert/` segment, or the IoT-side refusal. Fixing the physical resource id alone will still leave the ARN wrong if the serializer keeps emitting the `certificate/` segment.

Why: a template that wires a certificate into IoT the documented way — `{"Fn::GetAtt": ["Key", "Arn"]}` as the `Principal` of AWS::IoT::ThingPrincipalAttachment / PolicyPrincipalAttachment, or exported as a stack Output for an operator or another stack — hands clients an ARN that identifies nothing. Every subsequent principal lookup (ListPrincipalThingsV2, ListThingPrincipalsV2, DetachThingPrincipal, AttachPolicy) 404s on a certificate the stack really did create, so device onboarding and any teardown keyed off that ARN cannot proceed, and the negative case this check exercises (a second thing bond on an EXCLUSIVE_THING certificate) can never be reached.

Fix: the AWS::IoT::Certificate resource handler in the CloudFormation provisioner and its attribute resolver — resolve the `Arn` attribute to the ARN of the IoT-minted certificate, with the `cert/` resource segment and the 64-hex certificateId as the resource part, rather than synthesizing one from the generated stack-resource name; and have IoT's principal resolution accept that canonical certificate ARN.

Traces: cloudformation__iot.deploy-iot-thing-principal-attachment-second-thing-for-exclusive-certificate-rejected.

## Evidence
Expected: ListPrincipalThingsV2(principal=<KeyArn from stack output>) returns the two things the stack attached — [(<first thing>, 'NON_EXCLUSIVE_THING'), (<second thing>, 'NON_EXCLUSIVE_THING')] — because KeyArn is the certificate's ARN, of the form arn:<partition>:iot:<region>:<account>:cert/<64-hex certificateId>.

Actual: botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the ListPrincipalThingsV2 operation: Failed to list things for principal arn:aws:iot:<region>:<account>:certificate/<generated-stack-resource-name> because the principal does not exist in your account

The ARN the emulator returned carries the resource segment 'certificate/' (AWS uses 'cert/') and, in place of the 64-hex certificate id, the CloudFormation-generated resource name <stack-name>-<logical-id>-<suffix>.

## Steps to Reproduce
1. CreateStack with a template containing: two AWS::IoT::Thing resources, one AWS::IoT::Certificate ('Key') with a CertificateSigningRequest and Status ACTIVE, and two AWS::IoT::ThingPrincipalAttachment resources whose Principal is {"Fn::GetAtt": ["Key", "Arn"]} (the first with ThingPrincipalType NON_EXCLUSIVE_THING), plus an Output KeyArn = {"Fn::GetAtt": ["Key", "Arn"]}.
2. Wait for CREATE_COMPLETE and read the KeyArn output from DescribeStacks: it is arn:aws:iot:<region>:<account>:certificate/<generated stack-resource name>, not arn:aws:iot:<region>:<account>:cert/<64-hex certificate id>.
3. Call iot.ListPrincipalThingsV2(principal=<that KeyArn>): it fails with HTTP 404 ResourceNotFoundException 'Failed to list things for principal <arn> because the principal does not exist in your account' instead of returning the two attached things.
