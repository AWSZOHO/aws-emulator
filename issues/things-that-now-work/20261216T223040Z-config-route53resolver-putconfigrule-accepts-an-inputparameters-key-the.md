Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: config__route53resolver.resolver-rule-tagged-rule-with-unknown-parameter-name-rejected
Issue-Key: config__route53resolver.resolver-rule-tagged-rule-with-unknown-parameter-name-rejected|_refusal#8|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {answer!r}")
Issue-Finder-Service: com.amazonaws.route53resolver#Route53Resolver
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService com.amazonaws.route53resolver#Route53Resolver
Issue-Commit: 44ecfae3a6eb01d713005d3cb4d3f468073a72cd

# config__route53resolver: PutConfigRule accepts an InputParameters key the managed rule does not declare instead of refusing it with InvalidParameterValueException

> _Note: this issue was identified against the code base at commit `44ecfae3a6eb01d713005d3cb4d3f468073a72cd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutConfigRule

## Description
Cause 1 of 1: AWS Config does not validate a managed rule's InputParameters against the parameters that rule declares, so a misspelt parameter name is accepted and a rule is created that can never evaluate. Failing check id: config__route53resolver.resolver-rule-tagged-rule-with-unknown-parameter-name-rejected.

AWS: Smithy (config): PutConfigRule takes ConfigRule (+Tags), returns an empty output, and models InvalidParameterValueException among its errors. For a rule whose Source is {Owner: AWS, SourceIdentifier: ROUTE53_RESOLVER_RESOLVER_RULE_TAGGED}, the only documented parameter is requiredKeyTags (https://docs.aws.amazon.com/config/latest/developerguide/route53-resolver-resolver-rule-tagged.html); any other key is refused with HTTP 400, error code InvalidParameterValueException and the message "Unknown parameters provided in the inputParameters: <inputParameters>." — fixed text "Unknown parameters provided in the inputParameters: " and the trailing ".", with the variable part being the InputParameters JSON string exactly as sent. No rule of that name exists afterwards: DescribeConfigRules(ConfigRuleNames=[name]) answers NoSuchConfigRuleException.
Emulator: the call is accepted — HTTP 200 with an empty body ({'ResponseMetadata': {'HTTPStatusCode': 200, ... 'content-length': '2'}}) — and the rule is stored with the unknown parameter.
Why: a client that relies on PutConfigRule to catch a typo in a managed rule's parameters (the only time AWS reports it, since the rule later just never evaluates) gets a success, deploys a rule that silently produces no compliance results, and sees no error until it audits findings. A template or pipeline that asserts the refusal cannot distinguish a correct parameter set from a misspelt one.
Fix: the PutConfigRule handler's validation of ConfigRule.InputParameters against the managed-rule parameter catalog for Source.Owner == AWS, raising InvalidParameterValueException with AWS's message and storing nothing.
Traces: config__route53resolver.resolver-rule-tagged-rule-with-unknown-parameter-name-rejected (the control half of the same check — the documented requiredKeyTags parameter being stored and read back — is not reached).

## Evidence
config__route53resolver.resolver-rule-tagged-rule-with-unknown-parameter-name-rejected:
  request: PutConfigRule(ConfigRule={ConfigRuleName: <name>, Source: {Owner: 'AWS', SourceIdentifier: 'ROUTE53_RESOLVER_RESOLVER_RULE_TAGGED'}, Scope: {ComplianceResourceTypes: ['AWS::Route53Resolver::ResolverRule']}, InputParameters: '{"requiredTagKeys": "Owner"}'}, Tags=[...])
  expected: 400 InvalidParameterValueException, Message 'Unknown parameters provided in the inputParameters: {"requiredTagKeys": "Owner"}.' and no rule of that name
  actual: AssertionError: the call was expected to be refused but succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.1', 'content-length': '2', ...}, 'RetryAttempts': 0}}

The parameter name AWS accepts for this managed rule is requiredKeyTags; requiredTagKeys is the misspelling under test.

## Steps to Reproduce
1. config:PutConfigurationRecorder a recorder scoped to AWS::Route53Resolver::ResolverRule under a role Config may assume (the check first takes over the Region's single customer recorder).
2. config:PutConfigRule with ConfigRule = {ConfigRuleName: <name>, Source: {Owner: 'AWS', SourceIdentifier: 'ROUTE53_RESOLVER_RESOLVER_RULE_TAGGED'}, Scope: {ComplianceResourceTypes: ['AWS::Route53Resolver::ResolverRule']}, InputParameters: '{"requiredTagKeys": "Owner"}'}.
   Observed: HTTP 200, empty body. Expected: 400 InvalidParameterValueException with Message 'Unknown parameters provided in the inputParameters: {"requiredTagKeys": "Owner"}.'
3. config:DescribeConfigRules(ConfigRuleNames=[<name>]): the emulator returns the rule; AWS answers NoSuchConfigRuleException because nothing was stored.
4. Control: the same PutConfigRule with InputParameters '{"requiredKeyTags": "Owner"}' must be accepted and read back with those parameters.
5. Replay: run_behavioral_suite and re-run config__route53resolver.resolver-rule-tagged-rule-with-unknown-parameter-name-rejected.
