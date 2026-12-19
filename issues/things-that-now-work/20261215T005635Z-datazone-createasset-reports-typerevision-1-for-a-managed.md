Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-asset-filter-update-and-list
Issue-Step: setup#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-asset-filter-update-and-list
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|CreateAsset|2xx->2xx|$.typeRevision
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: f907e7c0516bc9396e69761cb7f1e3a0d3f3e5df

# datazone CreateAsset reports typeRevision 1 for a managed asset type instead of the type's published revision

> _Note: this issue was identified against the code base at commit `f907e7c0516bc9396e69761cb7f1e3a0d3f3e5df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAsset

## Description
CreateAsset answers 201 with the right shape, but the required output member `typeRevision` does not carry the revision of the asset type the asset was created against: the emulator always answers the first revision ('1'), because its asset-type registry registers AWS's managed (SYSTEM-owned) types at revision 1 rather than at the revision AWS publishes for them. 1 net-new cause is bundled here.

Cause 1 of 1 - CreateAsset serializes typeRevision as the first revision for an asset created against a managed asset type.
AWS: Smithy CreateAsset -> POST /v2/domains/{domainIdentifier}/assets, @http code 201 (model services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json). Input member `typeIdentifier` (AssetTypeIdentifier, required) names the asset type, and input `typeRevision` (Revision, length 1..64) is OPTIONAL: when the request omits it AWS resolves the type's CURRENT revision and echoes that resolved value in the required output member `typeRevision` ("The revision type of the asset."), alongside the asset's own `revision`. For an AWS-managed type the current revision is whatever the managed type catalog stands at, which is well past the first revision; the recorded 201 for this step answers a managed type's revision (the recording's literal value is '24' - the requirement is "the current revision of the named asset type as the domain's type registry holds it", not that number).
Emulator: the 201 carries `typeRevision` '1' (replay: "$.typeRevision: value_mismatch (expected '24', got '1')"). Status, error code and every other asserted member of the response match; only this member diverges, i.e. the type registry has one revision per managed type and the handler echoes it.
Why: `typeRevision` is how a client pins an asset to the schema it was validated against - an asset filter, a subscription or a later CreateAsset revision that re-sends the recorded typeRevision pins to a revision the real catalog does not have, and a client that compares the asset's typeRevision with the revision reported by GetAssetType/SearchTypes for the same managed type concludes the asset is stale (or, against AWS, sends '1' and is refused). Code that reads the revision to decide whether to re-validate an asset after a type upgrade never sees an upgrade.
Fix: the datazone asset-type state (services/service-com-amazonaws-datazone-datazone/src/state.rs - the managed/SYSTEM type catalog seeded into a new domain must carry each managed type's published revision, not 1) and the CreateAsset handler's type-revision resolution under services/service-com-amazonaws-datazone-datazone/src/ops, which must resolve the named type's current revision when the request omits typeRevision and echo the resolved value.
Related open issue (does NOT cover this cluster): 20261213T202615Z-datazone-asset-type-and-type-search-responses-drop.md reports that a new domain's managed type catalog is EMPTY on SearchTypes. This cluster is on the CreateAsset write path, under its own replay key (service=datazone|CreateAsset|status=201->201|keys=$.typeRevision), and remains after the catalog is seeded unless the seeded revisions are right; a fixer should read the two together.
Traces: datazone-asset-filter-update-and-list#setup#7 (CreateAsset, 201/201).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator booted from this checkout (emulator_up=true, score 68.6%, 47 divergence clusters; 46 of them are already owned by open issues).
- datazone-asset-filter-update-and-list#setup#7 - CreateAsset, expected 201 / actual 201, verdict mismatch, divergence_key "service=datazone|CreateAsset|status=201->201|keys=$.typeRevision", detail: "$.typeRevision: value_mismatch (expected '24', got '1')". affected_count 1, owned_by [] (no open issue carries this replay key), stub_path empty (the operation is implemented).
- Model: CreateAssetInput.typeIdentifier required (AssetTypeIdentifier, pattern ^(?!\.)[\w\.]*\w$), CreateAssetInput.typeRevision optional (Revision, length 1..64); CreateAssetOutput.typeRevision required (Revision), documented "The revision type of the asset."; http {method POST, uri /v2/domains/{domainIdentifier}/assets, code 201}.
- Fixed vs variable text: nothing in this divergence is an error message. The requirement is the VALUE of typeRevision - the current revision the domain's type registry holds for the asset type named by the request. '24' is the recording's value for that managed type at record time and must not be hard-coded.

## Steps to Reproduce
1. POST /v2/domains/{domainId} (CreateDomain) and POST /v2/domains/{domainId}/projects (CreateProject) to get a domain and an owning project.
2. POST /v2/domains/{domainId}/assets with name, owningProjectIdentifier, formsInput and typeIdentifier set to an AWS-managed asset type, with NO typeRevision in the request body.
3. Read `typeRevision` in the 201 response: the emulator answers '1' for every managed type, instead of the revision that type currently stands at in the domain's type registry (the recorded AWS response answers the managed type's published revision).
4. Cross-check: GET /v2/domains/{domainId}/asset-types/{typeIdentifier} (or POST .../types-search with managed=true) and compare the type's revision with the asset's typeRevision - against AWS they agree on the current revision.
5. Replay datazone-asset-filter-update-and-list step setup#7.
