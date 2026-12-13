Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-semantic-index-lifecycle
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-semantic-index-lifecycle
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-67257229.aliases
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-67257229.mappings.properties.title.semantic_enrichment.embedding_field
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-67257229.mappings.properties.title.semantic_enrichment.language_option
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-67257229.settings
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-67257229.mappings.properties.summary.semantic_enrichment.embedding_field
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-67257229.mappings.properties.summary.semantic_enrichment.language_option
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: eb7481b74192a146c918ab23be23890e6e0693d4

# opensearch GetIndex drops the semantic index settings block and enrichment

> _Note: this issue was identified against the code base at commit `eb7481b74192a146c918ab23be23890e6e0693d4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIndex

## Description
2 causes, both on GetIndex for a semantically enriched index: the IndexSchema document the emulator serves is mappings-only, so the settings block, the aliases object and each property's semantic_enrichment sub-document are absent. A fixer must close both.

Cause 1 of 2 - GetIndex after the index is created with one enriched property (fixture opensearch-semantic-index-lifecycle, step task#4).
AWS: Smithy GetIndex GET /2021-01-01/opensearch/domain/{DomainName}/index/{IndexName}, 200, output member IndexSchema is @required and is a document shape - AWS fills it with the index's full schema document keyed by index name: a `settings` object (index.number_of_shards, index.number_of_replicas, index.provided_name, index.uuid, index.creation_date, index.version.created, index.replication.type, index.default_pipeline and index.search.default_pipeline), an `aliases` object (an empty object when the index has no alias), and `mappings.properties.<field>` entries that carry a semantic_enrichment sub-document with embedding_field and language_option for each property configured for automatic semantic enrichment (recorded behavior; the model types IndexSchema as an opaque document so the document's contents are set by the recording).
Emulator: answers 200 with an IndexSchema that has mappings only - $.IndexSchema.<index>.settings, $.IndexSchema.<index>.aliases and $.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.embedding_field / .language_option are all absent (None).
Why: GetIndex is the only way a client reads back what CreateIndex/UpdateIndex actually stored. With no settings block it cannot see shard/replica counts, the ingest and search pipelines bound to the index, or the index uuid/creation date; with no semantic_enrichment it cannot tell that the field it asked to be enriched is enriched, nor which embedding field and language the service assigned. Code that round-trips GetIndex into UpdateIndex silently drops all of it.
Why the non-deterministic members are not the finding: index uuid, creation_date and version.created differ per run and are not themselves the requirement - the requirement is that the settings/aliases/semantic_enrichment structures are present and populated at all.
Fix: the GetIndex IndexSchema projection in the opensearch index-management read path - it renders only the mappings branch of the stored index document; the stored settings, aliases and per-property enrichment are not projected.

Cause 2 of 2 - GetIndex after a second property is enriched (fixture opensearch-semantic-index-lifecycle, step task#7).
AWS: after UpdateIndex adds enrichment to a second property, the same document is served with semantic_enrichment on both properties (recorded: title -> title_embedding/ENGLISH and summary -> summary_embedding/ENGLISH), still with the settings block and the aliases object.
Emulator: 200, with the same mappings-only document - both properties' semantic_enrichment sub-documents are absent along with settings and aliases, so the update is not observable at all.
Why: a client cannot confirm that an enrichment update landed, so the update path has no readable result.
Fix: as Cause 1, re-verified on the post-update read.

Related open issues: the replay reports owned_by empty for both clusters, so no open issue carries their replay keys. Several open issues describe a similar GetIndex symptom - 20261209T151542Z-opensearch-getindex-drops-index-settings-aliases-and-semantic.md, 20261210T075502Z-opensearch-getindex-indexschema-omits-the-settings-block-aliases.md, 20261212T105414Z-opensearch-getindex-omits-aliases-settings-and-per-property.md and 20261213T073105Z-opensearch-the-semantic-index-getindex-document-is-served.md - but none of them is bound to these two fixture steps, so these steps would otherwise go unexercised by any fix.

## Evidence
Cause 1 (opensearch-semantic-index-lifecycle#task#4, GetIndex, 200 vs 200): $.IndexSchema.items-67257229.settings missing - expected {'index': {'replication': {'type': 'DOCUMENT'}, 'search': {'default_pipeline': '<index>-search-pipeline'}, 'number_of_shards': '5', 'provided_name': '<index>', 'default_pipeline': '<index>-ingest-pipeline', 'creation_date': '<ms-epoch>', 'number_of_replicas': '1', 'uuid': '<uuid>', 'version': {'created': '<build>'}}}, got None; $.IndexSchema.<index>.aliases expected {}, got None; $.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.embedding_field expected 'title_embedding', got None; .language_option expected 'ENGLISH', got None.
Cause 2 (opensearch-semantic-index-lifecycle#task#7, GetIndex, 200 vs 200): same settings and aliases omissions, plus mappings.properties.summary.semantic_enrichment.embedding_field expected 'summary_embedding' / .language_option expected 'ENGLISH' and mappings.properties.title.semantic_enrichment.* all got None.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
2. Cause 1: replay fixture opensearch-semantic-index-lifecycle up to step task#4 - create a domain, CreateIndex with 5 shards / 1 replica, ingest+search pipelines and semantic enrichment on `title`, then GET /2021-01-01/opensearch/domain/<domain>/index/<index>; inspect IndexSchema.<index>.settings, .aliases and .mappings.properties.title.semantic_enrichment.
3. Cause 2: continue the same fixture to step task#7 - add enrichment on `summary`, then GetIndex again and inspect the same members plus .mappings.properties.summary.semantic_enrichment.
