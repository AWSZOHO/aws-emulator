Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-tool-profile-lifecycle
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-tool-profile-lifecycle
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|UpdateProfile|2xx->4xx|$.Profile
Issue-Key: wellarchitected|UpdateProfile|2xx->4xx|status
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileDescription
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileVersion
Issue-Key: wellarchitected|ListProfiles|2xx->2xx|$.ProfileSummaries[*].ProfileDescription
Issue-Key: wellarchitected|ListProfiles|2xx->2xx|$.ProfileSummaries[*].ProfileVersion
Issue-Key: wellarchitected|GetWorkload|2xx->2xx|$.Workload.Profiles[*].ProfileDescription
Issue-Key: wellarchitected|GetWorkload|2xx->2xx|$.Workload.Profiles[*].ProfileVersion
Issue-Related: 20261215T075919Z-wellarchitected-serves-invented-lens-and-profile-question-catalogs.md
Issue-Finder-Service: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Trace-Services: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Commit: 669e23d02bb7f9e09fdef4cf6e0ae4c72e2eecab

# UpdateProfile refuses a multi-choice profile-workload-lifecycle answer, so a profile revision never lands anywhere

> _Note: this issue was identified against the code base at commit `669e23d02bb7f9e09fdef4cf6e0ae4c72e2eecab`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Resolution

A revision of a profile is recorded and reaches every reader of that profile, and a read of a
profile reports the whole published questionnaire.

* Cause 1 (the refused multi-choice answer): the published template admits more than one choice
  for the lifecycle question at HEAD (`MaxSelectedChoices` 3), so a selection of two is recorded
  and answered 200. The drift came in with the profile-questionnaire catalog of
  `20261215T075919Z-…`; what was missing was a test pinning it, which
  `tests/all/profile_revision_reaches_every_reader.rs` now carries over a table of revisions
  (one choice, two, and the published maximum).
* Causes 2-4 (the stale description and version at `GetProfile`, `ListProfiles` and
  `GetWorkload`): they follow cause 1 and hold at HEAD — the same suite drives create → revise →
  read back through all three readers for every row.
* Cause 2's second half (a question row absent from `Profile.ProfileQuestions`): a profile now
  reports one row per question the published template asks, answered or not, so the question a
  create leaves unanswered is a row carrying its published text, choice catalog and selection
  bounds with no selected choice (`state/profiles.rs::profile_questions_of`).

RESIDUE, for whoever picks these keys up next: the fixture's `GetProfile` steps still differ at
`$.Profile.ProfileQuestions[3]`, and a wire replay withholds the recorded row, so the difference
cannot be read off it. Two findings that narrow it:

1. The replay resolves the recorded `CreateProfile`'s `QuestionId`s against the served template by
   POSITION: reordering `PROFILE_TEMPLATE_QUESTIONS` so the lifecycle question is published fourth
   made the replayed create answer the first four questions under the new order and fail with
   "All questions must be answered", which puts the published order of the four questions a create
   must answer beyond doubt — the order this catalog already carries — and shows the recorded
   create answers those four and leaves the lifecycle question unanswered.
2. What is left at that path is therefore the question ROW's content, which is the published
   question text this emulator does not carry (the same residue
   `20261215T075919Z-wellarchitected-serves-invented-lens-and-profile-question-catalogs.md`
   records, and the open `20261217T021345Z-wellarchitected-getprofiletemplate-serves-a-profile-template-without-the-published.md`
   owns for the template itself).

## Operation
UpdateProfile

## Description
Four causes, one root fault: a valid UpdateProfile revision is refused 400, so the profile never moves to its next version and every later read of that profile — directly, through the profile list, and through the workload it is associated with — keeps serving the pre-update revision. Causes 2-4 are separate failing steps a fixer must re-replay; they are not closed by fixing cause 1 alone unless the revision, the version counter and all three projections are checked. The open issue 'wellarchitected serves invented lens and profile-question catalogs instead of the AWS-published ones' (20261215T075919Z-...) names the same invented profile-question table but does NOT own any of these four clusters (the replay report attributes it only to the catalog-shaped clusters), so it does not cover them.

Cause 1 of 4: UpdateProfile refuses a selection of two choices for one profile-template question.
AWS: Smithy: UpdateProfile http PATCH /profiles/{ProfileArn}, success 200, output member Profile (Profile); input member ProfileQuestions targets ProfileQuestionUpdates, whose ProfileQuestionUpdate carries QuestionId (@length 1..128) and SelectedChoiceIds (SelectedProfileChoiceIds, a list) — the model places NO per-question cap on how many choices an update may select; that cap is published only by the service's own profile template (ProfileTemplateQuestion$MaxSelectedChoices), which the model does not fix to any value. Recorded behavior: AWS answers 200 and returns the revised Profile with ProfileQuestions containing QuestionId 'profile-workload-lifecycle' holding TWO SelectedChoiceIds ('in-development' and 'pre-production'), i.e. AWS's published template allows that question more than one selected choice. The revised profile also carries the new ProfileDescription and the next ProfileVersion.
Emulator: answers HTTP 400 and no Profile member at all (replay: 'status: expected 200, got 400; $.Profile: missing ... got None'). The emulator publishes its own invented profile template in services/service-com-amazonaws-wellarchitected-wellarchitectedapiservicelambda/src/state/profile_template.rs, whose 'profile-workload-lifecycle' entry declares min_selected_choices: 1 / max_selected_choices: 1, and state/profiles.rs::recorded_profile_questions refuses any selection above that bound before the store is touched. Hypothesis (the replay record carries the status but not the body): the refusal is the modelled ValidationException (400) built by selection_above_maximum, whose Message is the fixed text "SelectedChoiceIds for '<QuestionId>' exceeded maximum size of <MaxSelectedChoices>." — fixed text 'SelectedChoiceIds for', 'exceeded maximum size of' and the trailing period; variable parts the QuestionId from the request and the bound from the emulator's own template — wrapped by this service's envelope as '[Validation] <message>' on $.Message. Whatever the exact body, the requirement is that there be NO error: a selection AWS's template admits must be recorded and answered 200.
Why: a client that records a multi-choice answer (a lifecycle question answered for a fleet that spans development and pre-production is the ordinary case) gets a hard 400 for a request AWS accepts, and because the handler judges the questions before taking the store (ops/update_profile.rs: recorded_profile_questions is mapped to ValidationException ahead of the store lock), the whole revision — description included — is discarded. The client sees a validation failure it cannot fix from the service's own published template.
Fix: the service's published profile-question table (state/profile_template.rs, the PROFILE_TEMPLATE_QUESTIONS entry for 'profile-workload-lifecycle' and its MinSelectedChoices/MaxSelectedChoices), which is the catalog state/profiles.rs::recorded_profile_questions resolves an update against; the UpdateProfile handler itself is correct once the catalog admits the selection.
Traces: wellarchitected-tool-profile-lifecycle#task#5 (UpdateProfile, expected 200, got 400).

Cause 2 of 4: GetProfile after the revision reports the pre-revision description and version.
AWS: Smithy: GetProfile http GET /profiles/{ProfileArn}, output Profile; Profile$ProfileDescription (@length 3..100), Profile$ProfileVersion (@length 1..32, pattern ^[A-Za-z0-9-]+$). AWS documents ProfileVersion as the profile's version and Profile$UpdatedAt as 'the date and time when the profile was last updated', so a recorded revision publishes a new version and a read of the profile reports the revised text. Recorded behavior: after the update, GetProfile reports the new ProfileDescription and the next ProfileVersion.
Emulator: reports the description the profile was CREATED with and the creation version — replay: '$.Profile.ProfileDescription: value_mismatch (expected the revised description, got the created one)' and '$.Profile.ProfileVersion: value_mismatch (expected the next version, got the creation version)' — plus a template question row absent from $.Profile.ProfileQuestions[3], because a question the profile does not answer is omitted from the list (state/profiles.rs::profile_questions_of reports only answered questions) where AWS reports the template's question row.
Why: a client that revises a profile and then reads it back sees its own write silently absent; it cannot distinguish 'revision applied' from 'revision lost', and any workflow that pins the version it just published (UpgradeProfileVersion, profile notifications) is driven off a version that was never minted.
Fix: follows cause 1 — the revision must be recorded by the UpdateProfile handler so ProfileRecord::publish_revision / next_profile_version run; separately, the ProfileQuestions projection in state/profiles.rs must report the published template's question rows, not only the answered ones.
Traces: wellarchitected-tool-profile-lifecycle#task#6 (GetProfile).

Cause 3 of 4: ListProfiles summarises the stale revision.
AWS: Smithy: ListProfiles http GET /profileSummaries, output ProfileSummaries; a ProfileSummary carries ProfileDescription and ProfileVersion read off the same profile a GetProfile reads. Recorded behavior: the listed summary carries the revised description and the next version.
Emulator: '$.ProfileSummaries[0].ProfileDescription: value_mismatch' and '$.ProfileSummaries[0].ProfileVersion: value_mismatch' — the summary reports the creation-time description and version.
Why: a client that lists profiles to pick the one it just revised sees stale text and a stale version, so a selection or a diff made from the listing is wrong.
Fix: the same recorded state — ProfileRecord::to_summary (state/profiles.rs) is a faithful projection, so it is the unrecorded revision from cause 1 that it reports.
Traces: wellarchitected-tool-profile-lifecycle#task#7 (ListProfiles).

Cause 4 of 4: GetWorkload reports the stale revision for the associated profile.
AWS: Smithy: GetWorkload http GET /workloads/{WorkloadId}, output Workload; Workload$Profiles carries each associated profile with the version the association is pinned at and the profile's description. Recorded behavior: the workload's associated profile reports the revised description and the next version.
Emulator: '$.Workload.Profiles[0].ProfileVersion: value_mismatch' and '$.Workload.Profiles[0].ProfileDescription: value_mismatch' — the creation-time values.
Why: a profile association exists so a review can tell whether the workload is behind the profile it is reviewed against; with no revision recorded, the workload and the profile are always at the same version and ListProfileNotifications (which is derived from exactly that comparison) can never raise PROFILE_ANSWERS_UPDATED.
Fix: the same recorded state as cause 1; the workload-side projection of an associated profile (state/workload.rs / state/profiles.rs) reads the stored profile and is correct once the revision is recorded.
Traces: wellarchitected-tool-profile-lifecycle#task#9 (GetWorkload).

## Evidence
Replay of trace set simparity-wire-aws-v1 (32 fixtures, 312 steps, 301 passed, 11 mismatched):

1. wellarchitected-tool-profile-lifecycle#task#5 — UpdateProfile: expected_status 200, actual_status 400. detail: "status: expected 200, got 400 / $.Profile: missing (expected {'ProfileArn': ..., 'ProfileName': ..., 'ProfileDescription': <revised>, 'ProfileQuestions': [{'QuestionId': 'profile-workload-lifecycle', 'SelectedChoiceIds': ['in-development', 'pre-production']}, {'QuestionId': 'profile-business-priorities', ...}, {'QuestionId': 'profile-industry', ...}, {'QuestionId': 'profile-industry-type', ...}], 'ProfileVersion': <next version>, ...}, got None)". The recorded AWS response proves two SelectedChoiceIds are accepted for 'profile-workload-lifecycle'.

2. wellarchitected-tool-profile-lifecycle#task#6 — GetProfile 200/200: "$.Profile.ProfileDescription: value_mismatch (expected the revised description, got the creation description)", "$.Profile.ProfileVersion: value_mismatch (expected the next version, got the creation version)", "$.Profile.ProfileQuestions[3]: missing (expected the 'profile-workload-lifecycle' question row with its QuestionChoices)".

3. wellarchitected-tool-profile-lifecycle#task#7 — ListProfiles 200/200: "$.ProfileSummaries[0].ProfileDescription: value_mismatch", "$.ProfileSummaries[0].ProfileVersion: value_mismatch" (both report the creation-time values).

4. wellarchitected-tool-profile-lifecycle#task#9 — GetWorkload 200/200: "$.Workload.Profiles[0].ProfileVersion: value_mismatch", "$.Workload.Profiles[0].ProfileDescription: value_mismatch" (both report the creation-time values).

Code grounding in the checkout:
- services/service-com-amazonaws-wellarchitected-wellarchitectedapiservicelambda/src/state/profile_template.rs lines 296-331: PROFILE_TEMPLATE_QUESTIONS entry question_id 'profile-workload-lifecycle' with min_selected_choices: 1, max_selected_choices: 1 — this table's ids and text are the emulator's own invention (module docs say so).
- .../src/state/profiles.rs lines 32-115: recorded_profile_questions resolves each QuestionId against that table and selection_above_maximum returns a ValidationException whose message is "SelectedChoiceIds for '<QuestionId>' exceeded maximum size of <max>."
- .../src/ops/update_profile.rs lines 165-169: the questions are judged and mapped to UpdateProfileErrorModeled::ValidationException BEFORE the store is locked, so a refused update revises nothing at all — not even the ProfileDescription the same request carried.
- .../src/ops/update_profile.rs lines 205-211: publish_revision / next_profile_version / updated_at only run when the description or the questions actually change, which they never do on a refused request.
- .../src/state/profiles.rs lines 460-481: profile_questions_of emits a row only for a question the profile ANSWERS, so an unanswered template question has no row (cause 2's missing ProfileQuestions[3]).

## Steps to Reproduce
1. Boot the emulator from this checkout and point an AWS Well-Architected Tool client at it.
2. CreateProfile with a ProfileName and ProfileDescription, answering the template questions the service publishes via GetProfileTemplate.
3. Call UpdateProfile on the returned ProfileArn with a new ProfileDescription and ProfileQuestions = [{QuestionId: 'profile-workload-lifecycle', SelectedChoiceIds: ['in-development', 'pre-production']}] — i.e. two choices for that one question.
   Expected (AWS, recorded): 200 with the revised Profile: the new ProfileDescription, both SelectedChoiceIds recorded for that question, and the next ProfileVersion.
   Actual: HTTP 400 ValidationException; no Profile is returned and nothing is revised.
4. GetProfile on the same ProfileArn: the pre-update ProfileDescription and the creation ProfileVersion come back, and the 'profile-workload-lifecycle' question row is absent from Profile.ProfileQuestions.
5. ListProfiles: ProfileSummaries[0] reports the same stale ProfileDescription and ProfileVersion.
6. AssociateProfiles the profile with a workload, then GetWorkload: Workload.Profiles[0] reports the stale ProfileVersion and ProfileDescription.
Replay shortcut: re-run fixture wellarchitected-tool-profile-lifecycle steps task#5, task#6, task#7 and task#9.
