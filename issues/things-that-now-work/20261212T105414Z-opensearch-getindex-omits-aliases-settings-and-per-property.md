Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-semantic-index-lifecycle
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-semantic-index-lifecycle
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-f2ba319c.aliases
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-f2ba319c.mappings.properties.title.semantic_enrichment.embedding_field
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-f2ba319c.mappings.properties.title.semantic_enrichment.language_option
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-f2ba319c.settings
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-f2ba319c.mappings.properties.summary.semantic_enrichment.embedding_field
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-f2ba319c.mappings.properties.summary.semantic_enrichment.language_option
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 79223323abca8f65af3c4301f555b6baeb8ef655

# opensearch GetIndex omits aliases, settings and per-property semantic_enrichment from the IndexSchema document

> _Note: this issue was identified against the code base at commit `79223323abca8f65af3c4301f555b6baeb8ef655`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIndex

## Description
2 causes, both in the opensearch semantic-index lifecycle fixture, sharing one fault: the GetIndex IndexSchema projection serves only a mappings block, so the index's `settings` and `aliases` blocks and every enriched property's `semantic_enrichment` sub-document are never reported. Each cause is its own replay cluster and must be re-replayed separately.

Cause 1 of 2 — the index read after one semantically enriched property (fixture opensearch-semantic-index-lifecycle, step task#4).
AWS: Smithy: GetIndex, GET /2021-01-01/opensearch/domain/{DomainName}/index/{IndexName}, success code 200, output member GetIndexResponse$IndexSchema is @required and targets the `IndexSchema` document shape; the document's internal structure is not modeled, so its content is recorded behavior only. The recording shows AWS returning the full index schema document keyed by the index name, carrying the three blocks the engine keeps: `aliases` (an empty object when the index has none), `mappings` (whose `properties.<field>` carries a `semantic_enrichment` object with `embedding_field` and `language_option` for a semantically enriched field), and `settings.index` with `number_of_shards`, `number_of_replicas`, `provided_name`, `default_pipeline`, `search.default_pipeline`, `replication.type`, `uuid`, `creation_date` and `version.created`. The requirement is that document's structure plus the values that come from the request or the index's own configuration (shard and replica counts, provided_name, the configured ingest and search pipeline names, each enrichment's embedding_field and language_option). The per-environment values inside it — the index `uuid`, the `creation_date` instant and the engine's `version.created` build number — are generated per environment and are NOT requirements.
Emulator: answers 200, but the served document is mappings-only: `$.IndexSchema.<index>.settings` is absent (None) where the whole `index` settings block is expected, `$.IndexSchema.<index>.aliases` is absent (None) where `{}` is expected, and `$.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.embedding_field` / `.language_option` are absent (None) where the enrichment's embedding field name and `ENGLISH` are expected.
Why: GetIndex is the only read-back of what a client created. With no `settings` block a client cannot see the shard/replica layout or which ingest/search pipeline the index is wired to; with no `aliases` key it cannot distinguish "no aliases" from "not reported"; with no `semantic_enrichment` it cannot confirm that the field it configured is enriched, nor which embedding field and language the enrichment uses. A client that round-trips the schema (reads it to re-apply, diff or migrate an index) therefore silently drops the index's settings, pipeline wiring and enrichment configuration.
Fix: the GetIndex handler's IndexSchema projection in the opensearch service crate, together with the index state it reads — retain the `settings` and `aliases` blocks and the per-property enrichment alongside `mappings` instead of projecting mappings only.
Traces: opensearch-semantic-index-lifecycle#task#4.

Cause 2 of 2 — the same read after a SECOND enriched property is added (fixture opensearch-semantic-index-lifecycle, step task#7).
AWS: same modeled surface as above; the recording shows the schema document now carrying a `semantic_enrichment` block under BOTH enriched properties (each with its own `embedding_field` and `language_option`), alongside the same `settings.index` and `aliases` blocks.
Emulator: answers 200 with the same four omissions as Cause 1 and additionally omits the second property's enrichment: `$.IndexSchema.<index>.mappings.properties.summary.semantic_enrichment.embedding_field` and `.language_option` are both absent (None).
Why: the omission is not confined to the first enriched field — no enriched property is ever reported, so a client cannot enumerate which of an index's fields are semantically enriched at all.
Fix: same component; the projection must emit the enrichment sub-document for every enriched property, not for a subset.
Traces: opensearch-semantic-index-lifecycle#task#7.

Related, NOT a duplicate: these two clusters still diverge on this replay and no open issue owns their replay key (the replay reports owned_by empty for both). The open issues 20261212T031317Z-opensearch-getindex-indexschema-serves-mappings-only-dropping-settings.md, 20261209T151542Z-opensearch-getindex-drops-index-settings-aliases-and-semantic.md, 20261209T193139Z-opensearch-the-getindex-indexschema-projection-retains-no-settings.md, 20261210T075502Z-opensearch-getindex-indexschema-omits-the-settings-block-aliases.md, 20261210T224811Z-opensearch-getindex-still-serves-a-mappings-only-indexschema.md and 20261211T033115Z-opensearch-read-path-projections-drop-modeled-and-recorded.md describe the same fault but key on a previous run's generated index name, so a fixer closing any of them must re-replay the two steps named here before submitting.

## Evidence
Cause 1 — opensearch-semantic-index-lifecycle#task#4, GetIndex, expected 200 / actual 200 (body mismatch):
  $.IndexSchema.<index>.settings: missing — expected {'index': {'replication': {'type': 'DOCUMENT'}, 'search': {'default_pipeline': '<index>-search-pipeline'}, 'number_of_shards': '5', 'provided_name': '<index>', 'default_pipeline': '<index>-ingest-pipeline', 'creation_date': '<instant>', 'number_of_replicas': '1', 'uuid': '<uuid>', 'version': {'created': '<build>'}}}, got None
  $.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.embedding_field: missing — expected the field's embedding-field name ('title_embedding' in this recording), got None
  $.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.language_option: missing — expected 'ENGLISH', got None
  $.IndexSchema.<index>.aliases: missing — expected {}, got None
(uuid, creation_date and version.created are per-environment values that fill the template; number_of_shards, number_of_replicas, provided_name, default_pipeline, search.default_pipeline and replication.type come from the index's configuration and are requirements.)

Cause 2 — opensearch-semantic-index-lifecycle#task#7, GetIndex, expected 200 / actual 200 (body mismatch): the same four omissions as Cause 1, plus
  $.IndexSchema.<index>.mappings.properties.summary.semantic_enrichment.embedding_field: missing — expected the second field's embedding-field name ('summary_embedding' here), got None
  $.IndexSchema.<index>.mappings.properties.summary.semantic_enrichment.language_option: missing — expected 'ENGLISH', got None

No status or error-code divergence: both steps answer the modeled 200; the defect is entirely in the IndexSchema document's shape.

## Steps to Reproduce
1. Replay the wire corpus with replay_wire_corpus() and look at fixture opensearch-semantic-index-lifecycle.
2. Cause 1 (step task#4): create a domain, then create an index with 5 shards / 1 replica, an ingest pipeline and a search pipeline, and one semantically enriched text property; call GET /2021-01-01/opensearch/domain/{DomainName}/index/{IndexName}. The returned IndexSchema.<indexName> must carry an 'aliases' key ({} when the index has none), a 'settings.index' block with number_of_shards, number_of_replicas, provided_name, default_pipeline, search.default_pipeline, replication.type, uuid, creation_date and version.created, and mappings.properties.<field>.semantic_enrichment with embedding_field and language_option. The emulator returns a mappings-only document.
3. Cause 2 (step task#7): add a second semantically enriched property and repeat the same GetIndex call. Both enriched properties' semantic_enrichment blocks must be present, alongside the same settings and aliases blocks.
