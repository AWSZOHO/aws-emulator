Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__sts__wafv2.ai-security-guardrails-role-without-pass-role-rejected iam__sts__wafv2.ai-security-update-to-guardrails-role-without-pass-role-rejected
Issue-Key: iam__sts__wafv2|CreateWebACL|WAFNonexistentItemException
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.sts#AWSSecurityTokenServiceV20110615 com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 0bf892f1aa53404cc8d82ace6c0633f2710ec14d

# wafv2 CreateWebACL refuses a ManagedRuleGroupStatement for AWSManagedRulesAISecurityRuleSet with WAFNonexistentItemException

> _Note: this issue was identified against the code base at commit `0bf892f1aa53404cc8d82ace6c0633f2710ec14d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWebACL

## Description
Cause 1 of 1 — a web ACL whose rule references the AWS managed rule group AWSManagedRulesAISecurityRuleSet (vendor AWS) is rejected as if a resource were missing.
AWS: CreateWebACL accepts a Rules entry whose Statement is a ManagedRuleGroupStatement naming vendorName=AWS, name=AWSManagedRulesAISecurityRuleSet with ManagedRuleGroupConfigs [{AWSManagedRulesAISecurityRuleSet: {BedrockGuardrails: {...}}}] and returns a Summary with the new ACL's Id/Name/ARN; the ACL reads back with that guardrails configuration intact. The BedrockGuardrails variant {"Disable": {}} names no role, so no iam:PassRole check runs for it, and the request is served. Recorded behavior only for the managed-rule-group catalogue; the configuration shape is modelled (ManagedRuleGroupStatement / ManagedRuleGroupConfig).
Emulator: CreateWebACL raises WAFNonexistentItemException, "AWS WAF couldn’t perform the operation because your resource doesn’t exist." — even for the Disable configuration that references nothing, so the managed rule group itself is what cannot be resolved.
Why: no web ACL using an AWS managed rule group can be created, and the error names a nonexistent resource rather than the unknown rule group, so a client cannot tell that the managed-rule-group catalogue is the problem. It also blocks everything downstream: the iam:PassRole gate on BedrockGuardrails.ProtectRequestOnly.RoleArn (whose refusal AWS words "User: <session arn> is not authorized to perform: iam:PassRole on resource: <role arn> because no identity-based policy allows the iam:PassRole action") is never reached, on create or on update.
Fix: the wafv2 CreateWebACL/UpdateWebACL handler — resolve ManagedRuleGroupStatement against the AWS-vendor managed rule group catalogue (including AWSManagedRulesAISecurityRuleSet and its ManagedRuleGroupConfigs) instead of answering WAFNonexistentItemException, and then apply the iam:PassRole check for a role named in the guardrails configuration.
Traces: iam__sts__wafv2.ai-security-guardrails-role-without-pass-role-rejected, iam__sts__wafv2.ai-security-update-to-guardrails-role-without-pass-role-rejected

## Evidence
Both checks: botocore.errorfactory.WAFNonexistentItemException: An error occurred (WAFNonexistentItemException) when calling the CreateWebACL operation: AWS WAF couldn’t perform the operation because your resource doesn’t exist. The failing call is the POSITIVE control in each check — a web ACL whose single rule is a ManagedRuleGroupStatement (vendor AWS, AWSManagedRulesAISecurityRuleSet) with BedrockGuardrails {"Disable": {}}, which names no role at all. The role creation and AssumeRole steps before it succeeded.

## Steps to Reproduce
1. Create a role allowed wafv2:CreateWebACL/GetWebACL/DeleteWebACL/TagResource/ListWebACLs and AssumeRole into it.
2. Call CreateWebACL(Scope='REGIONAL', DefaultAction={Allow:{}}, Rules=[{Name:..., Priority:0, OverrideAction:{None:{}}, Statement:{ManagedRuleGroupStatement:{VendorName:'AWS', Name:'AWSManagedRulesAISecurityRuleSet', ManagedRuleGroupConfigs:[{AWSManagedRulesAISecurityRuleSet:{BedrockGuardrails:{Disable:{}}}}]}}, VisibilityConfig:{...}}]).
3. Observe WAFNonexistentItemException instead of a Summary.
