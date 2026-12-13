Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-semantic-index-lifecycle
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-semantic-index-lifecycle
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-ab39ee83.aliases
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-ab39ee83.mappings.properties.title.semantic_enrichment.embedding_field
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-ab39ee83.mappings.properties.title.semantic_enrichment.language_option
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-ab39ee83.settings
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-ab39ee83.mappings.properties.summary.semantic_enrichment.embedding_field
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-ab39ee83.mappings.properties.summary.semantic_enrichment.language_option
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: d5dbfef25d1e6586334a8442d899176799f99da0

# opensearch: the semantic-index GetIndex document is served without its settings block or per-property enrichment (2 causes)

> _Note: this issue was identified against the code base at commit `d5dbfef25d1e6586334a8442d899176799f99da0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIndex

## Description
GetIndex projects only the `mappings` member of the index-schema document it serves: the `settings` block and the `aliases` object are absent, and a property that was configured for automatic semantic enrichment carries no `semantic_enrichment` object. 2 causes, both in service `opensearch`.

Cause 1 of 2: GetIndex omits settings, aliases and the enrichment object for a single enriched property (fixture opensearch-semantic-index-lifecycle, step task#4).
  AWS: Smithy GetIndex — GET /2021-01-01/opensearch/domain/{DomainName}/index/{IndexName}; DomainName and IndexName are @required @httpLabel; output member IndexSchema is a @required document. The model does not describe the document's interior, so recorded behavior only: the document is keyed by the index name and each index carries `aliases`, `mappings` and `settings`. `settings.index` carries the index's own configuration — replication.type, number_of_shards, number_of_replicas, provided_name, the service-chosen uuid, version.created, creation_date, and the default ingest pipeline and search.default_pipeline that automatic semantic enrichment installs for that index. A mapped property that enrichment is configured on carries a `semantic_enrichment` object with `embedding_field` (the generated embedding field's name, derived from the property name) and `language_option` (the configured language). `aliases` is present as an object and is empty when the index has no aliases. The index name, uuid, creation_date, pipeline names and version numbers are per-run values; what is required is that the members are present and derived from the request and the index's own state.
  Emulator: HTTP 200 (status matches) but $.IndexSchema.<index>.settings is missing (None), $.IndexSchema.<index>.aliases is missing (None), and $.IndexSchema.<index>.mappings.properties.<enriched property>.semantic_enrichment.embedding_field and .language_option are missing — the schema document contains mappings only.
  Why: a client that reads back shard/replica counts, the index uuid or the ingest/search pipeline names that enrichment installed gets null and cannot verify or reproduce the index's configuration; a client that confirms an enrichment was applied to a field (or which embedding field and language it uses) sees no evidence of it, so a correctly configured index is indistinguishable from an unconfigured one. Code that iterates `aliases` dereferences a null instead of an empty object.
  Fix: the GetIndex response projection and the index state behind it — persist and serialize the index's settings block, its aliases map and each property's enrichment descriptor, not just the mappings tree.

Cause 2 of 2: the same document is still mappings-only after a second property is enriched (fixture opensearch-semantic-index-lifecycle, step task#7).
  AWS: as Cause 1. After a second property is configured for enrichment, the document carries `semantic_enrichment` (embedding_field + language_option) on BOTH enriched properties, alongside the same settings and aliases members.
  Emulator: HTTP 200 with settings and aliases still missing and `semantic_enrichment` missing on both enriched properties — so the update is not observable either.
  Why: a client that enriches a second field and reads the index back cannot tell the update took effect; the read is the only observable confirmation of the configuration change.
  Fix: same component as Cause 1 — the per-property enrichment descriptor must survive an update and be serialized for every enriched property.

Related already-filed issues: several open issues describe a mappings-only GetIndex IndexSchema for this service (for example 20261212T165933Z-opensearch-getindex-projects-only-mappings-dropping-settings-aliases.md, 20261212T130101Z-opensearch-getindex-serves-a-mappings-only-indexschema-dropping.md, 20261212T114036Z-opensearch-getindex-returns-a-mappings-only-schema-losing.md and 20261209T151542Z-opensearch-getindex-drops-index-settings-aliases-and-semantic.md). The replay reports no open issue owning either step below, so these two clusters are filed as net-new and carry their own replay keys.

## Evidence
Replay of trace set simparity-wire-aws-v1:

1) fixture opensearch-semantic-index-lifecycle step task#4 — GetIndex, status 200 expected and 200 observed, body diverges:
   $.IndexSchema.<index>.settings: missing — expected {'index': {'replication': {'type': 'DOCUMENT'}, 'search': {'default_pipeline': '<index>-search-pipeline'}, 'number_of_shards': '5', 'provided_name': '<index>', 'default_pipeline': '<index>-ingest-pipeline', 'creation_date': '<epoch ms>', 'number_of_replicas': '1', 'uuid': '<service-chosen>', 'version': {'created': '<engine build>'}}}, got None
   $.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.embedding_field: missing — expected the derived embedding field name ('title_embedding'), got None
   $.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.language_option: missing — expected the configured language ('ENGLISH'), got None
   $.IndexSchema.<index>.aliases: missing — expected {} (an empty object), got None

2) fixture opensearch-semantic-index-lifecycle step task#7 — GetIndex, 200 vs 200, same four omissions plus the second enriched property:
   $.IndexSchema.<index>.mappings.properties.summary.semantic_enrichment.embedding_field: missing (expected 'summary_embedding', got None)
   $.IndexSchema.<index>.mappings.properties.summary.semantic_enrichment.language_option: missing (expected 'ENGLISH', got None)
   plus title.semantic_enrichment.embedding_field / .language_option, settings and aliases all missing.

(Index name, uuid, creation_date and engine build number in the recording are per-run values; the divergence is that the members are absent, not that their values differ.)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Replay fixture opensearch-semantic-index-lifecycle: create a domain, create an index with a mapped text property configured for automatic semantic enrichment, then GET /2021-01-01/opensearch/domain/{DomainName}/index/{IndexName} (step task#4).
3. Observe the IndexSchema document contains only `mappings`: no `settings` block (no number_of_shards/number_of_replicas/uuid/provided_name/creation_date/version.created, no default_pipeline or search.default_pipeline), no `aliases` object, and no `semantic_enrichment` object on the enriched property.
4. Configure enrichment on a second property and GET the index again (step task#7): both enriched properties still carry no `semantic_enrichment`, and `settings`/`aliases` are still absent.
