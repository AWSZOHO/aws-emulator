Issue-Source: trace-sweep-divergence
Issue-Trace: license-manager-asset-group-delete-arn-grammar
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: license-manager-asset-group-delete-arn-grammar license-manager-asset-group-report-generator-lifecycle license-manager-asset-group-ruleset-lifecycle license-manager-asset-ruleset-delete-arn-length license-manager-asset-ruleset-delete-while-grouped license-manager-license-asset-group-lifecycle license-manager-license-asset-group-update-changes-fields-and-refuses-dimension-change license-manager-license-asset-ruleset-update-replaces-rules
Issue-Shape-Id: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Key: license-manager|CreateLicenseAssetRuleset|2xx->2xx|$.LicenseAssetRulesetArn
Issue-Key: license-manager|DeleteLicenseAssetRuleset|4xx->2xx|$
Issue-Key: license-manager|DeleteLicenseAssetRuleset|4xx->2xx|status
Issue-Key: license-manager|GetLicenseAssetRuleset|2xx->4xx|$.LicenseAssetRuleset
Issue-Key: license-manager|GetLicenseAssetRuleset|2xx->4xx|status
Issue-Key: license-manager|DeleteLicenseAssetRuleset|2xx->4xx|$
Issue-Key: license-manager|DeleteLicenseAssetRuleset|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Trace-Services: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Commit: f3015c1ea3af247b6be5ec0997737245aa2d609e

# license-manager license-asset-ruleset lifecycle diverges: minted ARN fails shape and delete is ungated

> _Note: this issue was identified against the code base at commit `f3015c1ea3af247b6be5ec0997737245aa2d609e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteLicenseAssetRuleset

## Description
FOUR causes, all on the license-asset-ruleset lifecycle of the license-manager emulator. A fixer must close all four before submitting; each names its own fixture and step.

Cause 1 of 4: every CreateLicenseAssetRuleset response carries a LicenseAssetRulesetArn that does not match the shape the corpus recorded for that field (fixture license-manager-asset-group-delete-arn-grammar, step task#1; the same cluster covers all 8 CreateLicenseAssetRuleset steps in the corpus).
  AWS: Smithy: CreateLicenseAssetRuleset output member LicenseAssetRulesetArn (String, @required) — the model publishes no pattern for the OUTPUT member, so this is recorded behavior only. The recording asserts this field by SHAPE rather than by literal value; the recorded License Manager ruleset ARN read back by GetLicenseAssetRuleset in the same corpus is of the form arn:aws:license-manager:<region>:<account-id>:license-asset-ruleset:lar-<32 lowercase hex> (region, account id and the id's hex digits are per-request/per-account values, not requirements).
  Emulator: the replay reports $.LicenseAssetRulesetArn value_mismatch (expected '<shaped-not-asserted>', got an arn:aws:license-manager:<region>:<account>:license-asset-ruleset:lar-<32 hex> string) for every create in the corpus — i.e. the minted identifier is rejected by the recorded shape for that field on all 8 creates, not on one. The emulator mints it in state/asset_rulesets.rs::asset_ruleset_arn via engine::emulator_arn(ARN_SERVICE, request_region, "license-asset-ruleset:" + "lar-"+32 hex).
  Hypothesis: the emulator's segmentation of the ARN (the Region segment it fills from the signing region, or the resource segment separator / id width it mints) differs from the recorded ruleset-ARN shape in one segment; the replay prints the placeholder instead of the recorded literal, so the diverging segment must be read off a fresh replay of this step.
  Why: the ARN a create returns is the handle every later call uses. A client that stores it, parses it (partition/region/account/resource) or compares it to an ARN it built itself gets an identifier of the wrong shape for every ruleset it creates, so ARN-shaped routing, IAM resource matching and round-tripping through a client that validates ARNs all break at the first create.
  Fix: the ARN minting for this resource — state/asset_rulesets.rs::asset_ruleset_arn and the CreateLicenseAssetRuleset handler's call to it; make the minted ARN match the shape License Manager returns for a ruleset.
  Traces: license-manager-asset-group-delete-arn-grammar#task#1 (representative; cluster also covers license-manager-asset-group-report-generator-lifecycle#task#1, license-manager-asset-group-ruleset-lifecycle#task#1, license-manager-asset-ruleset-delete-arn-length#task#1, license-manager-asset-ruleset-delete-while-grouped#task#1, license-manager-license-asset-group-lifecycle#setup#1, license-manager-license-asset-group-update-changes-fields-and-refuses-dimension-change#task#1, license-manager-license-asset-ruleset-update-replaces-rules#task#1).

Cause 2 of 4: DeleteLicenseAssetRuleset deletes a ruleset that is still associated with a license asset group, instead of refusing it (fixture license-manager-asset-ruleset-delete-while-grouped, step task#3).
  AWS: Smithy: DeleteLicenseAssetRuleset declares ValidationException (HTTP 400) and InvalidParameterValueException (HTTP 400). The recorded response is HTTP 400 with __type 'ValidationException' and Message 'LicenseAssetRuleset is currently associated with at least one LicenseAssetGroup and cannot be deleted.' — that sentence is entirely FIXED text: it interpolates no ARN, name or count, so it is reproduced verbatim. The ruleset is left in place.
  Emulator: HTTP 200 with an empty body {} — the delete succeeds and the record is removed. The handler (ops/delete_license_asset_ruleset.rs) only asks whether the store holds the ARN; the state module keeps no ruleset-to-asset-group association at all (state.rs and state/asset_rulesets.rs hold no asset-group map), so the gate can never fire. (CreateLicenseAssetGroup is still an unimplemented scaffold answering 501, which is its own filed stub issue; this issue is about the missing refusal on delete, not about that stub.)
  Why: a client relying on AWS's referential integrity treats a 200 as proof the ruleset was unused, and the association that AWS protects is silently broken — every asset group pointing at that ruleset is left dangling, and error-handling paths that exist precisely to catch this ValidationException are never exercised.
  Fix: the DeleteLicenseAssetRuleset handler's pre-delete gate plus the state it needs — a ruleset-to-asset-group association in crate::state — so an associated ruleset is refused with the modeled ValidationException and nothing is removed.
  Traces: license-manager-asset-ruleset-delete-while-grouped#task#3 (cluster also covers license-manager-license-asset-group-lifecycle#task#5).

Cause 3 of 4: GetLicenseAssetRuleset reports no ruleset for a ruleset AWS still holds (fixture license-manager-asset-ruleset-delete-while-grouped, step task#4).
  AWS: Smithy: GetLicenseAssetRuleset output member LicenseAssetRuleset (@required). Recorded: HTTP 200 carrying the stored ruleset — its LicenseAssetRulesetArn, Name and Rules exactly as created — because the delete AWS refused in cause 2 left the record in place.
  Emulator: HTTP 400 and no LicenseAssetRuleset member at all, because the ungated delete already removed the record; the read then takes the no-such-ruleset path (state/asset_rulesets.rs INVALID_ASSET_RULESET_ARN_MESSAGE).
  Why: a client that read a ruleset's rules after a refused delete gets a hard 400 where AWS returns the resource, so a read-after-refusal is unusable.
  Fix: follows from cause 2 — the record must survive a refused delete; verify with a replay of this step rather than closing it as a duplicate.
  Traces: license-manager-asset-ruleset-delete-while-grouped#task#4.

Cause 4 of 4: DeleteLicenseAssetRuleset refuses a delete AWS accepts, once the association has been removed (fixture license-manager-asset-ruleset-delete-while-grouped, step task#7).
  AWS: Smithy: DeleteLicenseAssetRulesetResponse has no members. Recorded: HTTP 200 with an empty body — with no asset group holding it any more, the ruleset deletes cleanly.
  Emulator: HTTP 400 with __type 'InvalidParameterValueException' and Message 'Invalid license asset rule set ARN <licenseAssetRulesetArn>.' — fixed text 'Invalid license asset rule set ARN ' plus the ARN taken verbatim from the request, then '.'. The ARN resolves to nothing because the earlier ungated delete already dropped it.
  Why: the ordinary teardown path fails: a client that detaches a ruleset and then deletes it gets a parameter-validation error naming an ARN it legitimately holds, so cleanup scripts abort and the resource looks un-deletable.
  Fix: same component as cause 2 — the DeleteLicenseAssetRuleset handler and the association state it consults; a delete after disassociation must answer 200 with an empty body.
  Traces: license-manager-asset-ruleset-delete-while-grouped#task#7 (cluster also covers license-manager-license-asset-group-lifecycle#task#9).

Related open issues that do NOT cover these causes: '20261210T052016Z-license-manager-mutation-gates-diverge-three-refusals-aws.md' (other mutation gates), '20261213T061235Z-license-manager-createlicenseassetruleset-refuses-a-six-rule-ruleset-with-invalidparametervalueexception.md' (the six-rule refusal, not the minted ARN) and the CreateLicenseAssetGroup/ListResourceInventory stub issues.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 248 steps, 123 passed, score 49.6%).

Cause 1 — CreateLicenseAssetRuleset, license-manager-asset-group-delete-arn-grammar#task#1: expected status 200, actual 200; $.LicenseAssetRulesetArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:license-manager:<region>:<account>:license-asset-ruleset:lar-<32 hex>'). affected_count=8 — every CreateLicenseAssetRuleset step in the corpus.

Cause 2 — DeleteLicenseAssetRuleset, license-manager-asset-ruleset-delete-while-grouped#task#3: expected status 400, got 200; expected body {'__type': 'ValidationException', 'Message': 'LicenseAssetRuleset is currently associated with at least one LicenseAssetGroup and cannot be deleted.'}, got {} (empty body). affected_count=2.

Cause 3 — GetLicenseAssetRuleset, license-manager-asset-ruleset-delete-while-grouped#task#4: expected status 200, got 400; $.LicenseAssetRuleset: missing — AWS returned the stored ruleset (LicenseAssetRulesetArn, Name, Rules with the InstanceRuleStatement/MatchingRuleStatement the create carried), emulator returned none.

Cause 4 — DeleteLicenseAssetRuleset, license-manager-asset-ruleset-delete-while-grouped#task#7: expected status 200 with body {}, got 400 with {'__type': 'InvalidParameterValueException', 'Message': 'Invalid license asset rule set ARN <arn>.'}. affected_count=2.

Code: ops/delete_license_asset_ruleset.rs lines 153-173 removes the ruleset on nothing but an ARN lookup; state.rs and state/asset_rulesets.rs contain no asset-group association (a grep for 'asset_group' over state.rs matches only message-text constants); state/asset_rulesets.rs line 132 mints the ARN.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay license-manager-asset-group-delete-arn-grammar step task#1 (CreateLicenseAssetRuleset with Name/Rules/ClientToken) and compare $.LicenseAssetRulesetArn with the shape the corpus records for that field.
3. Causes 2-4: replay license-manager-asset-ruleset-delete-while-grouped end to end — create a ruleset (task#1), associate it with a license asset group, then DeleteLicenseAssetRuleset on the ruleset ARN (task#3): expect HTTP 400 ValidationException 'LicenseAssetRuleset is currently associated with at least one LicenseAssetGroup and cannot be deleted.', observe 200 {}.
4. GetLicenseAssetRuleset on the same ARN (task#4): expect HTTP 200 carrying the ruleset, observe 400 with no LicenseAssetRuleset member.
5. Remove the association, then DeleteLicenseAssetRuleset again (task#7): expect HTTP 200 with an empty body, observe 400 InvalidParameterValueException 'Invalid license asset rule set ARN <arn>.'.
6. Cross-check with license-manager-license-asset-group-lifecycle steps task#5 and task#9, which show the same two delete divergences.
