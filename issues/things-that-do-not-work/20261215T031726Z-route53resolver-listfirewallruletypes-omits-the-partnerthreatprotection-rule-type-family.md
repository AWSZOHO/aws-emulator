Issue-Source: trace-sweep-divergence
Issue-Trace: route53resolver-catalog-list-firewall-rule-types
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53resolver-catalog-list-firewall-rule-types route53resolver-dns-firewall-rule-group-and-rules
Issue-Shape-Id: com.amazonaws.route53resolver#Route53Resolver
Issue-Key: route53resolver|ListFirewallRuleTypes|2xx->2xx|$.FirewallRuleTypes[*]
Issue-Finder-Service: com.amazonaws.route53resolver#Route53Resolver
Issue-Trace-Services: com.amazonaws.route53resolver#Route53Resolver
Issue-Commit: d753be6c1656a6bb1759d37f3cd9695aa047194c

# route53resolver ListFirewallRuleTypes omits the PartnerThreatProtection rule-type family

> _Note: this issue was identified against the code base at commit `d753be6c1656a6bb1759d37f3cd9695aa047194c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListFirewallRuleTypes

## Description
Cause 1 of 1: ListFirewallRuleTypes serves a rule-type catalog that is missing the PartnerThreatProtection variant, so every element of FirewallRuleTypes is shifted and no element carries SubscriptionInfo.

AWS: ListFirewallRuleTypes returns FirewallRuleTypes, a list of FirewallRuleTypeDefinition. Smithy (com.amazonaws.route53resolver): RuleTypeName documents the known values as FirewallAdvancedContentCategory, FirewallAdvancedThreatCategory, DnsThreatProtection and PartnerThreatProtection; FirewallRuleTypeDefinition.SubscriptionInfo is documented as present "for rule types that require an external subscription (today, only the PartnerThreatProtection variant)" and "Absent for rule types that are managed by Amazon Web Services and do not require a separate subscription", targeting SubscriptionInfo{VendorName, ProductId} where VendorName is the Marketplace seller (for example Palo Alto Networks) and ProductId is the Marketplace product identifier. The recorded response (status 200) begins the catalog with the PartnerThreatProtection entries — each with RuleType=PartnerThreatProtection, a PANW_* Value, a "Palo Alto Networks - <product>" DisplayName, the Description "Threat protection powered by Palo Alto Networks", and SubscriptionInfo{VendorName: "Palo Alto Networks", ProductId: "prod-..."} — and the Amazon-managed FirewallAdvancedContentCategory/FirewallAdvancedThreatCategory/DnsThreatProtection entries follow them. (The vendor name, product id and PANW_* value strings above are the recorded catalog's values; the requirement is that the PartnerThreatProtection family is served at all, with SubscriptionInfo populated, in the catalog's recorded order.)

Emulator: the response is still status 200 but the list starts straight at the Amazon-managed content categories (index 0 = {RuleType: FirewallAdvancedContentCategory, Value: ADULT_CONTENT, ...}, index 1 = ALCOHOL_AND_TOBACCO, index 2 = CRIMINAL_ACTIVITY, ...). No element in the served list has RuleType=PartnerThreatProtection and no element carries a SubscriptionInfo member at all. Because the partner block is absent from the head of the catalog, the whole list is off by that block and all 60 positions $.FirewallRuleTypes[0]..[59] report as diverging against the recording.

Why: a client enumerating the rule types a DNS Firewall advanced rule may reference never sees the PartnerThreatProtection variant, so a console or IaC flow that builds its rule-type picker (or validates a RuleType/Value pair) from this call cannot offer or accept a partner rule type, and code that reads SubscriptionInfo to tell a subscription-backed rule type from an Amazon-managed one finds the member missing on every entry and concludes no rule type needs a Marketplace subscription. Paginated callers (NextToken/MaxResults, items=FirewallRuleTypes) also get a different element at every offset than AWS returns.

Fix: the ListFirewallRuleTypes handler's static rule-type catalog (the seed data it serves from) — add the PartnerThreatProtection family with its SubscriptionInfo{VendorName, ProductId} populated, in the catalog order AWS returns, and keep SubscriptionInfo absent on the Amazon-managed entries; the serializer must emit the SubscriptionInfo structure when present.

Traces: route53resolver-catalog-list-firewall-rule-types#task#1 (representative), route53resolver-dns-firewall-rule-group-and-rules#task#12 (same cluster).

No existing open route53resolver issue covers this catalog gap; the related open issues (20261214T203447Z shape-asserted response values, 20261210T031544Z endpoint/rule update refusals) concern other operations.

## Evidence
Fixture route53resolver-catalog-list-firewall-rule-types, step task#1, ListFirewallRuleTypes. Expected status 200, actual status 200; the body diverges at every element.

Expected $.FirewallRuleTypes[0]: {"RuleType": "PartnerThreatProtection", "Value": "PANW_DYNAMIC_DNS_HOSTED_DOMAINS", "DisplayName": "Palo Alto Networks - Dynamic DNS Hosted Domains", "Description": "Threat protection powered by Palo Alto Networks", "SubscriptionInfo": {"VendorName": "Palo Alto Networks", "ProductId": "prod-mc6bdgaeu2tfm"}}
Actual   $.FirewallRuleTypes[0]: {"RuleType": "FirewallAdvancedContentCategory", "Value": "ADULT_CONTENT", "DisplayName": "Adult content", "Description": "Matches DNS queries for domains in the Amazon Web Services-managed adult content content category."}

Expected [1]: PartnerThreatProtection / PANW_PARKED_DOMAINS; actual [1]: FirewallAdvancedContentCategory / ALCOHOL_AND_TOBACCO.
Expected [2]: PartnerThreatProtection / PANW_PROXY_AVOIDANCE_AND_ANONYMIZERS; actual [2]: FirewallAdvancedContentCategory / CRIMINAL_ACTIVITY.
Expected [3]: PartnerThreatProtection / PANW_AD_TRACKING_DOMAINS; actual [3]: a further Amazon-managed content category.

The replay cluster reports keys $.FirewallRuleTypes[0] through $.FirewallRuleTypes[59] — i.e. all 60 served elements — as diverging, which is the shift produced by the absent partner block rather than 60 independent faults. No actual element carries RuleType=PartnerThreatProtection or a SubscriptionInfo member.

Smithy cited: ListFirewallRuleTypes output FirewallRuleTypes -> FirewallRuleTypeDefinitions -> FirewallRuleTypeDefinition{RuleType, Value, DisplayName, Description, SubscriptionInfo}; RuleTypeName doc lists PartnerThreatProtection as a known value; SubscriptionInfo{VendorName, ProductId}.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture route53resolver-catalog-list-firewall-rule-types, step task#1 (also reproduced by route53resolver-dns-firewall-rule-group-and-rules step task#12).
2. Equivalently: call route53resolver ListFirewallRuleTypes with no filters (optionally RuleType="PartnerThreatProtection").
3. Observe the 200 response body: FirewallRuleTypes begins with the Amazon-managed FirewallAdvancedContentCategory entries (ADULT_CONTENT first) and contains no element with RuleType="PartnerThreatProtection" and no SubscriptionInfo member on any element, whereas AWS leads the catalog with the PartnerThreatProtection entries, each carrying SubscriptionInfo{VendorName, ProductId}, before the Amazon-managed categories.
