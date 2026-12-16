Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore-control__cognito-idp.agent-runtime-jwt-authorizer-deleted-user-pool-rejected
Issue-Key: bedrock-agentcore-control__cognito-idp.agent-runtime-jwt-authorizer-deleted-user-pool-rejected|run#49|AttributeError|head, _, rest = message.partition(_REQUEST_ID)
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 5c1087c104ec6624f1eaaa081faa6ea0782094ae

# bedrock-agentcore-control__cognito-idp: CreateAgentRuntime accepts a customJWTAuthorizer discoveryUrl naming a deleted user pool instead of refusing it

> _Note: this issue was identified against the code base at commit `5c1087c104ec6624f1eaaa081faa6ea0782094ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAgentRuntime

## Description
Cause 1 of 1: the JWT-authorizer discovery URL is not fetched at create time.
AWS: CreateAgentRuntime with authorizerConfiguration.customJWTAuthorizer fetches the discoveryUrl while handling the request. When the URL names a user pool that has been deleted, the discovery fetch fails and the call is refused with ValidationException whose message is the identity service's answer: the fixed text "Failed to fetch discovery document (Service: AgentCredentialProvider, Status Code: 400, Request ID: <uuid>) (SDK Attempt Count: <n>)" — "Failed to fetch discovery document (Service: AgentCredentialProvider, Status Code: 400, Request ID: " and " (SDK Attempt Count: " are fixed, while the request id (a UUID) and the attempt count come from the attempt itself. No runtime is created and the name is not listed. Recorded behavior only for the exact text; the recording shows that message class.
Emulator: the call SUCCEEDS and returns an agentRuntimeId for a discovery URL whose user pool no longer exists (the check received an 'ok' result instead of a refusal tuple, which is why it ended in `AttributeError: 'dict' object has no attribute 'partition'` while parsing the refusal message).
Why: a client that mis-wires an agent runtime to a dead or wrong user pool gets a READY runtime that can never authorize a caller, instead of the create-time ValidationException AWS raises; the misconfiguration surfaces only at invoke time, if at all.
Fix: the CreateAgentRuntime handler's authorizerConfiguration validation — it must resolve the customJWTAuthorizer discoveryUrl (the pool's openid-configuration) and refuse with ValidationException when the fetch fails.
Traces: bedrock-agentcore-control__cognito-idp.agent-runtime-jwt-authorizer-deleted-user-pool-rejected.

## Evidence
Expected: ('ValidationException', 'Failed to fetch discovery document (Service: AgentCredentialProvider, Status Code: 400, Request ID: <uuid>) (SDK Attempt Count: <n>)') and the refused name absent from ListAgentRuntimes. Actual: the create succeeded and returned an agentRuntimeId; the check then failed with AttributeError: 'dict' object has no attribute 'partition' at `head, _, rest = message.partition('Request ID: ')` because `refused` was ('ok', <CreateAgentRuntime response dict>).

## Steps to Reproduce
1. Create a user pool plus an app client and note its openid-configuration discovery URL. 2. Delete that user pool. 3. Call CreateAgentRuntime with authorizerConfiguration.customJWTAuthorizer.discoveryUrl set to the deleted pool's discovery URL and allowedClients=[clientId]. 4. Observe the runtime is created (status settles READY) instead of the call being refused with ValidationException 'Failed to fetch discovery document ...'.
