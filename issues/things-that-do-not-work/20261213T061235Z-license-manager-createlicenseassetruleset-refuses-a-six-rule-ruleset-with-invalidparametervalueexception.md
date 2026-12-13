Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: license-manager.ruleset-with-more-than-five-rules-rejected
Issue-Shape-Id: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Key: license-manager.ruleset-with-more-than-five-rules-rejected|run#12|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Trace-Services: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Commit: 821713bc4e4267253be5e49b494e1d1e96c44c13

# CreateLicenseAssetRuleset refuses a six-rule ruleset with InvalidParameterValueException and a synthetic "1 validation error detected" sentence instead of AWS's ValidationException

> _Note: this issue was identified against the code base at commit `821713bc4e4267253be5e49b494e1d1e96c44c13`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLicenseAssetRuleset

## Description
One net-new root cause in this service.

Cause 1 of 1: the per-ruleset rule cap is enforced, but on the wrong error class and with emulator-authored message text.

AWS: Smithy: CreateLicenseAssetRuleset.Rules is @required and targets LicenseAssetRuleList, a list the model publishes NO @length bound for; the operation models both InvalidParameterValueException (HTTP 400) and ValidationException (HTTP 400). The five-rule-per-ruleset cap is therefore recorded/documented behavior only (License Manager user guide, "working with license asset rulesets"), and the recording shows AWS refusing a ruleset carrying six rules with HTTP 400, error code `ValidationException` and Message `LicenseAssetRuleset cannot have more than 5 rules` — the whole sentence is fixed text (the resource type name `LicenseAssetRuleset`, the limit `5`, no trailing period, no member name and no per-request values appear in it). The refused request creates no ruleset under its Name. A five-rule ruleset is accepted and reads back its rules in request order, which the emulator already does.

Emulator: it refuses the six-rule request with HTTP 400 but answers error code `InvalidParameterValueException` and Message `1 validation error detected: Value at 'rules' failed to satisfy constraint: Member must have length less than or equal to 5` — a generic Smithy constraint-violation sentence naming the wire member `rules`, which AWS does not serve for this cap. So both the code and the message diverge; only the status matches.

Why: a client keying off the error code cannot distinguish this refusal. License Manager uses ValidationException for the asset-ruleset input family, and a caller that catches ValidationException to surface "too many rules, split the ruleset" instead sees InvalidParameterValueException escape as an unexpected parameter rejection (or is retried as a transient/parameter-encoding problem). Tooling and tests that match AWS's message text — or parse the limit out of it — also fail, and the emulator's sentence misattributes the cap to a modeled member constraint that does not exist in the model, so an SDK consumer is told the limit lives in the shape when it does not.

Fix: CreateLicenseAssetRuleset's validation path — the rule-count guard in `crate::state::asset_ruleset_input_rejection` and the handler's refusal constructor, which funnels every rejection reason through `invalid_parameter(...)`/InvalidParameterValueException. The rule-count overflow must instead raise the modeled ValidationException carrying AWS's sentence; the other rejection reasons that path produces are unaffected by this issue. The sibling refusals already filed under 20261210T052016Z-license-manager-refusals-carry-the-wrong-error-class.md are a DIFFERENT set of operations (ExtendLicenseConsumption, GetGrant, UpdateLicenseConfiguration, ListTagsForResource, TagResource) and do not cover this one.

Traces: license-manager.ruleset-with-more-than-five-rules-rejected.

## Evidence
Check license-manager.ruleset-with-more-than-five-rules-rejected, step "a six-rule ruleset" (CreateLicenseAssetRuleset with Name=<unique name>, Rules=6 InstanceRuleStatement/MatchingRuleStatement rules, Tags, ClientToken):

  expected (AWS): HTTP 400, Error.Code = 'ValidationException',
                  Error.Message = 'LicenseAssetRuleset cannot have more than 5 rules'
  actual (emulator): HTTP 400, Error.Code = 'InvalidParameterValueException',
                  Error.Message = "1 validation error detected: Value at 'rules' failed to satisfy constraint: Member must have length less than or equal to 5"

Assertion as reported by the suite:
  AssertionError: a six-rule ruleset gave ('InvalidParameterValueException', "1 validation error detected: Value at 'rules' failed to satisfy constraint: Member must have length less than or equal to 5")

Message requirement: AWS's message is entirely fixed text — `LicenseAssetRuleset` (the resource type), `cannot have more than`, `5` (the documented cap), `rules`; there is no variable part taken from the request, and no trailing period. The ruleset names in the recording are that run's generated unique names and are not part of the requirement.

The preceding five-rule create, its read-back rule order, and the "no ruleset left under the refused name" check are the same check's other assertions; the five-rule create and read-back passed before the assertion above fired.

## Steps to Reproduce
1. Boot the emulator and point a license-manager client at it.
2. Call CreateLicenseAssetRuleset with Name=<any name>, ClientToken=<uuid> and Rules = five rules of the form {"RuleStatement": {"InstanceRuleStatement": {"MatchingRuleStatement": {"KeyToMatch": "InstanceType", "Constraint": "Equals", "ValueToMatch": [<instance type>]}}}}. It is accepted (this matches AWS).
3. Call CreateLicenseAssetRuleset again with a different Name, a fresh ClientToken and SIX such rules.
4. Observe the refusal: emulator answers 400 InvalidParameterValueException "1 validation error detected: Value at 'rules' failed to satisfy constraint: Member must have length less than or equal to 5"; AWS answers 400 ValidationException "LicenseAssetRuleset cannot have more than 5 rules".
5. Re-replay check license-manager.ruleset-with-more-than-five-rules-rejected to confirm the fix (note its tail assertions also exercise ListLicenseAssetRulesets, whose unimplemented stub is filed separately as 20261209T133430Z/ListLicenseAssetRulesets).
