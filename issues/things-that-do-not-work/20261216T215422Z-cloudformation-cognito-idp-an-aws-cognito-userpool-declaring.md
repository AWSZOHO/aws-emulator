Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__cognito-idp.deploy-user-pool-required-sms-mfa-without-sms-configuration-rejected cloudformation__cognito-idp.deploy-user-pool-required-totp-only-mfa-without-sms-challenges-setup
Issue-Key: cloudformation__cognito-idp.deploy-user-pool-required-sms-mfa-without-sms-configuration-rejected|run#7|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: cloudformation__cognito-idp.deploy-user-pool-required-totp-only-mfa-without-sms-challenges-setup|run#7|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 5c1087c104ec6624f1eaaa081faa6ea0782094ae

# cloudformation__cognito-idp: an AWS::Cognito::UserPool declaring MfaConfiguration ON with EnabledMfas cannot be created — the stack rolls back

> _Note: this issue was identified against the code base at commit `5c1087c104ec6624f1eaaa081faa6ea0782094ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack (AWS::Cognito::UserPool)

## Description
Cause 1 of 1: a CFN user pool that turns MFA on at create time fails to create.
AWS: Cognito's CreateUserPool accepts MfaConfiguration (Smithy: UpdateUserPool/CreateUserPool MfaConfiguration -> UserPoolMfaType enum) together with the MFA factors at creation, so a template declaring `{"Type": "AWS::Cognito::UserPool", "Properties": {"MfaConfiguration": "ON", "EnabledMfas": [...]}}` reaches CREATE_COMPLETE, and GetUserPoolMfaConfig on the Ref'd pool then reads MfaConfiguration 'ON' with the declared factors enabled (e.g. SoftwareTokenMfaConfiguration {'Enabled': True}). Only a pool asking for a factor it cannot deliver (SMS MFA with no SmsConfiguration) is refused, and that refusal must come from the resource handler.
Emulator: the control stack — the one whose pool is legal — ends 'ROLLBACK_COMPLETE' with events [('Pool', 'CREATE_FAILED'), ('Pool', 'DELETE_COMPLETE'), ('<stack>', 'ROLLBACK_COMPLETE')]. Every CFN-declared pool that turns MFA on at create time fails, so the negative half of the scenario (the pool that SHOULD be refused) can never be told apart from the legal one. Hypothesis: the handler creates the pool and then turns MFA on with a second call, which the emulator refuses with 'Cannot turn MFA functionality ON, once the user pool has been created.' (the message its UPDATE path emits).
Why: a client cannot deploy any MFA-enabled user pool through CloudFormation — the whole stack rolls back — and a template that is genuinely invalid is indistinguishable from a valid one because both roll back.
Fix: the AWS::Cognito::UserPool resource handler's create path — MfaConfiguration/EnabledMfas must be applied as part of pool creation (or via SetUserPoolMfaConfig on the newly created pool) rather than through an update that the service refuses.
Traces: cloudformation__cognito-idp.deploy-user-pool-required-sms-mfa-without-sms-configuration-rejected, cloudformation__cognito-idp.deploy-user-pool-required-totp-only-mfa-without-sms-challenges-setup.

## Evidence
Expected: status == 'CREATE_COMPLETE' for the control stack and GetUserPoolMfaConfig reading ('ON', {'Enabled': True}). Actual: AssertionError: control stack ended 'ROLLBACK_COMPLETE': [('Pool', 'CREATE_FAILED'), ('Pool', 'DELETE_COMPLETE'), ('sim2real-xsvc-upsms-goodstack-<id>', 'ROLLBACK_COMPLETE')]; and stack ended 'ROLLBACK_COMPLETE': [('Pool', 'CREATE_FAILED'), ('Pool', 'DELETE_COMPLETE'), ('sim2real-xsvc-upmfa-<id>', 'ROLLBACK_COMPLETE')]. Related open issue 20261127T225047Z-cloudformation-cognito-idp-7-net-new-causes-declared.md covers the UPDATE-time 'Cannot turn MFA functionality ON' refusal, not this create-time failure.

## Steps to Reproduce
1. CreateStack with Resources {"Pool": {"Type": "AWS::Cognito::UserPool", "Properties": {"UserPoolName": "<name>", "MfaConfiguration": "ON", "EnabledMfas": ["SOFTWARE_TOKEN_MFA"]}}} and an Output of {"Ref": "Pool"}. 2. Wait for the stack. 3. Observe ROLLBACK_COMPLETE with Pool CREATE_FAILED instead of CREATE_COMPLETE with GetUserPoolMfaConfig reading MfaConfiguration 'ON'.
