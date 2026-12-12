Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-semantic-index-lifecycle
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-semantic-index-lifecycle
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-be73c75b.aliases
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-be73c75b.mappings.properties.title.semantic_enrichment.embedding_field
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-be73c75b.mappings.properties.title.semantic_enrichment.language_option
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-be73c75b.settings
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-be73c75b.mappings.properties.summary.semantic_enrichment.embedding_field
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-be73c75b.mappings.properties.summary.semantic_enrichment.language_option
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 9ccdedbbba3183e652ebc633b41520f798538b1a

# opensearch GetIndex serves a mappings-only IndexSchema, dropping settings, aliases and semantic_enrichment

> _Note: this issue was identified against the code base at commit `9ccdedbbba3183e652ebc633b41520f798538b1a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIndex

## Description
GetIndex on an OpenSearch managed-cluster domain returns an IndexSchema document that contains only the `mappings` sub-document, and even inside `mappings` it drops the per-property semantic enrichment block. 2 net-new causes, both on opensearch GetIndex, both reachable through the same projection that builds the IndexSchema document.

Cause 1 of 2: GetIndex read-back of a freshly created semantic index omits `settings`, `aliases` and the enriched property's `semantic_enrichment` members (fixture opensearch-semantic-index-lifecycle, step task#4).
AWS: Smithy: GetIndex (GET /2021-01-01/opensearch/domain/{DomainName}/index/{IndexName}, 200) -> GetIndexResponse.IndexSchema, @required, a `document` shape whose documentation states "The JSON schema of the index including mappings, settings, and semantic enrichment configuration." The member's internal structure is not modeled further, so beyond that sentence this is recorded behavior only: the recording shows a 200 whose IndexSchema is keyed by the index name and carries, per index, three sibling sub-documents — `mappings`, `settings` and `aliases`. `aliases` is an object (empty when the index has no alias). `settings` is the OpenSearch index-settings block under a nested `index` key, carrying the settings the index was created with or defaulted to (`number_of_shards`, `number_of_replicas`, `provided_name` = the index name, `creation_date` = the index's creation time in epoch milliseconds as a string, `uuid`, `version.created`, `replication.type`, and the configured `default_pipeline` / `search.default_pipeline`). Inside `mappings.properties.<property>`, a property configured for semantic enrichment carries a `semantic_enrichment` object whose `embedding_field` names the generated vector field for that property and whose `language_option` is the configured language (the recording shows `ENGLISH`).
Emulator: answers 200, but the IndexSchema document for the index contains `mappings` only. Replay reports `$.IndexSchema.<index>.settings: missing (expected the nested index-settings block, got None)`, `$.IndexSchema.<index>.aliases: missing (expected {}, got None)`, `$.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.embedding_field: missing (expected the property's embedding field name, got None)` and `$.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.language_option: missing (expected the configured language, got None)`.
Why: a client reads an index's configuration back with GetIndex. Because `settings` is absent it cannot discover the index's shard/replica counts, its creation date, its uuid, or the ingest and search pipelines bound to it, and because `aliases` is absent it cannot distinguish "no aliases" from "aliases not reported" — the usual read-modify-write of an index definition loses every setting it did not itself supply. Because `semantic_enrichment` is empty it cannot learn the embedding field a semantic property writes into, which is the field it must query for vector search, so a semantically enriched index is indistinguishable from a plain one.
Fix: the GetIndex handler's response projection for the opensearch service — the code that materializes the IndexSchema document from stored index state must emit the stored settings and aliases sub-documents alongside mappings, and the mappings serializer must carry each property's stored semantic-enrichment configuration; whatever the index-create/update path persists must retain settings, aliases and per-property enrichment in the first place.
Traces: opensearch-semantic-index-lifecycle#task#4.

Cause 2 of 2: after UpdateIndex adds a second semantically enriched property, GetIndex drops that property's `semantic_enrichment` too, in addition to `settings` and `aliases` (fixture opensearch-semantic-index-lifecycle, step task#7).
AWS: same model citation as Cause 1 (GetIndexResponse.IndexSchema, @required document, "including mappings, settings, and semantic enrichment configuration"); otherwise recorded behavior only. The recording shows that once a second property is enriched, GetIndex reports a `semantic_enrichment` object under EVERY enriched property in `mappings.properties`, each with its own `embedding_field` and `language_option`, and still reports the `settings` and `aliases` siblings.
Emulator: answers 200 with the same mappings-only document. Replay reports the `settings` and `aliases` omissions again, plus `mappings.properties.summary.semantic_enrichment.embedding_field` and `.language_option` missing in addition to the `title` ones — i.e. the omission scales with the number of enriched properties rather than being specific to the first one.
Why: a client that enriches a further property cannot confirm the update took effect or learn the new property's embedding field, so the enrichment configured through UpdateIndex is write-only from the client's point of view.
Fix: same component — the GetIndex response projection / index-state serializer for opensearch; the per-property enrichment must be emitted for all enriched properties, not just carried for one.
Traces: opensearch-semantic-index-lifecycle#task#7.

Related open issues describe the same GetIndex projection gap but none of them carries the replay key for either step above (the replay reports both clusters as unowned), so this is filed separately and should be closed together with them: 20261212T114036Z-opensearch-getindex-returns-a-mappings-only-schema-losing.md, 20261212T105414Z-opensearch-getindex-omits-aliases-settings-and-per-property.md, 20261212T031317Z-opensearch-getindex-indexschema-serves-mappings-only-dropping-settings.md, 20261211T033115Z-opensearch-read-path-projections-drop-modeled-and-recorded.md, 20261209T121148Z-opensearch-domain-and-index-reads-omit-modeled-members.md.

## Evidence
Cause 1 — fixture opensearch-semantic-index-lifecycle, step task#4, operation GetIndex, expected 200 / actual 200:
  $.IndexSchema.<index>.settings: missing (expected {'index': {'replication': {'type': 'DOCUMENT'}, 'search': {'default_pipeline': '<index>-search-pipeline'}, 'number_of_shards': '5', 'provided_name': '<index>', 'default_pipeline': '<index>-ingest-pipeline', 'creation_date': '<epoch-millis string>', 'number_of_replicas': '1', 'uuid': '<uuid>', 'version': {'created': '<version>'}}}, got None)
  $.IndexSchema.<index>.aliases: missing (expected {}, got None)
  $.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.embedding_field: missing (expected '<property>_embedding', got None)
  $.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.language_option: missing (expected 'ENGLISH', got None)

Cause 2 — fixture opensearch-semantic-index-lifecycle, step task#7, operation GetIndex, expected 200 / actual 200:
  $.IndexSchema.<index>.settings: missing (same nested index-settings block, got None)
  $.IndexSchema.<index>.aliases: missing (expected {}, got None)
  $.IndexSchema.<index>.mappings.properties.summary.semantic_enrichment.embedding_field: missing (expected '<property>_embedding', got None)
  $.IndexSchema.<index>.mappings.properties.summary.semantic_enrichment.language_option: missing (expected 'ENGLISH', got None)
  $.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.embedding_field: missing (expected '<property>_embedding', got None)
  $.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.language_option: missing (expected 'ENGLISH', got None)

In both cases the status, the error-free outcome and the top-level `IndexSchema` key are correct; only the document's contents are reduced to `mappings`. The concrete index name, uuid, creation_date, pipeline names and version number in the recording are per-run values that fill the template — the requirement is that the `settings` and `aliases` siblings exist and that each enriched property carries `semantic_enrichment.embedding_field` and `semantic_enrichment.language_option`.

## Steps to Reproduce
1. Replay fixture `opensearch-semantic-index-lifecycle` against the emulator (replay_wire_corpus, trace set simparity-wire-aws-v1).
2. The fixture creates an OpenSearch domain, waits for it to go active, and calls CreateIndex with an index whose `title` property is configured for semantic enrichment (ENGLISH) plus ingest/search pipelines.
3. Step task#4 issues GET /2021-01-01/opensearch/domain/{DomainName}/index/{IndexName} (GetIndex). Compare the returned `IndexSchema` document with the recorded one: the emulator's document has only `mappings`, with no `settings` and no `aliases` sibling, and `mappings.properties.title` has no `semantic_enrichment` members.
4. The fixture then calls UpdateIndex to enrich a second property (`summary`).
5. Step task#7 calls GetIndex again: `settings` and `aliases` are still absent and now neither `title` nor `summary` reports `semantic_enrichment.embedding_field` / `.language_option`.
