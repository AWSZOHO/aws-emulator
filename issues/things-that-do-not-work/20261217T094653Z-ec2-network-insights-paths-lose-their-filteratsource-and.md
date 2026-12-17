Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-network-insights-path-destination-ip-fifteen-character-bound
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-network-insights-path-destination-ip-fifteen-character-bound ec2-network-insights-path-destination-ip-grammar ec2-network-insights-path-destination-port-bound ec2-network-insights-path-filter-at-source-conflicts ec2-network-insights-path-source-ip-length ec2-network-insights-path-source-ip-pattern ec2-network-insights-path-filter-destination-address-length ec2-network-insights-path-protocol-value-outside-enum-refused ec2-create-network-insights-path-filter-source-address-length ec2-access-scope-packet-header-protocol-values
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|CreateNetworkInsightsPath|2xx->2xx|$.CreateNetworkInsightsPathResponse.networkInsightsPath.filterAtDestination
Issue-Key: ec2|CreateNetworkInsightsPath|2xx->2xx|$.CreateNetworkInsightsPathResponse.networkInsightsPath.filterAtSource
Issue-Key: ec2|DescribeNetworkInsightsPaths|2xx->2xx|$.DescribeNetworkInsightsPathsResponse.networkInsightsPathSet.item.filterAtDestination
Issue-Key: ec2|DescribeNetworkInsightsPaths|2xx->2xx|$.DescribeNetworkInsightsPathsResponse.networkInsightsPathSet.item.filterAtSource
Issue-Key: ec2|CreateNetworkInsightsPath|2xx->4xx|$.CreateNetworkInsightsPathResponse
Issue-Key: ec2|CreateNetworkInsightsPath|2xx->4xx|status
Issue-Key: ec2|DescribeNetworkInsightsPaths|2xx->4xx|$.DescribeNetworkInsightsPathsResponse
Issue-Key: ec2|DescribeNetworkInsightsPaths|2xx->4xx|status
Issue-Key: ec2|CreateNetworkInsightsAccessScope|2xx->4xx|$.CreateNetworkInsightsAccessScopeResponse
Issue-Key: ec2|CreateNetworkInsightsAccessScope|2xx->4xx|status
Issue-Related: 20261217T094653Z-ec2-out-of-enum-and-malformed-value-refusals.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: b86b83ec27debed2fb097e8c76de0ff620d743b5

# ec2 Network Insights paths lose their FilterAtSource and FilterAtDestination filters

> _Note: this issue was identified against the code base at commit `b86b83ec27debed2fb097e8c76de0ff620d743b5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNetworkInsightsPath

## Description
10 causes. A network-insights path created with FilterAtSource / FilterAtDestination comes back without them, both from the create and from every later read, so the stored path does not describe the analysis the client asked for. Two further causes in the same family refuse calls AWS accepts, and one mis-words the parameter-conflict refusal. Values such as addresses and port ranges come from the request; the requirement is that the members are echoed, not the particular values.

Cause 1 of 10: CreateNetworkInsightsPath drops both filters.
  AWS: 200 and networkInsightsPath.filterAtDestination / .filterAtSource echo the submitted filters.
  Emulator: both members absent from the response.
  Why: the client cannot confirm what the analysis will match.
  Fix: CreateNetworkInsightsPath state and serializer.
  Traces: ec2-network-insights-path-destination-ip-fifteen-character-bound#task#5

Cause 2 of 10: DescribeNetworkInsightsPaths drops both filters.
  AWS: networkInsightsPathSet.item.filterAtDestination/.filterAtSource present.
  Emulator: both absent — the filters were never stored.
  Fix: the path state record and DescribeNetworkInsightsPaths serializer.
  Traces: ec2-network-insights-path-destination-ip-fifteen-character-bound#task#6

Cause 3 of 10: CreateNetworkInsightsPath drops FilterAtSource.destinationPortRange.
  AWS: filterAtSource.destinationPortRange {fromPort, toPort} echoed.  Emulator: filterAtSource absent.
  Fix: as cause 1.
  Traces: ec2-network-insights-path-destination-port-bound#task#8

Cause 4 of 10: DescribeNetworkInsightsPaths drops FilterAtSource.destinationPortRange.
  AWS: present.  Emulator: absent.
  Fix: as cause 2.
  Traces: ec2-network-insights-path-destination-port-bound#task#9

Cause 5 of 10: CreateNetworkInsightsPath drops FilterAtDestination.destinationAddress.
  AWS: present.  Emulator: absent.
  Fix: as cause 1.
  Traces: ec2-network-insights-path-filter-destination-address-length#task#7

Cause 6 of 10: DescribeNetworkInsightsPaths drops FilterAtDestination.destinationAddress.
  AWS: present.  Emulator: absent.
  Fix: as cause 2.
  Traces: ec2-network-insights-path-filter-destination-address-length#task#8

Cause 7 of 10: CreateNetworkInsightsPath with both SourceIp and FilterAtSource.
  AWS: 400 with message "The request can't include both the SourceIp and FilterAtSource parameters."
  Emulator: 400 with 'The parameter FilterAtSource cannot be used with the parameter SourceIp'.
  Why: the message is the emulator's wording, not AWS's.
  Fix: the parameter-conflict message in CreateNetworkInsightsPath.
  Traces: ec2-network-insights-path-filter-at-source-conflicts#task#5

Cause 8 of 10: CreateNetworkInsightsPath refuses a request AWS accepts.
  AWS: 200 with the created networkInsightsPath.  Emulator: 400, no response element.
  Why: after an out-of-enum protocol probe the legal create is refused, so the fixture's path never exists.
  Fix: CreateNetworkInsightsPath validation.
  Traces: ec2-network-insights-path-protocol-value-outside-enum-refused#task#4

Cause 9 of 10: DescribeNetworkInsightsPaths refuses with 400.
  AWS: 200 with the path's networkInsightsPathSet item.  Emulator: 400, response absent.
  Fix: DescribeNetworkInsightsPaths handler.
  Traces: ec2-create-network-insights-path-filter-source-address-length#task#4

Cause 10 of 10: CreateNetworkInsightsAccessScope refuses with 400.
  AWS: 200 with networkInsightsAccessScope and networkInsightsAccessScopeContent echoing the submitted matchPath protocolSet.
  Emulator: 400, no CreateNetworkInsightsAccessScopeResponse.
  Fix: CreateNetworkInsightsAccessScope validation/handler.
  Traces: ec2-access-scope-packet-header-protocol-values#task#6

## Evidence
Replay of simparity-wire-aws-v1 (ec2, 10 mismatch clusters). Representative: fixture ec2-network-insights-path-destination-ip-fifteen-character-bound step task#5 — expected $.CreateNetworkInsightsPathResponse.networkInsightsPath.filterAtDestination = {destinationAddress: ...} and .filterAtSource = {destinationPortRange: {fromPort, toPort}}; actual both missing. Step task#6 shows the same two members missing from DescribeNetworkInsightsPaths.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay the wire corpus. 3. CreateNetworkInsightsPath with FilterAtSource/FilterAtDestination, then DescribeNetworkInsightsPaths, and observe the filters are absent from both responses.
