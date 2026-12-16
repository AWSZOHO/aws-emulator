Issue-Severity: LOW
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.pinpointsmsvoice#PinpointSMSVoice
Issue-Commit: ddde07d42602ce6130d821dd660caa5fc127c1a4

# ListConfigurationSets mints its NextToken with the stored configuration-set name in the clear, where the page-token module it uses states a name cursor must be sealed

_Filed: 2026-12-12T05:20:43Z_
_Operation: ListConfigurationSets | Class: pagination_

> _Note: this issue was identified against the code base at commit `ddde07d42602ce6130d821dd660caa5fc127c1a4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The cursor a `ListConfigurationSets` page token resumes at IS the name of a stored record: `encode_token` is called with `page.last()`, the last configuration-set name of the page just served, and the cursor is handed to `PageTokenKey::mint`, which only AUTHENTICATES the cursor and carries it in the clear. The token is then rendered hex, so any holder of the token can `hex::decode` it, skip the 32 authenticator bytes and read the cursor — `pinpointsmsvoice:configuration-sets:4:<region digest>:<stored configuration set name>` — straight off the wire.

The page-token module this handler already depends on (`service_common::page_tokens`, reached through `crate::state::PageTokenKey`) states the rule for exactly this case and ships the operation for it: `PageTokenKey::seal` / `sealed_page_token` exist because a cursor spelled as a STORED NAME must not travel readable, while `mint` is "all a continuation token needs where the position is a number or an instant". This listing's position is a stored name, so it is the case the module says must be sealed, yet the handler uses the mint path.

Nothing in this crate states a reason for the clear cursor: the only justification `encode_token` records is about the RENDERING (hex rather than base64, because `+` would arrive as a space in a query string), which is orthogonal to whether the cursor is sealed, and no test pins the token's internal layout — `tests/all/next_token_authentication.rs` only pins that an unminted/altered token is refused and that an issued one resumes.

## Evidence

The rule, in the module this handler uses — services/common/src/page_tokens.rs:108-118 (`PageTokenKey::seal`):
    "[`Self::mint`] authenticates a cursor that travels in the clear, which is all a continuation token needs where the position is a number or an instant. Where the position is the NAME of a stored record, a token that carries it in the clear discloses stored content to everyone who sees a paging cursor — a client log, a request trace — so the cursor is sealed instead"
and services/common/src/page_tokens.rs:175-182:
    "/// The `NextToken` a listing hands back to resume at a cursor it must not DISCLOSE, ... nothing of the record the position names can be read out of it — so a cursor spelled as a stored name still puts no stored name on the wire.
    pub fn sealed_page_token(key: &PageTokenKey, cursor: &str) -> String { ::aws_smithy_types::base64::encode(key.seal(cursor)) }"

The handler, whose cursor IS a stored name — services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/ops/list_configuration_sets.rs:278-285:
    "let page: Vec<String> = remaining.by_ref().take(page_size).cloned().collect();
     ...
     let next_token = match (more, page.last()) {
         (true, Some(last)) => Some(encode_token(&token_key, &region, last)),"
and src/ops/list_configuration_sets.rs:357-359 / 379-384:
    "fn encode_token(key: &crate::state::PageTokenKey, region: &str, after: &str) -> String { hex::encode(key.mint(&cursor_scope(region, after))) }"
    "fn cursor_scope(region: &str, after: &str) -> String { format!(\"{TOKEN_SCOPE}{}:{after}\", ::service_common::page_tokens::scope_digest(region)) }"
so the stored name `after` is the tail of the minted, hex-rendered bytes.

The handler's own note that the cursor travels in the clear — src/ops/list_configuration_sets.rs:343-352: "The cursor travels inside the token — [`TOKEN_SCOPE`], the stand-in for the region the listing was of ([`cursor_scope`]), and then the exclusive-start name, which is enough to resume ... behind the authenticator this store's `key` puts over it."

Test coverage: tests/all/next_token_authentication.rs:248-296 (`a_next_token_this_store_did_not_issue_is_refused`) and :391-435 (`the_tokens_a_store_issues_walk_the_whole_collection`) pin refusal and resumption only — neither asserts the token's internal bytes, so neither pins the clear cursor.

## Steps to Reproduce

1. Create more than one configuration set (POST /v1/sms-voice/configuration-sets) in an entitled store, as tests/all/next_token_authentication.rs's harness does.
2. Call GET /v1/sms-voice/configuration-sets?PageSize=1 and take the `NextToken` from the response body.
3. Run `hex::decode(next_token)` and drop the first `service_common::page_tokens::AUTHENTICATOR_BYTES` (32) bytes: the remaining bytes are UTF-8 and read `pinpointsmsvoice:configuration-sets:4:<64 hex digest>:<name of the stored configuration set the page ended on>`.
4. Compare with services/common/src/page_tokens.rs:175-182, which states a cursor spelled as a stored name is handed back sealed so that "nothing of the record the position names can be read out of it".
