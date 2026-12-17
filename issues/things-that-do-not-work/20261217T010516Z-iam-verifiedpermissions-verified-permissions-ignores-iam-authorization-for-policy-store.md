Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__verifiedpermissions.alias-arn-as-iam-resource-grants-no-action-on-its-policy-store-denied iam__verifiedpermissions.create-policy-store-alias-without-grant-on-policy-store-denied iam__verifiedpermissions.deny-on-alias-arn-blocks-that-alias-not-its-policy-store-denied
Issue-Key: iam__verifiedpermissions.alias-arn-as-iam-resource-grants-no-action-on-its-policy-store-denied|run#29|AssertionError|assert denied == refusal, (
Issue-Key: iam__verifiedpermissions.create-policy-store-alias-without-grant-on-policy-store-denied|run#20|AssertionError|assert refused == (
Issue-Key: iam__verifiedpermissions.deny-on-alias-arn-blocks-that-alias-not-its-policy-store-denied|run#24|AssertionError|assert denied == (
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.verifiedpermissions#VerifiedPermissions
Issue-Commit: 083a48e06356866d50ffb75c8202cbaa7f700ff0

# Verified Permissions ignores IAM authorization for policy-store aliases: alias creation and IsAuthorized through an alias are served regardless of grants or denies

> _Note: this issue was identified against the code base at commit `083a48e06356866d50ffb75c8202cbaa7f700ff0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePolicyStoreAlias

## Description
Cause 1 of 1: Verified Permissions does not evaluate the caller's identity policy for alias-addressed requests.
AWS: a policy-store alias ARN is not a substitute for a grant on the policy store it points at. Three consequences, all exercised here:
- CreatePolicyStoreAlias requires the caller to hold verifiedpermissions:CreatePolicyStoreAlias on the POLICY STORE; a role granted only on the alias ARN is refused with HTTP 403 and error code `AccessDeniedException`, message of the form `User: <caller-arn> is not authorized to perform: verifiedpermissions:CreatePolicyStoreAlias on resource: <policy-store-arn> because no identity-based policy allows the verifiedpermissions:CreatePolicyStoreAlias action` (fixed text as quoted; the caller ARN and policy-store ARN come from the request and the aliased store).
- IsAuthorized issued through an alias by a role whose grant names only the alias ARN is refused the same way for verifiedpermissions:IsAuthorized.
- An explicit Deny on the alias ARN blocks requests addressed through that alias and does not block the same request addressed to the policy store directly.
Smithy (verifiedpermissions): these operations model AccessDeniedException and ValidationException, so the shape is modeled; the wording is recorded behavior only.
Emulator: all three are served. CreatePolicyStoreAlias answers HTTP 200 with the alias (`aliasName`, `policyStoreId`, `aliasArn`), and IsAuthorized answers HTTP 200 with `decision: ALLOW` and the determining policy — both when only the alias ARN was granted and when the alias ARN was explicitly denied. The checks report the status they got as `'ok'` where a refusal was required.
Why: alias ARNs become a way around the policy store's own IAM controls — a principal granted (or explicitly denied) on an alias gets the opposite of AWS's answer, so no authorization decision taken against the emulator carries over.
Fix: the authorization step of the verifiedpermissions CreatePolicyStoreAlias and IsAuthorized handlers and the alias-to-policy-store resolution they share (the request context must carry both ARNs and evaluate allows and explicit denies on each).
Traces: iam__verifiedpermissions.alias-arn-as-iam-resource-grants-no-action-on-its-policy-store-denied, iam__verifiedpermissions.create-policy-store-alias-without-grant-on-policy-store-denied, iam__verifiedpermissions.deny-on-alias-arn-blocks-that-alias-not-its-policy-store-denied.

## Evidence
Expected (AWS): HTTP 403 `AccessDeniedException` naming the action and the policy-store ARN (or the alias ARN for the explicit-deny leg).
Actual (emulator): `AssertionError: IsAuthorized through the alias by the alias-granted role answered ('ok', {'decision': 'ALLOW', 'determiningPolicies': [{'policyId': '<id>'}], 'errors': []})` at HTTP 200; `AssertionError: the alias-only role's create answered ('ok', {'aliasName': 'policy-store-alias/<name>', 'policyStoreId': '<id>', 'aliasArn': 'arn:aws:verifiedpermissions:us-west-2:000000000000:policy-store-alias/<name>', ...})` at HTTP 200; and the same ALLOW for the explicitly denied alias. Policy ids, alias names, account id and timestamps are this run's values only.

## Steps to Reproduce
1. Create a Verified Permissions policy store, a static policy and an alias for the store.
2. Create a role whose policy grants verifiedpermissions actions only on the ALIAS ARN; assume it and call CreatePolicyStoreAlias and IsAuthorized through the alias — both succeed.
3. Create a role with an explicit Deny on the alias ARN and call IsAuthorized through the alias — it returns ALLOW instead of being refused.
