Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__verifiedpermissions.deploy-identity-source-client-id-over-255-characters-rejected cloudformation__verifiedpermissions.deploy-identity-source-policy-store-change-replaces-the-identity-source
Issue-Key: cloudformation__verifiedpermissions|CreateStack|ValidationError
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.verifiedpermissions#VerifiedPermissions
Issue-Commit: bc483ce7861669408562360f07004edd83f75a05

# CloudFormation registers no AWS::VerifiedPermissions resource types, so every PolicyStore/IdentitySource template is refused as an unrecognized resource type

> _Note: this issue was identified against the code base at commit `bc483ce7861669408562360f07004edd83f75a05`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: the CloudFormation type registry does not know the Verified Permissions resource types.
AWS: AWS::VerifiedPermissions::PolicyStore and AWS::VerifiedPermissions::IdentitySource are registered public resource types; CreateStack accepts a template declaring them, provisions the policy store and identity source, and enforces their property constraints (e.g. an identity-source ClientId over 255 characters is refused during provisioning, and a PolicyStoreId change replaces the identity source).
Emulator: CreateStack refuses the whole template up front — `ValidationError: Template format error: Unrecognized resource types: [AWS::VerifiedPermissions::PolicyStore, AWS::VerifiedPermissions::IdentitySource]` (HTTP 400) — so nothing is provisioned and neither the property refusal nor the replacement behaviour can be observed.
Why: no Verified Permissions resource can be deployed through CloudFormation at all; a client's stack fails before any resource is created.
Fix: register the AWS::VerifiedPermissions::* resource types in the CloudFormation type registry and add their resource provisioners (create/read/update/delete), including the create-only PolicyStoreId on IdentitySource and the ClientId length constraint.
Traces: the two failing checks listed in trace_ids.

## Evidence
Expected (AWS): the stack reaches CREATE_COMPLETE and the resources read back; an IdentitySource whose ClientId exceeds 255 characters is refused with the service's validation error; changing PolicyStoreId replaces the identity source.
Actual (emulator), from both checks: `botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::VerifiedPermissions::PolicyStore, AWS::VerifiedPermissions::IdentitySource]`.

## Steps to Reproduce
CreateStack with a template declaring AWS::VerifiedPermissions::PolicyStore and AWS::VerifiedPermissions::IdentitySource -> expect the stack to deploy rather than a ValidationError naming unrecognized resource types. Then (a) set an IdentitySource ClientId longer than 255 characters and expect a refusal, (b) change the IdentitySource's PolicyStoreId and expect a replacement.
