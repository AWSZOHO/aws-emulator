Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-lens-review-answer-lifecycle
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-lens-review-answer-lifecycle
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|GetAnswer|2xx->2xx|$.Answer.HelpfulResourceUrl
Issue-Key: wellarchitected|UpdateAnswer|2xx->2xx|$.Answer.HelpfulResourceUrl
Issue-Key: wellarchitected|UpdateAnswer|2xx->2xx|$.Answer.ImprovementPlanUrl
Issue-Key: wellarchitected|GetAnswer|2xx->2xx|$.Answer.ImprovementPlanUrl
Issue-Finder-Service: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Trace-Services: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Commit: 8c56074ea502f6218bcf9d548d1a88807142d7da

# Answer guidance URLs are rewritten to an internal /_aws guidance path that identifies no lens guidance resource

> _Note: this issue was identified against the code base at commit `8c56074ea502f6218bcf9d548d1a88807142d7da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAnswer

## Description
Three net-new causes, one shared fault in the workload lens-review answer path (GetAnswer / UpdateAnswer): the guidance URLs the emulator puts in Answer.HelpfulResourceUrl and Answer.ImprovementPlanUrl no longer identify the lens guidance resource AWS names for the question. The emulator replaces AWS's resource path `/wellarchitected/<lensVersion>/TypeII/<locale>/wellarchitected/<pillar>.<helpful-resources|improvement-plan>.<locale>.html` with an internal, emulator-private prefix `/_aws/wellarchitected-lens-guidance/<lensVersion>/TypeII/...`, and the replay comparator classifies every one of these three steps `resource_not_identified` — i.e. the announced URL does not name the same resource. Only the path prefix is at issue here: the host:port an emulated environment answers on is per-environment and is NOT the requirement; the resource the URL identifies is. Note the previously filed, now-resolved issue 20261209T084836Z-wellarchitected-review-template-answers-announce-wa-aws-amazon-com.md asked for the sibling REVIEW-TEMPLATE answer path to stop announcing a host it does not serve; that change appears to have been applied to the workload answer path as a path rewrite as well, which is the divergence reported here. That resolved issue does not cover these steps, and a resolved issue never covers a failure.

Cause 1 of 3: GetAnswer returns a HelpfulResourceUrl that does not identify the question's helpful-resources guidance document.
AWS: Smithy Answer.HelpfulResourceUrl targets HelpfulResourceUrl @length min 1 max 2048 (no prose doc on the member; recorded behavior otherwise). For an AWS-official lens question, the recorded 200 response carries a guidance URL whose path is the lens-guidance resource path for that question: fixed text `/wellarchitected/`, then the lens version, `/TypeII/`, the locale, `/wellarchitected/`, then `<pillar-or-question key>.helpful-resources.<locale>.html`. The lens version, locale and question key are values taken from the lens and the question in the request; the surrounding path segments are fixed text.
Emulator: the same 200 response carries that path rewritten under an internal prefix — `/_aws/wellarchitected-lens-guidance/<lensVersion>/TypeII/<locale>/wellarchitected/<question key>.helpful-resources.<locale>.html` — so the `/wellarchitected/<lensVersion>/...` resource path AWS names is gone and the comparator reports `resource_not_identified`.
Why: a client (console, report generator, link checker) that resolves the answer's guidance link to fetch or display the question's helpful resources requests a resource path that is not the documented one, so it gets no guidance document and the answer's guidance link is dead for every AWS-official lens question.
Fix: the GetAnswer response serializer / the lens-guidance URL builder shared by the answer serializers — preserve AWS's guidance resource path when composing the URL.
Traces: wellarchitected-lens-review-answer-lifecycle#task#5.

Cause 2 of 3: UpdateAnswer's own response carries the same non-identifying URLs for BOTH guidance members.
AWS: Smithy Answer.ImprovementPlanUrl and Answer.HelpfulResourceUrl, both @length min 1 max 2048; UpdateAnswer's recorded 200 echoes the updated answer with the same two guidance resource paths as the read path, differing only in the trailing `improvement-plan` vs `helpful-resources` segment.
Emulator: both members come back under the internal `/_aws/wellarchitected-lens-guidance/...` prefix instead of `/wellarchitected/<lensVersion>/...`; status is 200 as expected, only the two URL values diverge.
Why: a client that stores or renders the links from the write response (the common pattern after answering a question) persists links that identify no guidance resource, so the improvement plan and helpful resources are unreachable from the recorded answer.
Fix: the UpdateAnswer response serializer, via the same shared guidance-URL builder.
Traces: wellarchitected-lens-review-answer-lifecycle#task#6.

Cause 3 of 3: the GetAnswer read-back after the update returns the same two non-identifying URLs, so the fault is in the serialized projection and not in one write.
AWS: as Cause 1, for both ImprovementPlanUrl and HelpfulResourceUrl.
Emulator: both members again carry the `/_aws/wellarchitected-lens-guidance/...` path.
Why: the divergence is stable across read-after-write, so no client can recover the documented guidance path by re-reading the answer.
Fix: as Cause 1 — the answer projection that composes guidance URLs for AWS-official lens questions.
Traces: wellarchitected-lens-review-answer-lifecycle#task#7.

## Evidence
Cause 1 — fixture wellarchitected-lens-review-answer-lifecycle step task#5, GetAnswer, expected status 200, actual status 200:
  $.Answer.HelpfulResourceUrl: resource_not_identified
    expected 'https://wa.aws.amazon.com/wellarchitected/2025-02-25T08-00-00/TypeII/en/wellarchitected/wellarchitected.cloud-financial-management.helpful-resources.en.html'
    actual   'https://127.0.0.1:44519/_aws/wellarchitected-lens-guidance/2025-02-25T08-00-00/TypeII/en/wellarchitected/wellarchitected.cloud-financial-management.helpful-resources.en.html'
The differing part that IS a requirement is the resource path: fixed text '/wellarchitected/' + '<lensVersion>' + '/TypeII/' + '<locale>' + '/wellarchitected/' + '<question key>.helpful-resources.<locale>.html'. In the recording the lens version is 2025-02-25T08-00-00, the locale 'en' and the question key 'wellarchitected.cloud-financial-management' — those are values from the lens and the request, not part of the requirement. The emulator's host and port (127.0.0.1:44519) are per-environment and are NOT part of this finding; the substituted '/_aws/wellarchitected-lens-guidance/' prefix is.

Cause 2 — same fixture, step task#6, UpdateAnswer, expected status 200, actual status 200:
  $.Answer.ImprovementPlanUrl: resource_not_identified
    expected '...wa.aws.amazon.com/wellarchitected/2025-02-25T08-00-00/TypeII/en/wellarchitected/wellarchitected.cloud-financial-management.improvement-plan.en.html'
    actual   '.../_aws/wellarchitected-lens-guidance/2025-02-25T08-00-00/TypeII/en/wellarchitected/wellarchitected.cloud-financial-management.improvement-plan.en.html'
  $.Answer.HelpfulResourceUrl: resource_not_identified (same prefix substitution, '...helpful-resources.en.html')

Cause 3 — same fixture, step task#7, GetAnswer, expected status 200, actual status 200: both $.Answer.ImprovementPlanUrl and $.Answer.HelpfulResourceUrl reported resource_not_identified with exactly the prefix substitution above.

Model citation: Smithy com.amazonaws.wellarchitected#Answer members ImprovementPlanUrl and HelpfulResourceUrl, both @length min 1 max 2048, no prose documentation — the guidance resource path itself is recorded behavior only.

No status or error-code divergence is involved: all three steps answer 200 as recorded; only the two URL values diverge.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Inspect fixture wellarchitected-lens-review-answer-lifecycle: step task#5 (GetAnswer on an AWS-official lens question of a workload lens review), step task#6 (UpdateAnswer on that question) and step task#7 (GetAnswer read-back).
3. In each 200 response, read $.Answer.HelpfulResourceUrl (task#5) and $.Answer.HelpfulResourceUrl plus $.Answer.ImprovementPlanUrl (task#6, task#7).
4. Compare only the URL PATH against the recorded response: the recording's path is '/wellarchitected/<lensVersion>/TypeII/<locale>/wellarchitected/<question key>.<helpful-resources|improvement-plan>.<locale>.html'; the emulator serves '/_aws/wellarchitected-lens-guidance/<lensVersion>/TypeII/...'. The replay reports each as resource_not_identified.
