Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-catalog-get-profile-template
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-catalog-get-profile-template
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|GetProfileTemplate|2xx->2xx|$.ProfileTemplate.TemplateQuestions[*]
Issue-Finder-Service: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Trace-Services: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Commit: e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7

# GetProfileTemplate serves a profile template without the published template questions

> _Note: this issue was identified against the code base at commit `e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProfileTemplate

## Description
One root cause, net-new: GetProfileTemplate answers 200 but the ProfileTemplate it returns does not carry the profile-template questions AWS publishes.
AWS: Smithy GetProfileTemplate (GET /profileTemplate, 200) -> GetProfileTemplateOutput.ProfileTemplate, a ProfileTemplate whose TemplateQuestions is a list of ProfileTemplateQuestion (QuestionId, QuestionTitle, QuestionDescription, QuestionChoices of ChoiceId/ChoiceTitle/ChoiceDescription, MinSelectedChoices, MaxSelectedChoices). Recorded behavior only for the catalog's CONTENT: AWS returns the published questionnaire — the first question is QuestionId 'org-cloud-adoption-phase', titled 'What is the current cloud adoption phase for the organization architecting or operating the workloads in this profile?', with MinSelectedChoices 1 and MaxSelectedChoices 1 and choices such as ChoiceId 'adoption-envision' ('Envision Adoption Phase') and 'adoption-align' ('Align Adoption Phase'), followed by four further published questions at indices 1..4, each with its own prose description and choice set.
Emulator: the replay reports TemplateQuestions[0] through TemplateQuestions[4] as missing from the response (got None) — the served template does not contain AWS's five published questions at those positions, so the catalog a client reads to discover QuestionIds and ChoiceIds is not AWS's.
Why: GetProfileTemplate is how a client discovers the vocabulary CreateProfile/UpdateProfile accept: ProfileQuestions[].SelectedChoiceIds must name ChoiceIds from this template. A client that reads the emulator's template finds none of AWS's question ids or choice ids, so it cannot build a valid profile at all, and any UI that renders the questionnaire from this call renders nothing AWS publishes.
Fix: the published profile-template catalog this operation projects — crate::state::profile_template(), which services/service-com-amazonaws-wellarchitected-wellarchitectedapiservicelambda/src/ops/get_profile_template.rs:154-156 returns verbatim; the handler itself is a pure read and needs no change.
Traces: wellarchitected-catalog-get-profile-template#task#1.
Related OPEN issue that does NOT carry this replay key, so does not cover this cluster: 20261215T075919Z-wellarchitected-serves-invented-lens-and-profile-question-catalogs.md — it owns the ListLenses and GetProfile catalog clusters and names the same seeded catalog as its Fix, but it carries no GetProfileTemplate replay key, so the GetProfileTemplate read path is not exercised by its replay.

## Evidence
Cluster service=wellarchitected|GetProfileTemplate|status=200->200, fixture wellarchitected-catalog-get-profile-template step task#1, verdict mismatch, expected_status 200, actual_status 200. Diverging keys: $.ProfileTemplate.TemplateQuestions[0], [1], [2], [3], [4]. Detail: '$.ProfileTemplate.TemplateQuestions[0]: missing (expected {'QuestionId': 'org-cloud-adoption-phase', 'QuestionTitle': 'What is the current cloud adoption phase for the organization architecting or operating the workloads in this profile?', 'QuestionDescription': "Consider your organization's experience and education about cloud best practices. ... The AWS Cloud Adoption Framework (AWS CAF) provides additional details to help you better determine your current phase of adoption. (Select the best option.)", 'MinSelectedChoices': '1', 'MaxSelectedChoices': '1', 'QuestionChoices': [{'ChoiceId': 'adoption-envision', 'ChoiceTitle': 'Envision Adoption Phase', 'ChoiceDescription': 'The Envision phase focuses on demonstrating how the cloud will help accelerate your business outcomes. ...'}, {'ChoiceId': 'adoption-align', 'ChoiceTitle': 'Align Adoption P...'}]}, got None)'. The same 'missing ... got None' verdict is reported for indices 1..4, i.e. none of the five published questions is present in the served template.

## Steps to Reproduce
Replay the wire fixture wellarchitected-catalog-get-profile-template, step task#1. By hand against the emulator: GET /profileTemplate (GetProfileTemplate) and read ProfileTemplate.TemplateQuestions — AWS returns five published questions beginning with QuestionId 'org-cloud-adoption-phase' (MinSelectedChoices 1, MaxSelectedChoices 1, choices adoption-envision / adoption-align / adoption-launch / adoption-scale / adoption-optimize); the emulator's response has no question at indices 0..4. Then try CreateProfile with SelectedChoiceIds taken from AWS's template (e.g. QuestionId 'org-cloud-adoption-phase', ChoiceId 'adoption-envision') to see that the discovered vocabulary does not exist in the emulator.
