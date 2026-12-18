Issue-Source: trace-sweep-divergence
Issue-Trace: automated-reasoning-policy-list-page-size-bounds
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: automated-reasoning-policy-list-page-size-bounds bedrock-automated-reasoning-import-build-assets-and-annotations bedrock-reasoning-annotation-type-value-description-length bedrock-reasoning-policy-refine-annotations bedrock-catalog-list-foundation-models
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|ListAutomatedReasoningPolicies|2xx->2xx|$.nextToken
Issue-Key: bedrock|UpdateAutomatedReasoningPolicyAnnotations|2xx->2xx|$.annotationSetHash
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="amazon.ergo-1.0"]
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="anthropic.claude-fable-5-2"]
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="anthropic.claude-haiku-5-5"]
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="anthropic.claude-opus-4-5-20251101-v1:0"].modelLifecycle.endOfLifeTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="anthropic.claude-opus-4-5-20251101-v1:0"].modelLifecycle.legacyTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="anthropic.claude-opus-4-5-20251101-v1:0"].modelLifecycle.publicExtendedAccessTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="anthropic.claude-opus-4-5-20251101-v1:0"].modelLifecycle.status
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="anthropic.claude-sonnet-4-20250514-v1:0"]
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="anthropic.claude-sonnet-4-5-20250929-v1:0"].modelLifecycle.endOfLifeTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="anthropic.claude-sonnet-4-5-20250929-v1:0"].modelLifecycle.legacyTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="anthropic.claude-sonnet-4-5-20250929-v1:0"].modelLifecycle.publicExtendedAccessTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="anthropic.claude-sonnet-4-5-20250929-v1:0"].modelLifecycle.status
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="deepseek.r1-v1:0"].modelLifecycle.endOfLifeTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="deepseek.r1-v1:0"].modelLifecycle.legacyTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="deepseek.r1-v1:0"].modelLifecycle.status
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="meta.llama3-1-70b-instruct-v1:0"].modelLifecycle.endOfLifeTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="meta.llama3-1-70b-instruct-v1:0"].modelLifecycle.legacyTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="meta.llama3-1-70b-instruct-v1:0"].modelLifecycle.status
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="meta.llama3-1-70b-instruct-v1:0:128k"].modelLifecycle.endOfLifeTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="meta.llama3-1-70b-instruct-v1:0:128k"].modelLifecycle.legacyTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="meta.llama3-1-70b-instruct-v1:0:128k"].modelLifecycle.status
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="meta.llama3-1-8b-instruct-v1:0"].modelLifecycle.endOfLifeTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="meta.llama3-1-8b-instruct-v1:0"].modelLifecycle.legacyTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="meta.llama3-1-8b-instruct-v1:0"].modelLifecycle.status
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="meta.llama3-1-8b-instruct-v1:0:128k"].modelLifecycle.endOfLifeTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="meta.llama3-1-8b-instruct-v1:0:128k"].modelLifecycle.legacyTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="meta.llama3-1-8b-instruct-v1:0:128k"].modelLifecycle.status
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="meta.llama3-3-70b-instruct-v1:0"].modelLifecycle.endOfLifeTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="meta.llama3-3-70b-instruct-v1:0"].modelLifecycle.legacyTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="meta.llama3-3-70b-instruct-v1:0"].modelLifecycle.status
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="meta.llama3-3-70b-instruct-v1:0:128k"].modelLifecycle.endOfLifeTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="meta.llama3-3-70b-instruct-v1:0:128k"].modelLifecycle.legacyTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="meta.llama3-3-70b-instruct-v1:0:128k"].modelLifecycle.status
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="meta.llama3-70b-instruct-v1:0"].modelLifecycle.endOfLifeTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="meta.llama3-70b-instruct-v1:0"].modelLifecycle.legacyTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="meta.llama3-70b-instruct-v1:0"].modelLifecycle.status
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="meta.llama3-8b-instruct-v1:0"].modelLifecycle.endOfLifeTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="meta.llama3-8b-instruct-v1:0"].modelLifecycle.legacyTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="meta.llama3-8b-instruct-v1:0"].modelLifecycle.status
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="meta.llama4-maverick-17b-instruct-v1:0"].modelLifecycle.endOfLifeTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="meta.llama4-maverick-17b-instruct-v1:0"].modelLifecycle.legacyTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="meta.llama4-maverick-17b-instruct-v1:0"].modelLifecycle.status
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="meta.llama4-scout-17b-instruct-v1:0"].modelLifecycle.endOfLifeTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="meta.llama4-scout-17b-instruct-v1:0"].modelLifecycle.legacyTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="meta.llama4-scout-17b-instruct-v1:0"].modelLifecycle.status
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="mistral.mistral-7b-instruct-v0:2"].modelLifecycle.endOfLifeTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="mistral.mistral-7b-instruct-v0:2"].modelLifecycle.legacyTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="mistral.mistral-7b-instruct-v0:2"].modelLifecycle.status
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="mistral.mixtral-8x7b-instruct-v0:1"].modelLifecycle.endOfLifeTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="mistral.mixtral-8x7b-instruct-v0:1"].modelLifecycle.legacyTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="mistral.mixtral-8x7b-instruct-v0:1"].modelLifecycle.status
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="moonshotai.kimi-k3.1"]
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="openai.gpt-5.6-luna"].explicitPromptCaching.isSupported
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="openai.gpt-5.6-luna"].featuresSupported.promptCaching
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="openai.gpt-5.6-sol"].explicitPromptCaching.isSupported
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="openai.gpt-5.6-sol"].featuresSupported.promptCaching
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="openai.gpt-5.6-terra"].explicitPromptCaching.isSupported
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="openai.gpt-5.6-terra"].featuresSupported.promptCaching
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="openai.gpt-6-astra"].explicitPromptCaching.isSupported
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="openai.gpt-6-astra"].featuresSupported.promptCaching
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="openai.gpt-6-luna"].explicitPromptCaching.isSupported
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="openai.gpt-6-luna"].featuresSupported.promptCaching
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="openai.gpt-6-sol"].explicitPromptCaching.isSupported
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="openai.gpt-6-sol"].featuresSupported.promptCaching
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="openai.gpt-6.1-sol"].explicitPromptCaching.isSupported
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="openai.gpt-6.1-sol"].featuresSupported.promptCaching
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="openai.gpt-6.1-terra"]
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="openai.gpt-6.2-astra"]
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="openai.gpt-6.2-sol"]
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="openai.gpt-6.3-astra"]
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="stability.sd3-5-large-v1:0"].modelLifecycle.endOfLifeTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="stability.sd3-5-large-v1:0"].modelLifecycle.legacyTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="stability.sd3-5-large-v1:0"].modelLifecycle.status
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="stability.stable-image-core-v1:1"].modelLifecycle.endOfLifeTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="stability.stable-image-core-v1:1"].modelLifecycle.legacyTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="stability.stable-image-core-v1:1"].modelLifecycle.status
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="stability.stable-image-ultra-v1:1"].modelLifecycle.endOfLifeTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="stability.stable-image-ultra-v1:1"].modelLifecycle.legacyTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="stability.stable-image-ultra-v1:1"].modelLifecycle.status
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="twelvelabs.pegasus-1-2-v1:0"].modelLifecycle.endOfLifeTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="twelvelabs.pegasus-1-2-v1:0"].modelLifecycle.legacyTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="twelvelabs.pegasus-1-2-v1:0"].modelLifecycle.status
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="twelvelabs.pegasus-1-5-v1:0"]
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="writer.palmyra-x4-v1:0"].modelLifecycle.endOfLifeTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="writer.palmyra-x4-v1:0"].modelLifecycle.legacyTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="writer.palmyra-x4-v1:0"].modelLifecycle.status
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="writer.palmyra-x5-v1:0"].modelLifecycle.endOfLifeTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="writer.palmyra-x5-v1:0"].modelLifecycle.legacyTime
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="writer.palmyra-x5-v1:0"].modelLifecycle.status
Issue-Key: bedrock|ListFoundationModels|2xx->2xx|$.modelSummaries[modelId="zai.glm-5.4"]
Issue-Related: 20261215T190448Z-bedrock-listfoundationmodels-catalog-body-diverges-membership-descriptions-lifecycle.md
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: dcc86ac5b4f0f047b5c7f206e5fd34c895da70c6

# bedrock response bodies are not derived from state: pagination token, annotation hash, model catalog

> _Note: this issue was identified against the code base at commit `dcc86ac5b4f0f047b5c7f206e5fd34c895da70c6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListFoundationModels

## Description
Three successful (200) responses whose bodies are not derived from what the service holds: a paginated list stops handing out a continuation token while more items remain, an annotation-set hash is computed over something other than the stored annotation set, and the foundation-model catalog is emulator-authored rather than AWS's. 3 net-new causes.

Cause 1 of 3: ListAutomatedReasoningPolicies drops nextToken mid-walk
AWS: 200 with nextToken present whenever the page returned is not the last — Smithy: ListAutomatedReasoningPolicies is @paginated (inputToken/outputToken nextToken, pageSize maxResults, items automatedReasoningPolicySummaries), maxResults @range 1..1000 default 25, and output nextToken is PaginationToken @length 1..2048 @pattern ^\\S*$.
Emulator: 200 with nextToken absent on a page the recording continues past, so the walk terminates early.
Why: a client paginating with a small maxResults silently sees a truncated policy list and never reads the remaining pages.
Fix: ListAutomatedReasoningPolicies' pagination — emit a continuation token while items remain.
Traces: automated-reasoning-policy-list-page-size-bounds#task#4.

Cause 2 of 3: UpdateAutomatedReasoningPolicyAnnotations returns a hash not derived from the annotation set
AWS: 200 whose annotationSetHash is the hash of the resulting annotation set, so that the next conditional update can present it; the recording shows a stable hash for a given annotation-set content (for an empty set, the well-known SHA-512 of the empty input).
Emulator: 200 with a different annotationSetHash for the same resulting annotation set, so the value is not a function of the stored annotations.
Why: annotationSetHash is the optimistic-concurrency token for annotation updates; a client that round-trips it cannot reason about it, and no recorded hash is reproducible. Related open issue 20261209T125847Z-bedrock-automated-reasoning-build-state-diverges-annotation-sets.md owns the GetAutomatedReasoningPolicyAnnotations clusters, but this UpdateAutomatedReasoningPolicyAnnotations cluster is NOT reported as owned by it, so it is filed here with its own replay key.
Fix: the annotation-set hash derivation in UpdateAutomatedReasoningPolicyAnnotations / the policy annotation state.
Traces: bedrock-automated-reasoning-import-build-assets-and-annotations#task#11 (cluster of 3 steps, also bedrock-reasoning-annotation-type-value-description-length#task#6 and bedrock-reasoning-policy-refine-annotations#task#6).

Cause 3 of 3: ListFoundationModels serves an emulator-authored catalog
AWS: 200 whose modelSummaries carry, per model, the capability and lifecycle facts AWS publishes — featuresSupported/explicitPromptCaching.isSupported, batchSupported.*, intelligentPromptRouting.isSupported, latencyOptimizationSupported, converse.{maxTokensDefault,maxTokensMaximum,additionalRequestFieldsSchema,userDocumentTypesSupported,userImageTypesSupported}, modelFamily, modelName, description, inputModalities/outputModalities, inferenceTypesSupported, customizationsSupported, guardrailsSupported, responseStreamingSupported and modelLifecycle.{status,startOfLifeTime,legacyTime,endOfLifeTime,publicExtendedAccessTime} — and a membership set that includes models the emulator omits (e.g. anthropic.claude-fable-5-2, anthropic.claude-haiku-5-5, amazon.ergo-1.0, cohere.command-text-v14 family) while the emulator serves entries AWS does not.
Emulator: 200 with a locally authored catalog: membership differs, converse blocks are defaulted ({} schemas, maxTokensDefault 8192), prompt-caching and routing flags are inverted, modelFamily/modelName/description strings differ, and lifecycle timestamps differ across more than a hundred summary paths.
Why: the catalog is what clients enumerate to choose a model and to decide whether a feature (batch, prompt caching, routing, latency optimization, Converse limits) is available; a wrong catalog sends them to a model or a feature that behaves differently.
Fix: the ListFoundationModels catalog data the handler serves. Related open issue 20261215T190448Z-bedrock-listfoundationmodels-catalog-body-diverges-membership-descriptions-lifecycle.md describes this surface, but the replay does not report this cluster as owned by any open issue, so it is filed here with its replay key; the sibling open issue 20261213T162319Z (ListInferenceProfiles / agreement-offer URL) owns only those two clusters.
Traces: bedrock-catalog-list-foundation-models#task#1.

## Evidence
Replay of simparity-wire-aws-v1, 3 mismatch clusters, all 200 -> 200. automated-reasoning-policy-list-page-size-bounds#task#4: $.nextToken missing (expected a token, got None). bedrock-automated-reasoning-import-build-assets-and-annotations#task#11: $.annotationSetHash expected 'dd27eb6f...dfd5e0', got '4ed4a257...e1eeea' (3 affected steps). bedrock-catalog-list-foundation-models#task#1: >100 diverging $.modelSummaries[modelId=...] paths, e.g. openai.gpt-6-astra explicitPromptCaching.isSupported expected True got False; anthropic.claude-haiku-4-5-20251001-v1:0 converse.maxTokensDefault expected 64000 got 8192, converse.additionalRequestFieldsSchema expected the top_k/reasoningConfig schema got '{}', modelFamily expected 'Claude Haiku' got 'Claude Haiku 4.5', intelligentPromptRouting.isSupported expected False got True; whole summaries missing for anthropic.claude-fable-5-2, anthropic.claude-haiku-5-5, amazon.ergo-1.0 and the cohere.command-text-v14 family.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay bedrock-catalog-list-foundation-models (task#1: ListFoundationModels), automated-reasoning-policy-list-page-size-bounds (task#4: ListAutomatedReasoningPolicies with a bounded maxResults) and bedrock-automated-reasoning-import-build-assets-and-annotations (task#11: UpdateAutomatedReasoningPolicyAnnotations). 3. Diff the 200 bodies against the recordings: the nextToken is absent, annotationSetHash differs for the same annotation set, and the model catalog differs in membership and per-model capability/lifecycle blocks.
