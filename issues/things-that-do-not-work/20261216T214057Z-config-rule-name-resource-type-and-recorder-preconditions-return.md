Issue-Source: trace-sweep-divergence
Issue-Trace: config-delete-rule-name-whitespace-pattern
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: config-delete-rule-name-whitespace-pattern config-get-custom-rule-policy-rule-name-whitespace-pattern config-put-external-evaluation-rule-name-pattern-edges config-resource-history-enum-edges associate-resource-types-recorder-arn-length config-describe-recorders-principal-and-arn-length-edge config-describe-recorders-principal-pattern-edge
Issue-Shape-Id: com.amazonaws.configservice#StarlingDoveService
Issue-Key: config|DeleteConfigRule|4xx->4xx|$.__type
Issue-Key: config|DeleteConfigRule|4xx->4xx|$.message
Issue-Key: config|GetCustomRulePolicy|4xx->4xx|$.__type
Issue-Key: config|GetCustomRulePolicy|4xx->4xx|$.message
Issue-Key: config|PutExternalEvaluation|4xx->4xx|$.__type
Issue-Key: config|PutExternalEvaluation|4xx->4xx|$.message
Issue-Key: config|GetResourceConfigHistory|4xx->4xx|$.__type
Issue-Key: config|GetResourceConfigHistory|4xx->4xx|$.message
Issue-Key: config|AssociateResourceTypes|4xx->4xx|$.__type
Issue-Key: config|AssociateResourceTypes|4xx->4xx|$.message
Issue-Key: config|DescribeConfigurationRecorders|4xx->2xx|$.__type
Issue-Key: config|DescribeConfigurationRecorders|4xx->2xx|$.message
Issue-Key: config|DescribeConfigurationRecorders|4xx->2xx|status
Issue-Key: config|DescribeConfigurationRecorders|4xx->4xx|$.__type
Issue-Key: config|DescribeConfigurationRecorders|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.configservice#StarlingDoveService
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService
Issue-Commit: 5c1087c104ec6624f1eaaa081faa6ea0782094ae

# Rule-name, resource-type and recorder preconditions return the wrong error class

> _Note: this issue was identified against the code base at commit `5c1087c104ec6624f1eaaa081faa6ea0782094ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteConfigRule

## Description
This issue bundles 7 net-new causes that share one fault: AWS Config checks an input precondition and answers with one error class, while the emulator reaches a different conclusion — either by skipping the precondition entirely and falling through to a not-found lookup, or by raising a validation complaint where AWS raises a not-discovered/not-found one, or by not checking at all and answering 200.

Cause 1 of 7: DeleteConfigRule with a configRuleName containing a character outside the service's accepted set (e.g. an embedded space).
AWS: HTTP 400 ValidationException, message "1 validation error detected: Value '<configRuleName>' at 'configRuleName' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9_-]+". Fixed text is everything but the echoed value; the variable part is the configRuleName from the request. Recorded behavior plus Smithy: DeleteConfigRule.ConfigRuleName targets ConfigRuleName (@length 1..128, @pattern "\\S") and the operation models NoSuchConfigRuleException — the character-set rule the recording shows is enforced by the service beyond the model's pattern, and it is applied BEFORE the rule lookup.
Emulator: HTTP 400 NoSuchConfigRuleException, message "The ConfigRule '<configRuleName>' provided in the request is invalid. Please check the configRule name."
Why: the emulator never applies the character-set rule, so a client gets a not-found answer for a request AWS rejects as malformed; code that treats NoSuchConfigRuleException as "already deleted" silently succeeds on a request AWS would refuse.
Fix: DeleteConfigRule input validation — apply the configRuleName character-set check ahead of the state lookup.
Traces: fixture config-delete-rule-name-whitespace-pattern, step task#2.

Cause 2 of 7: GetCustomRulePolicy with a configRuleName containing a disallowed character (e.g. a dot).
AWS: HTTP 400 ValidationException with the same template as Cause 1 ("... at 'configRuleName' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9_-]+"). Smithy: GetCustomRulePolicy.ConfigRuleName targets ConfigRuleName (@pattern "\\S"); the operation models only NoSuchConfigRuleException, so the validation refusal is recorded behavior.
Emulator: HTTP 400 NoSuchConfigRuleException with the "The ConfigRule '<name>' provided in the request is invalid. Please check the configRule name." text.
Why: as Cause 1 — malformed input is reported as absent state.
Fix: GetCustomRulePolicy input validation.
Traces: fixture config-get-custom-rule-policy-rule-name-whitespace-pattern, step task#2.

Cause 3 of 7: PutExternalEvaluation with a configRuleName carrying leading/trailing spaces.
AWS: HTTP 400 ValidationException, "1 validation error detected: Value '<configRuleName>' at 'configRuleName' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9_-]+" — the echoed value preserves the padding exactly as sent. Smithy: PutExternalEvaluation.ConfigRuleName targets ConfigRuleName (@pattern "\\S"); the operation models NoSuchConfigRuleException and InvalidParameterValueException.
Emulator: HTTP 400 NoSuchConfigRuleException with the "provided in the request is invalid" text.
Why: a padded rule name is a client bug AWS surfaces as a validation failure; the emulator turns it into a missing-rule answer, hiding the real defect from the caller.
Fix: PutExternalEvaluation input validation.
Traces: fixture config-put-external-evaluation-rule-name-pattern-edges, step task#2.

Cause 4 of 7: GetResourceConfigHistory for a resourceType token the service does not know.
AWS: does NOT refuse the request as a bad enum; it treats the resource as undiscovered and returns HTTP 400 __type ResourceNotDiscoveredException with message "Resource <resourceId> of resourceType:<resourceType> is unknown or has not been discovered" — fixed text "Resource ", " of resourceType:" and " is unknown or has not been discovered", with resourceId and resourceType taken verbatim from the request. Smithy: GetResourceConfigHistory models both ResourceNotDiscoveredException and ValidationException (both httpError 400) and resourceType targets the ResourceType enum, so the choice between them is recorded behavior.
Emulator: HTTP 400 ValidationException with message "The resource type you specified is not supported by AWS Config. Verify the resource type, and try again."
Why: a caller distinguishing "not recorded yet" from "bad request" — the normal pattern when polling for a resource's configuration history — gets the wrong verdict and stops polling.
Fix: GetResourceConfigHistory handler — resolve the resource and emit ResourceNotDiscoveredException for an unknown type/id pair rather than refusing the enum.
Traces: fixture config-resource-history-enum-edges, step task#1.

Cause 5 of 7: AssociateResourceTypes with a ConfigurationRecorderArn that is not a well-formed recorder ARN.
AWS: validates the ARN's shape first and returns HTTP 400 __type ValidationException with message "The configuration recorder arn provided is not valid." — this message is entirely fixed text, with no value interpolated from the request. Smithy: AssociateResourceTypes.ConfigurationRecorderArn targets AmazonResourceName (@length 1..1000) and the operation models both ValidationException and NoSuchConfigurationRecorderException (httpError 400).
Emulator: HTTP 400 __type NoSuchConfigurationRecorderException with message "The arn of the configuration recorder you entered cannot be found. Verify the configuration recorder arn, and try again. ".
Why: a client is told a recorder is missing when its ARN was never parseable, so ARN-construction bugs surface as phantom missing recorders.
Fix: AssociateResourceTypes input validation — check ARN well-formedness before the recorder lookup.
Traces: fixture associate-resource-types-recorder-arn-length, step task#1.

Cause 6 of 7: DescribeConfigurationRecorders with a ServicePrincipal that names no recorder (including one violating the member's pattern).
AWS: HTTP 400 __type ValidationException with message "The service principal of the configuration recorder you entered cannot be found. Verify the configuration recorder service principal, and try again." — entirely fixed text. Smithy: DescribeConfigurationRecorders.ServicePrincipal targets ServicePrincipal (@length 1..128, @pattern "^[\\w+=,.@-]+$") and the operation models ValidationException (httpError 400).
Emulator: HTTP 200 with a ConfigurationRecorders body and no __type or message at all — the ServicePrincipal filter is not validated or resolved.
Why: the single most serious shape of this bundle: a request AWS refuses is answered successfully, so a client filtering recorders by service principal believes its filter was honoured and acts on recorders it did not ask for.
Fix: DescribeConfigurationRecorders handler/validation — resolve ServicePrincipal and refuse when it matches no recorder.
Traces: fixture config-describe-recorders-principal-and-arn-length-edge, step task#2 (cluster also covers config-describe-recorders-principal-pattern-edge#task#2).

Cause 7 of 7: DescribeConfigurationRecorders with an Arn whose recorder-id portion is not valid.
AWS: HTTP 400 __type ValidationException with message "The configuration recorder id is not valid." — entirely fixed text. Smithy: the Arn member targets AmazonResourceName (@length 1..1000); the operation models both ValidationException and NoSuchConfigurationRecorderException.
Emulator: HTTP 400 __type NoSuchConfigurationRecorderException with message "The arn of the configuration recorder you entered cannot be found. Verify the configuration recorder arn, and try again. " (note also the trailing space, which AWS's text does not have).
Why: as Cause 5 — a malformed identifier is reported as an absent recorder.
Fix: DescribeConfigurationRecorders input validation — parse and validate the recorder id inside the ARN before lookup.
Traces: fixture config-describe-recorders-principal-and-arn-length-edge, step task#4.

## Evidence
Replay of trace set simparity-wire-aws-v1 (171 fixtures, 774 steps, 64 mismatched).

Cause 1 — config-delete-rule-name-whitespace-pattern#task#2, DeleteConfigRule, expected 400 / actual 400:
  $.__type: expected 'ValidationException', got 'NoSuchConfigRuleException'
  $.message: expected "1 validation error detected: Value '<name with space>' at 'configRuleName' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9_-]+", got "The ConfigRule '<name with space>' provided in the request is invalid. Please check the configRule name."

Cause 2 — config-get-custom-rule-policy-rule-name-whitespace-pattern#task#2, GetCustomRulePolicy: same inversion for a dotted name ('norule.dotted').

Cause 3 — config-put-external-evaluation-rule-name-pattern-edges#task#2, PutExternalEvaluation: same inversion for a space-padded name.

Cause 4 — config-resource-history-enum-edges#task#1, GetResourceConfigHistory, expected 400 / actual 400:
  $.__type: expected 'ResourceNotDiscoveredException', got 'ValidationException'
  $.message: expected 'Resource <resourceId> of resourceType:<resourceType> is unknown or has not been discovered', got 'The resource type you specified is not supported by AWS Config. Verify the resource type, and try again.'

Cause 5 — associate-resource-types-recorder-arn-length#task#1, AssociateResourceTypes, expected 400 / actual 400:
  $.__type: expected 'ValidationException', got 'NoSuchConfigurationRecorderException'
  $.message: expected 'The configuration recorder arn provided is not valid.', got 'The arn of the configuration recorder you entered cannot be found. Verify the configuration recorder arn, and try again. '

Cause 6 — config-describe-recorders-principal-and-arn-length-edge#task#2 (and config-describe-recorders-principal-pattern-edge#task#2), DescribeConfigurationRecorders:
  status: expected 400, got 200
  $.__type: expected 'ValidationException', got None
  $.message: expected 'The service principal of the configuration recorder you entered cannot be found. Verify the configuration recorder service principal, and try again.', got None

Cause 7 — config-describe-recorders-principal-and-arn-length-edge#task#4, DescribeConfigurationRecorders:
  $.__type: expected 'ValidationException', got 'NoSuchConfigurationRecorderException'
  $.message: expected 'The configuration recorder id is not valid.', got 'The arn of the configuration recorder you entered cannot be found. Verify the configuration recorder arn, and try again. '

Model evidence: DeleteConfigRule/GetCustomRulePolicy/PutExternalEvaluation ConfigRuleName = @length 1..128 @pattern "\\S"; GetResourceConfigHistory errors include ResourceNotDiscoveredException and ValidationException (both 400); AssociateResourceTypes and DescribeConfigurationRecorders both model ValidationException and NoSuchConfigurationRecorderException (both 400); DescribeConfigurationRecorders.ServicePrincipal = @length 1..128 @pattern "^[\\w+=,.@-]+$".

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus.
3. Cause 1: config-delete-rule-name-whitespace-pattern#task#2 — DeleteConfigRule with a ConfigRuleName containing a space; expect ValidationException quoting pattern [A-Za-z0-9_-]+.
4. Cause 2: config-get-custom-rule-policy-rule-name-whitespace-pattern#task#2 — GetCustomRulePolicy with a dotted ConfigRuleName.
5. Cause 3: config-put-external-evaluation-rule-name-pattern-edges#task#2 — PutExternalEvaluation with a space-padded ConfigRuleName.
6. Cause 4: config-resource-history-enum-edges#task#1 — GetResourceConfigHistory with an unknown resourceType and an absent resourceId; expect ResourceNotDiscoveredException.
7. Cause 5: associate-resource-types-recorder-arn-length#task#1 — AssociateResourceTypes with a malformed ConfigurationRecorderArn.
8. Cause 6: config-describe-recorders-principal-and-arn-length-edge#task#2 — DescribeConfigurationRecorders with a ServicePrincipal naming no recorder; the emulator answers 200.
9. Cause 7: same fixture task#4 — DescribeConfigurationRecorders with an ARN whose recorder id is invalid.
