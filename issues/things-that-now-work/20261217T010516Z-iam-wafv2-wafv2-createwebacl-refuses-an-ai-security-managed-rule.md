Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__wafv2.ai-security-eleventh-distinct-guardrails-role-rejected iam__wafv2.ai-security-guardrails-role-absent-from-iam-accepted-at-configuration iam__wafv2.resource-tag-condition-admits-the-tagged-ip-set-and-denies-the-untagged-one iam__wafv2.role-without-policies-denied-get-ip-set-until-an-inline-policy-allows-it
Issue-Key: iam__wafv2|CreateWebACL|WAFNonexistentItemException
Issue-Key: iam__wafv2.resource-tag-condition-admits-the-tagged-ip-set-and-denies-the-untagged-one|_refusal#18|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: iam__wafv2.role-without-policies-denied-get-ip-set-until-an-inline-policy-allows-it|_refusal#20|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 083a48e06356866d50ffb75c8202cbaa7f700ff0

# WAFv2 CreateWebACL refuses an AI-security managed rule group with WAFNonexistentItemException, and WAFv2 reads ignore IAM authorization

> _Note: this issue was identified against the code base at commit `083a48e06356866d50ffb75c8202cbaa7f700ff0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWebACL

## Description
Two net-new root causes in WAFv2.

Cause 1 of 2: CreateWebACL cannot create a web ACL whose rule references the AI-security managed rule group.
AWS: CreateWebACL with a ManagedRuleGroupStatement for the AWS-managed AI security rule set (with its guardrails-role configuration) is accepted — HTTP 200 returning the Summary with the ACL's Id, ARN and LockToken — and the AI-security-specific rules (for example the limit on distinct guardrails roles, or a guardrails role absent from IAM being accepted at configuration time) are then evaluated against that ACL. Smithy (wafv2): CreateWebACL models WAFNonexistentItemException for a referenced entity that does not exist, so the SHAPE is right but the AWS-managed rule group plainly does exist.
Emulator: the create is refused — error code `WAFNonexistentItemException` with the message `AWS WAF couldn't perform the operation because your resource doesn't exist.` The AWS-managed AI security rule group is not resolvable, so no such web ACL can be created at all and neither AI-security check can reach its subject.
Why: any client that attaches an AWS-managed rule group of this family — console, Terraform, CDK, CloudFormation — is refused outright with a not-found error for a resource it never created. Related open issue 20261216T210048Z-iam-sts-wafv2-wafv2-createwebacl-refuses-a-managedrulegroupstatement-for-awsmanagedrulesaisecurityruleset-with.md names the same refusal under the iam__sts__wafv2 heading; it does not cover these checks.
Fix: the managed-rule-group resolution in the wafv2 CreateWebACL handler (the AWS-managed rule group catalog it consults).
Traces: iam__wafv2.ai-security-eleventh-distinct-guardrails-role-rejected, iam__wafv2.ai-security-guardrails-role-absent-from-iam-accepted-at-configuration.

Cause 2 of 2: WAFv2 reads are served without evaluating the caller's identity policy, including resource-tag conditions.
AWS: GetIPSet is refused for a role with no policies at all, and a grant conditioned on `aws:ResourceTag/<key>` admits only the tagged IP set and refuses the untagged one — HTTP 400 with error code `AccessDeniedException` (Smithy wafv2 models WAFInvalidParameterException/WAFNonexistentItemException for GetIPSet; the denial arrives as the service-common AccessDeniedException), message of the form `User: <caller-arn> is not authorized to perform: wafv2:GetIPSet on resource: <ipset-arn> because no identity-based policy allows the wafv2:GetIPSet action` (fixed text as quoted; the caller ARN and IP set ARN come from the request).
Emulator: both calls are served — HTTP 200 with the full IPSet (Name, Id, ARN, Addresses) and a LockToken, for a role with NO attached or inline policy and for an IP set outside the tag condition.
Why: WAFv2 least privilege and ABAC are entirely inert on the emulator; a role with no permissions reads every IP set in the account.
Fix: the authorization step of the wafv2 GetIPSet handler (and the shared WAFv2 authorization it uses), including population of resource tags into the request context.
Traces: iam__wafv2.resource-tag-condition-admits-the-tagged-ip-set-and-denies-the-untagged-one, iam__wafv2.role-without-policies-denied-get-ip-set-until-an-inline-policy-allows-it.

## Evidence
Cause 1 — expected: HTTP 200 with the web ACL Summary. Actual: `WAFNonexistentItemException: An error occurred (WAFNonexistentItemException) when calling the CreateWebACL operation: AWS WAF couldn't perform the operation because your resource doesn't exist.`
Cause 2 — expected: HTTP 400 `AccessDeniedException` naming wafv2:GetIPSet and the IP set ARN. Actual: `AssertionError: expected the call to be refused, but it succeeded: {'IPSet': {'Name': '<name>', 'Id': '<uuid>', 'ARN': 'arn:aws:wafv2:us-west-2:000000000000:regional/ipset/<name>/<uuid>', 'IPAddressVersion': 'IPV4', 'Addresses': ['198.51.100.7/32', '192.0.2.0/24']}, 'LockToken': '<token>'}` at HTTP 200, for both the policy-free role and the untagged IP set.
Names, uuids, lock tokens and the account id are this run's values only.

## Steps to Reproduce
Cause 1: call CreateWebACL (Scope=REGIONAL) with a rule whose statement is a ManagedRuleGroupStatement for the AWS-managed AI security rule set; observe WAFNonexistentItemException.
Cause 2: create an IP set; create a role with no policies and assume it, then call GetIPSet — it succeeds. Create a role whose wafv2:GetIPSet grant is conditioned on a resource tag and call GetIPSet on an untagged IP set — it succeeds.
