// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite whose rule the OWNING crate pins on the same
//! assembly.
//!
//! What it held: a key a write names is resolved in KMS before anything is stored, and the
//! write is refused when KMS's answer says the key could not serve its purpose — a key KMS
//! holds no record of for `Code$SourceKMSKeyArn` (`InvalidParameterValueException`, HTTP 400,
//! relaying KMS's own answer), and a key whose own encryption algorithms do not name the
//! default symmetric one for `KMSKeyArn` with environment variables to encrypt
//! (`ServiceException`, HTTP 500) — with nothing created either way.
//!
//! Its own header named the TABLE spanning that rule as the owning crate's
//! `services/service-com-amazonaws-lambda-awsgirapiservice/tests/all/function_kms_key_usability.rs`,
//! and claimed the ASSEMBLY — Lambda and KMS side by side over one engine — as what only it
//! reached. That crate's suite mounts the key service beside Lambda on one engine itself
//! (`tests/all/environment_variable_key_state.rs`'s `router_with_kms`) and drives every row
//! through `MultiServiceRouter::dispatch` exactly as this file did, over a superset of these
//! rows: every absent reference form, every key usage `CreateKey` mints, the variables each
//! key would have to encrypt, and the same rule on `UpdateFunctionCode` and
//! `UpdateFunctionConfiguration`. So nothing this suite asserted is unasserted now, and the
//! hop Lambda makes to ask about a key is driven there over the same seam.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget: a
//! second driving of a rule the owning crate pins over a wider table is the first thing to go.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change able to delete a file should delete it.
