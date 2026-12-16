Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: chime-sdk-messaging.list-channel-memberships-reflects-add-and-remove
Issue-Shape-Id: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Key: chime-sdk-messaging.list-channel-memberships-reflects-add-and-remove|run#20|AssertionError|assert got == ("ForbiddenException", _GONE), (
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Trace-Services: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: c0d0d0c15652520fa971770bfadd6313d6326e71

# DescribeChannelMembership on a removed membership answers 404 NotFoundException instead of AWS's 403 ForbiddenException

> _Note: this issue was identified against the code base at commit `c0d0d0c15652520fa971770bfadd6313d6326e71`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeChannelMembership

## Description
One root cause, reached by one behavioral check.

Cause 1 of 1: DescribeChannelMembership classifies "the ChannelArn resolved, the caller may read the channel, but the channel holds no membership for the requested MemberArn" as NotFoundException (404) with this crate's own sentence. Real Chime SDK messaging refuses that lookup as an access denial, not as an absent sub-resource. Failing check: chime-sdk-messaging.list-channel-memberships-reflects-add-and-remove.

AWS: Smithy DescribeChannelMembership (GET /channels/{ChannelArn}/memberships/{MemberArn}, success 200) models ForbiddenException (httpError 403) and NotFoundException (httpError 404) alongside BadRequestException 400, UnauthorizedClientException 401, ThrottledClientException 429, ServiceFailureException 500, ServiceUnavailableException 503; the model does not state which of the two a non-held membership takes, so for that rule this is recorded behavior only. The recording/behavioral expectation is HTTP 403 with error code ForbiddenException and the message "You do not have sufficient access to perform this action." That sentence is entirely FIXED text for this error class: it interpolates nothing from the request (no channel ARN, no member ARN) and nothing from state, so it has no variable part. A membership the service will not serve is reported as an access refusal, so a caller cannot distinguish "this identity was never a member / was just removed" from "you may not ask".

Emulator: answers HTTP 404 with error code NotFoundException and the message "App instance user is not a member of the specified Channel." (also fixed text, but the wrong class, status and sentence). The branch is reached the normal way: the membership is created, listed and described 200 as DEFAULT, DeleteChannelMembership removes it, ListChannelMemberships correctly drops it, and only the read-back of the now-removed member by a caller who may still read the channel diverges. Status (403 vs 404), error code (ForbiddenException vs NotFoundException) and message text all diverge.

Why: a client gets a 404 that reads as "the channel is fine, this identity simply is not a member" instead of the 403 AWS uses to deny the read. Error-handling branches keyed on ForbiddenException (surface "no access", retry after a membership or admin grant lands, stop polling a removed member) never fire, while NotFoundException handlers — unreachable for this case on real AWS — fire instead. It also leaks the existence information AWS deliberately hides: the emulator states specifically that this identity holds no membership.

Fix: the membership-resolution branch of the DescribeChannelMembership handler — the lookup that runs after the readable-channel gate has already granted access — must answer the modelled ForbiddenException carrying AWS's fixed access sentence instead of NotFoundException with the crate's not-a-member message. The channel gate, the sub-channel admission check and the successful projection are correct; only the not-held-membership classification is wrong. Related already-open issues record the same AWS rule for neighbouring reads and do NOT cover this check: 20261212T042856Z-chime-sdk-messaging-describechannelmembership-answers-404-notfoundexception-for-a-membership-a.md (same operation, grounded in a wire fixture step, not in this behavioral check) and 20261211T130215Z-chime-sdk-messaging-getchannelmessage-answers-404-notfoundexception-for-a-message-id.md (GetChannelMessage).

Traces: behavioral check chime-sdk-messaging.list-channel-memberships-reflects-add-and-remove, final assertion after DeleteChannelMembership.

## Evidence
Check chime-sdk-messaging.list-channel-memberships-reflects-add-and-remove, verdict mismatch:

  AssertionError: describing the deleted membership got ('NotFoundException', 'App instance user is not a member of the specified Channel.'), expected ('ForbiddenException', 'You do not have sufficient access to perform this action.')

Expected (AWS): HTTP 403, Error.Code/x-amzn-errortype ForbiddenException, Error.Message "You do not have sufficient access to perform this action." — wholly fixed text, no request- or state-derived parts.
Actual (emulator): HTTP 404, Error.Code/x-amzn-errortype NotFoundException, Error.Message "App instance user is not a member of the specified Channel."

Everything else in the check passed: CreateChannelMembership echoed the member, ListChannelMemberships listed the creator plus both added members, DescribeChannelMembership returned Type DEFAULT for the live membership, and the roster dropped only the deleted member.

Model support: smithy_query(operation="DescribeChannelMembership") on services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/smithy-model/com-amazonaws-chimesdkmessaging-chimemessagingservice.json — errors include ForbiddenException (403) and NotFoundException (404); no modelled rule picks between them for a non-held membership, so the recorded 403 settles it.

## Steps to Reproduce
1. CreateAppInstance, then three AppInstanceUsers: an admin/creator, a 'stayer' and a 'leaver'.
2. As the creator (x-amz-chime-bearer = creator's AppInstanceUser ARN), CreateChannel (Mode=RESTRICTED, Privacy=PRIVATE).
3. CreateChannelMembership adding 'stayer' (Type=DEFAULT), then adding 'leaver' (Type=DEFAULT).
4. ListChannelMemberships — creator, stayer and leaver are all listed. DescribeChannelMembership for 'leaver' returns 200 with Type DEFAULT.
5. DeleteChannelMembership for 'leaver' on that channel; ListChannelMemberships now lists only creator and stayer.
6. Re-issue GET /channels/{ChannelArn}/memberships/{leaverArn} with x-amz-chime-bearer = creator's ARN (a caller who may still read the channel).
   Observed: HTTP 404, x-amzn-errortype NotFoundException, Message "App instance user is not a member of the specified Channel."
   Expected: HTTP 403, x-amzn-errortype ForbiddenException, Message "You do not have sufficient access to perform this action."
7. Controls that must keep passing: the 200 read in step 4; the existing 403 channel gate for an unresolvable ChannelArn and for a PRIVATE channel the bearer is not in; the roster contents after the delete.
