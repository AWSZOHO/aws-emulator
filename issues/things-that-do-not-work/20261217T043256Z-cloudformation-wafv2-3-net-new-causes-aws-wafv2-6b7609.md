Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__wafv2.deploy-ipset-name-change-replaces-ipset cloudformation__wafv2.deploy-ipset-rename-denied-by-replace-stack-policy cloudformation__wafv2.deploy-ipset-scope-change-set-previews-replacement cloudformation__wafv2.deploy-ipset-update-with-an-invalid-cidr-rejected-and-the-set-keeps-its-addresses cloudformation__wafv2.deploy-regexpatternset-without-scope-rejected cloudformation__wafv2.deploy-webacl-nested-logical-statements-keep-innermost-regex-text-transformation cloudformation__wafv2.deploy-rulegroup-name-change-replaces-rulegroup cloudformation__wafv2.deploy-webacl-update-adding-a-rule-keeps-identity-and-orders-rules-by-priority cloudformation__wafv2.deploy-webacl-update-adding-a-rule-with-a-duplicate-name-rejected-and-rolled-back
Issue-Key: cloudformation__wafv2.deploy-ipset-name-change-replaces-ipset|run#11|AssertionError|assert status == "UPDATE_COMPLETE", f"description update ended {status!r}"
Issue-Key: cloudformation__wafv2.deploy-ipset-rename-denied-by-replace-stack-policy|run#22|AssertionError|assert status == "UPDATE_COMPLETE", f"in-place update ended {status!r}: {rows!r}"
Issue-Key: cloudformation__wafv2.deploy-ipset-scope-change-set-previews-replacement|run#24|AssertionError|assert status == "UPDATE_COMPLETE", (
Issue-Key: cloudformation__wafv2.deploy-ipset-update-with-an-invalid-cidr-rejected-and-the-set-keeps-its-addresses|handler_reason#16|AssertionError|assert m is not None, f"not a resource-handler failure reason: {reason!r}"
Issue-Key: cloudformation__wafv2.deploy-regexpatternset-without-scope-rejected|run#7|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: cloudformation__wafv2.deploy-webacl-nested-logical-statements-keep-innermost-regex-text-transformation|run#8|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: cloudformation__wafv2.deploy-rulegroup-name-change-replaces-rulegroup|stack_outputs#8|KeyError|return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
Issue-Key: cloudformation__wafv2.deploy-webacl-update-adding-a-rule-keeps-identity-and-orders-rules-by-priority|stack_outputs#10|KeyError|return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
Issue-Key: cloudformation__wafv2.deploy-webacl-update-adding-a-rule-with-a-duplicate-name-rejected-and-rolled-back|stack_outputs#9|KeyError|return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: e35d31dd1af54e4bb84b0d2c968d4d6806306a1e

# cloudformation__wafv2: 3 net-new causes — AWS::WAFv2::IPSet has no update handler, AWS::WAFv2::RegexPatternSet never creates, and stack Outputs are serialized without OutputValue

> _Note: this issue was identified against the code base at commit `e35d31dd1af54e4bb84b0d2c968d4d6806306a1e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
Three net-new root causes in the CloudFormation-provisioned WAFv2 surface, each grounded in failing behavioral checks of cloudformation__wafv2. Related open issue which does NOT carry these replay keys: 20261109T195723Z-cloudformation-wafv2-3-net-new-causes-aws-wafv2.md (its Cause 3 names the same RegexPatternSet create failure, reached from a different check; Cause 2 below is NOT the handler-reason-suffix cause filed there).

Cause 1 of 3: no update handler exists for AWS::WAFv2::IPSet, so ANY stack update that touches an existing IPSet fails and rolls back.
AWS: UpdateStack on a template whose AWS::WAFv2::IPSet changed is carried out by the resource provider: a change to Description or Addresses is applied in place through the modelled UpdateIPSet call (Smithy com.amazonaws.wafv2#AWSWAF_20190729: UpdateIPSet — Name/Scope/Id/Addresses/LockToken required, refusals WAFInvalidParameterException, WAFLimitsExceededException, WAFOptimisticLockException, WAFNonexistentItemException, all modelled 400s), while a change to Name or Scope is a REPLACEMENT: the provider creates the new set, re-points dependents and deletes the old one, and a change set previews the change as Replacement=True. The stack then settles UPDATE_COMPLETE and the resource row reads UPDATE_COMPLETE.
Emulator: every such update fails. The IPSet resource row goes UPDATE_FAILED and the stack settles UPDATE_ROLLBACK_COMPLETE, and the handler reason states the cause verbatim: `NotImplemented: this emulator does not change the properties of an existing AWS::WAFv2::IPSet in place; the resource was left as it is.` — emulator-authored text no AWS handler ever produces, and not even the shape of a CFN resource-handler failure reason (`Resource handler returned message: "<message>" (RequestToken: <id>, HandlerErrorCode: <code>)`). It fires for an in-place Description edit, for a Name change (which AWS would do as a replacement, not in place), for a Scope change, and for an invalid-CIDR update whose refusal reason must be WAF's own.
Why: an IPSet declared as infrastructure-as-code is write-once. Every subsequent deploy of the same template — adding a blocked address, renaming the set, correcting a typo — rolls the whole stack back, so a client cannot evolve a WAF deployment at all, and the reason it is given names the emulator instead of a WAF error it could act on.
Fix: the AWS::WAFv2::IPSet resource provider in the CloudFormation crate — its update handler (in-place property mapping onto UpdateIPSet with the current lock token, and Name/Scope classified as replacement-requiring properties so the create/delete replacement path runs), and the reason formatting that must carry the downstream WAF refusal rather than a NotImplemented sentence.
Traces: cloudformation__wafv2.deploy-ipset-name-change-replaces-ipset, cloudformation__wafv2.deploy-ipset-rename-denied-by-replace-stack-policy, cloudformation__wafv2.deploy-ipset-scope-change-set-previews-replacement, cloudformation__wafv2.deploy-ipset-update-with-an-invalid-cidr-rejected-and-the-set-keeps-its-addresses.

Cause 2 of 3: an AWS::WAFv2::RegexPatternSet resource always fails to create, rolling the whole stack back.
AWS: a stack declaring AWS::WAFv2::RegexPatternSet (Name, Scope, RegularExpressionList as a list of plain pattern strings, Tags) reaches CREATE_COMPLETE; the provider wraps each template string into the API's Regex member, so GetRegexPatternSet afterwards reports RegularExpressionList == [{"RegexString": "<pattern>"}] (Smithy: CreateRegexPatternSet — Name required @length 1..128 @pattern ^[\w\-]+$, Scope required, RegularExpressionList required; refusals WAFInvalidParameterException / WAFDuplicateItemException / WAFLimitsExceededException, modelled 400s). Only a template that OMITS the required Scope is refused.
Emulator: the RegexPatternSet row goes CREATE_FAILED and then DELETE_COMPLETE and the stack settles ROLLBACK_COMPLETE, even for the positive-control stack that declares a perfectly valid set — decisive rows `[('Patterns', 'CREATE_FAILED'), ('Patterns', 'DELETE_COMPLETE'), ('<stack>', 'ROLLBACK_COMPLETE')]`. The replay does not carry the CREATE_FAILED row's ResourceStatusReason, so the refusal behind it is not stated by the recording. Hypothesis: the provider forwards the template's list of bare pattern strings to CreateRegexPatternSet unchanged instead of wrapping each in a Regex member.
Why: no WAF stack containing a regex pattern set can be deployed, and because CloudFormation rolls the stack back, the WebACL and every other resource beside it is destroyed too — including the negative-control case, where the check cannot even observe that a Scope-less template is the thing AWS refuses.
Fix: the AWS::WAFv2::RegexPatternSet resource provider — its create handler and the RegularExpressionList property mapping, plus attribute/Ref resolution the rest of the template reads.
Traces: cloudformation__wafv2.deploy-regexpatternset-without-scope-rejected, cloudformation__wafv2.deploy-webacl-nested-logical-statements-keep-innermost-regex-text-transformation.

Cause 3 of 3: DescribeStacks serializes an Output entry with OutputKey but no OutputValue.
AWS: every resolved stack Output in DescribeStacks carries both OutputKey and OutputValue (the resolved string of the template's Outputs.<key>.Value, including an Fn::GetAtt such as `{"Fn::GetAtt": ["Group", "Id"]}` or `["Group", "Arn"]`, and a Ref such as the composite `<Name>|<Id>|<Scope>` physical id of a WAFv2 resource); a stack in a complete state publishes an Outputs list every entry of which is a fully-populated Output. Recorded behavior only for the absence rule: AWS never returns an Output entry whose OutputValue is missing, so `o["OutputValue"]` is always readable.
Emulator: at least one Output entry of a WAFv2 stack is serialized without the OutputValue member at all, so reading the outputs raises `KeyError: 'OutputValue'` — the client sees an Output that names a key and carries no value. It happens on the first read of a stack that has just reached a complete state, for the RuleGroup stack and for both WebACL-update stacks, i.e. for outputs built from Fn::GetAtt/Ref over AWS::WAFv2::RuleGroup and AWS::WAFv2::WebACL.
Why: stack outputs are the documented hand-off between a stack and whatever consumes it. A client reading `{o["OutputKey"]: o["OutputValue"]}` — the shape every AWS example uses — crashes instead of getting the ARN/Id it needs, and a stack whose outputs cannot be read cannot be chained into another stack or a deploy script.
Fix: the CloudFormation DescribeStacks output serializer and the output-resolution step that feeds it — an Output whose Value has not resolved must either be resolved before the stack is reported complete or not be emitted as a half-filled entry.
Traces: cloudformation__wafv2.deploy-rulegroup-name-change-replaces-rulegroup, cloudformation__wafv2.deploy-webacl-update-adding-a-rule-keeps-identity-and-orders-rules-by-priority, cloudformation__wafv2.deploy-webacl-update-adding-a-rule-with-a-duplicate-name-rejected-and-rolled-back.

## Evidence
Cause 1 — check cloudformation__wafv2.deploy-ipset-update-with-an-invalid-cidr-rejected-and-the-set-keeps-its-addresses, verdict [mismatch]:
  AssertionError: not a resource-handler failure reason: 'NotImplemented: this emulator does not change the properties of an existing AWS::WAFv2::IPSet in place; the resource was left as it is.'
  check cloudformation__wafv2.deploy-ipset-name-change-replaces-ipset: AssertionError: description update ended 'UPDATE_ROLLBACK_COMPLETE'
  check cloudformation__wafv2.deploy-ipset-rename-denied-by-replace-stack-policy: AssertionError: in-place update ended 'UPDATE_ROLLBACK_COMPLETE': [('Allowlist', 'UPDATE_FAILED')]
  check cloudformation__wafv2.deploy-ipset-scope-change-set-previews-replacement: AssertionError: in-place update ended 'UPDATE_ROLLBACK_COMPLETE': [('Blocklist', 'CREATE_COMPLETE'), ('<stack>', 'CREATE_COMPLETE'), ('Blocklist', 'UPDATE_FAILED'), ('<stack>', 'UPDATE_ROLLBACK_COMPLETE')]
Expected: UPDATE_COMPLETE with the IPSet's row UPDATE_COMPLETE (in place for Description/Addresses, replacement for Name/Scope), and for the invalid-CIDR case a CREATE_FAILED/UPDATE_FAILED reason of the form 'Resource handler returned message: "<WAF message>" (RequestToken: <id>, HandlerErrorCode: <code>)'.
Actual: UPDATE_FAILED / UPDATE_ROLLBACK_COMPLETE with the NotImplemented sentence above. Stack and logical-id names in these rows are per-run values, not part of the requirement.

Cause 2 — check cloudformation__wafv2.deploy-regexpatternset-without-scope-rejected, verdict [mismatch]:
  AssertionError: control stack ended 'ROLLBACK_COMPLETE': [('Patterns', 'CREATE_FAILED'), ('Patterns', 'DELETE_COMPLETE'), ('<stack>', 'ROLLBACK_COMPLETE')]
  check cloudformation__wafv2.deploy-webacl-nested-logical-statements-keep-innermost-regex-text-transformation: AssertionError: stack ended 'ROLLBACK_COMPLETE': [('Patterns', 'CREATE_FAILED'), ('Patterns', 'DELETE_COMPLETE'), ('<stack>', 'ROLLBACK_COMPLETE')]
Expected: CREATE_COMPLETE for the stack whose RegexPatternSet declares a Scope.
Actual: the Patterns resource fails its CREATE and the stack rolls back.

Cause 3 — check cloudformation__wafv2.deploy-rulegroup-name-change-replaces-rulegroup, verdict [error]:
  File "...deploy_rulegroup_name_change_replaces_rulegroup.py", line 126, in stack_outputs
    return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
  KeyError: 'OutputValue'
Identical KeyError in cloudformation__wafv2.deploy-webacl-update-adding-a-rule-keeps-identity-and-orders-rules-by-priority and cloudformation__wafv2.deploy-webacl-update-adding-a-rule-with-a-duplicate-name-rejected-and-rolled-back.
Expected: each Outputs entry carries OutputKey and OutputValue (e.g. GroupId = the Fn::GetAtt <Group>.Id value).
Actual: an entry has no OutputValue member at all.

## Steps to Reproduce
Cause 1:
1. CreateStack with a single AWS::WAFv2::IPSet (Name, Scope REGIONAL, IPAddressVersion IPV4, Addresses ['192.0.2.0/24']); wait for CREATE_COMPLETE.
2. UpdateStack with the same template but a changed Description (or a changed Addresses list, or a changed Name, or a changed Scope).
3. The IPSet row goes UPDATE_FAILED with reason 'NotImplemented: this emulator does not change the properties of an existing AWS::WAFv2::IPSet in place; the resource was left as it is.' and the stack settles UPDATE_ROLLBACK_COMPLETE.
4. Or replay checks cloudformation__wafv2.deploy-ipset-name-change-replaces-ipset / deploy-ipset-rename-denied-by-replace-stack-policy / deploy-ipset-scope-change-set-previews-replacement / deploy-ipset-update-with-an-invalid-cidr-rejected-and-the-set-keeps-its-addresses.

Cause 2:
1. CreateStack with a template declaring AWS::WAFv2::RegexPatternSet (Name, Scope REGIONAL, RegularExpressionList: ['^/blocked$'], Tags).
2. Poll DescribeStacks: the stack reaches ROLLBACK_COMPLETE, the Patterns row CREATE_FAILED then DELETE_COMPLETE. Read that row's ResourceStatusReason to see which WAFv2 call was refused.
3. Or replay check cloudformation__wafv2.deploy-regexpatternset-without-scope-rejected.

Cause 3:
1. CreateStack with an AWS::WAFv2::RuleGroup (or WebACL) plus Outputs publishing {"Fn::GetAtt": ["<logical id>", "Id"]}, {"Fn::GetAtt": ["<logical id>", "Arn"]} and {"Ref": "<logical id>"}.
2. Wait for the stack to reach a complete status, then DescribeStacks and read Stacks[0].Outputs.
3. At least one entry has OutputKey but no OutputValue, so {o['OutputKey']: o['OutputValue'] ...} raises KeyError.
4. Or replay check cloudformation__wafv2.deploy-rulegroup-name-change-replaces-rulegroup.
