Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-semantic-index-lifecycle
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-semantic-index-lifecycle
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-f1533966.aliases
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-f1533966.mappings.properties.title.semantic_enrichment.embedding_field
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-f1533966.mappings.properties.title.semantic_enrichment.language_option
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-f1533966.settings
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-f1533966.mappings.properties.summary.semantic_enrichment.embedding_field
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-f1533966.mappings.properties.summary.semantic_enrichment.language_option
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 7c40276cddcd72e04aacefd4a3fb0d7870333419

# opensearch GetIndex IndexSchema returns mappings only, without settings, aliases or enrichment

> _Note: this issue was identified against the code base at commit `7c40276cddcd72e04aacefd4a3fb0d7870333419`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIndex

## Description
GetIndex answers 200 but serves an index-schema document that contains only the `mappings` tree: the per-index `settings` block and the `aliases` object are absent, and every mapped property that automatic semantic enrichment is configured on carries no `semantic_enrichment` descriptor. 2 causes, both in service `opensearch`, both on operation GetIndex.

Cause 1 of 4 is not applicable — there are exactly 2 causes in this bundle; they are numbered below.

Cause 1 of 2: the first enriched-property read serves a mappings-only document (fixture opensearch-semantic-index-lifecycle, step task#4).
  AWS: Smithy GetIndex — GET /2021-01-01/opensearch/domain/{DomainName}/index/{IndexName}, response code 200; input DomainName and IndexName are @required @httpLabel (DomainName @length 3..28 @pattern ^[a-z][a-z0-9\-]+$, IndexName @length 1..255); output member IndexSchema is a @required `document` shape. The model does not describe the document's interior, so recorded behavior only: the document is keyed by the index name, and that index object carries three sibling members — `aliases`, `mappings` and `settings`. `settings.index` carries the index's own configuration: replication.type, number_of_shards, number_of_replicas, provided_name (the index name taken from the request), the service-chosen uuid, version.created (the engine build number), creation_date (epoch millis), and the `default_pipeline` / `search.default_pipeline` names that automatic semantic enrichment installs for that index. Each mapped property configured for enrichment carries a `semantic_enrichment` object with `embedding_field` (the generated embedding field's name, derived from the property name — '<property>_embedding') and `language_option` (the configured language). `aliases` is present as an object and is an empty object when the index has no aliases. The index name, uuid, creation_date, pipeline names and engine build number in the recording are per-run values; the requirement is that the members are present and derived from the request and the index's own state.
  Emulator: HTTP 200 (status matches the recording), body diverges — $.IndexSchema.<index>.settings is missing (None), $.IndexSchema.<index>.aliases is missing (None), and $.IndexSchema.<index>.mappings.properties.<enriched property>.semantic_enrichment.embedding_field and .language_option are missing (None). Only `mappings` survives.
  Why: a client that reads back shard/replica counts, the index uuid, provided_name, or the ingest/search pipeline names that enrichment installed receives null and cannot verify or reproduce the index's configuration. A client that confirms an enrichment was applied to a field — and which embedding field and language it uses — sees no evidence at all, so a correctly enriched index is indistinguishable from an unenriched one. Code that iterates `aliases` dereferences null instead of an empty object.
  Fix: the GetIndex response projection (the IndexSchema document serializer) and the index state behind it — the index settings block, the aliases map and each property's enrichment descriptor must be persisted and serialized, not just the mappings tree.
  Traces: fixture opensearch-semantic-index-lifecycle step task#4.

Cause 2 of 2: after a second property is enriched the document is still mappings-only, so the update is unobservable (fixture opensearch-semantic-index-lifecycle, step task#7).
  AWS: as Cause 1. Once a second property is configured for automatic semantic enrichment, the read-back document carries a `semantic_enrichment` object (embedding_field + language_option) on BOTH enriched properties, alongside the same `settings` and `aliases` members.
  Emulator: HTTP 200 with `settings` and `aliases` still missing (None) and `semantic_enrichment` missing on BOTH enriched properties (None for embedding_field and language_option on each).
  Why: the read is the only observable confirmation that an enrichment configuration change took effect; a client that enriches a second field and reads the index back cannot tell whether the update landed, and sees no difference from the pre-update state.
  Fix: same component as Cause 1 — the per-property enrichment descriptor must survive an update and be serialized for every enriched property, not only the most recently configured one.
  Traces: fixture opensearch-semantic-index-lifecycle step task#7.

Status and error code do not diverge for either cause: both steps answer 200, as AWS does, so there is no error message requirement here — the divergence is entirely a dropped-member one in the 200 body.

Related already-filed issues: several open issues describe a mappings-only GetIndex IndexSchema for this service (for example 20261213T225659Z-opensearch-getindex-indexschema-loses-settings-aliases-and-enrichment.md, 20261213T073105Z-opensearch-the-semantic-index-getindex-document-is-served.md, 20261212T165933Z-opensearch-getindex-projects-only-mappings-dropping-settings-aliases.md and 20261209T151542Z-opensearch-getindex-drops-index-settings-aliases-and-semantic.md). The replay reports no open issue OWNING either cluster below — owned_by is empty for both — so they are filed here as net-new with their own replay keys.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true, 134 fixtures replayed, 800 steps (648 passed, 152 mismatched, 0 errored, 0 blocked), score 81.0%, 42 divergence clusters. These are the only two clusters with an empty owned_by and an empty stub_path.

Cause 1 — fixture opensearch-semantic-index-lifecycle step task#4, operation GetIndex, expected status 200, actual status 200, body diverges:
  $.IndexSchema.<index>.settings: missing — expected {'index': {'replication': {'type': 'DOCUMENT'}, 'search': {'default_pipeline': '<index>-search-pipeline'}, 'number_of_shards': '5', 'provided_name': '<index>', 'default_pipeline': '<index>-ingest-pipeline', 'creation_date': '<epoch ms>', 'number_of_replicas': '1', 'uuid': '<service-chosen>', 'version': {'created': '<engine build>'}}} — got None
  $.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.embedding_field: missing — expected the derived embedding field name ('<property>_embedding', i.e. 'title_embedding' for property 'title') — got None
  $.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.language_option: missing — expected the configured language ('ENGLISH') — got None
  $.IndexSchema.<index>.aliases: missing — expected {} (an empty object, the index has no aliases) — got None

Cause 2 — fixture opensearch-semantic-index-lifecycle step task#7, operation GetIndex, expected status 200, actual status 200, body diverges:
  $.IndexSchema.<index>.settings: missing (same expected settings.index block as Cause 1) — got None
  $.IndexSchema.<index>.aliases: missing (expected {}) — got None
  $.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.embedding_field: missing (expected 'title_embedding') — got None
  $.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.language_option: missing (expected 'ENGLISH') — got None
  $.IndexSchema.<index>.mappings.properties.summary.semantic_enrichment.embedding_field: missing (expected 'summary_embedding') — got None
  $.IndexSchema.<index>.mappings.properties.summary.semantic_enrichment.language_option: missing (expected 'ENGLISH') — got None

The index name, uuid, creation_date, pipeline names and engine build number carried by the recording are per-run values and are not themselves the requirement; the divergence is that the members are absent entirely from the served document.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from this checkout, then replay wire trace set simparity-wire-aws-v1.
2. Replay fixture opensearch-semantic-index-lifecycle: create a domain, create an index with a mapped text property ('title') configured for automatic semantic enrichment, then issue GET /2021-01-01/opensearch/domain/{DomainName}/index/{IndexName} (step task#4).
3. Observe the returned IndexSchema document contains only `mappings`: no `settings` block (no number_of_shards / number_of_replicas / uuid / provided_name / creation_date / version.created, and no default_pipeline or search.default_pipeline), no `aliases` object, and no `semantic_enrichment` object on the enriched property.
4. Configure enrichment on a second property ('summary') and GET the index again (step task#7): `settings` and `aliases` are still absent and neither enriched property carries a `semantic_enrichment` descriptor.
5. Both steps answer HTTP 200, so the divergence is only in the body's dropped members.
