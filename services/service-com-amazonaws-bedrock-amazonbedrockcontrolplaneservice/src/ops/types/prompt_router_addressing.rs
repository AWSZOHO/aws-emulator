// SPDX-License-Identifier: CC0-1.0

//! What the `promptRouterArn` members that ADDRESS a prompt router admit, and the member
//! schema the operations carrying one are written with.
//!
//! WHY THIS MODULE EXISTS. This model spells a prompt router's ARN in TWO places, with two
//! resource types:
//!
//! * `PromptRouterArn` —
//!   `^arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:default-prompt-router/[a-zA-Z0-9-:.]+$`
//!   (`smithy_query(query="shape",shape="PromptRouterArn")`) — the routers Amazon Bedrock
//!   publishes itself, whose ids are the `<provider>.<family>:<n>` form no caller can mint;
//! * `TaggableResourcesArn` — `…:(…|prompt-router|…)/[a-z0-9]{12}$`
//!   (`smithy_query(query="operation",operation="TagResource")`) — a prompt router that is a
//!   RESOURCE OF THE ACCOUNT, which is what `CreatePromptRouter` mints (the operation takes
//!   `tags`, so the router it creates is taggable under that spelling).
//!
//! A created router is therefore published under `prompt-router/<id>`
//! ([`crate::state::prompt_router_arn`]), and the members that address a router — the
//! `@httpLabel` of `GetPromptRouter` and of `DeletePromptRouter` — have to admit it: holding
//! those labels to `PromptRouterArn`'s pattern alone would refuse the ARN this service hands
//! back from the create, leaving a router that cannot be read or deleted. The derive takes a
//! member's constraints off the model's target shape and so would do exactly that, which is
//! why the two input shapes are written out with [`PROMPT_ROUTER_ARN_LABEL_TRAITS`] instead.
//!
//! WHAT IS KEPT. The `@length(1..2048)` of `PromptRouterArn` and the `@pattern`, widened by
//! nothing but the resource type the same model spells for the same family: the partition,
//! the service, the region and the account fields are the model's, so an ARN of another
//! service, another account form or no ARN at all is refused exactly as before.

use ::aws_smithy_schema::TraitMap;
use ::aws_smithy_schema_server::constraints::{LengthTrait, PatternTrait};
use ::std::sync::LazyLock;

/// The `@pattern` a member that ADDRESSES a prompt router admits: `PromptRouterArn`'s own
/// expression with the resource type widened to the two this model spells for the family —
/// `default-prompt-router/<published id>` and `prompt-router/<minted id>`.
pub const PROMPT_ROUTER_ARN_PATTERN: &str = "^arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:(default-)?prompt-router/[a-zA-Z0-9-:.]+$";

/// `PromptRouterArn`'s `@length`, unchanged.
const PROMPT_ROUTER_ARN_LENGTH: (i64, i64) = (1, 2048);

/// The constraint traits a `promptRouterArn` path label carries.
#[allow(non_upper_case_globals)]
pub static PROMPT_ROUTER_ARN_LABEL_TRAITS: LazyLock<TraitMap> = LazyLock::new(|| {
    let mut traits = TraitMap::new();
    traits.insert(::std::boxed::Box::new(LengthTrait::new(
        Some(PROMPT_ROUTER_ARN_LENGTH.0),
        Some(PROMPT_ROUTER_ARN_LENGTH.1),
    )));
    traits.insert(::std::boxed::Box::new(PatternTrait::new(
        PROMPT_ROUTER_ARN_PATTERN,
    )));
    traits
});
