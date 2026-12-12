Issue-Source: trace-sweep-divergence
Issue-Trace: pipeline-version-display-name-and-alias-move
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: pipeline-version-display-name-and-alias-move sagemaker-pipeline-update-records-a-new-version
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|ListPipelineVersions|2xx->2xx|$.PipelineVersionSummaries[*].PipelineVersionAliases
Issue-Key: sagemaker|ListPipelineVersions|2xx->2xx|$.PipelineVersionSummaries[*].PipelineVersionDescription
Issue-Key: sagemaker|ListPipelineVersions|2xx->2xx|$.PipelineVersionSummaries[*].PipelineVersionDisplayName
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 8cd75a1b1c02d0a4f841f7da505a864ff5f22557

# SageMaker ListPipelineVersions omits PipelineVersionDisplayName, PipelineVersionDescription and PipelineVersionAliases from every summary

> _Note: this issue was identified against the code base at commit `8cd75a1b1c02d0a4f841f7da505a864ff5f22557`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPipelineVersions

## Description
TWO net-new root causes under the `sagemaker` service heading: ListPipelineVersions serves summaries stripped of the version-identifying members AWS populates. This issue bundles TWO causes (Cause 1 of 2 and Cause 2 of 2) and BOTH must be closed before submitting.

Cause 1 of 2 — the display name, description and aliases set on a pipeline version are absent from its summary (fixture pipeline-version-display-name-and-alias-move, step task#5).
AWS:      Smithy: ListPipelineVersions returns PipelineVersionSummaries (PipelineVersionSummaryList, @length 0..100); PipelineVersionSummary declares PipelineArn, PipelineVersionId (long, @range min 1), CreationTime, PipelineVersionDescription (@length 0..3072), PipelineVersionDisplayName (PipelineVersionName, @length 1..82, @pattern ^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,81}$) and PipelineVersionAliases (@length 0..10). The documented meaning is per member: the display name is 'The display name of the pipeline version', the description 'The description of the pipeline version', and the aliases 'The aliases assigned to the pipeline version'. Recorded AWS reports, for the version whose display name/description were set and to which an alias was moved, PipelineVersionDisplayName and PipelineVersionDescription as set and PipelineVersionAliases holding the alias currently assigned to that version; the other version carries its own (defaulted) display name.
Emulator: all three members are absent from the summaries — PipelineVersionAliases, PipelineVersionDescription and PipelineVersionDisplayName are None on the first summary, and PipelineVersionDisplayName is None on the second.
Why:      these members are how a client (and the console) tells pipeline versions apart and finds which version an alias currently points at. With them missing, an alias move is unobservable: a client cannot confirm the alias landed on the intended version, cannot render version names, and version-pinned deployment logic that resolves an alias to a version through this listing finds nothing.
Fix:      pipeline-version state must retain the display name, description and alias assignments written at create/update time, and the ListPipelineVersions serializer must emit PipelineVersionDisplayName, PipelineVersionDescription and PipelineVersionAliases on every summary.
Traces:   pipeline-version-display-name-and-alias-move#task#5.

Cause 2 of 2 — the same listing omits the DEFAULT display names AWS assigns to versions recorded by UpdatePipeline (fixture sagemaker-pipeline-update-records-a-new-version, step task#6).
AWS:      as Cause 1 for the shape. Here no display name is supplied by the client at all: AWS still reports a defaulted PipelineVersionDisplayName per version, sequenced in version order ('V1' for the first version, 'V2' for the version recorded by the update, in the recording).
Emulator: PipelineVersionDisplayName is None on both summaries.
Why:      a client that never set a display name still relies on the defaulted one to name versions; absent it, the two versions produced by an update are indistinguishable in the listing except by id. This is a distinct cause from Cause 1 — it is the DEFAULTING of the member at version-creation time, not the retention of a client-supplied value — and it has its own replay key, so it must be re-run to confirm. Related open issue 20261210T034307Z-sagemaker-feature-group-pipeline-model-card-and-trial.md covers the same defaulted member on DescribePipeline; the replay reports these ListPipelineVersions clusters as unowned, so that issue does not cover them.
Fix:      pipeline-version state must assign the default version display name when a version is created or recorded by an update, and the ListPipelineVersions serializer must emit it.
Traces:   sagemaker-pipeline-update-records-a-new-version#task#6.

## Evidence
Cause 1 — pipeline-version-display-name-and-alias-move#task#5, ListPipelineVersions, 200 vs 200:
  $.PipelineVersionSummaries[0].PipelineVersionAliases missing (expected the alias list assigned to that version, ['approved'] in the recording, got None);
  $.PipelineVersionSummaries[0].PipelineVersionDescription missing (expected the description set on the version, got None);
  $.PipelineVersionSummaries[0].PipelineVersionDisplayName missing (expected the display name set on the version, got None);
  $.PipelineVersionSummaries[1].PipelineVersionDisplayName missing (expected the other version's display name, 'V2' in the recording, got None).

Cause 2 — sagemaker-pipeline-update-records-a-new-version#task#6, ListPipelineVersions, 200 vs 200:
  $.PipelineVersionSummaries[0].PipelineVersionDisplayName missing (expected the defaulted name of the first version, 'V1' in the recording, got None);
  $.PipelineVersionSummaries[1].PipelineVersionDisplayName missing (expected the defaulted name of the version recorded by the update, 'V2', got None).
(The concrete names/descriptions/alias strings above are one run's values; the requirement is that each member is present and carries what was set, or the sequenced default when nothing was set.)

## Steps to Reproduce
Cause 1: CreatePipeline, UpdatePipeline so a second version is recorded, set a display name and description on a version and assign an alias to it, then move the alias to the other version; call ListPipelineVersions(PipelineName=<name>) — each summary must carry PipelineVersionDisplayName, PipelineVersionDescription where set, and PipelineVersionAliases reflecting the current assignment. Observed: all three absent.
Cause 2: CreatePipeline, UpdatePipeline with a new definition (supplying no display names), then ListPipelineVersions(PipelineName=<name>) — both summaries must carry a defaulted PipelineVersionDisplayName sequenced by version ('V1', 'V2'). Observed: PipelineVersionDisplayName absent on both.
