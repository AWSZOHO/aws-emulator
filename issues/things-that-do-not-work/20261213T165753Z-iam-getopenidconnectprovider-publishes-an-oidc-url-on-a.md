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
Issue-Commit: 1acca4acf534a7f8cebd35eac43e9b00ab09baee

# iam GetOpenIDConnectProvider publishes an OIDC Url on a host the emulator does not serve

> _Note: this issue was identified against the code base at commit `1acca4acf534a7f8cebd35eac43e9b00ab09baee`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetOpenIDConnectProvider

## Description
Cause 1 of 1: GetOpenIDConnectProvider returns the provider's `Url` naming an external identity-provider host that the emulator does not answer on, so the OIDC discovery address the response hands a client leads outside the emulator.

AWS: GetOpenIDConnectProvider returns `Url`, documented as "The URL that the IAM OIDC provider resource object is associated with" (Smithy: GetOpenIDConnectProvider.Url -> OpenIDConnectProviderUrlType, @length min 1 max 255; errors InvalidInput/400, NoSuchEntity/404, ServiceFailure/500). The value is the provider URL supplied to CreateOpenIDConnectProvider (Smithy: CreateOpenIDConnectProvider.Url, required), stored without its scheme and echoed back verbatim on the read path. On real AWS that host is the real identity provider's host and is genuinely reachable: a relying party can fetch `https://<Url>/.well-known/openid-configuration` at the address the response names.

Emulator: the emulator echoes the recorded provider host back unchanged — the replay reports verdict `host_not_own` on `$.GetOpenIDConnectProviderResponse.GetOpenIDConnectProviderResult.Url`, with expected and actual text identical (an OIDC issuer host of the form `cognito-idp.<region>.amazonaws.com/<user-pool-id>` in this recording), on an otherwise HTTP 200 response. The host component of that Url is not a host the emulator serves or is reached on: the emulator announces an address other than its own, so nothing answers there inside the hermetic environment. The status (200) and every other member of the response (ClientIDList, ThumbprintList, CreateDate, Tags) match.

Why: a client that does anything with the returned Url beyond printing it — OIDC discovery, JWKS fetch, issuer comparison against a live metadata document, any federation bring-up driven off the provider read path — is pointed at a host outside the emulator. It then either escapes to the public internet or fails name resolution, and the federation flow the fixture exercises cannot be completed against the emulator at all. Every other published-endpoint member in this project (service endpoints, registry URIs, DNS names) must resolve to the address the emulator is reached on for the same reason.

Fix: the IAM OIDC-provider state and the GetOpenIDConnectProvider response serializer in the IAM service crate. The provider URL must be published on a host the emulator serves — the authority it is reached on — with the provider path (the issuer path component, e.g. the user-pool segment) preserved intact, exactly as the emulator already rewrites other announced endpoints; the stored provider identity (ARN, ClientIDList, ThumbprintList, CreateDate) is unaffected. No status or error-code change is required: the response stays 200.

Traces: iam-add-client-id-to-openid-connect-provider#task#4 (GetOpenIDConnectProvider, expected 200 / actual 200, Url host_not_own). No open issue covers the OIDC provider read path — a search of the open issues for "OpenIDConnect" returns nothing, and the other open iam issues on this corpus (e.g. 20261211T194948Z-iam-aws-managed-policy-catalog-and-service-last-accessed.md, 20261212T144642Z-iam-2-net-new-causes-attachgrouppolicy-arn-shape.md) concern the managed-policy catalog and ARN-shape rejections, not published hosts.

## Evidence
Fixture iam-add-client-id-to-openid-connect-provider, step task#4, operation GetOpenIDConnectProvider.
Expected status 200; actual status 200.
Divergence key: service=iam|GetOpenIDConnectProvider|status=200->200|keys=$.GetOpenIDConnectProviderResponse.GetOpenIDConnectProviderResult.Url
Detail: $.GetOpenIDConnectProviderResponse.GetOpenIDConnectProviderResult.Url: host_not_own (expected 'cognito-idp.us-west-2.amazonaws.com/us-west-2_fc0094c97', got 'cognito-idp.us-west-2.amazonaws.com/us-west-2_fc0094c97')
The two strings are byte-identical: the divergence is not a value mismatch but host ownership — the emulator publishes an issuer host it does not serve. The region, user-pool id and account in that string are per-recording values filling the template `cognito-idp.<region>.amazonaws.com/<user-pool-id>`; the requirement is that whatever issuer the provider was created with is republished on an authority the emulator answers on, path preserved, not that this particular string appear.
Affected steps in cluster (1): iam-add-client-id-to-openid-connect-provider#task#4.
Smithy (services/service-com-amazonaws-iam-awsidentitymanagementv20100508): GetOpenIDConnectProvider output member Url -> OpenIDConnectProviderUrlType @length(min 1, max 255); doc "The URL that the IAM OIDC provider resource object is associated with."; CreateOpenIDConnectProvider input member Url required.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus), or drive the steps by hand:
2. CreateOpenIDConnectProvider with Url set to an external OIDC issuer (the fixture uses a Cognito user-pool issuer of the form cognito-idp.<region>.amazonaws.com/<user-pool-id>), a ClientIDList and a ThumbprintList.
3. AddClientIDToOpenIDConnectProvider for that provider ARN (fixture steps task#1..task#3).
4. GetOpenIDConnectProvider with the returned OpenIDConnectProviderArn (fixture iam-add-client-id-to-openid-connect-provider, step task#4).
5. Observe GetOpenIDConnectProviderResult.Url: its host component is the external issuer host, which the emulator does not serve and is not reached on. Attempting OIDC discovery against the returned Url (GET https://<Url>/.well-known/openid-configuration) leaves the emulator instead of being answered by it.
