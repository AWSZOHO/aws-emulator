Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: config__iam.delete-config-rule-denied-for-a-rule-outside-the-policy-resource config__iam.put-evaluations-denied-without-the-action-before-token-validation config__iam.stored-query-tags-on-create-denied-without-tag-resource
Issue-Key: config__iam.delete-config-rule-denied-for-a-rule-outside-the-policy-resource|_refusal#17|AssertionError|raise AssertionError(f"the call was expected to be refused, but it returned {out!r}")
Issue-Key: config__iam.put-evaluations-denied-without-the-action-before-token-validation|_refusal#17|AssertionError|raise AssertionError(f"the call was expected to be refused, but it returned {out!r}")
Issue-Key: config__iam.stored-query-tags-on-create-denied-without-tag-resource|_refusal#16|AssertionError|raise AssertionError(f"the call was expected to be refused, but it returned {out!r}")
Issue-Finder-Service: com.amazonaws.configservice#StarlingDoveService
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 90ab7802670ab9777e8814960e23f76c9aff07da

# config__iam: identity-based IAM policies are not enforced on Config calls — DeleteConfigRule, PutEvaluations and tagged PutStoredQuery all succeed for a principal AWS refuses AccessDeniedException

> _Note: this issue was identified against the code base at commit `90ab7802670ab9777e8814960e23f76c9aff07da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteConfigRule

## Description
ONE root cause, grounded in three failing behavioral checks under service heading `config__iam`: AWS Config does not authorize requests against the caller's identity-based policy. A session assumed from a role whose policy does not grant the action (or grants it only on another resource) is served HTTP 200 instead of being refused AccessDeniedException. The three checks exercise the action grant, the Resource scope, and the tag-on-create side condition, and all three fail the same way.

AWS: every Config API call is authorized before it is executed. When the assumed session's identity-based policy does not allow the action, the call is refused HTTP 400 `AccessDeniedException` whose message is AWS's standard identity-based-denial template:
  - action not allowed at all: "User: <caller arn> is not authorized to perform: <service:Action> because no identity-based policy allows the <service:Action> action"
  - action allowed but not on this resource: "User: <caller arn> is not authorized to perform: <service:Action> on resource: <resource> because no identity-based policy allows the <service:Action> action"
The fixed text is "User: ", " is not authorized to perform: ", the optional " on resource: ", and " because no identity-based policy allows the " + action + " action"; the variable parts are the assumed-role session ARN of the caller, the action name, and the resource as Config reports it for that operation. The three replayed shapes are:
  (a) DeleteConfigRule on a rule outside the policy's Resource — resource rendered as the CONFIG RULE NAME, not its ARN: "... is not authorized to perform: config:DeleteConfigRule on resource: <configRuleName> because no identity-based policy allows the config:DeleteConfigRule action"; the rule stays ACTIVE, and once its ARN is added to the policy the same delete succeeds.
  (b) PutEvaluations without config:PutEvaluations — refused with the resource-less form, and the authorization decision is made BEFORE the ResultToken is read, so a bogus token yields AccessDeniedException for both TestMode=true and TestMode=false; granted the action, the same bogus token then yields InvalidResultTokenException (and a well-formed TestMode call returns FailedEvaluations []).
  (c) PutStoredQuery carrying Tags without config:TagResource — refused with "... is not authorized to perform: config:TagResource on resource: arn:aws:config:<region>:<account>:stored-query/<queryName>/* because no identity-based policy allows the config:TagResource action", the query is NOT created (GetStoredQuery answers its not-found error), while the identical save WITHOUT Tags succeeds under the same policy; adding config:TagResource then lets the tagged save through.
Smithy: these operations model their service errors only — authorization is a service-common concern — so the status, error code and message template are recorded behavior (AWS's documented identity-based policy examples for Config).

Emulator: all three calls are executed and answered 200: DeleteConfigRule on the ungranted rule returns an empty 200 (and deletes it), PutEvaluations returns {'FailedEvaluations': []} for a principal with no config:PutEvaluations (both TestMode values), and the tagged PutStoredQuery returns the new query ARN. No AccessDeniedException is produced on any Config operation for a restricted session.

Why: authorization is the contract a client depends on to confine a role — least-privilege roles, break-glass separation, tag-on-create guardrails. An emulator that serves every request as if the caller were an administrator cannot be used to validate a policy before it is deployed: a policy that denies in AWS silently permits here, and conversely a client's AccessDeniedException handling path is never exercised. The PutEvaluations case also hides the ORDERING requirement (deny before token validation), which is what keeps an unauthorized evaluator from learning whether a result token is valid. The side effects are real: a rule is deleted, a stored query is created and tagged.

Fix: the request-authorization layer for the Config service — evaluate the caller's identity-based policy (action, Resource scope and the tag-on-create condition that requires config:TagResource when a create carries Tags) before the handler runs, and refuse with AccessDeniedException and the message templates above, leaving state untouched. The PutEvaluations handler must take the authorization decision before it inspects ResultToken.

Traces (failing check ids, as examples): config__iam.delete-config-rule-denied-for-a-rule-outside-the-policy-resource (Resource scope), config__iam.put-evaluations-denied-without-the-action-before-token-validation (action grant, deny-before-token-validation), config__iam.stored-query-tags-on-create-denied-without-tag-resource (tag-on-create side condition).

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 193/237 passed, bootstrap_signal false; service heading `config__iam`: 1/4 passed, 3 failed — the three below. In every case the role was created, its policy attached, and the session assumed through STS successfully (the checks back off on AccessDenied/UnrecognizedClientException while the grant propagates), so the only divergence is that the restricted session's Config call was served.

config__iam.delete-config-rule-denied-for-a-rule-outside-the-policy-resource [mismatch]:
  Policy grants config:DeleteConfigRule on ONE rule's ARN; the granted delete succeeds, then scoped.delete_config_rule(ConfigRuleName=<other rule>)
  File "check_config__iam_delete_config_rule_denied_for_a_rule_outside_the_policy_resource.py", line 246, in run
  AssertionError: the call was expected to be refused, but it returned {'ResponseMetadata': {'HTTPStatusCode': 200, ... 'content-length': '2'}}
  expected: ('AccessDeniedException', "User: <assumed-role session arn> is not authorized to perform: config:DeleteConfigRule on resource: <otherRuleName> because no identity-based policy allows the config:DeleteConfigRule action") and the other rule still ACTIVE.

config__iam.put-evaluations-denied-without-the-action-before-token-validation [mismatch]:
  Policy grants config:DescribeConfigRules only; ungranted.put_evaluations(Evaluations=[...], ResultToken=<bogus>, TestMode=True/False)
  AssertionError: the call was expected to be refused, but it returned {'FailedEvaluations': [], 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}
  expected: ('AccessDeniedException', "User: <assumed-role session arn> is not authorized to perform: config:PutEvaluations because no identity-based policy allows the config:PutEvaluations action") for both TestMode values, i.e. the denial precedes any ResultToken validation; after granting config:PutEvaluations the same bogus token must then draw InvalidResultTokenException.

config__iam.stored-query-tags-on-create-denied-without-tag-resource [mismatch]:
  Policy grants the base stored-query actions but NOT config:TagResource; the untagged PutStoredQuery succeeds, then the same save WITH Tags
  AssertionError: the call was expected to be refused, but it returned 'arn:aws:config:us-west-2:000000000000:stored-query/<queryName>/query-<id>'
  expected: ('AccessDeniedException', "User: <assumed-role session arn> is not authorized to perform: config:TagResource on resource: arn:aws:config:<region>:<account>:stored-query/<queryName>/* because no identity-based policy allows the config:TagResource action"), and GetStoredQuery for that name must answer its not-found error because the query was never created.

Per-run values (role/session/rule/query names from ctx.unique_name, the account id, the minted query id in the returned ARN, request ids) are not part of the requirement; the requirements are the 400 status, the AccessDeniedException code, the message templates above with the caller ARN/action/resource filled from the request and state, and the unchanged state.

## Steps to Reproduce
1. git_clone the repo; build and boot the emulator; replay simparity-behavioral-aws-v1.
2. Create an IAM role trusted by the caller, attach an inline policy granting config:DeleteConfigRule on exactly one Config rule ARN, assume it via STS and build a Config client from the session credentials.
3. Put two Config rules. DeleteConfigRule on the granted one must succeed; DeleteConfigRule on the other must be refused 400 AccessDeniedException with "User: <session arn> is not authorized to perform: config:DeleteConfigRule on resource: <ruleName> because no identity-based policy allows the config:DeleteConfigRule action", and that rule must stay ACTIVE. Add its ARN to the policy and confirm the delete then succeeds.
4. With a role granting only config:DescribeConfigRules, call PutEvaluations with a well-formed Evaluations list and a bogus ResultToken, for TestMode=true and TestMode=false: both must be refused AccessDeniedException (resource-less message) BEFORE the token is examined. Grant config:PutEvaluations and confirm the same bogus token then draws InvalidResultTokenException.
5. With a role granting the stored-query actions but not config:TagResource, call PutStoredQuery without Tags (must succeed) and then with Tags (must be refused AccessDeniedException naming config:TagResource on arn:aws:config:<region>:<account>:stored-query/<name>/*, with no query created). Grant config:TagResource and confirm the tagged save then succeeds.
6. Re-replay the three check ids in trace_ids to confirm the fix.
