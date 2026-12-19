Issue-Source: trace-sweep-divergence
Issue-Trace: license-asset-group-create-read-delete
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: license-asset-group-create-read-delete license-manager-asset-group-delete-arn-grammar license-manager-asset-group-report-generator-lifecycle license-manager-asset-group-ruleset-lifecycle license-manager-asset-ruleset-delete-while-grouped license-manager-license-asset-group-lifecycle license-manager-license-asset-group-update-changes-fields-and-refuses-dimension-change license-manager-asset-ruleset-delete-arn-length license-manager-license-asset-ruleset-update-replaces-rules
Issue-Shape-Id: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Key: license-manager|CreateLicenseAssetGroup|2xx->2xx|$.LicenseAssetGroupArn
Issue-Key: license-manager|CreateLicenseAssetRuleset|2xx->2xx|$.LicenseAssetRulesetArn
Issue-Key: license-manager|GetLicenseAssetGroup|2xx->2xx|$.LicenseAssetGroup.Properties
Issue-Key: license-manager|GetLicenseAssetGroup|2xx->2xx|$.LicenseAssetGroup.Description
Issue-Key: license-manager|GetLicenseAssetGroup|2xx->2xx|$.LicenseAssetGroup.Name
Issue-Key: license-manager|GetLicenseAssetGroup|2xx->2xx|$.LicenseAssetGroup.Properties[Key="cost-center"].Value
Issue-Key: license-manager|GetLicenseAssetGroup|2xx->2xx|$.LicenseAssetGroup.Properties[Key="owner"]
Issue-Key: license-manager|GetLicenseAssetGroup|2xx->2xx|$.LicenseAssetGroup.Status
Issue-Finder-Service: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Trace-Services: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Commit: 63de285ecad5e5a8d3f07ed3b8312158a72f059b

# license-manager license-asset resources diverge from the recording: minted ARN grammar, omitted Properties list, stale reads after update (4 causes)

> _Note: this issue was identified against the code base at commit `63de285ecad5e5a8d3f07ed3b8312158a72f059b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLicenseAssetGroup

## Description
Four net-new root causes in the license-asset slice of license-manager (the license asset group and the license asset ruleset). All four are wire divergences replayed against the emulator; none is covered by an open issue (the open license-manager issues 20261210T052016Z-license-manager-refusals-carry-the-wrong-error-class.md, 20261213T145102Z-license-manager-refresh-token-paths-diverge-listtokens-omits.md, 20261215T091432Z-license-manager-license-configuration-reads-omit-consumedlicensesbystoppedinstances-and.md and 20261213T061235Z-license-manager-createlicenseassetruleset-refuses-a-six-rule-ruleset-with-invalidparametervalueexception.md cover other operations/refusals, and the per-operation stub issue the replay files for the unimplemented UpdateLicenseAssetGroup covers only that operation answering 501, not the read divergence in Cause 4).

Cause 1 of 4: the ARN CreateLicenseAssetGroup mints does not satisfy the ARN shape the recording asserts for LicenseAssetGroupArn.

AWS: Smithy: CreateLicenseAssetGroup.LicenseAssetGroupArn is a @required String on the output; LicenseAssetGroup.LicenseAssetGroupArn targets Arn (@length 0..2048, pattern ^arn:aws[a-zA-Z-]*:[A-Za-z0-9][A-Za-z0-9_/.-]{0,62}:[A-Za-z0-9_/.-]{0,63}:[A-Za-z0-9_/.-]{0,63}:[A-Za-z0-9][A-Za-z0-9:_/+=,@.-]{0,1023}$), so the model constrains only the generic ARN frame and says nothing about the resource grammar of a license asset group. Recorded behavior only: the fixture carries this member as a SHAPE assertion (the recorded account/region/id are environment-specific, hence '<shaped-not-asserted>'), and the emulator's value does not satisfy that shape. HTTP status (200) and the sibling Status member match, so the whole divergence is the spelling of the ARN. Note what the same corpus does show about this service's ARN grammars: license and grant ARNs are recorded Region-LESS ('arn:aws:license-manager::000000000000:license:l-...', 'arn:aws:license-manager::000000000000:grant:g-...'), while a license-configuration ARN is recorded WITH a Region ('arn:aws:license-manager:us-west-2:000000000000:license-configuration:lic-...'), so this service does not use one ARN grammar for all of its resources. Hypothesis: the recorded license-asset-group ARN differs from the emulator's in the Region segment (asset-group resources being global like the license/grant family) and/or in the resource-id spelling; the exact recorded grammar must be re-derived from the fixture rather than assumed.

Emulator: it answers 200 and returns 'arn:aws:license-manager:<request Region>:<account>:license-asset-group:lag-<32 lowercase hex>' — built by crate::state::asset_group_arn() from ASSET_GROUP_ARN_RESOURCE_PREFIX = "license-asset-group:" and ASSET_GROUP_ID_PREFIX = "lag-" with a 32-hex id, interpolating the Region the request was signed for. The replay reports: $.LicenseAssetGroupArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:license-manager:us-west-2:000000000000:license-asset-group:lag-78eac13363d43da2bce6e08873565332'). This affects EVERY CreateLicenseAssetGroup in the corpus (7 fixtures).

Why: the ARN is the resource's identity. A client that stores the returned ARN, parses it to recover the Region/account/resource-id, builds an IAM policy resource pattern from it, or matches it against the ARNs AWS mints elsewhere gets a value with the wrong grammar; anything comparing an emulator-minted ARN with a real one, or asserting the ARN family of this resource, diverges — while the call still looks successful.

Fix: the ARN minting for this resource — crate::state::asset_group_arn and the ASSET_GROUP_ARN_RESOURCE_PREFIX/ASSET_GROUP_ID_PREFIX constants it is built from, plus is_asset_group_arn and the pre-handler ARN-grammar recogniser that must keep accepting what is minted. Fix the grammar in state, not in the handler, so the create, the read-back and every ARN-bearing refusal agree.

Traces: license-asset-group-create-read-delete#task#2 (representative; 7 fixtures in the cluster, including license-manager-asset-group-delete-arn-grammar#task#2, license-manager-asset-group-ruleset-lifecycle#task#4 and license-manager-license-asset-group-lifecycle#task#2).

Cause 2 of 4: the ARN CreateLicenseAssetRuleset mints does not satisfy the ARN shape the recording asserts for LicenseAssetRulesetArn — the same defect in the sibling resource.

AWS: Smithy: CreateLicenseAssetRuleset.LicenseAssetRulesetArn is a @required String on the output, and the ruleset ARN members elsewhere target Arn with the same generic frame pattern; the model states no resource grammar. Recorded behavior only: the fixture shape-asserts this member and the emulator's value does not satisfy it; status 200 matches.

Emulator: it returns 'arn:aws:license-manager:<request Region>:<account>:license-asset-ruleset:lar-<32 lowercase hex>'. The replay reports: $.LicenseAssetRulesetArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:license-manager:us-west-2:000000000000:license-asset-ruleset:lar-28b77876356b84936e538c7263a9cf50'). This affects EVERY CreateLicenseAssetRuleset in the corpus (8 fixtures).

Why: same as Cause 1 — and worse here, because a ruleset ARN is passed BACK IN as AssociatedLicenseAssetRulesetARNs on CreateLicenseAssetGroup/UpdateLicenseAssetGroup and as licenseAssetRulesetArn on the ruleset read/delete, so a client that hard-codes or validates the AWS grammar for these ARNs cannot drive the association at all.

Fix: crate::state::asset_ruleset_arn and the ASSET_RULESET_ARN_RESOURCE_PREFIX/ASSET_RULESET_ID_PREFIX constants in src/state/asset_rulesets.rs, with the matching recogniser; keep it consistent with Cause 1's resource grammar.

Traces: license-manager-asset-group-delete-arn-grammar#task#1 (representative of its cluster; 8 fixtures, including license-manager-asset-ruleset-delete-while-grouped#task#1 and license-manager-license-asset-group-lifecycle#setup#1).

Cause 3 of 4: GetLicenseAssetGroup OMITS Properties for a group that carries none, where AWS serves an empty list.

AWS: Smithy: LicenseAssetGroup.Properties targets LicenseAssetGroupPropertyList and is NOT @required and carries no @default, so the model permits either spelling; recorded behavior only: the recording shows AWS answering HTTP 200 with Properties present as an empty JSON array ([]) for a group created without properties, i.e. an always-present list member.

Emulator: it answers 200 but omits the member entirely. The replay reports: $.LicenseAssetGroup.Properties: missing (expected [], got None). The cause is in the read projection: StoredAssetGroup::properties is Option<Vec<..>> and StoredAssetGroup::wire() passes it straight through (properties: self.properties.clone()), so a create that carried no Properties stores None and the serializer drops the key.

Why: a client that reads response['LicenseAssetGroup']['Properties'] — or iterates it without a presence guard — raises a KeyError/NPE against the emulator where it works against AWS, and code that distinguishes "no properties" from "field not returned" draws the wrong conclusion about the resource.

Fix: the GetLicenseAssetGroup read projection — StoredAssetGroup::wire() in src/state/asset_groups.rs (the properties member) and the StoredAssetGroup field it reads, so a group with no properties projects Some(vec![]) rather than None, and every read path that reports a group (get and any list) agrees.

Traces: license-manager-asset-group-delete-arn-grammar#task#5.

Cause 4 of 4: after an UpdateLicenseAssetGroup, GetLicenseAssetGroup still reports the group exactly as it was CREATED — the group's mutable state is never updated.

AWS: Smithy: UpdateLicenseAssetGroup takes LicenseAssetGroupArn (@required), ClientToken (@required), AssociatedLicenseAssetRulesetARNs (@required) plus optional Name (@length 0..128), Description (@length 0..1024), LicenseAssetGroupConfigurations, Properties and Status (LicenseAssetGroupStatus: ACTIVE|DISABLED|DELETED), and returns LicenseAssetGroupArn + Status; the recording shows the accepted update being reflected by the next GetLicenseAssetGroup — the renamed Name, the new Description, the REPLACED Properties list (the new key present, the changed value updated) and Status DISABLED. A read after an accepted update reports what the update persisted, for every member the update may change.

Emulator: the read answers 200 with the create-time record. The replay reports, on the read that follows the update: $.LicenseAssetGroup.Name: value_mismatch (expected the renamed name, got the create-time name); $.LicenseAssetGroup.Description: value_mismatch (expected 'tracks Linux instances, paused', got 'tracks Linux instances by vCPU'); $.LicenseAssetGroup.Properties[Key="owner"]: missing (expected {'Key': 'owner', 'Value': 'platform'}, got None); $.LicenseAssetGroup.Properties[Key="cost-center"].Value: value_mismatch (expected '5678', got '1234'); $.LicenseAssetGroup.Status: value_mismatch (expected 'DISABLED', got 'ACTIVE'). The names/descriptions/values above are that recording's inputs filling a template, not the requirement — the requirement is that the read reports whatever the accepted update wrote. Root cause: UpdateLicenseAssetGroup's handler is still the scaffold — its handle() body ends in Scaffolded::not_implemented("UpdateLicenseAssetGroup") (src/ops/update_license_asset_group.rs), so the update writes nothing and the read is served the untouched record. The 501 of the update step itself is filed by the replay as that operation's stub issue; what is filed HERE is the state divergence the read reports, which that stub issue does not describe.

Why: the whole create→update→read lifecycle of a license asset group is silently wrong. A client that renames or disables a group, then reads it back to confirm, is told the change did not happen — or, worse, acts on a group it believes is DISABLED while the emulator still reports ACTIVE, and property-driven cost attribution reads stale keys.

Fix: implement the UpdateLicenseAssetGroup handler against the stored record — resolve the group by its ARN, apply the members the request carried (Name, Description, LicenseAssetGroupConfigurations, AssociatedLicenseAssetRulesetARNs, Properties replaced wholesale, Status), honour ClientToken idempotency the way the create does, and return the ARN and the resulting Status — with the mutation applied through state (crate::state::asset_groups, which today exposes no asset_group_mut) so GetLicenseAssetGroup reports it.

Traces: license-manager-license-asset-group-update-changes-fields-and-refuses-dimension-change#task#7 (and #task#9 in the same cluster).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 248 steps, 171 passed). Four net-new divergence clusters, all service=license-manager, none carrying stub_path or owned_by:

Cause 1 — fixture license-asset-group-create-read-delete, step task#2, operation CreateLicenseAssetGroup, verdict mismatch, status 200 -> 200:
  $.LicenseAssetGroupArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:license-manager:us-west-2:000000000000:license-asset-group:lag-78eac13363d43da2bce6e08873565332')
  affected_count 7: license-asset-group-create-read-delete#task#2, license-manager-asset-group-delete-arn-grammar#task#2, license-manager-asset-group-report-generator-lifecycle#task#2, license-manager-asset-group-ruleset-lifecycle#task#4, license-manager-asset-ruleset-delete-while-grouped#task#2, license-manager-license-asset-group-lifecycle#task#2, license-manager-license-asset-group-update-changes-fields-and-refuses-dimension-change#task#2

Cause 2 — fixture license-manager-asset-group-delete-arn-grammar, step task#1, operation CreateLicenseAssetRuleset, verdict mismatch, status 200 -> 200:
  $.LicenseAssetRulesetArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:license-manager:us-west-2:000000000000:license-asset-ruleset:lar-28b77876356b84936e538c7263a9cf50')
  affected_count 8 (every CreateLicenseAssetRuleset in the corpus, including license-manager-asset-ruleset-delete-arn-length#task#1 and license-manager-license-asset-ruleset-update-replaces-rules#task#1)

Cause 3 — fixture license-manager-asset-group-delete-arn-grammar, step task#5, operation GetLicenseAssetGroup, verdict mismatch, status 200 -> 200:
  $.LicenseAssetGroup.Properties: missing (expected [], got None)

Cause 4 — fixture license-manager-license-asset-group-update-changes-fields-and-refuses-dimension-change, step task#7 (and task#9), operation GetLicenseAssetGroup, verdict mismatch, status 200 -> 200:
  $.LicenseAssetGroup.Description: value_mismatch (expected 'tracks Linux instances, paused', got 'tracks Linux instances by vCPU')
  $.LicenseAssetGroup.Name: value_mismatch (expected 'sim2real-probe-lm-grp-renamed-72476b46', got 'sim2real-probe-lm-grp-3a964442')
  $.LicenseAssetGroup.Properties[Key="owner"]: missing (expected {'Key': 'owner', 'Value': 'platform'}, got None)
  $.LicenseAssetGroup.Properties[Key="cost-center"].Value: value_mismatch (expected '5678', got '1234')
  $.LicenseAssetGroup.Status: value_mismatch (expected 'DISABLED', got 'ACTIVE')
  (The generated group names, descriptions and property values are that run's inputs; the requirement is that the read reports what the accepted update persisted.)

Code the causes were traced to (at the current checkout): src/state/asset_groups.rs — asset_group_arn()/ASSET_GROUP_ARN_RESOURCE_PREFIX/ASSET_GROUP_ID_PREFIX (Cause 1) and StoredAssetGroup::wire() passing properties: self.properties.clone() (Cause 3); src/state/asset_rulesets.rs — the ruleset ARN minting (Cause 2); src/ops/update_license_asset_group.rs — handle() returning Scaffolded::not_implemented("UpdateLicenseAssetGroup") (Cause 4).

## Steps to Reproduce
1. Boot the emulator and point a license-manager client at it (SigV4, Region us-west-2).
2. Cause 2: call CreateLicenseAssetRuleset(Name=<name>, Rules=[one InstanceRuleStatement rule], ClientToken=<uuid>) and inspect LicenseAssetRulesetArn — it is 'arn:aws:license-manager:us-west-2:<account>:license-asset-ruleset:lar-<32 hex>', which does not satisfy the ARN shape the recording asserts for this member.
3. Cause 1: call CreateLicenseAssetGroup(Name=<name>, LicenseAssetGroupConfigurations=[{UsageDimension:...}], AssociatedLicenseAssetRulesetARNs=[the ruleset ARN from step 2], ClientToken=<uuid>) with NO Properties, and inspect LicenseAssetGroupArn — likewise 'arn:aws:license-manager:us-west-2:<account>:license-asset-group:lag-<32 hex>'.
4. Cause 3: call GetLicenseAssetGroup(LicenseAssetGroupArn=<the group ARN>) — the 200 body's LicenseAssetGroup has NO Properties key at all; AWS returns Properties: [].
5. Cause 4: call UpdateLicenseAssetGroup(LicenseAssetGroupArn=<the group ARN>, AssociatedLicenseAssetRulesetARNs=[the same ruleset ARN], ClientToken=<uuid>, Name=<new name>, Description=<new description>, Properties=[{Key:'owner',Value:'platform'},{Key:'cost-center',Value:'5678'}], Status='DISABLED'); then call GetLicenseAssetGroup again — the read still reports the create-time Name, Description, Properties and Status ACTIVE (the update itself answers 501 NotImplemented, filed separately as that operation's stub issue).
6. Re-replay to confirm a fix: license-asset-group-create-read-delete#task#2, license-manager-asset-group-delete-arn-grammar#task#1, license-manager-asset-group-delete-arn-grammar#task#5 and license-manager-license-asset-group-update-changes-fields-and-refuses-dimension-change#task#7 — all four causes must close, not only the representative.
