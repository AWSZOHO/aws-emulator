Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: chime-sdk-identity.tag-resource-lifecycle-roundtrip
Issue-Shape-Id: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Key: chime-sdk-identity.tag-resource-lifecycle-roundtrip|run#9|KeyError|tags_after = client.list_tags_for_resource(ResourceARN=arn)["Tags"]
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Trace-Services: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: 99efed99ea79e0a8b0211b656929577ed8c5a770

# ListTagsForResource omits the Tags member for a resource left with no tags, so the tag lifecycle roundtrip cannot read back an empty tag set

> _Note: this issue was identified against the code base at commit `99efed99ea79e0a8b0211b656929577ed8c5a770`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
Cause 1 of 1: ListTagsForResource reports "this resource carries no tags" by LEAVING the Tags output member out of the response body entirely, where AWS serializes the member as a present, zero-length list. The behavioral check tag-resource-lifecycle-roundtrip tags an app instance, reads the tags back (that read succeeds, because the set is non-empty), untags the only key, and then reads again — the second read answers a body with no Tags member, so the client's `response["Tags"]` raises KeyError: 'Tags' and the removal can never be confirmed.

AWS: Smithy model services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/smithy-model/com-amazonaws-chimesdkidentity-chimeidentityservice.json models ListTagsForResource as GET /tags with ResourceARN bound to the `arn` query string (ChimeArn, @length 5..1600, required) and output ListTagsForResourceResponse$Tags targeting TagList with @length(min: 1, max: 50); success status 200; modeled errors BadRequestException 400, ForbiddenException 403, UnauthorizedClientException 401, ThrottledClientException 429, ServiceFailureException 500, ServiceUnavailableException 503. UntagResource is modeled POST /tags?operation=untag-resource with success 204 and empty output. The TagList @length bound constrains a tag set a client SUBMITS (TagResource input, and the Tags member of the creates); the model nowhere states that an empty OUTPUT collection is represented by omitting the member. Recorded behavior: after the tag/untag roundtrip leaves the resource carrying no tags, AWS answers HTTP 200 with the member present and empty — {"Tags": []} — so a reader always finds the member and finds it iterable. No error code or message is in play on either side: both answer 200, and the divergence is entirely the presence of the output member.

Emulator: the second listing answers HTTP 200 with a body that has no Tags member at all. Through a generated SDK the member deserializes to absent, and the check fails at `tags_after = client.list_tags_for_resource(ResourceARN=arn)["Tags"]` with `KeyError: 'Tags'` (behavioral check chime-sdk-identity.tag-resource-lifecycle-roundtrip, verdict error). The omission is deliberate rather than accidental: the handler builds the tag vector and then constructs the output as `tags: (!tags.is_empty()).then_some(tags)`, justified in an adjacent comment that reads TagList's @length(min: 1) as forbidding an empty value on the way OUT as well as in. The crate's own end-to-end test pins that reading as a cross-handler rule — `an_empty_tag_set_is_reported_by_leaving_the_bounded_member_out` asserts `body.get("Tags") == None` for every untagged-resource row — so the test and the module/test prose that state the rule must be re-pinned to the recorded wire shape together with the expression.

Why: a client that reads the tag set of an untagged resource gets a missing/null collection instead of an empty one. Iterating it, taking its length, or feeding it into a tag diff or an idempotent "ensure exactly these tags" reconcile raises or takes the wrong branch, while the same code against real AWS sees [] and proceeds — which is exactly how this check breaks: the untag it just issued succeeded, but the verification read cannot be performed. It also makes "this resource has no tags" wire-indistinguishable from "the service did not report tags", so a caller cannot tell a fully-untagged resource from an unanswered field, and a completed tag removal looks unconfirmed.

Fix: the ListTagsForResource output serialization — the `Ok(ListTagsForResourceOutput { .. })` construction at the end of `handle`, which must emit the member whenever the resource resolves, carrying exactly the pairs the shared Chime tag directory holds for that ARN and a zero-length list when it holds none. The same reading of TagList's @length as an output-side prohibition is written up as a cross-handler rule in that file's module and test documentation, so correct the rule there rather than only the one expression. Leave the INPUT-side @length validation on TagResource and the creates unchanged: that bound is a real constraint on a submitted tag set.

Related open issue: 20261212T121510Z-chime-sdk-identity-listtagsforresource-omits-the-tags-member-for-a-resource.md describes the same handler behavior from the WIRE corpus (fixture chime-sdk-identity-tag-resource-lifecycle-roundtrip step task#5). This entry is the BEHAVIORAL grounding of it — the suite report did not mark the check as OWNED by that issue, so it is filed here with its check id so the behavioral replay key is not lost; a fixer closing one should re-replay both.

Traces: behavioral check chime-sdk-identity.tag-resource-lifecycle-roundtrip.

## Evidence
Behavioral check chime-sdk-identity.tag-resource-lifecycle-roundtrip (group: state), verdict error.

Sequence exercised: CreateAppInstance -> TagResource(ResourceARN=<app instance ARN>, Tags=[{Key: sim2real-env, Value: behavioral}]) -> ListTagsForResource (passes, one tag present) -> UntagResource(TagKeys=[sim2real-env]) -> ListTagsForResource.

Expected (AWS): HTTP 200, body {"Tags": []} — the Tags member present and holding a zero-length list, so the assertion that the removed key is absent from the returned set can be evaluated.
Actual (emulator): HTTP 200, body with NO Tags member. The client raises:
  File "check_chime_sdk_identity_tag_resource_lifecycle_roundtrip.py", line 34, in run
    tags_after = client.list_tags_for_resource(ResourceARN=arn)["Tags"]
  KeyError: 'Tags'

The fixed text of the divergence is the absence of the member, not any value: there is no status, error code or error message difference (200 vs 200). The variable parts of the correct body are the key/value pairs the tag directory holds for the requested ARN (none, here), not any literal from this run — the ARN, instance name and tag value are generated per run.

Emulator source of the behavior: services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/list_tags_for_resource.rs, line 200 — `tags: (!tags.is_empty()).then_some(tags)`, with the comment at lines 195-199 asserting that TagList's @length(min: 1) means an empty tag set must be reported by omitting the member. The crate test at lines 393-569, `an_empty_tag_set_is_reported_by_leaving_the_bounded_member_out`, asserts `body.get("Tags") == None` across eleven untagged-resource rows, pinning the diverging shape.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Point a chime-sdk-identity client at it in us-east-1 (identity-chime publishes no us-west-2 endpoint).
3. CreateAppInstance(Name=<any>, Metadata="", ClientRequestToken=<uuid>) and keep the returned AppInstanceArn.
4. TagResource(ResourceARN=<that ARN>, Tags=[{"Key": "sim2real-env", "Value": "behavioral"}]).
5. ListTagsForResource(ResourceARN=<that ARN>) — succeeds, reports the one tag.
6. UntagResource(ResourceARN=<that ARN>, TagKeys=["sim2real-env"]) — answers 204.
7. ListTagsForResource(ResourceARN=<that ARN>) again. Observe HTTP 200 with no Tags member; an SDK client reading response["Tags"] raises KeyError. AWS answers HTTP 200 with {"Tags": []}.
8. Equivalently: create any app instance / app-instance user / app-instance bot WITHOUT a Tags member and GET /tags?arn=<url-encoded ARN>; the member is absent there too.
9. Replay behavioral check chime-sdk-identity.tag-resource-lifecycle-roundtrip to see the same KeyError: 'Tags'.
