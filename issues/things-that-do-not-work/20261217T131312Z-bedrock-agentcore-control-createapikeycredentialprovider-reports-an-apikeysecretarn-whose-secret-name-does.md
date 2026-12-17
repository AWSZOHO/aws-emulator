Issue-Source: trace-sweep-divergence
Issue-Trace: resource-api-key-served-to-workload
Issue-Step: setup#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: resource-api-key-served-to-workload
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore-control|CreateApiKeyCredentialProvider|2xx->2xx|$.apiKeySecretArn.secretArn
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: 776c1df7ba92e6cc312486b44b3b48dcf6b5af8a

# CreateApiKeyCredentialProvider reports an apiKeySecretArn whose secret name does not match the recorded Secrets Manager ARN

> _Note: this issue was identified against the code base at commit `776c1df7ba92e6cc312486b44b3b48dcf6b5af8a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApiKeyCredentialProvider

## Description
1 net-new wire divergence on bedrock-agentcore-control (the replay marks it neither stub-blocked nor owned by an open issue).

Cause 1 of 1: the Secrets Manager ARN CreateApiKeyCredentialProvider reports for the provider's API key is built from one fixed template, and that template is not the ARN AWS reports for this provider.

AWS: Smithy bedrock-agentcore-control CreateApiKeyCredentialProvider -> CreateApiKeyCredentialProviderResponse.apiKeySecretArn targets the structure `Secret`, whose `secretArn` member is `@required` and `@pattern ^arn:(aws|aws-us-gov):secretsmanager:[A-Za-z0-9-]{1,64}:[0-9]{12}:secret:[a-zA-Z0-9-_/+=.@!]+$` ("The Amazon Resource Name (ARN) of the secret in Amazon Web Services Secrets Manager"). The model also declares two sources for that secret: `apiKeySecretSource` is `MANAGED` ("the secret is managed by the service") or `EXTERNAL` ("you manage the secret yourself in Amazon Web Services Secrets Manager"), with `apiKeySecretConfig` (a `SecretReference` of secretId + jsonKey) "Required when apiKeySecretSource is set to EXTERNAL". So which secret this member names is a function of the request's secret source, not of the provider name alone. For a service-managed secret the recorded form is `arn:aws:secretsmanager:<region>:<account>:secret:bedrock-agentcore-identity!<tokenVaultId>/apikey/<providerName>-<6 random alphanumerics>` — the identity namespace, the '!' separator Secrets Manager reserves for a service-owned secret name, the resource path, and Secrets Manager's own six-character suffix (this is the form the resolved issue 20261209T100707Z-bedrock-agentcore-control-response-bodies-omit-modeled-members-and-mis-shape.md read off the recording for fixture api-key-credential-provider-update-validation#setup#1, and that fixture now passes). Recorded behavior only for THIS fixture's value: the recording of resource-api-key-served-to-workload#setup#2 carries a secretArn of a DIFFERENT shape from the one the emulator mints, which is why the step's shape assertion on `$.apiKeySecretArn.secretArn` fails while the other fixture's passes. The random six-character suffix, the region and the account id are per-environment values and are NOT part of the requirement; the secret NAME the ARN ends in is.

Emulator: HTTP 201, with `$.apiKeySecretArn.secretArn` = `arn:aws:secretsmanager:us-west-2:000000000000:secret:bedrock-agentcore-identity!default/apikey/sim2real-probe-keystore-2b97a536-DlJh6Q` — i.e. the service-managed template, built unconditionally from MANAGED_SECRET_PREFIX + '!' + <tokenVaultId>/apikey/<provider name> for every accepted create. The replay verdict is `$.apiKeySecretArn.secretArn: value_mismatch (expected '<shaped-not-asserted>', got '<that ARN>')`: the value does not conform to the shape of the ARN the recording carries for this step.

Hypothesis: this fixture's create supplies `apiKeySecretSource: EXTERNAL` with an `apiKeySecretConfig.secretId` naming a secret the caller already holds, so AWS reports THAT secret's own ARN (a caller-chosen name, with no `bedrock-agentcore-identity!` namespace and no `<vault>/apikey/` path) rather than minting a managed one — while the emulator falls through to the managed-name template. Neither the model nor the replay output states this outright; what both state is that the reported ARN is not the one the recording carries.

Why: `apiKeySecretArn` is how a client reaches the credential itself — it reads that ARN back with Secrets Manager GetSecretValue, or parses the name to recover the identity namespace and the provider path. An ARN of the wrong shape resolves to a different secret (or to none), so a client that follows the provider's own answer cannot retrieve the API key it just stored, and a client that must distinguish a service-owned secret from one it manages itself is told the wrong thing.

Fix: the CreateApiKeyCredentialProvider handler's secret resolution — the branch that decides which secret the reported ARN names (the managed mint vs. the caller-referenced secret) — and the managed-secret name derivation it shares with the provider's later reads, so one create and every read of the same provider report one ARN.

Traces: resource-api-key-served-to-workload#setup#2 (CreateApiKeyCredentialProvider, 201 -> 201, key $.apiKeySecretArn.secretArn).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, score 86.2%).

Fixture resource-api-key-served-to-workload, step setup#2, operation CreateApiKeyCredentialProvider, service bedrock-agentcore-control, verdict mismatch, expected_status 201, actual_status 201.

Divergence detail, verbatim:
  $.apiKeySecretArn.secretArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:secretsmanager:us-west-2:000000000000:secret:bedrock-agentcore-identity!default/apikey/sim2real-probe-keystore-2b97a536-DlJh6Q')

Expected: a secretArn of the shape the recording carries for this step (it satisfies Secret.secretArn's pattern either way; the divergence is in the secret NAME the ARN ends in). Actual: the service-managed template `bedrock-agentcore-identity!<tokenVaultId>/apikey/<providerName>-<6 chars>`, which is what the emulator mints for every accepted create regardless of the request's apiKeySecretSource.

Code the value comes from, for reference: services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/src/state/api_key_credential_providers.rs — MANAGED_SECRET_PREFIX (line 195), MANAGED_SECRET_NAMESPACE_SEPARATOR (line 204), managed_secret_name (line 214), MANAGED_SECRET_KIND = "apikey" (line 219), managed_api_key_secret_name (line 245), store_managed_api_key (line 550); the create itself at services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/src/ops/create_api_key_credential_provider.rs lines 200-256 (RequestedApiKeySecret::from_input -> resolve). The six-character suffix is minted by services/service-com-amazonaws-secretsmanager-secretsmanager/src/state.rs new_arn_suffix (line 2221) and is AWS-shaped, so it is not the divergence.

Not covered by an existing issue: the replay reports owned_by=[] and stub_path="" for this cluster. The open issue 20261217T021037Z-bedrock-agentcore-control-secretsmanager-bedrock-agentcore-control-2-causes-credential-provider-managed.md concerns the same secret but a different property (DescribeSecret.OwningService not being stamped, plus an EXTERNAL P-256 key check) and carries no replay key for this step. The issue 20261209T100707Z-bedrock-agentcore-control-response-bodies-omit-modeled-members-and-mis-shape.md is RESOLVED (it fixed '/' -> '!' for api-key-credential-provider-update-validation#setup#1, which now passes) and therefore covers nothing here.

## Steps to Reproduce
1. Clone this checkout and boot the emulator built from it.
2. Replay the wire fixture resource-api-key-served-to-workload and stop at step setup#2 (CreateApiKeyCredentialProvider on service bedrock-agentcore-control).
3. Compare the 201 body's $.apiKeySecretArn.secretArn with the recorded one: the emulator answers the service-managed template arn:aws:secretsmanager:<region>:<account>:secret:bedrock-agentcore-identity!default/apikey/<providerName>-<6 chars>, which does not match the shape the recording carries for this step.
4. Contrast with fixture api-key-credential-provider-update-validation step setup#1, where the same template DOES match — the emulator produces one ARN shape for both, so whatever distinguishes the two creates (the request's apiKeySecretSource / apiKeySecretConfig) is not being honoured when the reported ARN is chosen.
5. Follow the returned ARN with secretsmanager GetSecretValue to confirm which secret, if any, it resolves to.
