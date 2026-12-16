Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: route53resolver.batch-update-firewall-rule-by-domain-list-applies-rule-type route53resolver.batch-create-firewall-rule-domain-list-with-threat-type-rejected route53resolver.delete-firewall-rule-type28-does-not-select-an-aaaa-rule-rejected route53resolver.update-firewall-rule-id-one-past-length-limit-rejected route53resolver.auto-allowlist-deny-lists-the-domain-in-the-rule-review-view
Issue-Shape-Id: com.amazonaws.route53resolver#Route53Resolver
Issue-Key: route53resolver.batch-update-firewall-rule-by-domain-list-applies-rule-type|run#16|AssertionError|assert resp.get("UpdateErrors", []) == [], f"the entry reported errors {resp['UpdateErrors']!r}"
Issue-Key: route53resolver.batch-create-firewall-rule-domain-list-with-threat-type-rejected|run#17|AssertionError|assert refusals == sorted([
Issue-Key: route53resolver.delete-firewall-rule-type28-does-not-select-an-aaaa-rule-rejected|run#16|AssertionError|assert (code, body) == (
Issue-Key: route53resolver.update-firewall-rule-id-one-past-length-limit-rejected|run#26|AssertionError|assert got == want, f"64-character domain list id: expected {want!r}, got {got!r}"
Issue-Key: route53resolver.auto-allowlist-deny-lists-the-domain-in-the-rule-review-view|_wait_for#23|AssertionError|raise AssertionError(f"{label} not seen within {limit_s:.0f}s; last read {value!r}")
Issue-Finder-Service: com.amazonaws.route53resolver#Route53Resolver
Issue-Trace-Services: com.amazonaws.route53resolver#Route53Resolver
Issue-Commit: 44ecfae3a6eb01d713005d3cb4d3f468073a72cd

# route53resolver firewall-rule selectors are mishandled: FirewallDomainListId is treated as a match source in batch updates, Qtype is ignored on delete, an unknown domain list reports the wrong not-found, and the DENIED review view adds a trailing dot

> _Note: this issue was identified against the code base at commit `44ecfae3a6eb01d713005d3cb4d3f468073a72cd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchUpdateFirewallRule

## Description
Five net-new root causes in how DNS Firewall rules are selected and projected. All five are route53resolver and none is carried by an open issue.

Cause 1 of 5: BatchUpdateFirewallRule refuses a legal entry that SELECTS its rule by FirewallDomainListId and SETS a FirewallRuleType. Failing check id: route53resolver.batch-update-firewall-rule-by-domain-list-applies-rule-type.
AWS: Smithy (route53resolver): BatchUpdateFirewallRule takes UpdateFirewallRuleEntries and models ValidationException; an update entry names its target rule by FirewallRuleGroupId plus FirewallDomainListId (or FirewallThreatProtectionId) — on UPDATE those members are the SELECTOR, not a match-source declaration, so an entry {FirewallRuleGroupId, FirewallDomainListId, Action: 'ALERT', FirewallRuleType: {DnsThreatProtection: {Value: 'DGA', ConfidenceThreshold: 'HIGH'}}} is accepted: UpdateErrors is empty, UpdatedFirewallRules holds one rule echoing that FirewallRuleType, and ListFirewallRules then reads the rule with its original Name and Priority, Action ALERT, DnsThreatProtection DGA, ConfidenceThreshold HIGH and that FirewallRuleType.
Emulator: the entry is refused per-entry with Code ValidationException and Message "Exactly one of FirewallDomainListId, DnsThreatProtection and FirewallRuleType identifies the rule's match source" — the create-time mutual-exclusion rule applied to an update selector, so a rule type can never be set on an existing domain-list rule.

Cause 2 of 5: BatchCreateFirewallRule's mutual-exclusion refusals use one invented message for two different AWS refusals. Failing check id: route53resolver.batch-create-firewall-rule-domain-list-with-threat-type-rejected.
AWS: an entry carrying FirewallDomainListId together with the FLAT threat members is refused per-entry with Code ValidationException and Message '[RSLVR-02045] Firewall DomainListId is mutually exclusive with (DnsThreatProtection and ConfidenceThreshold)'; an entry carrying FirewallDomainListId together with the UNION member is refused with '[RSLVR-02601] FirewallRuleType is mutually exclusive with FirewallDomainListId.' Both are entirely fixed text; the request itself answers 200 and the domain-list-only entry is created.
Emulator: both entries are refused with the same invented message, "Exactly one of FirewallDomainListId, DnsThreatProtection and FirewallRuleType identifies the rule's match source" — no RSLVR code, and the two distinct refusals are indistinguishable.

Cause 3 of 5: DeleteFirewallRule ignores the Qtype selector and reports ambiguity instead. Failing check id: route53resolver.delete-firewall-rule-type28-does-not-select-an-aaaa-rule-rejected.
AWS: Smithy (route53resolver): DeleteFirewallRule takes FirewallRuleGroupId (required), FirewallDomainListId and Qtype (@length 1..16) and models ResourceNotFoundException and ValidationException. The triple (group, domain list, Qtype) selects exactly one rule, and Qtype is matched verbatim — 'TYPE28' does NOT select the rule created with Qtype 'AAAA'. With rules at Qtype AAAA and TYPE65534 on one list, deleting with Qtype='TYPE28' is refused with 400 ResourceNotFoundException '[RSLVR-02004] Can’t locate the rule for the Firewall rule group ID: "<group id>" and Firewall domain list ID "<domain list id>".' plus the Trace Id clause (fixed text apart from the two ids from the request), and both rules remain.
Emulator: 400 ValidationException 'More than one rule of firewall rule group <group id> matches <domain list id>; name the Qtype of the rule to delete' — the supplied Qtype is dropped, the wrong error class is used and the message is invented.

Cause 4 of 5: UpdateFirewallRule reports a rule-lookup failure for a FirewallDomainListId that names no domain list. Failing check id: route53resolver.update-firewall-rule-id-one-past-length-limit-rejected.
AWS: Smithy (route53resolver): UpdateFirewallRule.FirewallDomainListId targets ResourceId (@length 1..64) and models ResourceNotFoundException. A 64-character id (within the bound) that names no domain list is refused as a missing RESOURCE: 400 ResourceNotFoundException '[RSLVR-02025] Can’t find the resource with ID "<the submitted id>".' plus the Trace Id clause — fixed text apart from the id. (A 65-character id is refused earlier by the length constraint, which the emulator gets right.)
Emulator: 400 ResourceNotFoundException '[RSLVR-02004] Can’t locate the rule for the Firewall rule group ID: "<group id>" and Firewall domain list ID "<the submitted id>".' — the rule-not-found code and message for a domain list that does not exist at all.

Cause 5 of 5: the AutoAllowlist rule review view appends a trailing dot to domain names. Failing check id: route53resolver.auto-allowlist-deny-lists-the-domain-in-the-rule-review-view.
AWS: ListFirewallRuleDomains has two views. The managed-LIST view (FirewallRuleGroupId + FirewallDomainListId) reports stored domains in canonical rooted form, with a trailing period. The rule REVIEW view (FirewallRuleGroupId + FirewallThreatProtectionId, with QueryOptions.DomainStatus) reports the domain WITHOUT the trailing period — so after UpdateFirewallDomains(Operation='DENY', Domains=['<host>']) the DENIED view lists exactly '<host>' while the managed-list view no longer lists '<host>.' (recorded behavior only; the model does not state the form).
Emulator: the DENIED review view returns '<host>.' with the trailing period, i.e. the managed-list form, so a client matching the name it denied against the review view never finds it.

Why (all five): rule selection is how clients address DNS Firewall rules. A rule type can never be applied to an existing domain-list rule; the two distinct mutual-exclusion refusals cannot be told apart, so a client cannot learn which field combination was wrong; a delete addressed at one Qtype reports a nonexistent ambiguity instead of either deleting or reporting not-found, and a retry loop keyed on ResourceNotFoundException never terminates; a typo'd domain list id is reported as a missing RULE, sending a client to look for the wrong resource; and the review view's domain form differs from the one the client sent, breaking the only way to confirm a denial took effect.
Fix: BatchUpdateFirewallRule's entry validation (separate selector members from match-source members), BatchCreateFirewallRule's per-entry mutual-exclusion messages, DeleteFirewallRule's (group, list, Qtype) lookup, UpdateFirewallRule's resource-existence check ahead of its rule lookup, and the ListFirewallRuleDomains projection for the threat-protection review view.
Traces: the five check ids in trace_ids, attributed per cause above.

## Evidence
route53resolver.batch-update-firewall-rule-by-domain-list-applies-rule-type:
  request: BatchUpdateFirewallRule(UpdateFirewallRuleEntries=[{FirewallRuleGroupId: <g>, FirewallDomainListId: <d>, Action: 'ALERT', FirewallRuleType: {'DnsThreatProtection': {'Value': 'DGA', 'ConfidenceThreshold': 'HIGH'}}}])
  expected: UpdateErrors [] and one UpdatedFirewallRules row echoing that FirewallRuleType
  actual: the entry reported errors [{'FirewallRule': {...}, 'Code': 'ValidationException', 'Message': "Exactly one of FirewallDomainListId, DnsThreatProtection and FirewallRuleType identifies the rule's match source"}]

route53resolver.batch-create-firewall-rule-domain-list-with-threat-type-rejected:
  expected CreateErrors: (<flat entry>, 'ValidationException', '[RSLVR-02045] Firewall DomainListId is mutually exclusive with (DnsThreatProtection and ConfidenceThreshold)') and (<union entry>, 'ValidationException', '[RSLVR-02601] FirewallRuleType is mutually exclusive with FirewallDomainListId.')
  actual: both entries refused with "Exactly one of FirewallDomainListId, DnsThreatProtection and FirewallRuleType identifies the rule's match source"

route53resolver.delete-firewall-rule-type28-does-not-select-an-aaaa-rule-rejected:
  setup: rules at Qtype 'AAAA' (priority 110) and 'TYPE65534' (priority 220) on one domain list
  request: DeleteFirewallRule(FirewallRuleGroupId=<g>, FirewallDomainListId=<d>, Qtype='TYPE28')
  expected ('ResourceNotFoundException', '[RSLVR-02004] Can’t locate the rule for the Firewall rule group ID: "<g>" and Firewall domain list ID "<d>".' + Trace Id clause)
  actual: ('ValidationException', 'More than one rule of firewall rule group rslvr-frg-975835de1c9756ce matches rslvr-fdl-910a2dec89025cc1; name the Qtype of the rule to delete')

route53resolver.update-firewall-rule-id-one-past-length-limit-rejected:
  request: UpdateFirewallRule(FirewallRuleGroupId=<real group>, FirewallDomainListId=<64-character id naming nothing>, Priority=202)
  expected ('ResourceNotFoundException', '[RSLVR-02025] Can’t find the resource with ID "rslvr-fdl-c7c7...c7".')
  actual: ('ResourceNotFoundException', '[RSLVR-02004] Can’t locate the rule for the Firewall rule group ID: "rslvr-frg-975835de1c9756ce" and Firewall domain list ID "rslvr-fdl-c7c7...c7".')

route53resolver.auto-allowlist-deny-lists-the-domain-in-the-rule-review-view:
  request: ListFirewallRuleDomains(FirewallRuleGroupId=<g>, FirewallThreatProtectionId=<ftp>, QueryOptions={'DomainStatus': 'DENIED'}) after DENY of '<host>'
  expected: ['<host>']  (the review view names the domain without a trailing period)
  actual: denied domain in the DENIED view not seen within 10s; last read ['refused-host.example.org.']

## Steps to Reproduce
1. CreateFirewallRuleGroup, CreateFirewallDomainList, CreateFirewallRule(FirewallRuleGroupId=<g>, FirewallDomainListId=<d>, Priority=110, Action='ALLOW'). Then BatchUpdateFirewallRule with one entry {FirewallRuleGroupId: <g>, FirewallDomainListId: <d>, Action: 'ALERT', FirewallRuleType: {'DnsThreatProtection': {'Value': 'DGA', 'ConfidenceThreshold': 'HIGH'}}}: the emulator returns an UpdateErrors row; AWS accepts it and ListFirewallRules reads the rule with Action ALERT, DnsThreatProtection DGA, ConfidenceThreshold HIGH and that FirewallRuleType.
2. BatchCreateFirewallRule with three entries on one group: (a) FirewallDomainListId only, (b) FirewallDomainListId + DnsThreatProtection/ConfidenceThreshold, (c) FirewallDomainListId + FirewallRuleType: compare the two CreateErrors messages with [RSLVR-02045] and [RSLVR-02601].
3. Create two rules on one (group, domain list) with Qtype 'AAAA' and 'TYPE65534', then DeleteFirewallRule(..., Qtype='TYPE28'): expect ResourceNotFoundException [RSLVR-02004] naming the group and list ids plus the Trace Id clause, and both rules still present; the emulator answers ValidationException about ambiguity. Deleting with Qtype='TYPE65534' and then 'AAAA' must each return the matching rule.
4. UpdateFirewallRule(FirewallRuleGroupId=<real group>, FirewallDomainListId=<64-character id that names no list>, Priority=202): expect ResourceNotFoundException '[RSLVR-02025] Can’t find the resource with ID "<id>".'; the emulator answers [RSLVR-02004].
5. Create an AutoAllowlist rule, ADD two domains to its managed list, DENY one of them, then ListFirewallRuleDomains(FirewallRuleGroupId=<g>, FirewallThreatProtectionId=<ftp>, QueryOptions={'DomainStatus':'DENIED'}): the review view must name the denied domain WITHOUT a trailing period, while the managed-list view keeps the rooted form.
6. Replay: run_behavioral_suite and re-run the five checks in trace_ids.
