Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.kinesisvideomedia#AWSAcuityInletService
Issue-Commit: a2a46e87fceb3a57a996473fb9c68ad3dd7326c9

# A continuation token this service never issued is answered as a dropped fragment (200 + AWS_KINESISVIDEO_ERROR_CODE 4000) or as an expired credential (401), because token recognition ignores the mint instant the token states

_Filed: 2026-12-13T11:20:55Z_
_Operation: GetMedia | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `a2a46e87fceb3a57a996473fb9c68ad3dd7326c9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

A continuation token's text is `kvm-<log id>-<cursor id>-<mint instant millis>` (`src/state/continuation_token.rs:84-89`). Three predicates decide what a presented token IS, and they do not agree on what counts as a token of this log:

* `MediaStream::held_cursor` requires the WHOLE text to be the one that cursor was handed out as — it compares the parsed `MintedCursor` (cursor id AND mint instant) against the record the log holds (`src/state.rs:324-329`).
* `MediaStream::minted_cursor_of_this_log` — which `minted_cursor_is_gone` and `minted_cursor_has_expired` recognise a token by — validates only the CURSOR ID range and never the mint instant (`src/state.rs:359-361`).

So a text whose log id and cursor id are genuine but whose mint-instant field is anything other than the instant that cursor was minted at is text this service never issued, yet it satisfies `minted_cursor_of_this_log`. The `GetMedia` CONTINUATION_TOKEN arm then classifies it as one of the two conditions reserved for a token this service DID mint:

1. mint-instant field still inside the window (e.g. the last digit changed): `continuation_token_has_expired` is false, `store.continuation(..)` is `None` (text mismatch), and `cursor_names_a_dropped_fragment` is TRUE — so the handler answers **HTTP 200 with a payload whose only content is `AWS_KINESISVIDEO_ERROR_CODE = "Requested fragment is not found" / AWS_KINESISVIDEO_ERROR_ID = 4000`** (`src/ops/get_media.rs:1357-1359`, `1453-1468`), i.e. it reports that a fragment of the stream has been dropped when every fragment the log ever held is still present.
2. mint-instant field set into the past (e.g. `kvm-1-3-0`): `minted_cursor_has_expired` is TRUE, so the handler answers **401 `NotAuthorizedException` "… or the token has expired"** (`src/ops/get_media.rs:1347-1348`) for a credential this service never issued and therefore never set a window for.

The crate states the answer such a text must get, and it is neither of those: `InvalidArgumentException` (400) carrying `UNDECODABLE_CONTINUATION_TOKEN_MESSAGE`, which the handler only reaches when `cursor_names_a_dropped_fragment` is also false (`src/ops/get_media.rs:1360-1362`).

## Evidence

The crate's rule for a token it did not mint — services/service-com-amazonaws-kinesisvideomedia-awsacuityinletservice/src/ops/get_media.rs:231-239:
    /// The message a `StartSelector$ContinuationToken` this service never issued is refused
    /// with: the one fixed sentence Kinesis Video Streams states when it cannot DECODE the
    /// token a request presented.
    ///
    /// A continuation token is an opaque value the service itself mints and encodes, so a token
    /// it did not mint is a token it cannot decode, whatever text it carries.
    pub const UNDECODABLE_CONTINUATION_TOKEN_MESSAGE: &str = "Illegal embedded sign character";

The STRICT reading, which the resolution path uses — src/state.rs:318-329:
    /// The cursor this log holds that `token` is the text of, or `None` when it holds none.
    ///
    /// The text has to be that cursor's OWN: a token naming a cursor id this log holds while
    /// stating another mint instant is not the text that cursor was handed out as, so it names
    /// no cursor here
    fn held_cursor(&self, token: &str) -> Option<&HeldCursor> {
        let cursor = self.minted_cursor_of_this_log(token)?;
        self.cursors
            .get(&cursor.cursor_id)
            .filter(|held| held.minted == cursor)
    }

The LOOSE reading used to classify the same text — src/state.rs:353-361 (doc claims it tells a cursor of its own "from text that was never minted here", code filters on the id alone):
    /// What `token` says about itself, when it is a cursor id THIS log has handed out.
    /// … so a live log can tell a cursor of its own from text that was
    /// never minted here
    fn minted_cursor_of_this_log(&self, token: &str) -> Option<MintedCursor> {
        minted_cursor(token, self.id)
            .filter(|cursor| (1..self.next_cursor_id).contains(&cursor.cursor_id))
    }

and the two predicates built on it — src/state.rs:331-337 and 340-350:
    /// Whether `token` is a cursor THIS log handed out that it no longer holds — … — as
    /// against text no cursor of this log was ever minted under, which names nothing at all.
    fn minted_cursor_is_gone(&self, token: &str) -> bool {
        self.minted_cursor_of_this_log(token).is_some() && self.held_cursor(token).is_none()
    }
    /// Whether `token` is a cursor THIS log handed out whose window has closed by `now`
    fn minted_cursor_has_expired(&self, token: &str, now: SystemTime) -> bool {
        self.minted_cursor_of_this_log(token)
            .is_some_and(|cursor| !cursor.is_live_at(now))
    }
(`minted_cursor_is_gone` is true for exactly the texts `held_cursor`'s own doc says "name no cursor here", so "text no cursor of this log was ever minted under" is reported as a cursor of this log whose fragment has gone.)

The handler arm that consumes them — src/ops/get_media.rs:1340-1362:
                "CONTINUATION_TOKEN" => {
                    let token = selector.continuation_token.as_deref().unwrap_or_default();
                    if store.continuation_token_has_expired(token, &stream.arn, now) {
                        return Err(expired_continuation_token());
                    }
                    match store.continuation(token, &stream.arn) {
                        Some(index) => SessionStart::At(index),
                        None if store.cursor_names_a_dropped_fragment(token, &stream.arn) => {
                            SessionStart::Stopped(REQUESTED_FRAGMENT_NOT_FOUND)
                        }
                        None => return Err(invalid_argument(UNDECODABLE_CONTINUATION_TOKEN_MESSAGE)),
                    }
                }

Test coverage: the unit test that pins which texts name no cursor, src/state/continuation_token.rs:264-281, walks "another log's token", "no mint instant", "a negative mint instant", zero-padded fields, an empty field, "a further field", another prefix and arbitrary text — every row fails to PARSE as a `MintedCursor`. No row presents a parseable token with a genuine cursor id and a different mint instant, which is the case `minted_cursor_of_this_log` admits. The end-to-end refusal table, tests/all/get_media.rs:1035-1058, covers only "a continuation token this service never minted" (`"not-a-token-we-minted"`, which fails the prefix) and "a continuation token minted for another stream" (another log id) — both 400 `InvalidArgumentException`; nothing presents a token of this log with an altered mint instant.

## Steps to Reproduce

1. CreateStream(StreamName="probe", DataRetentionInHours=1) on the Kinesis Video control plane, then GetDataEndpoint(APIName=PUT_MEDIA) and GetDataEndpoint(APIName=GET_MEDIA) for it.
2. POST /putMedia at the ingest address with one Cluster, so the stream's media log holds fragment number 1 and the log is created with id >= 1.
3. POST /getMedia at the read address with {"StreamName":"probe","StartSelector":{"StartSelectorType":"EARLIEST"}} and read AWS_KINESISVIDEO_CONTINUATION_TOKEN out of the chunk's Tags element: it reads `kvm-<log id>-<cursor id>-<mint instant millis>`.
4. Present the same token with only the LAST field changed by one millisecond (still inside the 300 s window), as StartSelector={"StartSelectorType":"CONTINUATION_TOKEN","ContinuationToken":"kvm-<log id>-<cursor id>-<mint instant + 1>"}. Observe HTTP 200 whose payload is a single Tags element carrying AWS_KINESISVIDEO_ERROR_CODE "Requested fragment is not found" / AWS_KINESISVIDEO_ERROR_ID 4000, although no fragment of the stream has been dropped — expected: 400 InvalidArgumentException with UNDECODABLE_CONTINUATION_TOKEN_MESSAGE ("Illegal embedded sign character"), the answer src/ops/get_media.rs:231-239 states for a token this service never issued.
5. Present the same token with the last field set to "0" ("kvm-<log id>-<cursor id>-0"). Observe HTTP 401 NotAuthorizedException "The caller is not authorized to perform an operation on the given stream, or the token has expired." for a credential this service never minted and never opened a window for — again instead of the 400 InvalidArgumentException the crate states for undecodable text.
