// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of ONE rule, whose rows its siblings carry.
//!
//! What it held: a CloudFormation stack declaring the rest of the `AWS::BedrockAgentCore::*`
//! estate, reaching `CREATE_COMPLETE` and publishing, for each declared resource, an identifier
//! the AgentCore control plane's own read resolves.
//!
//! That rule — a stack creates each declared resource through the OWNING service's create, so
//! the identity it publishes is the one that service minted and resolves in it — is pinned by
//! the two siblings this suite named itself: `cloudformation_agentcore_estate_identities`, whose
//! rows span the resource family, whether the ARN nests the resource under another, whether the
//! declaration names it, both template spellings and `Ref` beside each published attribute, and
//! which also holds that such an estate deploys and reads back rather than rolling back; and
//! `cloudformation_provisions_agentcore_resources`, which holds it for the runtime, the memory,
//! the gateway and its targets.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a binary that does not link blocks every release, and a second driving
//! of a rule a sibling pins over a wider table is the first thing to go.
