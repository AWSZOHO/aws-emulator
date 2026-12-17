Issue-Source: trace-sweep-divergence
Issue-Trace: elasticbeanstalk-catalog-list-platform-branches
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticbeanstalk-catalog-list-platform-branches
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Key: elasticbeanstalk|ListPlatformBranches|2xx->2xx|$.ListPlatformBranchesResponse.ListPlatformBranchesResult.PlatformBranchSummaryList.member[*]
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# ListPlatformBranches catalog is stale: newest branch absent and retired branches reported deprecated

> _Note: this issue was identified against the code base at commit `cc9472d8da91af39517e21ef776dc6fd2e6ca342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPlatformBranches

## Description
2 causes sharing one fault: the platform-branch catalog the emulator serves from ListPlatformBranches does not match the catalog AWS serves — the newest branch of a platform is missing and the lifecycle state of end-of-life branches is wrong. Both are HTTP 200 bodies, so a client sees a plausible but wrong catalog.

Cause 1 of 2 — the newest branch of a platform is absent, shifting the whole list.
AWS: Smithy: ListPlatformBranches returns PlatformBranchSummaryList of PlatformBranchSummary {PlatformName, BranchName, LifecycleState, BranchOrder, SupportedTierList}; BranchOrder is documented as "an ordinal number that designates the order in which platform branches have been added to a platform... A larger BranchOrder value designates a newer platform branch within the platform", and the recording shows the list ordered newest-first. Recorded behavior: the first entry for PlatformName '.NET Core on Linux' is the highest-BranchOrder branch of that platform, with SupportedTierList ['WebServer/Standard','Worker/SQS/HTTP'].
Emulator: the highest-BranchOrder .NET Core on Linux branch is absent entirely, so position 0 is occupied by the next-older branch and every subsequent position is shifted by one.
Why: a client that picks the newest supported branch for a platform (the normal way to choose a solution stack for a new environment) selects a stale branch; anything that indexes the list positionally, or pages it with MaxRecords/NextToken, reads the wrong branch at every offset.
Fix: the ListPlatformBranches handler's platform catalog data — the catalog must carry the current branch set for each platform.
Traces: elasticbeanstalk-catalog-list-platform-branches#task#1 (cluster also covers task#7, task#8, task#10 of the same fixture).

Cause 2 of 2 — retired branches are reported with LifecycleState 'Deprecated' instead of 'Retired'.
AWS: Smithy: PlatformBranchSummary.LifecycleState targets PlatformBranchLifecycleState, documented "Possible values: beta | supported | deprecated | retired" — 'Deprecated' and 'Retired' are distinct states. Recorded behavior: end-of-life '.NET on Windows Server' branches (the IIS 10.0 on Windows Server 2016 and Windows Server Core 2016 branches) report LifecycleState 'Retired'.
Emulator: the same branches, at the same BranchOrder and with the same SupportedTierList, report LifecycleState 'Deprecated'.
Why: 'Deprecated' means still usable but discouraged, while 'Retired' means an environment can no longer be launched on it. A client that filters the catalog to launchable branches by excluding only 'Retired' offers a branch AWS would refuse, and the resulting CreateEnvironment fails for a reason the catalog said would not apply.
Fix: the ListPlatformBranches handler's platform catalog data — the LifecycleState recorded for each branch.
Traces: elasticbeanstalk-catalog-list-platform-branches#task#2.

## Evidence
Cause 1 (HTTP 200 vs 200) — $.ListPlatformBranchesResponse.ListPlatformBranchesResult.PlatformBranchSummaryList.member[0]: expected {'PlatformName': '.NET Core on Linux', 'BranchName': '.NET 11 running on 64bit Amazon Linux 2023', 'LifecycleState': 'Supported', 'BranchOrder': '11400', 'SupportedTierList': {'member': ['WebServer/Standard','Worker/SQS/HTTP']}}, got the BranchOrder 11300 entry ('.NET 10 running on 64bit Amazon Linux 2023') in that position. 4 steps affected.
Cause 2 (HTTP 200 vs 200) — member[6]: expected LifecycleState 'Retired' for {'PlatformName': '.NET on Windows Server', 'BranchName': 'IIS 10.0 running on 64bit Windows Server 2016', 'BranchOrder': '9800'}, got 'Deprecated'; member[7]: expected 'Retired' for 'IIS 10.0 running on 64bit Windows Server Core 2016' (BranchOrder 9700), got 'Deprecated'.
Smithy: PlatformBranchSummary.LifecycleState -> PlatformBranchLifecycleState, doc "Possible values: beta | supported | deprecated | retired"; BranchOrder doc "A larger BranchOrder value designates a newer platform branch within the platform".

## Steps to Reproduce
1. Replay elasticbeanstalk-catalog-list-platform-branches step task#1 — ListPlatformBranches and inspect PlatformBranchSummaryList[0]; the highest-BranchOrder '.NET Core on Linux' branch is missing and the list is shifted.
2. Replay the same fixture's step task#2 — inspect the '.NET on Windows Server' IIS 10.0 / Windows Server 2016 and Windows Server Core 2016 entries; LifecycleState is 'Deprecated' where AWS reports 'Retired'.
