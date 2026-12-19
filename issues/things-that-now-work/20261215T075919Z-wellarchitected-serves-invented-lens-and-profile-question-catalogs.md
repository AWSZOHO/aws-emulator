Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-catalog-list-lenses
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-catalog-list-lenses wellarchitected-profile-workload-association-lifecycle wellarchitected-tool-profile-lifecycle wellarchitected-workload-profile-version-upgrade
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|ListLenses|2xx->2xx|$.LensSummaries[*]
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileQuestions[*].MaxSelectedChoices
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileQuestions[*].QuestionChoices[*]
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileQuestions[*].QuestionChoices[*].ChoiceDescription
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileQuestions[*].QuestionChoices[*].ChoiceId
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileQuestions[*].QuestionChoices[*].ChoiceTitle
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileQuestions[*].QuestionDescription
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileQuestions[*].QuestionTitle
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileQuestions[*]
Issue-Finder-Service: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Trace-Services: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Commit: 6fd242a21e11566adafd0a6fab4ec4cf686cb211

# wellarchitected serves invented lens and profile-question catalogs instead of the AWS-published ones

> _Note: this issue was identified against the code base at commit `6fd242a21e11566adafd0a6fab4ec4cf686cb211`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Resolution

Both seeded catalogs now state the PUBLISHED data they are catalogs of.

* Cause 1 (the lens library): the library AWS publishes today is the one served — the Games
  Industry Lens, which AWS publishes no summary for, is no longer a row (its alias stays one a
  workload may be reviewed against), the Mergers and Acquisitions Lens AWS does publish is a row,
  the Healthcare Industry Lens is named by the alias its recorded `LensArn` ends in
  (`healthcare`), the Government and Healthcare rows report the day AWS publishes each at
  (`2024-03-26`, `2024-06-27`) instead of this catalog's content revision, and the library is
  served in AWS's own order (by published lens name, so the framework lens leads and the SaaS Lens
  precedes the Serverless Lens) rather than in alias order.
* Causes 2-4 (the profile questionnaire): the published first question
  (`org-cloud-adoption-phase`, with the `adoption-envision` … `adoption-optimize` choices and
  `Min`/`Max` 1) is published, the questions are served in the published order the service's own
  "All questions must be answered" refusal names them in, the second published question carries
  its published title, the lifecycle question offers the published operational-outcome choices
  (`priority-availability`, `priority-monitoring-observability`,
  `priority-ops-incident-response`) and admits a selection of more than one, and the sixth
  question AWS publishes no counterpart for is gone. Whether a create must answer a question is
  per-row published data now, which is why a create that leaves the lifecycle question unanswered
  is accepted.

RESIDUE, for whoever picks these keys up next — neither reachable from here, because a wire replay
withholds recorded values and no report quotes them:

1. `$.LensSummaries[7]`..`[15]` still differ on `Description` and on `CreatedAt`/`UpdatedAt`. The
   published descriptions of those rows (Government, Healthcare Industry, IoT, Machine Learning,
   Mergers and Acquisitions, Migration, SAP, SaaS, Serverless) and the instants AWS publishes and
   revises them at are not disclosed, so those rows keep the catalog's short-form description —
   labelled per row as a placeholder — and the day-start fallback the module documents.
2. `GetProfile`'s remaining question text: the published `QuestionDescription` of each question and
   the `ChoiceTitle`/`ChoiceDescription` of the choices beyond the cloud-adoption phases are not
   disclosed either. The adoption question's choice descriptions carry the published opening
   sentence of each AWS Cloud Adoption Framework phase; the recorded descriptions continue past it.

## Operation
GetProfile

## Description
Four net-new root causes, all one fault family in the wellarchitected READ plane: the static catalogs the emulator serves (the AWS-official lens catalog behind ListLenses, and the profile-question catalog behind GetProfile) are locally invented sets rather than the catalogs AWS publishes. They are bundled because they share one service and one component (the seeded reference catalogs); a fixer must close all four before submitting. Related OPEN issues that do NOT carry any of these replay keys, so do not cover them: 20261209T084836Z-wellarchitected-lens-review-upgrade-milestones-and-lens-listings-diverge.md (owns the GetLensVersionDifference / UpgradeLensReview / ListMilestones clusters, not the ListLenses catalog cluster below) and 20261209T101337Z-wellarchitected-9-net-new-causes-in-the-profile.md (behavioral profile-plane causes; its Cause 6 observes in passing that the served template catalog is not AWS's, but it carries no wire replay key for GetProfile's question content).

Cause 1 of 4: ListLenses returns a different AWS-official lens catalog from the one AWS publishes — entries past the first seven are the wrong lenses, with synthesized descriptions, one shared version and one shared timestamp.
AWS: Smithy ListLenses -> ListLensesOutput.LensSummaries (GET /lenses, 200); each LensSummary carries LensArn, LensName, LensType=AWS_OFFICIAL, Description, LensVersion, Owner, LensStatus, CreatedAt, UpdatedAt. Recorded behavior only for the catalog's CONTENT: AWS returns the full set of published AWS-official lenses, each with its own prose Description, its own publication LensVersion (a date such as the Government Lens's 2024-03-26, the Healthcare Industry Lens's 2024-06-27) and its own CreatedAt/UpdatedAt epoch, in AWS's own ordering (Government Lens, then Healthcare Industry Lens, then IoT Lens, ... at indices 7, 8, 9 ...).
Emulator: the first seven summaries match, then the list diverges for every remaining entry. At index 8 AWS's Healthcare Industry Lens is replaced by the Games Industry Lens, and indices 9..15 are likewise the wrong lenses; every served entry carries a templated Description of the form "Best practices for <X> workload" instead of the lens's published prose, the same LensVersion for all lenses instead of each lens's own publication date, and one identical CreatedAt/UpdatedAt for all of them. The entries also carry a LensAlias member the recorded summaries do not.
Why: the lens catalog is the service's entry point — a client that picks a lens by name or arn (healthcare, iot, ...) to start a review finds no such lens, or finds one whose version and description do not match what AWS serves, so lens selection, lens-version pinning and any UI listing the catalog are all wrong.
Fix: the seeded AWS-official lens catalog the ListLenses handler reads (its content, per-lens version/description/timestamps and ordering), not ListLenses' pagination.
Traces: wellarchitected-catalog-list-lenses#task#1.

Cause 2 of 4: GetProfile's ProfileQuestions are a different question set from AWS's — wrong QuestionTitle, QuestionDescription, ChoiceId and ChoiceTitle at every index.
AWS: Smithy GetProfile (GET /profiles/{ProfileArn}, 200) -> Profile.ProfileQuestions, each with QuestionId, QuestionTitle, QuestionDescription and QuestionChoices (ChoiceId/ChoiceTitle/ChoiceDescription). Recorded behavior only for the catalog's CONTENT: the published profile template's first question asks for the organization's cloud adoption phase ("What is the current cloud adoption phase for the organization architecting or operating the workloads in this profile?") with choices titled Envision/Align/Launch/Scale Adoption Phase and Post-Adoption Optimization Phase (ChoiceIds adoption-launch, adoption-scale, adoption-optimize, ...), and its second asks for the business value the workloads represent.
Emulator: the same positions carry an entirely different, locally authored set — question 0 is "Which of the following is the most important business priority for the workloads this profile is used to review?" with choices "Reduce cost" / "Improve operational resilience" / "Strengthen security and compliance" (ChoiceIds security-and-compliance, speed-to-market, performance-at-scale, environmental-impact), question 1 is "Which industry type best describes your organization?", and the descriptions are one-sentence paraphrases rather than AWS's published guidance text.
Why: profile questions and their ChoiceIds are the API's vocabulary — CreateProfile/UpdateProfile take SelectedChoiceIds from this list, so a client built against AWS's catalog sends choice ids the emulator rejects, and anything rendering the questionnaire shows text AWS never publishes.
Fix: the seeded profile-question/profile-template catalog that GetProfile (and GetProfileTemplate/CreateProfile validation) reads.
Traces: wellarchitected-profile-workload-association-lifecycle#task#5.

Cause 3 of 4: GetProfile serves fewer profile questions than AWS publishes — the fourth question is absent entirely.
AWS: same modelling as Cause 2. Recorded behavior: Profile.ProfileQuestions includes a fourth question (QuestionId profile-workload-lifecycle) whose QuestionChoices include planning / in-development / pre-production / priority-ops-incident-response / priority-monitoring-observability / priority-availability and more, with its own MaxSelectedChoices.
Emulator: ProfileQuestions[3] is missing — the served list stops short of AWS's, so that question, its ChoiceIds and its MaxSelectedChoices do not exist in the emulator at all.
Why: a client iterating the profile's questions to build or validate a selection never sees that question; a selection that names one of its choice ids cannot be submitted, and per-question MaxSelectedChoices validation for it is unreachable.
Fix: the same seeded profile-question catalog as Cause 2 — the missing question's entry.
Traces: wellarchitected-tool-profile-lifecycle#task#4 (same cluster also at task#6).

Cause 4 of 4: the same wrong profile-question catalog is served by GetProfile after a profile-version upgrade, so no version of a profile ever carries AWS's questions.
AWS: same modelling as Cause 2; GetProfile with or without ProfileVersion returns that version's ProfileQuestions drawn from the published template — cloud-adoption-phase question first, business-value question second.
Emulator: after the upgrade the response again carries the locally authored set (business-priority question first with an extra environmental-impact choice, industry-type question second, and a divergent MaxSelectedChoices on the fourth question), with mismatching ChoiceIds at every index.
Why: the divergence is not confined to a freshly created profile — every read path for every profile version returns a vocabulary the client does not know, so profile upgrade and version comparison are wrong too.
Fix: as Cause 2/3 — the single seeded catalog, so the fix must cover the version-resolving read path in GetProfile as well.
Traces: wellarchitected-workload-profile-version-upgrade#task#6.

## Evidence
Cause 1 (ListLenses, status 200 vs 200, keys $.LensSummaries[7]..[15]): expected LensSummaries[8] = Healthcare Industry Lens (LensArn arn:aws:wellarchitected::aws:lens/healthcare, its own prose Description, LensVersion 2024-06-27, its own CreatedAt/UpdatedAt); actual LensSummaries[8] = Games Industry Lens (arn:aws:wellarchitected::aws:lens/games, Description 'Best practices for Games Industry workload', LensVersion shared across all lenses, CreatedAt == UpdatedAt shared across all lenses, plus a LensAlias member). Index 7 (Government Lens) matches by arn/name but carries the templated Description 'Best practices for Government workload' in place of the published text and the shared version/timestamps. Indices 9..15 diverge the same way.
Cause 2 (GetProfile, 200 vs 200): expected $.Profile.ProfileQuestions[0].QuestionTitle 'What is the current cloud adoption phase for the organization architecting or operating the workloads in this profile?'; actual 'Which of the following is the most important business priority for the workloads this profile is used to review?'. Expected ProfileQuestions[0].QuestionChoices[0].ChoiceTitle 'Envision Adoption Phase'; actual 'Reduce cost'. QuestionDescription, every ChoiceTitle/ChoiceDescription and the ChoiceIds of ProfileQuestions[0..3] all mismatch; ProfileQuestions[0].QuestionChoices[5] is extra.
Cause 3 (GetProfile, 200 vs 200): expected $.Profile.ProfileQuestions[3] present (QuestionId 'profile-workload-lifecycle', choices planning / in-development / pre-production / priority-ops-incident-response / priority-monitoring-observability / priority-availability ...); actual missing.
Cause 4 (GetProfile, 200 vs 200): expected ProfileQuestions[0].QuestionChoices[2].ChoiceId 'adoption-launch', [3] 'adoption-scale', [4] 'adoption-optimize'; actual 'security-and-compliance', 'speed-to-market', 'performance-at-scale', plus an extra choice 'environmental-impact' and a divergent ProfileQuestions[3].MaxSelectedChoices. Expected ProfileQuestions[1].QuestionTitle 'What is the business value that workloads in this profile represent for your team, organization, or company?'; actual 'Which industry type best describes your organization?'.

## Steps to Reproduce
Replay the wellarchitected wire fixtures named in Issue-Trace/Issue-Step and Issue-Trace-Ids. By hand against the emulator: (1) GET /lenses (ListLenses) with no filter and compare LensSummaries from index 7 on against the AWS-official catalog — the lenses, their Descriptions, LensVersions and CreatedAt/UpdatedAt diverge (Cause 1). (2) CreateProfile from GetProfileTemplate, then GET /profiles/{ProfileArn} (GetProfile) and read Profile.ProfileQuestions: question 0 asks for a business priority instead of the cloud adoption phase and the ChoiceIds differ (Cause 2), and only three questions are returned — the profile-workload-lifecycle question is absent (Cause 3). (3) UpdateProfile to publish a new version, then GetProfile again (with and without ProfileVersion): the same divergent question set is returned (Cause 4).
