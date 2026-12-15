Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-semantic-index-lifecycle
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-semantic-index-lifecycle
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-29a30ac8.aliases
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-29a30ac8.mappings.properties.title.semantic_enrichment.embedding_field
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-29a30ac8.mappings.properties.title.semantic_enrichment.language_option
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-29a30ac8.settings
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-29a30ac8.mappings.properties.summary.semantic_enrichment.embedding_field
Issue-Key: opensearch|GetIndex|2xx->2xx|$.IndexSchema.items-29a30ac8.mappings.properties.summary.semantic_enrichment.language_option
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 4899201c6447804b876bae228083550f6257a276

# opensearch GetIndex projects only mappings, dropping settings, aliases and per-property semantic_enrichment

> _Note: this issue was identified against the code base at commit `4899201c6447804b876bae228083550f6257a276`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIndex

## Description
GetIndex on a domain index returns an IndexSchema document that contains ONLY the `mappings` object, and even inside `mappings` it drops the per-property `semantic_enrichment` block that CreateIndex/UpdateIndex accepted. The emulator's index state keeps a mappings-only projection of the schema it was handed and never materializes the server-side `settings` block or an `aliases` object, so every GetIndex read of a semantic index is lossy. Two divergence clusters in one fixture are grounded on this same projection, one per read point in the index lifecycle.

Cause 1 of 2 — GetIndex after CreateIndex of a semantically enriched index (fixture opensearch-semantic-index-lifecycle, step task#4):
  AWS: recorded behavior only. The Smithy model defines GetIndex output as a single required member `IndexSchema` targeting a free-form `document` shape (GET /2021-01-01/opensearch/domain/{DomainName}/index/{IndexName}, 200), so the model constrains none of the document's interior; the requirement therefore comes from the recording. AWS returns the document keyed by index name, and under that key it returns three siblings: `mappings`, `settings` and `aliases`. `settings.index` carries the server-materialized settings AWS assigns at creation — `provided_name` (the index name from the request), `number_of_shards` / `number_of_replicas`, `creation_date` (epoch millis as a string), `uuid`, `version.created`, `replication.type`, and the `default_pipeline` / `search.default_pipeline` entries derived from the index's ingest and search pipelines. `aliases` is present and is an empty object when the index has no aliases. Inside `mappings.properties.<field>`, a field created with semantic enrichment carries a `semantic_enrichment` object holding `embedding_field` (the generated companion field name for that property) and `language_option` (the language the index was created with).
  Emulator: the response is 200 with an IndexSchema document that has `mappings` and nothing else — `<index>.settings` is absent (expected the whole settings.index block, got None), `<index>.aliases` is absent (expected {}, got None), and `<index>.mappings.properties.title.semantic_enrichment.embedding_field` / `.language_option` are both absent (expected the title property's generated embedding-field name and the index's language option, got None).
  Why: a client reading an index back cannot discover its shard/replica counts, its creation metadata, its attached ingest/search pipelines or its aliases, and cannot tell that a property is semantically enriched or which companion embedding field holds its vectors. Tooling that round-trips GetIndex into UpdateIndex silently strips settings, aliases and enrichment from the index; a client that drives semantic search off `semantic_enrichment.embedding_field` has no field name to query.
  Fix: the GetIndex handler's IndexSchema projection and the index state it reads from — CreateIndex/UpdateIndex must persist the whole submitted schema document (including each property's enrichment) rather than a mappings-only reduction, the index state must materialize the server-assigned `settings.index` block and an `aliases` object at creation, and GetIndex must serve all three siblings back under the index-name key.
  Traces: opensearch-semantic-index-lifecycle#task#4.

Cause 2 of 2 — GetIndex after the index's mappings are extended with a second enriched property (fixture opensearch-semantic-index-lifecycle, step task#7):
  AWS: recorded behavior only, same document contract as Cause 1. After a second property is added with semantic enrichment, AWS still returns `settings` and `aliases` alongside `mappings`, and now returns `semantic_enrichment` (`embedding_field`, `language_option`) under BOTH enriched properties, i.e. enrichment is recorded per property and survives a mappings update.
  Emulator: 200 with the same mappings-only document — `<index>.settings` missing, `<index>.aliases` missing (expected {}), and `semantic_enrichment.embedding_field` / `.language_option` missing under BOTH the newly added property and the original one. So the update path neither preserves the first property's enrichment nor records the second's, confirming the loss is in what is stored/projected and not a one-off of the create path.
  Why: a client that enriches a further field and re-reads the index sees no enrichment at all on any field, so it cannot learn the new companion embedding field and cannot verify the update landed.
  Fix: same component — the index state written by the update path plus the GetIndex projection; enrichment must be stored per property and emitted for every enriched property on read.
  Traces: opensearch-semantic-index-lifecycle#task#7.

Relation to open issues: several open issues describe a similar-sounding GetIndex projection gap — e.g. 20261212T130101Z-opensearch-getindex-serves-a-mappings-only-indexschema-dropping.md, 20261212T105414Z-opensearch-getindex-omits-aliases-settings-and-per-property.md, 20261212T031317Z-opensearch-getindex-indexschema-serves-mappings-only-dropping-settings.md, 20261211T033115Z-opensearch-read-path-projections-drop-modeled-and-recorded.md and 20261209T121148Z-opensearch-domain-and-index-reads-omit-modeled-members.md — but the replay reports NO owner for these two clusters, so neither of these two fixture steps is carried as a replay key by any of them and a fix closing them would never be exercised against this fixture. Filed so both steps are gated.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout.

Cluster 1 — service=opensearch, GetIndex, fixture opensearch-semantic-index-lifecycle, step task#4, verdict mismatch, expected status 200 / actual status 200 (body divergence only), owned_by: none, stub_path: none.
  $.IndexSchema.<index>.settings: missing — expected the server-materialized settings block {index: {replication.type, search.default_pipeline, number_of_shards, provided_name, default_pipeline, creation_date, number_of_replicas, uuid, version.created}}, got None.
  $.IndexSchema.<index>.aliases: missing — expected {} (empty object), got None.
  $.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.embedding_field: missing — expected the generated embedding-field name for the `title` property, got None.
  $.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.language_option: missing — expected the index's language option ('ENGLISH' in the recording), got None.

Cluster 2 — service=opensearch, GetIndex, fixture opensearch-semantic-index-lifecycle, step task#7, verdict mismatch, expected 200 / actual 200, owned_by: none, stub_path: none.
  $.IndexSchema.<index>.settings: missing (expected the same settings.index block, got None).
  $.IndexSchema.<index>.aliases: missing (expected {}, got None).
  $.IndexSchema.<index>.mappings.properties.summary.semantic_enrichment.embedding_field: missing, got None.
  $.IndexSchema.<index>.mappings.properties.summary.semantic_enrichment.language_option: missing, got None.
  $.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.embedding_field: missing, got None.
  $.IndexSchema.<index>.mappings.properties.title.semantic_enrichment.language_option: missing, got None.

Model grounding: Smithy (com-amazonaws-opensearch-amazonopensearchservice) GetIndex — input DomainName/IndexName both @httpLabel @required; output IndexSchema @required targeting a `document` shape; http GET /2021-01-01/opensearch/domain/{DomainName}/index/{IndexName}, success code 200. The document's interior is unmodelled, so the settings/aliases/semantic_enrichment requirement above is recorded behavior only. The index name, generated uuid, creation_date, embedding-field names and shard counts in the recording are per-run values that fill the template, not requirements; the requirement is that the three sibling keys exist and that enrichment is reported for every enriched property.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay fixture `opensearch-semantic-index-lifecycle` from trace set simparity-wire-aws-v1.
3. Step task#4: after CreateIndex creates an index whose `title` property is created with semantic enrichment, call GetIndex (GET /2021-01-01/opensearch/domain/<domain>/index/<index>). Observe 200 with an IndexSchema document containing only `mappings` — no `settings`, no `aliases`, and no `semantic_enrichment` under `mappings.properties.title`.
4. Step task#7: extend the index's mappings with a second enriched property (`summary`) and call GetIndex again. Observe 200 with the same mappings-only document: still no `settings`/`aliases`, and no `semantic_enrichment` under either `summary` or `title`.
5. Expected in both reads: the document keyed by index name carries `mappings`, `settings` (with the server-assigned index settings block) and `aliases` ({} when none), and each enriched property carries `semantic_enrichment.embedding_field` and `semantic_enrichment.language_option`.
