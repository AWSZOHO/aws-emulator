Issue-Source: trace-sweep-divergence
Issue-Trace: elb-catalog-describe-load-balancer-policies
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elb-catalog-describe-load-balancer-policies
Issue-Shape-Id: com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7
Issue-Key: elb|DescribeLoadBalancerPolicies|2xx->2xx|$.DescribeLoadBalancerPoliciesResponse.DescribeLoadBalancerPoliciesResult.PolicyDescriptions.member[*]
Issue-Finder-Service: com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7
Issue-Trace-Services: com.amazonaws.elasticloadbalancing#ElasticLoadBalancing_v7
Issue-Commit: 36778dbba30cfce6841bbf5af1a07c74c5567ac9

# elb DescribeLoadBalancerPolicies serves no predefined policy catalog

> _Note: this issue was identified against the code base at commit `36778dbba30cfce6841bbf5af1a07c74c5567ac9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeLoadBalancerPolicies

## Description
Cause 1 of 1: DescribeLoadBalancerPolicies called with no LoadBalancerName (the sample/predefined-policy catalog read) returns none of the service-owned policy descriptions.
AWS: Smithy: DescribeLoadBalancerPolicies input {LoadBalancerName (optional), PolicyNames (list)}, output PolicyDescriptions (list of PolicyDescription{PolicyName, PolicyTypeName, PolicyAttributeDescriptions[]}). When LoadBalancerName is omitted, AWS answers 200 with the service's predefined sample policies - the ELBSecurityPolicy-* / ELBSample-* set - and each entry carries its full PolicyAttributeDescriptions member list: one {AttributeName, AttributeValue} pair per protocol, cipher and ordering knob the policy fixes (Protocol-TLSv1, Protocol-SSLv3, Protocol-TLSv1.1, Protocol-TLSv1.2, Server-Defined-Cipher-Order, then the per-cipher entries such as ECDHE-ECDSA-AES128-GCM-SHA256, AES256-SHA, DHE-RSA-AES128-SHA, CAMELLIA128-SHA ...), with AttributeValue 'true' or 'false' per policy. The catalog's contents are the service's own data, so the exact member set is recorded behavior; the requirement is that a predefined policy is present and carries its attribute descriptions, not that a caller's load balancer happens to have a policy.
Emulator: answers 200 with a PolicyDescriptions list that does not contain the catalog at all - all eleven expected members are reported missing by the replay ($...PolicyDescriptions.member[0] through member[10]: missing), so the response body is effectively an empty/short catalog.
Why: a client that enumerates the predefined security policies to pick one (the documented way to choose a TLS policy before SetLoadBalancerPoliciesOfListener, and what the console and IaC tools do) gets nothing back, so policy selection cannot proceed and any code that looks up a named ELBSecurityPolicy-* entry or inspects its protocol/cipher attributes fails against an empty list rather than against a missing policy.
Why this is net-new: no open issue carries this fixture step's replay key (the replay reports owned_by empty and no stub_path for it), and the open ELB-classic issues filed alongside it concern AdditionalAttributes refusals and DNSName minting, not the policy catalog.
Fix: the DescribeLoadBalancerPolicies handler and the policy catalog in the service's state - seed the predefined policy set with its PolicyAttributeDescriptions and serve it when LoadBalancerName is absent.
Traces: elb-catalog-describe-load-balancer-policies#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1, fixture elb-catalog-describe-load-balancer-policies step task#1, DescribeLoadBalancerPolicies, expected status 200 / actual status 200, verdict mismatch.

Diverging keys: $.DescribeLoadBalancerPoliciesResponse.DescribeLoadBalancerPoliciesResult.PolicyDescriptions.member[0] .. member[10] - all eleven reported 'missing'.

member[0] was expected to carry PolicyAttributeDescriptions.member = [{AttributeName 'Protocol-TLSv1', AttributeValue 'true'}, {'Protocol-SSLv3','false'}, {'Protocol-TLSv1.1','true'}, {'Protocol-TLSv1.2','true'}, {'Server-Defined-Cipher-Order','true'}, {'ECDHE-ECDSA-AES128-GCM-SHA256','true'}, {'ECDHE-RSA-AES128-GCM-SHA256','true'}, {'ECDHE-ECDSA-AES128-SHA256','true'}, {'ECDHE-RSA-AES128-SHA256','true'}, {'ECDHE-ECDSA-AES128-SHA','true'}, {'ECDHE-RSA-AES128-SHA','true'}, {'DHE-RSA-AES128-SHA','false'}, {'ECDHE-ECDSA-AES256-GCM-SHA384','true'}, {'ECDHE-RSA-AES256-GCM-SHA384','true'}, {'ECDHE-ECDSA-AES256-SHA384','true'}, {'ECDHE-RSA-AES256-SHA384','true'}, {'ECDHE-RSA-AES256-SHA','true'}, {'ECDHE-ECDSA-AES256-SHA','true'}, {'AES128-GCM-SHA256','true'}, {'AES128-SHA256','true'}, {'AES128-SHA','true'}, {'AES256-GCM-SHA384','true'}, {'AES256-SHA256','true'}, {'AES256-SHA','true'}, {'DHE-DSS-AES128-SHA','false'}, {'CAMELLIA128-SHA','false'}, ...]; the emulator returned no such member.

Model citation: Smithy DescribeLoadBalancerPolicies - input LoadBalancerName (AccessPointName, optional) + PolicyNames (list); output PolicyDescriptions (list); errors AccessPointNotFoundException (LoadBalancerNotFound, 400) and PolicyNotFoundException (PolicyNotFound, 400).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture 'elb-catalog-describe-load-balancer-policies' step task#1: POST the query-protocol Action=DescribeLoadBalancerPolicies with NO LoadBalancerName and no PolicyNames.
3. Read DescribeLoadBalancerPoliciesResponse.DescribeLoadBalancerPoliciesResult.PolicyDescriptions: the predefined ELBSecurityPolicy-* / sample policy members and their PolicyAttributeDescriptions are absent, where AWS returns the catalog.
