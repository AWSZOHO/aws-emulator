Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-semantic-index-lifecycle
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-semantic-index-lifecycle
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-29c8c59a.aliases
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-29c8c59a.mappings.properties.title.semantic_enrichment.embedding_field
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-29c8c59a.mappings.properties.title.semantic_enrichment.language_option
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-29c8c59a.settings
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-29c8c59a.mappings.properties.summary.semantic_enrichment.embedding_field
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-29c8c59a.mappings.properties.summary.semantic_enrichment.language_option
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: f1240dba0e63895d076a2ad2c6d7a35edc0c6034

# opensearch GetIndex IndexSchema loses settings, aliases and enrichment on every read

> _Note: this issue was identified against the code base at commit `f1240dba0e63895d076a2ad2c6d7a35edc0c6034`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIndex

## Description
GetIndex serves an index-schema document that contains only the `mappings` tree. The `settings` block and the `aliases` object are absent from the per-index document, and a mapped property that automatic semantic enrichment has been configured on carries no `semantic_enrichment` object. 2 causes, both in service `opensearch`.

Cause 1 of 2: the GetIndex document omits settings, aliases and the enrichment descriptor for the first enriched property (fixture opensearch-semantic-index-lifecycle, step task#4).
  AWS: Smithy GetIndex — GET /2021-01-01/opensearch/domain/{DomainName}/index/{IndexName}, response code 200; input DomainName and IndexName are @required @httpLabel (DomainName @length 3..28 pattern ^[a-z][a-z0-9\-]+$, IndexName @length 1..255); output member IndexSchema is a @required document shape. The model does not describe the document's interior, so recorded behavior only: the document is keyed by the index name, and that index object carries `aliases`, `mappings` and `settings`. `settings.index` carries the index's own configuration — replication.type, number_of_shards, number_of_replicas, provided_name (the index name from the request), the service-chosen uuid, version.created, creation_date, and the `default_pipeline` / `search.default_pipeline` names that automatic semantic enrichment installs for that index. Each mapped property that enrichment is configured on carries a `semantic_enrichment` object with `embedding_field` (the generated embedding field's name, derived from the property name) and `language_option` (the configured language). `aliases` is present as an object and is an empty object when the index has no aliases. The index name, uuid, creation_date, pipeline names and engine build number in the recording are per-run values; the requirement is that the members are present and derived from the request and the index's own state.
  Emulator: HTTP 200 (status matches the recording), but the body diverges — $.IndexSchema.<index>.settings is missing (None), $.IndexSchema.<index>.aliases is missing (None), and $.IndexSchema.<index>.mappings.properties.<enriched property>.semantic_enrichment.embedding_field and .language_option are missing (None). Only `mappings` survives.
  Why: a client that reads back shard/replica counts, the index uuid, provided_name or the ingest/search pipeline names that enrichment installed receives null and cannot verify or reproduce the index's configuration. A client that confirms an enrichment was applied to a field — and which embedding field and language it uses — sees no evidence at all, so a correctly enriched index is indistinguishable from an unenriched one. Code that iterates `aliases` dereferences null instead of an empty object.
  Fix: the GetIndex response projection and the index state behind it — the index's settings block, its aliases map and each property's enrichment descriptor must be persisted and serialized, not just the mappings tree.
  Traces: fixture opensearch-semantic-index-lifecycle step task#4.

Cause 2 of 2: the document is still mappings-only after a second property is enriched, so the update is unobservable (fixture opensearch-semantic-index-lifecycle, step task#7).
  AWS: as Cause 1. Once a second property is configured for automatic semantic enrichment, the read-back document carries a `semantic_enrichment` object (embedding_field + language_option) on BOTH enriched properties, alongside the same `settings` and `aliases` members.
  Emulator: HTTP 200 with `settings` and `aliases` still missing and `semantic_enrichment` missing on both enriched properties.
  Why: the read is the only observable confirmation that an enrichment configuration change took effect; a client that enriches a second field and reads the index back cannot tell whether the update landed.
  Fix: same component as Cause 1 — the per-property enrichment descriptor must survive an update and be serialized for every enriched property, not only the most recent one.
  Traces: fixture opensearch-semantic-index-lifecycle step task#7.

Related already-filed issues: several open issues describe a mappings-only GetIndex IndexSchema for this service (for example 20261213T073105Z-opensearch-the-semantic-index-getindex-document-is-served.md, 20261212T165933Z-opensearch-getindex-projects-only-mappings-dropping-settings-aliases.md, 20261212T130101Z-opensearch-getindex-serves-a-mappings-only-indexschema-dropping.md and 20261209T151542Z-opensearch-getindex-drops-index-settings-aliases-and-semantic.md). The replay reports no open issue owning either cluster below (owned_by is empty for both), so they are filed here as net-new with their own replay keys.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, 134 fixtures replayed, 800 steps, score 80.9%).

Cause 1 — fixture opensearch-semantic-index-lifecycle step task#4, operation GetIndex, expected status 200, actual status 200, body diverges:
  $.IndexSchema.<index>.settings: missing — expected {'index': {'replication': {'type': 'DOCUMENT'}, 'search': {'default_pipeline': '<index>-search-pipeline'}, 'number_of_shards': '5', 'provided_name': '<index>', 'default_pipeline': '<index>-ingest-pipeline', 'creation_date': '<epoch ms>', 'number_of_replicas': '1', 'uuid': '<service-chosen>', 'version': {'created': '<engine build>'}}}, got None
  $.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.embedding_field: missing — expected the derived embedding field name ('title_embedding' for property 'title'), got None
  $.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.language_option: missing — expected the configured language ('ENGLISH'), got None
  $.IndexSchema.<index>.aliases: missing — expected {} (an empty object), got None

Cause 2 — fixture opensearch-semantic-index-lifecycle step task#7, operation GetIndex, expected status 200, actual status 200, body diverges:
  $.IndexSchema.<index>.settings: missing (same expected settings.index block as above), got None
  $.IndexSchema.<index>.aliases: missing (expected {}), got None
  $.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.embedding_field: missing (expected 'title_embedding'), got None
  $.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.language_option: missing (expected 'ENGLISH'), got None
  $.IndexSchema.<index>.mappings.properties.summary.semantic_enrichment.embedding_field: missing (expected 'summary_embedding'), got None
  $.IndexSchema.<index>.mappings.properties.summary.semantic_enrichment.language_option: missing (expected 'ENGLISH'), got None

The index name, uuid, creation_date, pipeline names and engine build number in the recording are per-run values and are not themselves the requirement; the divergence is that the members are absent entirely. Status and error code do not diverge here — both steps answer 200, as AWS does.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay wire trace set simparity-wire-aws-v1.
2. Replay fixture opensearch-semantic-index-lifecycle: create a domain, create an index with a mapped text property ('title') configured for automatic semantic enrichment, then GET /2021-01-01/opensearch/domain/{DomainName}/index/{IndexName} (step task#4).
3. Observe the returned IndexSchema document contains only `mappings`: no `settings` block (no number_of_shards / number_of_replicas / uuid / provided_name / creation_date / version.created, no default_pipeline or search.default_pipeline), no `aliases` object, and no `semantic_enrichment` object on the enriched property.
4. Configure enrichment on a second property ('summary') and GET the index again (step task#7): `settings` and `aliases` are still absent and neither enriched property carries `semantic_enrichment`.
