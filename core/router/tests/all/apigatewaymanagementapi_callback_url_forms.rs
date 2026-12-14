// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: every rule it read is pinned by the three siblings
//! named below, which drive it over supersets of its own rows.
//!
//! It read the FORMS of a `@connections` callback URL — that a request is served only where
//! the host and the whole invoke path in front of the modelled `/@connections/{ConnectionId}`
//! binding resolve to a stage some api has DEPLOYED, and that every other addressing is
//! refused `403 ForbiddenException` with the fixed sentence before the `ConnectionId` is read
//! and before the registry is consulted. Where each of its rows now lives:
//!
//! * the host forms and the whole path form, custom domains and base paths included, are
//!   [`super::apigatewaymanagementapi_callback_url_invoke_path`], whose rows cross five host
//!   forms with the path that names the stage, a path one segment under it, a nested path and
//!   no path at all — the stageless and bare-separator addressings among them;
//! * that the endpoint is judged BEFORE the id's own form and before the registry, so no id
//!   changes the answer and a refused call leaves the connection untouched, is
//!   [`super::apigatewaymanagementapi_connections_decision_order`], which walks the whole
//!   fixed sequence of decisions over all three operations;
//! * the undeployed stage, and the `400 BadRequestException` naming a value nothing could have
//!   minted beside the memberless `410 GoneException` for an id of the issued form the
//!   registry holds nothing for, are
//!   [`super::apigatewaymanagementapi_minted_connection_endpoint`], which drives them from a
//!   connection an RFC 6455 handshake really minted.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
