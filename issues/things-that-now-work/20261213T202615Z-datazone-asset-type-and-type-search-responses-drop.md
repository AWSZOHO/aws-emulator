Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-custom-asset-type-revisions-read-back
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-custom-asset-type-revisions-read-back datazone-search-types-managed-catalog-in-new-domain
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|CreateAssetType|2xx->2xx|$.formsOutput.AssetCommonDetailsForm.required
Issue-Key: datazone|GetAssetType|2xx->2xx|$.formsOutput.AssetCommonDetailsForm.required
Issue-Key: datazone|SearchTypes|2xx->2xx|$.items[*]
Issue-Related: 20261209T121748Z-datazone-asset-types-ignore-re-create-revisioning-omit.md
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: 2ac82e7465bc8fbbc0ddeb2eb84477f1ea171358

# datazone asset-type and type-search responses drop form required flags, the latest revision and the managed type catalog

> _Note: this issue was identified against the code base at commit `2ac82e7465bc8fbbc0ddeb2eb84477f1ea171358`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAssetType

## Description
The datazone type registry serializes FormEntryOutput without its `required` member, still exposes the first revision of a re-created asset type on the read path, and leaves a freshly created domain's managed type catalog empty. 4 net-new causes are bundled here.

NOTE ON OVERLAP: the open issue 20261209T121748Z-datazone-asset-types-ignore-re-create-revisioning-omit.md describes the ABSENCE of the whole AssetCommonDetailsForm entry and the re-create revisioning model. Replay now shows that form entry present, so these clusters are no longer covered by that issue's replay keys: what diverges now is the entry's `required` member, and the stale-revision read is reported under a changed cluster key. They are filed here so they are re-replayed; the fixer should read them together with that issue.

Cause 1 of 4 — CreateAssetType omits `required` from every formsOutput entry.
AWS: Smithy CreateAssetType -> POST /v2/domains/{domainIdentifier}/asset-types, @http code 201, output member formsOutput: FormsOutputMap of FormEntryOutput. FormEntryOutput models three members — typeName (required), typeRevision (required) and `required`: Boolean, documented "Specifies whether a form entry is required". The member carries NO @default, so it is a boxed boolean that AWS serializes whenever it is known, including when its value is false; the recording's 201 carries `required: false` on the AssetCommonDetailsForm entry.
Emulator: the formsOutput entry is present with typeName and typeRevision, but `required` is absent from the JSON object (replay: "$.formsOutput.AssetCommonDetailsForm.required: missing (expected False, got None)").
Why: a client reading an asset type to build a form editor or to validate an asset payload cannot tell a required form from an optional one — an absent member reads as "unknown", so generated UIs and validators treat every form as optional and accept assets AWS would reject.
Fix: the CreateAssetType response serializer for FormEntryOutput (stop skipping the member when the value is false; emit the stored boolean).
Traces: datazone-custom-asset-type-revisions-read-back#task#5.

Cause 2 of 4 — GetAssetType omits `required` from every formsOutput entry.
AWS: Smithy GetAssetType -> GET /v2/domains/{domainIdentifier}/asset-types/{identifier}, code 200, same FormsOutputMap/FormEntryOutput shape; the recorded 200 carries `required: false` on the AssetCommonDetailsForm entry.
Emulator: member absent, same as cause 1, on the read path.
Why: as cause 1 — the read-back a client actually uses to discover a type's schema loses the required/optional distinction.
Fix: the GetAssetType response serializer (shared FormEntryOutput serialization) and, if the flag is not persisted at create time, the asset-type state record.
Traces: datazone-custom-asset-type-revisions-read-back#task#6 (cluster also covers #task#9).

Cause 3 of 4 — GetAssetType returns the stale first revision and the superseded description after a new revision is published.
AWS: re-posting CreateAssetType with an existing name publishes the next revision; a subsequent GetAssetType WITHOUT a `revision` query parameter returns the latest revision and that revision's description. In the recording the type stands at revision "2" with the updated description after the second create (the literal revision number and description text are the recording's values; the requirement is "latest revision, and the description stored with it").
Emulator: GetAssetType still answers revision "1" with the original description (replay: "$.revision: value_mismatch (expected '2', got '1')", "$.description: value_mismatch"), i.e. the read path has no revision history to select from.
Why: a client that publishes a new schema revision and then reads the type back silently keeps operating against the old schema, and any asset pinned by reading `revision` is pinned to the wrong one.
Fix: the asset-type state (keep a revision history keyed by type name) plus GetAssetType's latest-revision selection when the request omits `revision`.
Traces: datazone-custom-asset-type-revisions-read-back#task#8.

Cause 4 of 4 — SearchTypes returns nothing for the managed catalog of a new domain.
AWS: Smithy SearchTypes -> POST /v2/domains/{domainIdentifier}/types-search, code 200, required input members searchScope (TypesSearchScope) and `managed` (Boolean); output items is a list of the SearchTypesResultItem union (assetTypeItem | formTypeItem | lineageNodeTypeItem). Every domain is created with AWS's managed type catalog already registered, so a managed asset-type search in a brand-new domain returns those system types as assetTypeItem entries: createdBy "SYSTEM", domainId = the caller's domain, originDomainId/originProjectId/owningProjectId pointing at the managed catalog domain and project, and each type's managed form in formsOutput (recorded behavior; the recording shows amazon.datazone.GlueTableAssetType with GlueTableForm required true and amazon.datazone.S3ObjectCollectionAssetType with S3ObjectCollectionForm required true).
Emulator: 200 with no items at all (replay: "$.items[0]: missing", "$.items[1]: missing").
Why: a client that discovers which managed types a domain supports before creating an asset finds none, so every managed-type flow (Glue table assets, S3 object-collection assets) is unreachable — and the type search cannot be used to validate a type name before use.
Fix: domain-creation state (seed the managed type catalog into the new domain) and the SearchTypes handler's managed-scope branch, which must project those seeded types as assetTypeItem entries.
Traces: datazone-search-types-managed-catalog-in-new-domain#task#4.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator booted from this checkout (score 66.8%, 53 divergence clusters).
- datazone-custom-asset-type-revisions-read-back#task#5 — CreateAssetType, 201/201: "$.formsOutput.AssetCommonDetailsForm.required: missing (expected False, got None)".
- datazone-custom-asset-type-revisions-read-back#task#6 — GetAssetType, 200/200, 2 affected steps (also #task#9): "$.formsOutput.AssetCommonDetailsForm.required: missing (expected False, got None)".
- datazone-custom-asset-type-revisions-read-back#task#8 — GetAssetType, 200/200: "$.description: value_mismatch (expected 'invoice records with currency', got 'invoice records')", "$.revision: value_mismatch (expected '2', got '1')", "$.formsOutput.AssetCommonDetailsForm.required: missing".
- datazone-search-types-managed-catalog-in-new-domain#task#4 — SearchTypes, 200/200: "$.items[0]: missing (expected {'assetTypeItem': {'createdBy': 'SYSTEM', ... 'name': 'amazon.datazone.GlueTableAssetType', 'originDomainId': 'dzd_amazon_datazone_domain', 'originProjectId': 'dzd_amazon_datazone_domain_project', 'owningProjectId': 'dzd_amazon_datazone_domain_project', 'formsOutput': {'GlueTableForm': {'required': True, 'typeName': 'amazon.datazone.GlueTableFormType'}}}}, got None)"; "$.items[1]: missing" for amazon.datazone.S3ObjectCollectionAssetType with S3ObjectCollectionForm.
Model (services/service-com-amazonaws-datazone-datazone/smithy-model): FormEntryOutput members typeName/typeRevision (required) and `required`: Boolean with no @default; CreateAssetType 201 POST .../asset-types; GetAssetType 200 GET .../asset-types/{identifier} with optional `revision` httpQuery; SearchTypes 200 POST .../types-search with required `managed` Boolean and items: SearchTypesResultItems.

## Steps to Reproduce
1. POST /v2/domains/{domainId}/asset-types with a name and formsInput; inspect formsOutput — each entry has typeName and typeRevision but no `required` member (AWS emits `required: false`).
2. GET /v2/domains/{domainId}/asset-types/{name} — same missing `required`.
3. POST .../asset-types again with the same name and a changed description (publishing revision 2), then GET .../asset-types/{name} with no `revision` query parameter — the emulator returns revision '1' and the superseded description instead of the latest revision.
4. Create a fresh domain, then POST /v2/domains/{newDomainId}/types-search with searchScope=ASSET_TYPE and managed=true — the emulator returns an empty items list instead of the domain's SYSTEM-owned managed asset types.
5. Replay datazone-custom-asset-type-revisions-read-back step task#5, then the steps listed in trace_ids (datazone-custom-asset-type-revisions-read-back#task#6, #task#8 and datazone-search-types-managed-catalog-in-new-domain#task#4).
