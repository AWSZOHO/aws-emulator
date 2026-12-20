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
Issue-Related: 20261219T201804Z-wellarchitected-getprofile-and-updateprofile-serve-a-profile-question-catalog.md
Issue-Finder-Service: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Trace-Services: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Commit: d737b3e401ee4886a3e3f26e9b3bec2a101ae0b2

# UpdateProfile rejects a valid profile update and never applies it

## Resolution

All four causes follow from ONE fault: the published profile template declared the question about
the industries a profile's workloads serve as taking exactly one of its nine choices, so
`state/profiles.rs::recorded_profile_questions` refused a two-industry answer before the store was
touched and the whole revision — the description with it — was discarded.

* Cause 1: that question now publishes `MaxSelectedChoices` 3, like the other question about the set
  of workloads a profile covers, so a selection of several industries is recorded and answered 200.
* Causes 2-4 (the stale description and version at `GetProfile`, `ListProfiles` and `GetWorkload`):
  they follow cause 1 and hold once the revision lands — `UpdateProfile` publishes the next version
  and every reader projects the same stored profile.

`tests/all/profile_multi_choice_revisions.rs` pins both halves: the bound the template publishes for
every question it asks, and — for every question whose bound admits several — a revision of each
admissible size reaching all three readers.

> _Note: this issue was identified against the code base at commit `d737b3e401ee4886a3e3f26e9b3bec2a101ae0b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateProfile

## Description
A PATCH /profiles/{ProfileArn} that AWS accepts is refused by the emulator with 400, and because the update is refused the new description and the bumped profile version never reach the emulator's state — so every later read of that profile (GetProfile, ListProfiles, and the Profiles block of GetWorkload) keeps serving the pre-update values. This bundle has 4 causes; all four must be closed.

Cause 1 of 4 — UpdateProfile answers 400 where AWS answers 200 with the updated Profile (fixture wellarchitected-tool-profile-lifecycle, step task#5).
AWS: Smithy: UpdateProfile, http PATCH /profiles/{ProfileArn}, success code 200, output member Profile; input ProfileDescription @length 3..100 and ProfileQuestions (ProfileQuestionUpdates). Modeled errors are AccessDenied 403, Conflict 409, InternalServer 500, ResourceNotFound 404, Throttling 429, Validation 400. The recorded response is 200 carrying the updated Profile: the new ProfileDescription, ProfileVersion bumped to the next major version, and SelectedChoiceIds set per submitted question (profile-industry -> ['healthcare-and-life-sciences','retail-and-consumer-goods'], org-cloud-adoption-phase -> ['adoption-envision'], profile-industry-type -> ['enterprise'], profile-business-priorities -> ['cost-reduction']).
Emulator: returns HTTP 400 with no Profile member at all.
Why: updating a profile is impossible through the emulator — a client gets a client-side validation refusal for a request AWS accepts, so the whole profile-revision workflow dead-ends.
Fix: the UpdateProfile handler's request validation (Hypothesis: it rejects the submitted SelectedChoiceIds because its question catalog carries different choice ids — see the companion catalog issue on GetProfile/UpdateProfile) and its state write.

Cause 2 of 4 — GetProfile keeps serving the stale description and version after the update (fixture wellarchitected-tool-profile-lifecycle, step task#6).
AWS: Smithy: GetProfile GET /profiles/{ProfileArn}, output Profile with ProfileDescription (@length 3..100) and ProfileVersion (@length 1..32, pattern ^[A-Za-z0-9-]+$). Recorded behavior: after a successful UpdateProfile the read-back carries the newly submitted description and the bumped version.
Emulator: returns the description the profile was created with and ProfileVersion still at the initial version — in the recording, expected 'Revised priorities for order intake' / '2.0.0', got 'Priorities for the order intake team' / '1.0.0'. ProfileQuestions[3] also diverges (that part belongs to the catalog issue).
Why: a client that writes then reads sees its own update silently lost.
Fix: the UpdateProfile handler's profile state mutation (description + version bump), observed through the GetProfile handler.

Cause 3 of 4 — ListProfiles summaries carry the stale description and version (fixture wellarchitected-tool-profile-lifecycle, step task#7).
AWS: Smithy: ListProfiles GET /profileSummaries, output ProfileSummaries. Recorded behavior: each summary reflects the profile's current description and version.
Emulator: ProfileSummaries[0].ProfileDescription and .ProfileVersion still hold the creation-time values.
Why: a listing used to pick a profile shows revisions that do not exist and a version a client will then pin incorrectly.
Fix: same profile state; the ListProfiles handler reads it faithfully once the update lands.

Cause 4 of 4 — GetWorkload's associated-profile block carries the stale description and version (fixture wellarchitected-tool-profile-lifecycle, step task#9).
AWS: recorded behavior only: Workload.Profiles[i] reflects the associated profile's current ProfileVersion and ProfileDescription.
Emulator: $.Workload.Profiles[0].ProfileVersion and .ProfileDescription remain at the creation-time values.
Why: a workload review reports it is governed by an older profile revision than it actually is.
Fix: same profile state, surfaced by the GetWorkload handler's profile projection.

## Evidence
Replay of simparity-wire-aws-v1, fixture wellarchitected-tool-profile-lifecycle:
- step task#5 UpdateProfile: status expected 200, got 400; $.Profile missing (expected the full updated Profile — ProfileArn, ProfileName, ProfileDescription 'Revised priorities for order intake', ProfileVersion '2.0.0', four ProfileQuestions with their SelectedChoiceIds, Owner — got None).
- step task#6 GetProfile (200/200): $.Profile.ProfileDescription value_mismatch (expected 'Revised priorities for order intake', got 'Priorities for the order intake team'); $.Profile.ProfileVersion value_mismatch (expected '2.0.0', got '1.0.0').
- step task#7 ListProfiles (200/200): $.ProfileSummaries[0].ProfileDescription and $.ProfileSummaries[0].ProfileVersion diverge the same way.
- step task#9 GetWorkload (200/200): $.Workload.Profiles[0].ProfileVersion (expected '2.0.0', got '1.0.0') and .ProfileDescription (expected 'Revised priorities for order intake', got 'Priorities for the order intake team').
The quoted description text and version numbers are this recording's values filling the template; the requirement is that the submitted description and the bumped version are what every subsequent read returns.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Replay fixture wellarchitected-tool-profile-lifecycle through step task#5: PATCH /profiles/{ProfileArn} with a new ProfileDescription and ProfileQuestions selections — observe HTTP 400 instead of 200 + Profile.
3. Continue to steps task#6 (GET /profiles/{ProfileArn}), task#7 (GET /profileSummaries) and task#9 (GET /workloads/{WorkloadId}) and observe the pre-update description and version still being served.
