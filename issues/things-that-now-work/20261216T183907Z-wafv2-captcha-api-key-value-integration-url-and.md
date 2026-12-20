Issue-Source: trace-sweep-divergence
Issue-Trace: wafv2-api-key-lifecycle
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wafv2-api-key-lifecycle wafv2-delete-apikey-nonexistent-rejected wafv2-list-api-keys-unissued-next-marker-rejected wafv2-catalog-describe-all-managed-products wafv2-catalog-describe-all-managed-products-cloudfront
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2|CreateAPIKey|2xx->2xx|$.APIKey
Issue-Key: wafv2|ListAPIKeys|2xx->2xx|$.ApplicationIntegrationURL
Issue-Key: wafv2|DescribeAllManagedProducts|2xx->2xx|$.ManagedProducts[*]
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 3ca81c0839a26734618ba105684cabb620172b06

# wafv2: CAPTCHA API-key value, integration URL and managed-product catalog are emulator-local placeholders

> _Note: this issue was identified against the code base at commit `3ca81c0839a26734618ba105684cabb620172b06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAPIKey, ListAPIKeys, DescribeAllManagedProducts

## Description
Three net-new wafv2 causes, all 200-status response-content divergences in which the emulator substitutes a locally generated placeholder for a value AWS composes to a WAF-specific shape. Each cause is independent and must be closed separately. No open wafv2 issue covers any of them: the open issues 20261026T120000Z-wafv2-two-refusals-carry-the-right-class-but-not-wafs-own-sentence (error sentences for Challenge immunity / invalid version key) and 20261025T231222Z-wafv2-getrevenuestatistics-stub (unimplemented op) concern other operations.

Cause 1 of 3: CreateAPIKey returns a key that is not in WAF's API-key encoding (severity MEDIUM).
AWS: Smithy wafv2 CreateAPIKey -> CreateAPIKeyResponse.APIKey, target APIKey (@length min 1 max 2048, @pattern \S), documented on APIKeySummary.APIKey as "The generated, encrypted API key. You can copy this for use in your JavaScript CAPTCHA integration." The model does not state the encoding, so: recorded behavior only - the recording shows the APIKey as a single opaque encrypted token in WAF's own base64 encoding, with no vendor prefix, which the client passes verbatim to the CAPTCHA JS integration and which ListAPIKeys echoes back for the same scope and token domains. Status 200, no error.
Emulator: status 200, but $.APIKey is a value the fixture's shape assertion rejects - the emulator emits a token built from its generic opaque-handle factory: a literal 'f-' prefix followed by base64url characters ('-' and '_'), e.g. the replayed value 'f-PKIR5up5nuTk9cg7s73Pg_...' (that literal string is one run's value, not a requirement; the requirement is the encoding class - an unprefixed WAF-encoded key).
Why: a client that takes the APIKey and hands it to the CAPTCHA JavaScript integration, or that decodes/validates it before use, rejects or mis-parses a token carrying a non-WAF prefix and a different alphabet. Any assertion that the returned key has WAF's API-key shape fails against the emulator even though the request succeeded.
Fix: the CreateAPIKey handler's key generation (and whatever state record ListAPIKeys reads it back from), which must mint keys in WAF's API-key encoding instead of delegating to the generic handle factory.
Traces: wafv2-api-key-lifecycle#task#1; also wafv2-delete-apikey-nonexistent-rejected#task#4.

Cause 2 of 3: ListAPIKeys.ApplicationIntegrationURL is the emulator's own listener address instead of a CAPTCHA SDK URL (severity MEDIUM).
AWS: Smithy wafv2 ListAPIKeys -> ListAPIKeysResponse.ApplicationIntegrationURL, target OutputUrl, documented "The CAPTCHA application integration URL, for use in your JavaScript implementation." The model does not state the URL template, so: recorded behavior only - the recording shows the URL composed as https://<integration-id>.<region>.captcha-sdk.awswaf.com/<integration-id>/ : scheme https, a per-account/scope hex integration id as the leftmost label, the region of the request as the next label, the fixed suffix captcha-sdk.awswaf.com, and a path that repeats the same integration id and ends in '/'. The hex id itself is a per-environment value; the region label, the captcha-sdk.awswaf.com suffix and the id-repeating path are the shape. Status 200, no error.
Emulator: status 200 with $.ApplicationIntegrationURL = 'https://127.0.0.1:40315/aa730e0b0523/' - the emulator announces its own loopback host and data-listener port in place of the CAPTCHA SDK domain, keeping only the trailing id path segment, so the replay classifies the value as resource_not_identified. (The specific host/port of a run is not the finding; publishing a URL with no region label and no captcha-sdk.awswaf.com suffix is.)
Why: a client that reads ApplicationIntegrationURL to load the CAPTCHA SDK, or that parses it to recover the integration id and the region, gets a URL whose authority carries neither, so SDK loading and any region/id extraction break. It is also not an address that identifies the API-key integration resource at all.
Fix: the ListAPIKeys response serializer's composition of ApplicationIntegrationURL, which must build the host from the integration id plus the request's region plus the captcha-sdk.awswaf.com suffix rather than from the emulator's bound listener address.
Traces: wafv2-api-key-lifecycle#task#2; also wafv2-delete-apikey-nonexistent-rejected#task#1, wafv2-delete-apikey-nonexistent-rejected#task#3, wafv2-list-api-keys-unissued-next-marker-rejected#task#2.

Cause 3 of 3: DescribeAllManagedProducts omits every Amazon Web Services Marketplace managed rule group (severity HIGH).
AWS: Smithy wafv2 DescribeAllManagedProducts(Scope) -> ManagedProducts: list<ManagedProductDescriptor>, whose doc is "The properties of a managed product, such as an Amazon Web Services Managed Rules rule group or an Amazon Web Services Marketplace managed rule group", with ProductLink documented "For Amazon Web Services Marketplace managed rule groups only, the link to the rule group product page." Recorded behavior shows the catalog is the full set of managed products available for the scope - the AWS-vendor rule groups followed by the Marketplace vendor products (VendorName values such as F5 and ThreatSTOP, each with a ProductLink to its marketplace page, SnsTopicArn 'n/a' and IsVersioningSupported false) - 46 descriptors in total for both REGIONAL and CLOUDFRONT scope. Status 200, no error.
Emulator: status 200, but the list agrees only through index 10: from $.ManagedProducts[11] through $.ManagedProducts[45] every expected Marketplace descriptor is absent and the positions are filled with further AWS-vendor entries (index 11 returns AWS/AWSManagedRulesCommonRuleSet where F5/OWASP_Managed is expected, index 12 returns AWS/AWSManagedRulesAdminProtectionRuleSet where ThreatSTOP/Managed_ITAR_OFAC is expected, and so on), i.e. the emulator serves only the AWS-managed subset and no Marketplace products. The same truncated catalog is served for CLOUDFRONT scope.
Why: a client enumerating the catalog to discover purchasable/managed rule groups never sees any Marketplace product, and a client resolving a ProductId or ProductLink from a position in the list gets the wrong product entirely, so subsequent calls that take a ProductId (subscription, rule-group reference) are made against a product the user did not choose.
Fix: the DescribeAllManagedProducts handler's static managed-product catalog in the wafv2 crate, which must carry the Marketplace vendor descriptors (VendorName, ManagedRuleSetName, ProductId, ProductLink, ProductTitle, ProductDescription, SnsTopicArn, IsVersioningSupported, IsAdvancedManagedRuleSet) in addition to the AWS-vendor rows, in the catalog order the recording shows.
Traces: wafv2-catalog-describe-all-managed-products#task#1; also wafv2-catalog-describe-all-managed-products-cloudfront#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up; 400 steps, 388 passed, 12 mismatched, score 97.0%) reported exactly 3 divergence clusters, all service=wafv2, all verdict=mismatch, none with a stub_path and none owned_by an open issue.

Cause 1 - CreateAPIKey, fixture wafv2-api-key-lifecycle step task#1 (cluster of 2: wafv2-api-key-lifecycle#task#1, wafv2-delete-apikey-nonexistent-rejected#task#4):
  expected status 200, actual status 200
  detail: $.APIKey: value_mismatch (expected '<shaped-not-asserted>', got 'f-PKIR5up5nuTk9cg7s73Pg_ktuvW3RP5craRF0CJgeOiLIqvHcjYN6HoHOAnr_mfmF9UfWLcjxNYZ8XUeXzJO2QwjkU')
  i.e. expected an unprefixed WAF-encoded API key; got the emulator's 'f-'-prefixed base64url handle.

Cause 2 - ListAPIKeys, fixture wafv2-api-key-lifecycle step task#2 (cluster of 4: wafv2-api-key-lifecycle#task#2, wafv2-delete-apikey-nonexistent-rejected#task#1, wafv2-delete-apikey-nonexistent-rejected#task#3, wafv2-list-api-keys-unissued-next-marker-rejected#task#2):
  expected status 200, actual status 200
  detail: $.ApplicationIntegrationURL: resource_not_identified (expected 'https://d1bdd7b0ad06.us-west-2.captcha-sdk.awswaf.com/d1bdd7b0ad06/', got 'https://127.0.0.1:40315/aa730e0b0523/')
  Fixed part of the expected value: the '<region>.captcha-sdk.awswaf.com' authority suffix and the '/<integration-id>/' path; variable part: the integration id and the region.

Cause 3 - DescribeAllManagedProducts, fixture wafv2-catalog-describe-all-managed-products step task#1 (cluster of 2, the second being the CLOUDFRONT-scope fixture wafv2-catalog-describe-all-managed-products-cloudfront#task#1):
  expected status 200, actual status 200
  divergent keys: $.ManagedProducts[11] .. $.ManagedProducts[45] (35 positions)
  detail (first two): [11] expected {VendorName 'F5', ManagedRuleSetName 'OWASP_Managed', ProductId 'b2430cdc-707c-418d-b253-871f4c0bd53d', ProductTitle 'Web Exploits OWASP Rules', ProductLink 'https://aws.amazon.com/marketplace/pp/B077PJGPWH', SnsTopicArn 'n/a', IsVersioningSupported false}, got {VendorName 'AWS', ManagedRuleSetName 'AWSManagedRulesCommonRuleSet', ProductId 'be970441-e25f-48c9-a2a2-86b87dea319e', ...}; [12] expected {VendorName 'ThreatSTOP', ManagedRuleSetName 'Managed_ITAR_OFAC', ProductId '7cd28b45-fb89-4438-a5e9-4cce76c65a09', ...}, got {VendorName 'AWS', ManagedRuleSetName 'AWSManagedRulesAdminProtectionRuleSet', ...}.

Model evidence: Smithy services/service-com-amazonaws-wafv2-awswaf-20190729 - CreateAPIKeyResponse.APIKey @length 1..2048 @pattern \S; ListAPIKeysResponse.ApplicationIntegrationURL (OutputUrl) doc "The CAPTCHA application integration URL, for use in your JavaScript implementation."; ManagedProductDescriptor doc covers "an Amazon Web Services Managed Rules rule group or an Amazon Web Services Marketplace managed rule group" and ProductLink is "For Amazon Web Services Marketplace managed rule groups only".

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from the checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Cause 1: replay fixture wafv2-api-key-lifecycle step task#1 - CreateAPIKey{Scope, TokenDomains} returns 200 with $.APIKey carrying the emulator's 'f-' prefix and base64url alphabet instead of an unprefixed WAF-encoded key (also wafv2-delete-apikey-nonexistent-rejected#task#4).
4. Cause 2: replay fixture wafv2-api-key-lifecycle step task#2 - ListAPIKeys{Scope} returns 200 with $.ApplicationIntegrationURL pointing at the emulator's own host:port instead of https://<integration-id>.<region>.captcha-sdk.awswaf.com/<integration-id>/ (also wafv2-delete-apikey-nonexistent-rejected#task#1 and #task#3, wafv2-list-api-keys-unissued-next-marker-rejected#task#2).
5. Cause 3: replay fixture wafv2-catalog-describe-all-managed-products step task#1 - DescribeAllManagedProducts{Scope: REGIONAL} returns 200 with 11 matching descriptors and then AWS-vendor entries at indices 11..45 where the Marketplace vendor descriptors (F5, ThreatSTOP, ...) are expected; repeat with Scope CLOUDFRONT via wafv2-catalog-describe-all-managed-products-cloudfront#task#1 for the same result.
6. A fix must make all three replays pass; re-replay every fixture/step listed above before closing.
