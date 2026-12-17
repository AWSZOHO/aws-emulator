Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__kms.deploy-guard-hook-encryption-key-without-generate-data-key-rejected-by-set-type-configuration
Issue-Key: cloudformation__kms.deploy-guard-hook-encryption-key-without-generate-data-key-rejected-by-set-type-configuration|_hook_settings#24|AssertionError|assert not got["Errors"] and not got["UnprocessedTypeConfigurations"], (
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.kms#TrentService
Issue-Commit: 7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e

# cloudformation__kms: a configuration stored by SetTypeConfiguration is not returned by BatchDescribeTypeConfigurations, which reports 404 TypeConfiguration not found

> _Note: this issue was identified against the code base at commit `7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchDescribeTypeConfigurations

## Description
Cause 1 of 1: SetTypeConfiguration appears to succeed, but the configuration it stored cannot be read back.
AWS: Smithy (cloudformation): SetTypeConfiguration returns a ConfigurationArn for the type it configured, and BatchDescribeTypeConfigurations answers 200 with one TypeConfigurations entry per requested TypeConfigurationIdentifier, Errors and UnprocessedTypeConfigurations empty, the entry's Configuration being the JSON document that was set. An Errors entry carries ErrorCode '404' with ErrorMessage 'TypeConfiguration not found' only for a type that has never been configured.
Emulator: after SetTypeConfiguration on a private hook type ARN returns successfully, BatchDescribeTypeConfigurations for the same TypeArn answers with Errors = [{'ErrorCode': '404', 'ErrorMessage': 'TypeConfiguration not found', 'TypeConfigurationIdentifier': {'TypeArn': '<hook type arn>'}}] and no TypeConfigurations entry.
Why: a client that configures a hook (here, to point its guard at a KMS encryption key) and then reads its settings back — the normal way to confirm a hook's configuration before relying on it — sees the hook as unconfigured, and any flow that gates on the stored settings cannot proceed.
Fix: the SetTypeConfiguration handler / type-configuration state — the document it accepts must be registered under the type ARN that BatchDescribeTypeConfigurations looks up (the two paths are keying the configuration differently).
Traces: cloudformation__kms.deploy-guard-hook-encryption-key-without-generate-data-key-rejected-by-set-type-configuration

## Evidence
Expected (AWS): BatchDescribeTypeConfigurations(TypeConfigurationIdentifiers=[{'TypeArn': 'arn:aws:cloudformation:<region>:<account>:type/hook/<HookName>'}]) -> Errors [] , UnprocessedTypeConfigurations [], one TypeConfigurations entry whose Configuration is the JSON just stored by SetTypeConfiguration.
Actual (emulator): AssertionError: BatchDescribeTypeConfigurations errors [{'ErrorCode': '404', 'ErrorMessage': 'TypeConfiguration not found', 'TypeConfigurationIdentifier': {'TypeArn': 'arn:aws:cloudformation:us-west-2:000000000000:type/hook/Simreal-Guard-Kc4f5246d87a3'}}] unprocessed []

## Steps to Reproduce
1. Deploy a stack that registers a private hook type (AWS::CloudFormation::HookVersion/HookTypeConfig) so a hook type ARN exists.
2. Call cloudformation:SetTypeConfiguration(TypeArn=<hook type arn>, Configuration=<json>) -> succeeds.
3. Call cloudformation:BatchDescribeTypeConfigurations(TypeConfigurationIdentifiers=[{'TypeArn': <same arn>}]) -> the emulator returns an Errors entry with ErrorCode '404' / 'TypeConfiguration not found' instead of the stored configuration.
