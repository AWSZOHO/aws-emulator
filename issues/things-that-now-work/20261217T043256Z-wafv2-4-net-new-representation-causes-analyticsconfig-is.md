Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: wafv2.webacl-analytics-mode-follows-create-and-update wafv2.bot-control-catalog-lists-targeted-rules-their-labels-and-versions-past-3 wafv2.data-protection-substitutes-a-protected-header-in-sampled-requests wafv2.geo-match-forwarded-ip-fallback-and-the-xx-country-label-of-an-unlocated-address
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2.webacl-analytics-mode-follows-create-and-update|run#15|AssertionError|assert not present, f"an update omitting AnalyticsConfig still returns it with mode {mode!r}"
Issue-Key: wafv2.bot-control-catalog-lists-targeted-rules-their-labels-and-versions-past-3|run#6|AssertionError|assert newer, f"no Bot Control version past Version_3.0 is listed: {listed!r}"
Issue-Key: wafv2.data-protection-substitutes-a-protected-header-in-sampled-requests|run#19|AssertionError|assert headers.get(_PROTECTED) == "REDACTED", (
Issue-Key: wafv2.geo-match-forwarded-ip-fallback-and-the-xx-country-label-of-an-unlocated-address|_await_tag#18|AssertionError|assert time.monotonic() < deadline, f"no sample under {metric!r} carried {tag!r}: {sorted(found)!r}"
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: e35d31dd1af54e4bb84b0d2c968d4d6806306a1e

# wafv2: 4 net-new representation causes — AnalyticsConfig is never cleared, the Bot Control version catalog stops at 3.0, sampled requests are not data-protection redacted, and no forwarded-IP geo label is sampled

> _Note: this issue was identified against the code base at commit `e35d31dd1af54e4bb84b0d2c968d4d6806306a1e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateWebACL

## Description
Four net-new root causes in what the wafv2 control plane reads back, each grounded in a failing behavioral check of wafv2. Related open issue which does NOT carry these replay keys: 20261217T011258Z-wafv2-managed-rule-group-catalog-is-missing-the-api.md.

Cause 1 of 4: an UpdateWebACL that omits AnalyticsConfig does not clear the stored setting.
AWS: AnalyticsConfig is an optional member of CreateWebACL/UpdateWebACL (Smithy: UpdateWebACL input AnalyticsConfig, optional) and UpdateWebACL replaces the web ACL's configuration wholesale: a request that states AnalyticsConfig stores that mode (CROSS_REGION when asked, DISABLED when switched off), and a request that OMITS it leaves the web ACL with no security-analytics configuration at all, so GetWebACL afterwards does not return an AnalyticsConfig member. Docs: web-acl-security-analytics-enabling.
Emulator: after an update that omits AnalyticsConfig, GetWebACL still returns AnalyticsConfig with Mode 'DISABLED' — the member is present where AWS omits it, so an omitted optional member is treated as 'keep/default' instead of 'clear'.
Why: a client that reads the web ACL back to see whether analytics is configured sees a configuration object that AWS would not return, so round-tripping GetWebACL into UpdateWebACL, or diffing the ACL against a desired state, reports a difference that does not exist and can never be reconciled.
Fix: the AnalyticsConfig handling in the UpdateWebACL handler and the GetWebACL projection — an absent member must clear the stored configuration and read back as absent.
Traces: wafv2.webacl-analytics-mode-follows-create-and-update.

Cause 2 of 4: the Bot Control managed-rule-group version catalog stops at Version_3.0.
AWS: ListAvailableManagedRuleGroupVersions for AWS/AWSManagedRulesBotControlRuleSet reports the vendor's published static versions, which now extend past Version_3.0, and names a CurrentDefaultVersion among them; DescribeManagedRuleGroup for a listed version reports its rules, their labels and capacity. Recorded behavior only for the catalog contents: AWS publishes versions beyond 3.0 for this group.
Emulator: the catalog lists exactly ['Version_3.0', 'Version_2.0', 'Version_1.0'] — no version past 3.0 exists, so a client pinning a current static version cannot, and the targeted rules/labels the newer versions publish are unreachable.
Why: version pinning is the documented way to adopt a managed rule group safely. A client that pins the version it uses in production gets a refusal here, and one that reads the catalog to discover the newest version adopts a stale one.
Fix: the wafv2 managed-rule-group catalog data for AWSManagedRulesBotControlRuleSet — the published version list, its default, and each version's rule/label inventory.
Traces: wafv2.bot-control-catalog-lists-targeted-rules-their-labels-and-versions-past-3.

Cause 3 of 4: a header a DataProtectionConfig protects is not substituted in sampled requests.
AWS: a web ACL's DataProtectionConfig (Smithy: UpdateWebACL input DataProtectionConfig) applies to the request components WAF stores and shows: a header protected with the SUBSTITUTION action appears in GetSampledRequests with its value replaced by the fixed token `REDACTED`, never with the value the viewer sent.
Emulator: the sampled request carries the viewer's real header value — the sample read the protected header's cleartext ('hunter2' in the recording, a per-run secret) where AWS shows `REDACTED`.
Why: data protection exists so that credentials and personal data in request components are not persisted or displayed. An emulator that stores and serves the cleartext inverts the guarantee, and a client testing that its secrets never reach WAF's samples gets a false pass here and a false sense of safety.
Fix: the data-protection pass applied to request components before a sample is stored/projected by GetSampledRequests (and the same substitution on the logging path).
Traces: wafv2.data-protection-substitutes-a-protected-header-in-sampled-requests.

Cause 4 of 4: no sample carries the geo label produced under a forwarded-IP geo match.
AWS: a GeoMatchStatement with a ForwardedIPConfig labels every request it evaluates with the country label in the web ACL's label namespace — including `awswaf:clientip:geo:country:XX` for an address WAF cannot locate — and GetSampledRequests for the rule's metric reports those Labels on the sampled requests.
Emulator: no sample under the rule's metric carries the expected label at all; the sample list for the label is empty, so neither the forwarded-IP fallback nor the XX country label of an unlocated address is observable.
Why: country labels are how a client builds a second rule on a geo decision ('count here, block there'). If labels never appear on samples, the labelling pipeline cannot be verified and any rule chained to a geo label is untestable.
Fix: the geo-match evaluation's label emission and the Labels projection of GetSampledRequests.
Traces: wafv2.geo-match-forwarded-ip-fallback-and-the-xx-country-label-of-an-unlocated-address.

## Evidence
Cause 1 — wafv2.webacl-analytics-mode-follows-create-and-update [mismatch]:
  AssertionError: an update omitting AnalyticsConfig still returns it with mode 'DISABLED'
Expected: GetWebACL's WebACL has no 'AnalyticsConfig' key after an UpdateWebACL that does not state it.

Cause 2 — wafv2.bot-control-catalog-lists-targeted-rules-their-labels-and-versions-past-3 [mismatch]:
  AssertionError: no Bot Control version past Version_3.0 is listed: ['Version_3.0', 'Version_2.0', 'Version_1.0']

Cause 3 — wafv2.data-protection-substitutes-a-protected-header-in-sampled-requests [mismatch]:
  AssertionError: the protected header read 'hunter2' in the sample, expected 'REDACTED'
('hunter2' is the per-run secret the check sent; the requirement is the fixed token REDACTED in its place.)

Cause 4 — wafv2.geo-match-forwarded-ip-fallback-and-the-xx-country-label-of-an-unlocated-address [mismatch]:
  AssertionError: no sample under 'fwdgeorojl8khz' carried 'mll0jnytclyzr': []
(The metric and label names are per-run; the requirement is that the geo rule's country label appears on the sampled requests.)

## Steps to Reproduce
Cause 1: CreateWebACL with AnalyticsConfig {'Mode': 'CROSS_REGION'}, UpdateWebACL with {'Mode': 'DISABLED'}, then UpdateWebACL omitting AnalyticsConfig entirely; GetWebACL still returns AnalyticsConfig {'Mode': 'DISABLED'}.
Cause 2: ListAvailableManagedRuleGroupVersions(VendorName='AWS', Name='AWSManagedRulesBotControlRuleSet', Scope='REGIONAL', Limit=100) and page it — only Version_1.0..3.0 come back.
Cause 3: Create a web ACL with SampledRequestsEnabled and a DataProtectionConfig protecting a request header with SUBSTITUTION; send a request carrying that header through a protected resource and read GetSampledRequests — the header holds the sent value instead of 'REDACTED'.
Cause 4: Create a web ACL with a Count GeoMatchStatement carrying a ForwardedIPConfig, send requests whose forwarded address cannot be located, and read GetSampledRequests for the rule's metric — no sample carries the country label.
Or replay the checks named in trace_ids.
