Issue-Source: trace-sweep-divergence
Issue-Trace: personalize-solution-lifecycle
Issue-Step: task#17
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: personalize-solution-lifecycle
Issue-Shape-Id: com.amazonaws.personalize#AmazonPersonalize
Issue-Key: personalize|DescribeSolution|2xx->2xx|$.solution.solutionConfig.eventsConfig
Issue-Related: 20261209T092121Z-personalize-delete-stop-and-update-mutations-never-reach.md
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: 39c48775776f5ee0b391c3c7961187a94e2e2bd4

# Personalize UpdateSolution discards solutionUpdateConfig, so DescribeSolution never reports latestSolutionUpdate or the updated eventsConfig

> _Note: this issue was identified against the code base at commit `39c48775776f5ee0b391c3c7961187a94e2e2bd4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeSolution

## Description
Cause 1 of 1: DescribeSolution after UpdateSolution keeps serving the pre-update solution, so a solution-configuration update is silently dropped.

AWS: UpdateSolution takes solutionArn plus solutionUpdateConfig (Smithy: UpdateSolution input solutionArn @required, solutionUpdateConfig -> SolutionUpdateConfig, whose members are autoTrainingConfig and eventsConfig; EventsConfig.eventParametersList, a list of up to 10 event parameters). Once that update is accepted, DescribeSolution reports the update on the solution it returns (Smithy: Solution.latestSolutionUpdate -> SolutionUpdateSummary, doc "Provides a summary of the latest updates to the solution", with members solutionUpdateConfig, status, performAutoTraining, creationDateTime, lastUpdatedDateTime; SolutionUpdateSummary.status documented lifecycle "CREATE PENDING > CREATE IN_PROGRESS > ACTIVE -or- CREATE FAILED"), and the solution's own solutionConfig reflects the submitted eventsConfig (Smithy: Solution.solutionConfig -> SolutionConfig.eventsConfig). Both responses are HTTP 200; no error is involved. The recording shows latestSolutionUpdate reaching status ACTIVE and carrying back the submitted solutionUpdateConfig.eventsConfig.eventParametersList (the event type, its eventValueThreshold and its weight, taken from the UpdateSolution request), performAutoTraining false, plus creationDateTime/lastUpdatedDateTime timestamps, while solution.solutionConfig.eventsConfig carries the same eventParametersList.

Emulator: DescribeSolution answers HTTP 200 with the solution exactly as created — no latestSolutionUpdate member at all and solutionConfig serialized as an empty object {} — for the whole 60 s poll the fixture allows, so the state AWS reaches is never observed. The only members served are name, solutionArn, performHPO, performAutoML, performAutoTraining, recipeArn, datasetGroupArn, solutionConfig {}, status, creationDateTime, lastUpdatedDateTime.

Why: a client that calls UpdateSolution to change its events configuration gets a 2xx and can never confirm the change: there is no latestSolutionUpdate to poll for ACTIVE (so a waiter loops until it times out), and solutionConfig keeps reporting no eventsConfig, so the caller concludes the configuration is unset and either re-submits forever or trains with a configuration it did not ask for.

Fix: the UpdateSolution handler must write the submitted solutionUpdateConfig into the stored solution — both merged into the solution's solutionConfig and recorded as a latestSolutionUpdate summary (status ACTIVE, performAutoTraining, creation/lastUpdated timestamps) — and the DescribeSolution serializer must emit solution.latestSolutionUpdate and the populated solution.solutionConfig.eventsConfig.

Related but not covering: the open issue 20261209T092121Z-personalize-delete-stop-and-update-mutations-never-reach.md describes lost mutations in the same service, but its replay pointer does not carry this fixture step as a fixture#step binding and its recorded keys name $.solution.solutionConfig rather than $.solution.solutionConfig.eventsConfig / $.solution.latestSolutionUpdate.status, so this divergence is still unowned and would not be re-replayed when that issue is closed.

Traces: personalize-solution-lifecycle#task#17.

## Evidence
personalize-solution-lifecycle#task#17 DescribeSolution, expected 200 / actual 200:
- $.solution.latestSolutionUpdate: expected {status 'ACTIVE', performAutoTraining false, solutionUpdateConfig.eventsConfig.eventParametersList [{eventType 'click', eventValueThreshold 2.0, weight 0.5}], creationDateTime/lastUpdatedDateTime shaped-not-asserted}; actual: member absent.
- $.solution.solutionConfig.eventsConfig: expected the same eventParametersList; actual: solutionConfig serialized as {}.
- $.solution.latestSolutionUpdate.status: expected 'ACTIVE'; actual: absent.
- The step's poll was capped at 60 s without ever observing the post-update body; the body served throughout was the as-created solution (status 'ACTIVE', solutionConfig {}).
(The event type, threshold and weight above are the values this recording submitted on UpdateSolution; the requirement is that whatever eventParametersList the request carries is echoed back, not these particular numbers.)

## Steps to Reproduce
1. Create a dataset group, schema and dataset, then CreateSolution with recipe aws-user-personalization-v2 (fixture personalize-solution-lifecycle).
2. Call UpdateSolution on that solutionArn with solutionUpdateConfig.eventsConfig.eventParametersList = [{eventType, eventValueThreshold, weight}].
3. Poll DescribeSolution on the same solutionArn (step task#17): the response is 200 but has no solution.latestSolutionUpdate and solution.solutionConfig is {}, until the 60 s poll cap expires. AWS reports latestSolutionUpdate with status ACTIVE carrying the submitted solutionUpdateConfig, and solutionConfig.eventsConfig with the submitted eventParametersList.
