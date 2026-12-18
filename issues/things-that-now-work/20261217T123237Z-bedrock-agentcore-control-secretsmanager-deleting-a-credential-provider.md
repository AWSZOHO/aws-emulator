Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore-control__secretsmanager.api-key-credential-provider-managed-secret-rotates-in-place-and-retires bedrock-agentcore-control__secretsmanager.payment-credential-provider-external-app-secret-referenced-not-copied bedrock-agentcore-control__secretsmanager.payment-credential-provider-managed-secrets-hold-values-and-retire-on-delete
Issue-Key: bedrock-agentcore-control__secretsmanager.api-key-credential-provider-managed-secret-rotates-in-place-and-retires|run#27|Timeout|time.sleep(2.0)
Issue-Key: bedrock-agentcore-control__secretsmanager.payment-credential-provider-external-app-secret-referenced-not-copied|run#27|Timeout|time.sleep(2.0)
Issue-Key: bedrock-agentcore-control__secretsmanager.payment-credential-provider-managed-secrets-hold-values-and-retire-on-delete|_await_marked_deleted#23|Timeout|time.sleep(2.0)
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: bc483ce7861669408562360f07004edd83f75a05

# bedrock-agentcore-control__secretsmanager: deleting a credential provider never retires its service-owned secret — DescribeSecret never reports DeletedDate, so all three managed-secret lifecycle checks are killed at the 60s budget

> _Note: this issue was identified against the code base at commit `bc483ce7861669408562360f07004edd83f75a05`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteApiKeyCredentialProvider

## Description
Cause 1 of 1: deleting an AgentCore Identity credential provider does not mark the Secrets Manager secret(s) that the token vault minted for it as scheduled for deletion, so secretsmanager DescribeSecret on those secrets never carries a DeletedDate and the secret stays readable.

AWS: Smithy bedrock-agentcore-control DeleteApiKeyCredentialProvider (POST /identities/DeleteApiKeyCredentialProvider, success 204) and DeletePaymentCredentialProvider (POST /identities/DeletePaymentCredentialProvider, success 204) tear down the provider together with the secrets the token vault minted for it. Smithy secretsmanager DescribeSecret output declares member DeletedDate (DeletedDateType, timestamp) — the date a secret is scheduled for deletion — and GetSecretValue declares InvalidRequestException (HTTP 400). Recorded behavior: after the provider's delete, DescribeSecret on each service-owned secret (an API key provider's MANAGED apiKeySecretArn.secretArn; a StripePrivy payment provider's MANAGED appSecretArn.secretArn and authorizationPrivateKeyArn.secretArn) comes back carrying DeletedDate, and GetSecretValue on it is then refused with error code InvalidRequestException and the message "You can't perform this operation on the secret because it was marked for deletion." — that message is entirely fixed text for this error class and carries no value from the request or from state. A customer-owned secret only REFERENCED by an EXTERNAL-source provider is NOT retired: it keeps no DeletedDate and stays readable with its value.

Emulator: the provider delete is accepted, but the minted secret is left live. DescribeSecret on it keeps answering with no DeletedDate member at all, so each check's bounded poll (`while True: if sm.describe_secret(SecretId=arn).get("DeletedDate"): break`, 60s budget, 2s sleep) never terminates and the whole check is killed by the harness: every one of the three reports only `Error: Check timed out after 60.0s`. The poll on DescribeSecret is the single unbounded wait in each of the three checks, so it is where the budget is consumed; whether the secret is genuinely never scheduled or is scheduled but DescribeSecret omits the member cannot be separated from the replay alone. Hypothesis: both the credential-provider delete path and DescribeSecret's serializer are implicated — the open issue 20261217T030607Z-secretsmanager-secret-metadata-and-lookup-kmskeyid-and-deleteddate.md reports DeletedDate being omitted by DescribeSecret for plain secretsmanager secrets and may share the serializer half, but it does not cover the credential-provider teardown and does not carry these three checks' replay keys. The open issue 20261217T021037Z-bedrock-agentcore-control-secretsmanager-bedrock-agentcore-control-2-causes-credential-provider-managed.md names these same three checks in its Issue-Trace-Ids, but its recorded keys bind them to the OwningService assertions (run#13/#16/#21); they now fail later, on this timeout, which that issue does not describe.

Why: a client that deletes a credential provider cannot observe that the service-owned secret behind it was retired. The secret keeps answering DescribeSecret as live and GetSecretValue keeps returning the API key / app secret / private key in cleartext instead of being refused with InvalidRequestException, so a credential that AWS has taken out of service remains readable; cleanup and audit tooling that waits for DeletedDate, or that asserts a retired credential is no longer retrievable, hangs forever instead of completing. The companion guarantee — that a merely referenced caller-owned secret is left alone — also reaches no verdict.

Fix: the delete path of the credential-provider handlers (DeleteApiKeyCredentialProvider and DeletePaymentCredentialProvider) must schedule every secret the vault minted for that provider for deletion, leaving EXTERNAL-source caller secrets untouched; and secretsmanager's DescribeSecret output serializer must emit DeletedDate for a secret that is scheduled for deletion, with GetSecretValue on such a secret refused as InvalidRequestException.

Traces: bedrock-agentcore-control__secretsmanager.api-key-credential-provider-managed-secret-rotates-in-place-and-retires, bedrock-agentcore-control__secretsmanager.payment-credential-provider-external-app-secret-referenced-not-copied, bedrock-agentcore-control__secretsmanager.payment-credential-provider-managed-secrets-hold-values-and-retire-on-delete.

## Evidence
All three checks fail with the same detail and no assertion text: `Error: Check timed out after 60.0s`.

Expected, after the provider's delete, for each secret the vault minted:
  - DescribeSecret(SecretId=<minted arn>) carries DeletedDate (a timestamp), within the 60s the checks allow.
  - GetSecretValue(SecretId=<minted arn>) is then refused: error code `InvalidRequestException`, message `You can't perform this operation on the secret because it was marked for deletion.` (wholly fixed text for this error class).
  - For the EXTERNAL case, the caller's own secret keeps NO DeletedDate and GetSecretValue still returns its value unchanged.

Actual: DescribeSecret on the minted secret answers with no DeletedDate member, indefinitely. Each check's poll loop (`_await_marked_deleted` / the inline `while True` with a 60.0s deadline and `time.sleep(2.0)`) therefore never breaks, and the harness kills the check at its 60.0s cap before it can reach either its own AssertionError ("the managed secret was not marked for deletion within 60s of the delete" / "the provider's own private-key secret was not marked for deletion in 60s" / "secret still not marked for deletion after 60.0s") or the subsequent GetSecretValue refusal assertion. Because the budget is consumed by the poll, the checks' later assertions — the retired secret's refusal, and the caller-owned secret surviving the provider delete — produce no verdict at all.

## Steps to Reproduce
Cause 1, via the API-key provider:
1. bedrock-agentcore-control CreateApiKeyCredentialProvider(name=<name>, apiKey=<key>) and take apiKeySecretArn.secretArn from the response (apiKeySecretSource is MANAGED).
2. bedrock-agentcore-control DeleteApiKeyCredentialProvider(name=<name>) — accepted; GetApiKeyCredentialProvider(name=<name>) is then ResourceNotFoundException, as it must be.
3. secretsmanager DescribeSecret(SecretId=<that secretArn>) — the response carries no DeletedDate, and polling it never produces one. GetSecretValue(SecretId=<that secretArn>) still returns the API key instead of being refused with InvalidRequestException "You can't perform this operation on the secret because it was marked for deletion."

Cause 1, via the StripePrivy payment provider (MANAGED, two secrets):
1. CreatePaymentCredentialProvider(name=<name>, credentialProviderVendor="StripePrivy", providerConfigurationInput={stripePrivyConfiguration:{appId, authorizationId, appSecret:<value>, authorizationPrivateKey:<base64 PKCS#8 P-256 key>}}) and take appSecretArn.secretArn and authorizationPrivateKeyArn.secretArn (both sources MANAGED, distinct ARNs).
2. DeletePaymentCredentialProvider(name=<name>).
3. DescribeSecret on each of the two ARNs — neither ever reports DeletedDate, and both remain readable via GetSecretValue.

Cause 1, EXTERNAL variant (the caller's secret must be spared):
1. secretsmanager CreateSecret(Name=<own>, SecretString={"privyAppSecret":<value>}).
2. CreatePaymentCredentialProvider with stripePrivyConfiguration appSecretSource="EXTERNAL", appSecretConfig={secretId:<own arn>, jsonKey:"privyAppSecret"} and an inline authorizationPrivateKey; take authorizationPrivateKeyArn.secretArn (the provider's own minted secret).
3. DeletePaymentCredentialProvider(name=<name>) and poll DescribeSecret on the minted private-key ARN — DeletedDate never appears, so the check never gets to verify that the caller's own secret was left untouched.
