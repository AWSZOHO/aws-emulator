Issue-Source: trace-sweep-divergence
Issue-Trace: medialive-channel-alerts-on-an-idle-channel
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: medialive-channel-alerts-on-an-idle-channel
Issue-Shape-Id: com.amazonaws.medialive#MediaLive
Issue-Key: medialive|ListAlerts|2xx->4xx|$.alerts
Issue-Key: medialive|ListAlerts|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.medialive#MediaLive
Issue-Trace-Services: com.amazonaws.medialive#MediaLive
Issue-Commit: 41cd5b64a3e103946c3c63158f1a826c28cd9d46

# medialive ListAlerts 404s a channel with no alerts instead of 200 and an empty alerts list

> _Note: this issue was identified against the code base at commit `41cd5b64a3e103946c3c63158f1a826c28cd9d46`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAlerts

## Description
Cause 1 of 1: ListAlerts treats "this channel currently has no alerts" as "this channel does not exist" and answers 404 NotFoundException instead of a successful, empty page.

AWS: Smithy (medialive model): ListAlerts is GET /prod/channels/{ChannelId}/alerts with http code 200; its input binds ChannelId as a required @httpLabel plus the maxResults/nextToken/stateFilter query members, and its output shape ListAlertsResponse carries Alerts (target __listOfChannelAlert, jsonName "alerts") and NextToken (jsonName "nextToken"); the operation is @paginated with items=Alerts. The modeled 404 is NotFoundException, and it is the refusal for a ChannelId that does not resolve to a channel — an existing channel that simply has no alerts raised against it is an EMPTY COLLECTION, not a missing resource, so the success path applies and the response is 200 with "alerts" present and empty. The recording agrees: for an idle (alert-free) channel that was created earlier in the same fixture, AWS answered 200 with alerts == []. When an error IS warranted (an unknown channel id), the requirement is a 404 whose x-amzn-errortype is NotFoundException and whose message is AWS's fixed NotFoundException text for the channel resource, with the channel identifier taken from the request — not a 404 for a channel the emulator itself is holding in state.

Emulator: the same request answers 404. The body carries no "alerts" member at all (replay reports `$.alerts: missing (expected [], got None)` alongside `status: expected 200, got 404`), so the client gets a modeled client error rather than an empty first page. Hypothesis: the handler resolves the channel's alert collection and maps an absent/empty collection to the not-found branch, rather than resolving the CHANNEL and then serializing whatever (possibly empty) alert list it holds.

Why: a client that polls channel health cannot distinguish "channel is healthy, nothing to report" from "channel is gone". Against AWS the healthy case is the ordinary 200 an SDK paginator consumes and terminates on; against the emulator the paginator raises NotFoundException, so every health-check, dashboard or wait-loop built on ListAlerts fails for exactly the channels that are fine, and retry logic may tear down or recreate a live channel on the strength of a bogus 404. It also breaks pagination generally: a 404 has no nextToken, so the paginator cannot even start.

Fix: the ListAlerts handler in the medialive service crate (and its state lookup). Resolve ChannelId against channel state and reserve NotFoundException/404 for an id that resolves to no channel; when the channel exists, take the success path and serialize ListAlertsResponse with "alerts" always present — an empty JSON array when the channel has no alerts — honouring maxResults/stateFilter and emitting nextToken per the @paginated contract. The emptiness of the alert collection must not influence the status code.

Traces: medialive-channel-alerts-on-an-idle-channel#task#9.

Related but NOT covering this: open issue 20261210T213030Z-medialive-multiplex-surface-5-net-new-causes-destinations.md records the same shape of fault for ListMultiplexAlerts (404 on a live multiplex). That is a different operation on a different resource and does not carry this step's replay key, so this cause is filed separately.

## Evidence
Fixture medialive-channel-alerts-on-an-idle-channel, step task#9, operation ListAlerts (GET /prod/channels/{ChannelId}/alerts), service medialive.

Expected (recorded AWS response): HTTP 200, body contains "alerts": [] (ListAlertsResponse.Alerts, jsonName "alerts"), no error type header.
Actual (emulator): HTTP 404; replay detail verbatim: `status: expected 200, got 404` and `$.alerts: missing (expected [], got None)` — i.e. the response carries no alerts member at all.

Smithy basis: ListAlerts http {method: GET, uri: /prod/channels/{ChannelId}/alerts, code: 200}; output ListAlertsResponse{Alerts -> __listOfChannelAlert (jsonName alerts), NextToken (jsonName nextToken)}; errors include NotFoundException (client, httpError 404); paginated {inputToken: NextToken, outputToken: NextToken, items: Alerts, pageSize: MaxResults}. Nothing in the model makes an empty Alerts list an error condition.

## Steps to Reproduce
1. Replay fixture medialive-channel-alerts-on-an-idle-channel against the emulator (replay_wire_corpus) and look at step task#9.
2. Equivalently, by hand: create a MediaLive network/cluster-free plain channel as the fixture's setup does, leave it idle so no alert is ever raised, then call GET /prod/channels/{ChannelId}/alerts with that channel's id (aws medialive list-alerts --channel-id <id>).
3. Observe the emulator answers HTTP 404 with no "alerts" member; AWS answers HTTP 200 with "alerts": [].
4. Confirm the 404 is not about an unknown id: the same channel id answers successfully on DescribeChannel in the preceding steps of the fixture.
