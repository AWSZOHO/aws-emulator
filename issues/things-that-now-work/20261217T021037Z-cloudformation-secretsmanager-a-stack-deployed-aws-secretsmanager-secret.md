Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__secretsmanager.deploy-secret-string-from-join-of-8193-characters-is-served-whole-by-get-secret-value cloudformation__secretsmanager.deploy-secret-string-joined-past-65536-bytes-rejected-and-rolled-back
Issue-Key: secrets-manager|GetSecretValue|ResourceNotFoundException
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 8c51e8625d8880c2e9c63109ee2eba8eda305a6f

# cloudformation__secretsmanager: a stack-deployed AWS::SecretsManager::Secret whose SecretString resolves to more than 8,192 characters reaches CREATE_COMPLETE with no AWSCURRENT version

> _Note: this issue was identified against the code base at commit `8c51e8625d8880c2e9c63109ee2eba8eda305a6f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause behind the two failing cloudformation__secretsmanager checks that are not marked ALREADY FILED or OWNED. The open issues 20261127T225047Z (in-place Secret updates / write-only members / hosted rotation), 20261117T143604Z (colliding name handler reason) and 20261109T223435Z (DescribeSecret after stack delete, ResourcePolicy Ref) describe other causes on this resource and do not cover this one.

Cause 1 of 1: a long SecretString produced by Fn::Join is never stored as the secret's value.
AWS: Smithy secretsmanager CreateSecret accepts a SecretString up to 65,536 bytes (the resource's own refusal above that quotes "1 validation error detected: Value at 'secretString' failed to satisfy constraint: Member must have length less than or equal to 65536"). An AWS::SecretsManager::Secret whose SecretString is an Fn::Join that resolves to 8,193 characters, or to exactly 65,536 bytes, deploys to CREATE_COMPLETE and GetSecretValue(VersionStage=AWSCURRENT) serves the joined value whole, with AWSCURRENT among VersionStages.
Emulator: the stack reaches CREATE_COMPLETE and the secret exists (ListSecrets finds it under its name and Ref is its ARN), but it holds no current version: GetSecretValue answers ResourceNotFoundException "Secrets Manager can't find the specified secret value for staging label: AWSCURRENT". Both failing checks hit it, one at 8,193 characters and one at exactly 65,536 bytes, while shorter joined values in this same suite deploy and read back. Hypothesis (neither the model nor the recording states it): the resource handler drops or truncates away the resolved SecretString past roughly 8,192 characters and then creates the secret with no version instead of failing the resource.
Why: a stack reports success while the secret it was deployed for is valueless — every consumer of that secret fails at read time with a not-found on AWSCURRENT, and the over-limit negative class (which must end ROLLBACK_COMPLETE with a CREATE_FAILED reason quoting the service's 65,536-byte validation sentence) cannot be observed either, because its in-range control stack already fails.
Fix: the AWS::SecretsManager::Secret create handler's SecretString resolution/pass-through to CreateSecret (and whatever length guard sits in front of it), plus the secret-version write it performs.
Traces: cloudformation__secretsmanager.deploy-secret-string-from-join-of-8193-characters-is-served-whole-by-get-secret-value, cloudformation__secretsmanager.deploy-secret-string-joined-past-65536-bytes-rejected-and-rolled-back.

## Evidence
botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the GetSecretValue operation: Secrets Manager can't find the specified secret value for staging label: AWSCURRENT — raised after the stack reached CREATE_COMPLETE and ListSecrets returned the secret for the stack output Ref. Expected: GetSecretValue returns the full joined SecretString (8,193 characters in the first check, 65,536 bytes in the second check's control stack) with "AWSCURRENT" in VersionStages.

## Steps to Reproduce
CreateStack with a template containing one AWS::SecretsManager::Secret whose Properties.SecretString is {"Fn::Join": ["", [<parts>]]} resolving to more than 8,192 characters (e.g. twelve 700-character parts, or sixteen references to a 4,096-character parameter), wait for CREATE_COMPLETE, then call GetSecretValue(SecretId=<the stack's Ref output>, VersionStage="AWSCURRENT").
