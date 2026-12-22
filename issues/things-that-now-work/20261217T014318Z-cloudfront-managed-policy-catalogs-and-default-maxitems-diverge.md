Issue-Source: trace-sweep-divergence
Issue-Trace: cloudfront-catalog-list-cache-policies
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudfront-catalog-list-cache-policies cloudfront-catalog-list-origin-request-policies cloudfront-catalog-list-response-headers-policies
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|ListCachePolicies|2xx->2xx|$.CachePolicyList.Items.CachePolicySummary[*]
Issue-Key: cloudfront|ListCachePolicies|2xx->2xx|$.CachePolicyList.MaxItems
Issue-Key: cloudfront|ListOriginRequestPolicies|2xx->2xx|$.OriginRequestPolicyList.Items.OriginRequestPolicySummary[*]
Issue-Key: cloudfront|ListOriginRequestPolicies|2xx->2xx|$.OriginRequestPolicyList.MaxItems
Issue-Key: cloudfront|ListOriginRequestPolicies|2xx->2xx|$.OriginRequestPolicyList.Quantity
Issue-Key: cloudfront|ListResponseHeadersPolicies|2xx->2xx|$.ResponseHeadersPolicyList.Items.ResponseHeadersPolicySummary[*]
Issue-Key: cloudfront|ListResponseHeadersPolicies|2xx->2xx|$.ResponseHeadersPolicyList.MaxItems
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: f505a4f5087a7113b3837e23ea265afd6823d384

# CloudFront managed-policy catalogs and default MaxItems diverge from AWS

> _Note: this issue was identified against the code base at commit `f505a4f5087a7113b3837e23ea265afd6823d384`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCachePolicies

## Description
The three managed-policy catalogs the emulator serves do not match AWS's published managed policies (ids, names, comments, header casing, and the number of policies), and all three list operations echo the wrong default MaxItems. Managed policy ids and names are fixed AWS-wide values, not per-run values, so they are requirements.

Cause 1 of 3: ListCachePolicies echoes MaxItems 1000 and serves a managed cache-policy catalog whose entries differ from AWS's.
AWS: Smithy ListCachePolicies (GET /2020-05-31/cache-policy, success 200) returns CachePolicyList with required MaxItems ('The maximum number of cache policies requested') and Quantity. With no MaxItems in the query, the recording shows MaxItems 100 — CloudFront's default page size. The recorded managed catalog carries, among others, Managed-CachingOptimizedForUncompressedObjects (Id b2884449-e4de-46a7-ac36-70bc7f1ddd6d) with Comment 'Default policy when compression is disabled', and Managed-Elemental-MediaPackage (Id 08627262-05a9-4f76-9ded-b50ca2e3a84f) with Comment 'Policy for Elemental MediaPackage Origin'.
Emulator: MaxItems 1000, and 13 of the CachePolicySummary entries (indices 2-14) do not match — e.g. Managed-CachingOptimizedForUncompressedObjects is served with Comment 'Policy with caching enabled that does not support compression', and entries of the recorded catalog are absent.
Why: a client that resolves a managed cache policy by name/id (the documented way to attach one to a cache behavior) gets a different id or no entry at all, and a client paginating on the echoed MaxItems computes the wrong page size.
Fix: the managed-policy seed data behind ListCachePolicies in the cloudfront service crate (catalog contents) plus the default MaxItems applied when the query parameter is absent.
Traces: cloudfront-catalog-list-cache-policies#task#1.

Cause 2 of 3: ListOriginRequestPolicies echoes MaxItems 1000, is short one managed policy, and spells whitelisted header names in the wrong case.
AWS: ListOriginRequestPolicies returns OriginRequestPolicyList with required MaxItems and Quantity; the recording has MaxItems 100 and Quantity 8. Managed-CORS-S3Origin (Id 88a5eaf4-2fd4-4709-b370-b4c650ea3fcf) has Comment 'Policy for S3 origin with CORS' and whitelists the headers lowercased ('origin', 'access-control-request-headers', 'access-control-request-method'); Managed-CORS-CustomOrigin has Id 59781a5b-3903-41f3-afcb-af62929ccde1.
Emulator: MaxItems 1000, Quantity 7 (one managed policy missing), Managed-CORS-S3Origin Comment 'Policy to forward the CORS request headers, for CORS requests to an Amazon S3 origin' with headers title-cased ('Origin', 'Access-Control-Request-Headers', 'Access-Control-Request-Method'), and Managed-CORS-CustomOrigin served under Id 216adef6-5c7f-47e4-b989-5492eafa07d3.
Why: a client that looks a managed origin-request policy up by id gets 404/none, and one that compares the forwarded-header list byte-for-byte sees different casing than AWS returns.
Fix: the managed origin-request-policy seed data and the default MaxItems in the ListOriginRequestPolicies handler.
Traces: cloudfront-catalog-list-origin-request-policies#task#1.

Cause 3 of 3: ListResponseHeadersPolicies echoes MaxItems 1000 and serves Managed-CORS-and-SecurityHeadersPolicy under a non-AWS id.
AWS: ListResponseHeadersPolicies returns ResponseHeadersPolicyList with required MaxItems (recorded 100 when the query omits it); Managed-CORS-and-SecurityHeadersPolicy has Id e61eb60c-9c35-4d20-a928-2b84e02af89c.
Emulator: MaxItems 1000 and that policy served as Id e61eb345-f6c1-4b97-f0d2-0bdcb2b0b6d3.
Why: attaching the managed CORS-and-security-headers policy by its documented id fails against the emulator.
Fix: the managed response-headers-policy seed data and the default MaxItems in the ListResponseHeadersPolicies handler.
Traces: cloudfront-catalog-list-response-headers-policies#task#1.

## Evidence
Cluster service=cloudfront|ListCachePolicies|status=200->200: "$.CachePolicyList.MaxItems: value_mismatch (expected '100', got '1000')" plus CachePolicySummary[2]..[14] missing/mismatched, e.g. Comment expected 'Default policy when compression is disabled', got 'Policy with caching enabled that does not support compression'. Cluster service=cloudfront|ListOriginRequestPolicies|status=200->200: "$.OriginRequestPolicyList.MaxItems: value_mismatch (expected '100', got '1000')", "$.OriginRequestPolicyList.Quantity: value_mismatch (expected '8', got '7')", Managed-CORS-S3Origin headers expected {'origin','access-control-request-headers','access-control-request-method'} got {'Origin','Access-Control-Request-Headers','Access-Control-Request-Method'}, Managed-CORS-CustomOrigin Id expected 59781a5b-3903-41f3-afcb-af62929ccde1 got 216adef6-5c7f-47e4-b989-5492eafa07d3. Cluster service=cloudfront|ListResponseHeadersPolicies|status=200->200: "$.ResponseHeadersPolicyList.MaxItems: value_mismatch (expected '100', got '1000')" and Managed-CORS-and-SecurityHeadersPolicy Id expected e61eb60c-9c35-4d20-a928-2b84e02af89c got e61eb345-f6c1-4b97-f0d2-0bdcb2b0b6d3.

## Steps to Reproduce
1. Replay cloudfront-catalog-list-cache-policies#task#1: GET /2020-05-31/cache-policy with no MaxItems — expect CachePolicyList.MaxItems 100 and AWS's managed catalog, observe MaxItems 1000 and divergent summaries. 2. Replay cloudfront-catalog-list-origin-request-policies#task#1: GET /2020-05-31/origin-request-policy — expect MaxItems 100 and Quantity 8 with lowercase whitelisted CORS header names, observe 1000/7 and title-cased names. 3. Replay cloudfront-catalog-list-response-headers-policies#task#1: GET /2020-05-31/response-headers-policy — expect MaxItems 100 and Managed-CORS-and-SecurityHeadersPolicy at id e61eb60c-9c35-4d20-a928-2b84e02af89c.

## Resolution

Fixed:

- the `MaxItems` the three policy listings report is now the page bound they applied (the
  request's value clamped to the service's page bound), for all three causes;
- `Managed-CORS-and-SecurityHeadersPolicy` is served under the published id
  `e61eb60c-9c35-4d20-a928-2b84e02af89c` (cause 3 complete; its recorded unit replays clean);
- the published descriptions of `Managed-CachingOptimizedForUncompressedObjects`,
  `Managed-Elemental-MediaPackage`, `Managed-CORS-S3Origin` and `Managed-CORS-CustomOrigin`;
- every published cache policy and origin request policy now names its headers in the
  normalised (lowercase) form the service reports them in.

Still open, carried by this report rather than closed:

- the cache-policy catalogue entries for `Managed-Amplify`, the eight `Managed-Amplify-*`
  policies and the two `Managed-UseOriginCacheControlHeaders` policies, and
- the eighth managed origin request policy (`OriginRequestPolicyList.Quantity` 7 vs 8) with the
  descriptions of `Managed-AllViewerAndCloudFrontHeaders-2022-06` and
  `Managed-Elemental-MediaTailor-PersonalizedManifests`.

Their published descriptions, and the identifiers of the entries AWS does not document, are
not in the Smithy model and are not quoted anywhere in this report, so serving them would mean
writing guessed text and minted UUIDs into the catalogue as if they were AWS's. They are left
as they are until the published values are available.
