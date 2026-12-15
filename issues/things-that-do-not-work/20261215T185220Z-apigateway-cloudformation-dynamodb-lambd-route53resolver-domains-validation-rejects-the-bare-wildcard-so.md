Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cloudformation__dynamodb__lambda__s3__ssm__stepfunctions.cdk-reference-estate-deploys-serves-and-destroys
Issue-Key: apigateway__cloudformation__dynamodb__lambda__s3__ssm__stepfunctions.cdk-reference-estate-deploys-serves-and-destroys|_run_cli#13|AssertionError|assert result.returncode == 0, (
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudformation#CloudFormation com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3 com.amazonaws.sfn#AWSStepFunctions com.amazonaws.ssm#AmazonSSM
Issue-Commit: 640a4c972a0b81d072f222926427dd8721c9f20d

# route53resolver: Domains validation rejects the bare "*" wildcard, so AWS::Route53Resolver::FirewallDomainList fails to deploy

> _Note: this issue was identified against the code base at commit `640a4c972a0b81d072f222926427dd8721c9f20d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateFirewallDomains

## Description
Cause 1 of 1: the Route 53 Resolver DNS-Firewall domain-list write path refuses a domain specification consisting of the lone asterisk ("*"), which AWS accepts, and the refusal propagates out of CloudFormation as a failed stack. Failing check ids: apigateway__cloudformation__dynamodb__lambda__s3__ssm__stepfunctions.cdk-reference-estate-deploys-serves-and-destroys.

AWS: a DNS-Firewall domain specification may consist of nothing but the optional leading asterisk. Smithy (com.amazonaws.route53resolver): UpdateFirewallDomains.Domains documents the rule verbatim — "It can optionally start with * (asterisk). With the exception of the optional starting asterisk, it must only contain the following characters: A-Z, a-z, 0-9, - (hyphen). It must be from 1-255 characters in length." The member target FirewallDomainName carries only @length min 1 / max 255 and NO @pattern, so "*" (length 1, starts with the optional asterisk, no other characters) satisfies every stated requirement. The operation therefore succeeds with HTTP 200 and the list's domain count includes the wildcard entry; the equivalent CloudFormation resource AWS::Route53Resolver::FirewallDomainList with Domains: ["*"] reaches CREATE_COMPLETE. Note: AWS's documented character set for the non-asterisk remainder is A-Z, a-z, 0-9 and hyphen — the emulator's own message also admits underscores and dot-separated labels, which is a second, looser-than-AWS reading of the same rule.

Emulator: the domain is rejected. Replayed through CloudFormation the resource handler for AWS::Route53Resolver::FirewallDomainList returns HandlerErrorCode: InvalidRequest with the message 'Domains carries "*", which is not a domain specification: a domain may start with an asterisk and otherwise carries only letters, digits, hyphens and underscores in dot-separated labels'. In that message the fixed text is everything but the quoted domain; the only value taken from the request is the offending domain string ("*" here — a per-run value, not part of the requirement). The whole DnsFirewall stack then ends in a failed/rolled-back state and `cdk deploy --all` exits 1 instead of 0, so the 39-stack estate never comes up and none of its later service-level assertions are even reached.

Why: a client that legitimately allow-lists or block-lists every domain with the single wildcard entry — the normal way to express "all domains" in a DNS-Firewall domain list, and what the CDK reference estate's AllowedDomainList does — gets a hard InvalidRequest where AWS gives a 200. Under CloudFormation the refusal is fatal: the stack fails to create, so any template carrying a wildcard domain list is undeployable against the emulator even though it deploys against AWS.

Fix: the Domains validation on the Route 53 Resolver firewall-domain write path (UpdateFirewallDomains, and the same predicate reached by CreateFirewallDomainList/ImportFirewallDomains and by the AWS::Route53Resolver::FirewallDomainList CloudFormation resource handler). The predicate must treat a leading asterisk as an optional prefix over a possibly-EMPTY remainder, rather than requiring at least one label after it, and must accept any entry of 1-255 characters whose non-asterisk remainder is A-Z/a-z/0-9/hyphen/dot per the modelled documentation.

Traces: apigateway__cloudformation__dynamodb__lambda__s3__ssm__stepfunctions.cdk-reference-estate-deploys-serves-and-destroys — the DnsFirewall stack's AllowedDomainList resource. Related open issues that do NOT cover this (they concern other Resolver surfaces): 20261213T105401Z-route53resolver-createfirewallrule-echoes-blockoverridedomain-verbatim-instead-of-canonicalizing.md and 20261215T181521Z-cloudformation-route53resolver-resolver-resources-deployed-by-cloudformation-never.md.

## Evidence
Expected (AWS): UpdateFirewallDomains / CreateFirewallDomainList with Domains containing "*" returns HTTP 200 and the domain is stored; AWS::Route53Resolver::FirewallDomainList with that domain list reaches CREATE_COMPLETE and `cdk deploy --all` exits 0. Smithy: UpdateFirewallDomains.Domains docs — "It can optionally start with * (asterisk)... It must be from 1-255 characters in length"; FirewallDomainName has @length(1,255) and no @pattern.

Actual (emulator): the stack <prefix>-DnsFirewall failed to deploy — resource AllowedDomainList (AWS::Route53Resolver::FirewallDomainList): 'Resource handler returned message: "Domains carries "*", which is not a domain specification: a domain may start with an asterisk and otherwise carries only letters, digits, hyphens and underscores in dot-separated labels" (HandlerErrorCode: InvalidRequest)'. `cdk deploy --all` exited 1, expected 0 (AssertionError raised at the check's _run_cli).

## Steps to Reproduce
1. Against the emulator, call route53resolver CreateFirewallDomainList, then UpdateFirewallDomains with Operation=ADD and Domains=["*"] (equivalently, create a CloudFormation stack with an AWS::Route53Resolver::FirewallDomainList whose Domains property is ["*"]).
2. Observe the InvalidRequest refusal quoted above instead of a 200 / CREATE_COMPLETE.
3. Full reproduction: replay check apigateway__cloudformation__dynamodb__lambda__s3__ssm__stepfunctions.cdk-reference-estate-deploys-serves-and-destroys — `cdk deploy --all` of the reference estate aborts when the DnsFirewall stack's AllowedDomainList is refused.
