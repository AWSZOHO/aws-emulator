Issue-Source: trace-sweep-divergence
Issue-Trace: iam-add-client-id-to-openid-connect-provider
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-add-client-id-to-openid-connect-provider
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|GetOpenIDConnectProvider|2xx->2xx|$.GetOpenIDConnectProviderResponse.GetOpenIDConnectProviderResult.Url
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: c46e4924310dfaca0fa04d675ba31a700f712ed0

# iam GetOpenIDConnectProvider publishes an OIDC issuer URL the emulator does not serve

> _Note: this issue was identified against the code base at commit `c46e4924310dfaca0fa04d675ba31a700f712ed0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetOpenIDConnectProvider

## Description
Cause 1 of 1: GetOpenIDConnectProvider answers 200 and echoes the OIDC provider's Url verbatim as a real public AWS host, which is not an address this emulator serves. The replay classifies the Url member as host_not_own: the textual value equals the recording, but the host it names is not the one the emulator is reached on, so following it leaves the emulated environment entirely.

AWS: GetOpenIDConnectProvider answers 200 with Url, the OIDC identity provider's issuer host and path as registered by CreateOpenIDConnectProvider. Smithy (services/service-com-amazonaws-iam-awsidentitymanagementv20100508): GetOpenIDConnectProvider output member Url -> OpenIDConnectProviderUrlType, @length min 1 max 255; errors InvalidInputException (InvalidInput, 400), NoSuchEntityException (NoSuchEntity, 404), ServiceFailureException (ServiceFailure, 500). The model does not constrain which host the Url names, so for the host's reachability this is recorded behavior only: in the recording the provider was registered against the account's own Cognito user-pool issuer, and in AWS that issuer host is a live endpoint whose /.well-known/openid-configuration document and JWKS a relying party can actually fetch. The requirement is therefore relational, not literal: the Url an IAM OIDC provider publishes must name the issuer endpoint that is actually served for that provider's identity source in the environment answering the call. Its fixed part is the issuer path shape (a user-pool issuer is <cognito-idp host>/<user-pool-id>); its variable parts are the host and the user-pool id, both taken from the request that created the provider and from the environment that serves that pool.

Emulator: answers 200 with the Url member set to the public AWS Cognito host plus the pool id (host cognito-idp.<region>.amazonaws.com with path /<user-pool-id>), a host the emulator does not serve and does not resolve to its own data listener. The replay reports the member as host_not_own rather than a value mismatch, i.e. the string round-trips but the announced address is not the address the emulator is reached on. The pool itself was created in, and is served by, the emulator's own cognito-idp surface, so the provider advertises an issuer that exists nowhere in the emulated environment.

Why: a client that reads an IAM OIDC provider in order to use it does not treat Url as an opaque label - it fetches <Url>/.well-known/openid-configuration, then the jwks_uri from that document, to validate tokens or to confirm the provider's thumbprint. Against the emulator that fetch is directed at a public internet host instead of the emulator, so it either fails outright in a sealed environment or silently reaches real AWS; every OIDC-federation flow built on the provider (web-identity token validation, thumbprint verification, discovery-driven audience checks) therefore cannot be exercised against the emulator at all, even though every IAM call in the flow answered 200. The open issue 20261207T211628Z-cognito-idp-4-net-new-causes-the-hosted.md records the same class of fault on cognito-idp's own hosted-UI/OAuth2 prefix domain and its openid-configuration document; it does not cover IAM's GetOpenIDConnectProvider response, which is a separate surface and is filed here.

Fix: the GetOpenIDConnectProvider handler's serialization of the Url member, together with whatever stores the provider's issuer at CreateOpenIDConnectProvider time - the issuer host must be rewritten to the address the emulator actually serves that identity source on (the same host:port the caller reached) while keeping the issuer path (the user-pool id) intact, rather than being persisted and replayed as the public AWS host.

Traces: iam-add-client-id-to-openid-connect-provider#task#4 (GetOpenIDConnectProvider, 200 -> 200, $.GetOpenIDConnectProviderResponse.GetOpenIDConnectProviderResult.Url).

## Evidence
Fixture iam-add-client-id-to-openid-connect-provider, step task#4, service iam, operation GetOpenIDConnectProvider. Expected status 200, actual status 200 - the divergence is in the response body.

Replay detail, verbatim:
  $.GetOpenIDConnectProviderResponse.GetOpenIDConnectProviderResult.Url: host_not_own (expected 'cognito-idp.us-west-2.amazonaws.com/us-west-2_6fc635ea2', got 'cognito-idp.us-west-2.amazonaws.com/us-west-2_6fc635ea2')

Divergence key: service=iam|GetOpenIDConnectProvider|status=200->200|keys=$.GetOpenIDConnectProviderResponse.GetOpenIDConnectProviderResult.Url
Affected steps in the cluster: iam-add-client-id-to-openid-connect-provider#task#4 (affected_count 1). stub_path empty, owned_by empty - no open issue carries this replay key.

The two strings are identical, so this is not a text mismatch: the verdict host_not_own records that the host the emulator announced in Url is not an address the emulator serves. The region token and the user-pool id in the value are per-environment values from the recording and are not themselves the requirement; the requirement is that the issuer host published for the provider be the host serving that user pool in the environment answering the call, with the issuer path (/<user-pool-id>) preserved.

## Steps to Reproduce
1. Clone the repository and boot the emulator built from that checkout.
2. Replay wire fixture iam-add-client-id-to-openid-connect-provider and let it run through step task#4.
3. The fixture creates a Cognito user pool on the emulator, registers an IAM OIDC provider for that pool's issuer, adds a client id to it with AddClientIDToOpenIDConnectProvider, then calls GetOpenIDConnectProvider for the provider ARN.
4. Read $.GetOpenIDConnectProviderResponse.GetOpenIDConnectProviderResult.Url in the 200 response: it names cognito-idp.<region>.amazonaws.com/<user-pool-id>, a public AWS host.
5. Resolve/fetch https://<Url>/.well-known/openid-configuration from the replay client: it does not reach the emulator's data listener (the host the GetOpenIDConnectProvider call itself was made against) and no discovery document for the emulator-created pool is served there.
