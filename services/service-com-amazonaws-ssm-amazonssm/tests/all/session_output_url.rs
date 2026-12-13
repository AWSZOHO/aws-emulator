// SPDX-License-Identifier: CC0-1.0

//! Where a Session Manager session's output goes, as every report of a session carries it.
//!
//! RULE under test: **a session a read reports always carries the modelled `OutputUrl`
//! structure — on an active session and on one in history alike — rather than leaving the
//! member out, so a client reading where a session's output is finds the structure on every
//! session; its own two members are the ones the model documents as reserved for future use,
//! and nothing fills them.**
//!
//! The rows differ along what the rule generalises over: which set the session is reported in
//! (`Active` and `History`) and whether the start named a session document, which is what
//! would state an output location if anything did.
//!
//! Every call goes through the wire a client uses, and the managed node the sessions connect to
//! is one an Amazon EC2 launch registered — the helpers of the suites that own that setup
//! ([`crate::ec2_managed_node_registration`], [`crate::session_manager_sessions`]) are driven
//! rather than copied.

use serde_json::{json, Value};

use crate::ec2_managed_node_registration::{
    create_profile, emulator, image_id, AL2023_PARAMETER,
};
use crate::parameter_store::{call_in_region, REGION};
use crate::session_manager_sessions::{
    create_session_document, registered_node, registering_profile, session_in, start_session,
    SESSION_DOCUMENT,
};

/// The `OutputUrl` every reported session carries: the structure itself, holding neither URL,
/// because nothing stated where this session's output goes and the model reserves both members.
fn empty_output_url() -> Value {
    json!({})
}

/// RULE: every reported session carries the `OutputUrl` structure, in either set it is
/// reported in.
#[tokio::test]
async fn every_reported_session_carries_the_output_url_structure() {
    let router = emulator();
    create_profile(&router, &registering_profile()).await;
    let image = image_id(&router, AL2023_PARAMETER).await;
    create_session_document(&router).await;
    let node = registered_node(&router, "a registered node", &image, &registering_profile()).await;

    // (case, the document the start names)
    let rows: [(&str, Option<&str>); 2] = [
        ("a start that names no document", None),
        (
            "a start that names the account's own session document",
            Some(SESSION_DOCUMENT),
        ),
    ];

    for (case, document) in rows {
        let mut request = json!({"Target": node});
        if let Some(document) = document {
            request["DocumentName"] = json!(document);
        }
        let (status, body) = start_session(&router, REGION, &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: StartSession must be served, got {status} with {body}"
        );
        let session_id = body["SessionId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a start reports a SessionId, got {body}"))
            .to_string();

        // Reported while the session is still usable…
        let active = session_in(&router, REGION, "Active", &session_id)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: expected {session_id} in the Active set"));
        assert_eq!(
            active["OutputUrl"],
            empty_output_url(),
            "case {case:?}: expected the active session to carry the OutputUrl structure, got \
             {active}"
        );

        // … and reported the same way once it has ended, which is the other set a session is
        // reported in.
        let (status, ended) = call_in_region(
            &router,
            REGION,
            "TerminateSession",
            &json!({"SessionId": session_id}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: TerminateSession must be served, got {status} with {ended}"
        );
        let history = session_in(&router, REGION, "History", &session_id)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: expected {session_id} in the History set"));
        assert_eq!(
            history["OutputUrl"],
            empty_output_url(),
            "case {case:?}: expected the ended session to carry the OutputUrl structure, got \
             {history}"
        );
    }
}
