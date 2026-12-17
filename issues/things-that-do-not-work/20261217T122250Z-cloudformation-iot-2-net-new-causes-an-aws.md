Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__iot.deploy-iot-certificates-from-csr-paged-through-list-certificates-marker cloudformation__iot.deploy-iot-policy-single-resource-drift-detection-rejected
Issue-Key: cloudformation__iot.deploy-iot-certificates-from-csr-paged-through-list-certificates-marker|run#9|AssertionError|assert re.fullmatch(r"[0-9a-f]{64}", cid), f"certificate id of length {len(cid)} not hex64"
Issue-Key: cloudformation__iot.deploy-iot-policy-single-resource-drift-detection-rejected|run#11|AssertionError|assert policy_name in names, f"IoT does not list the stack's policy among {len(names)}"
Issue-Finder-Service: com.amazonaws.iot#AWSIotService
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.iot#AWSIotService
Issue-Commit: 8d6f761c2c5f4ef419d0f48181a9990a8c596336

# cloudformation__iot: 2 net-new causes — an AWS::IoT::Certificate from a CSR yields a 51-character id instead of the 64-hex certificateId, and a stack's AWS::IoT::Policy is absent from IoT ListPolicies

> _Note: this issue was identified against the code base at commit `8d6f761c2c5f4ef419d0f48181a9990a8c596336`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Two independent root causes where a CloudFormation-provisioned AWS::IoT::* resource is not the IoT resource the service then serves. Each must be closed separately.

=== Cause 1 of 2: AWS::IoT::Certificate created from a CSR exposes a non-certificateId identifier ===
AWS: an AWS::IoT::Certificate created from a CertificateSigningRequest has as its identifier the IoT certificate id — 64 lowercase hexadecimal digits (Smithy: CertificateId is @length 64..64 with pattern ^(0x)?[a-fA-F0-9]+$), and its ARN is arn:aws:iot:<region>:<account>:cert/<certificateId>. A stack Output that returns the resource's Id therefore carries that 64-hex id, and DescribeCertificate/ListCertificates answer for it.
Emulator: the stack's Output for the certificate's Id is a 51-character value — not 64 hex digits — so it is not an IoT certificate id at all and cannot be used against DescribeCertificate, ListCertificates or as a principal. The fixed text here is the id's shape (64 lowercase hex digits) and the ARN template arn:aws:iot:<region>:<account>:cert/<id>; the id itself is generated per run and is not part of the requirement.
Why: every downstream reference to a CFN-created certificate — ARN construction, principal attachment, policy attachment, the ListCertificates walk — is built on a value IoT does not know, so a template that provisions certificates produces an estate no IoT call can address. The open issues 20261111T111216Z-cloudformation-iot-aws-iot-certificate-physical-resource-id-is-a.md (physical resource id is a generated stack name) and 20261213T104211Z-cloudformation-iot-fn-getatt-arn-of-aws-iot-certificate-is.md (Fn::GetAtt Arn is a bogus ARN) describe the same handler from other suites, but neither carries this check's replay key.
Fix: the AWS::IoT::Certificate resource handler — call IoT's CreateCertificateFromCsr and adopt the certificateId it returns as the resource's physical id and the Id attribute, and derive the Arn from it.
Traces: cloudformation__iot.deploy-iot-certificates-from-csr-paged-through-list-certificates-marker.

=== Cause 2 of 2: a stack's AWS::IoT::Policy is not registered with IoT, so ListPolicies does not hold it ===
AWS: after a stack containing an AWS::IoT::Policy reaches CREATE_COMPLETE, IoT's ListPolicies holds that policy under the name the template gave it, and the stack's resources can then be drift-checked (DetectStackResourceDrift on an AWS::IoT::Policy is refused with ValidationError "Drift detection is not supported for ResourceType AWS::IoT::Policy" while the same call on the stack's AWS::IoT::Thing returns IN_SYNC, leaving the policy NOT_CHECKED).
Emulator: the stack reaches CREATE_COMPLETE and reports the thing's physical id, but IoT's ListPolicies returns ZERO policies — the declared policy was never provisioned in IoT state — so neither the policy's existence nor the drift-detection refusal that follows can be observed.
Why: a template that grants device permissions silently provisions nothing; a caller reading CREATE_COMPLETE believes the policy exists while every IoT call for it fails. It also blocks the per-resource drift behaviour the same stack exercises. The open issue 20261109T122953Z-cloudformation-iot-3-net-new-causes-every-aws.md notes a declared AWS::IoT::Policy is never provisioned, but does not carry this check's replay key.
Fix: the AWS::IoT::Policy resource handler — create the policy through IoT so it is in the service's state, and record its physical id.
Traces: cloudformation__iot.deploy-iot-policy-single-resource-drift-detection-rejected.

## Evidence
Cause 1 — expected every stack-output certificate Id to match ^[0-9a-f]{64}$ and its ARN to be arn:aws:iot:<region>:<account>:cert/<id>; actual 'certificate id of length 51 not hex64'.

Cause 2 — after CREATE_COMPLETE, expected the template's policy name to appear in ListPolicies and then DetectStackResourceDrift(LogicalResourceId='SensorPolicy') to answer ('ValidationError', 'Drift detection is not supported for ResourceType AWS::IoT::Policy') with the stack's drift statuses {'SensorPolicy': 'NOT_CHECKED', 'Sensor': 'IN_SYNC'}; actual 'IoT does not list the stack's policy among 0' — ListPolicies returned no policies at all.

## Steps to Reproduce
1. Boot the emulator.
2. Cause 1: CreateStack with three AWS::IoT::Certificate resources, each given a CertificateSigningRequest, and Outputs returning each resource's Id and Arn; wait for CREATE_COMPLETE and check each Id against ^[0-9a-f]{64}$, then walk ListCertificates(pageSize=2) for those ids.
3. Cause 2: CreateStack with an AWS::IoT::Policy ('SensorPolicy') and an AWS::IoT::Thing ('Sensor'); wait for CREATE_COMPLETE, then call IoT ListPolicies (paginated) and look for the template's policy name; then DetectStackResourceDrift for 'Sensor' and for 'SensorPolicy' and read DescribeStackResources' DriftInformation.
