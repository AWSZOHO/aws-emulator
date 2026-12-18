// SPDX-License-Identifier: CC0-1.0

//! The recording destination a browser is CONFIGURED with, as the plane that RUNS its
//! sessions reads it.
//!
//! `CreateBrowser` carries a `recording` configuration: "when enabled, browser sessions are
//! recorded and stored in the specified Amazon S3 location" (`smithy_query
//! operation=CreateBrowser`), and `s3Location` is "the Amazon S3 location where browser
//! recordings are stored" (`smithy_query shape=RecordingConfig`). The browser is THIS
//! service's resource, so the destination lives on its record here; the sessions, though,
//! are the AgentCore DATA plane's, and it is that plane that has a recording to deliver
//! when a session ends.
//!
//! So this is the ONE reading of that destination, stated by the component that OWNS the
//! browser: which bucket and prefix a browser's recordings go under, and the execution role
//! they are delivered as — "the IAM role that provides permissions for the browser to
//! access Amazon Web Services services" (`smithy_query operation=CreateBrowser`). A browser
//! whose recording is not enabled, or that names no destination at all, has none, so there
//! is nothing for the other plane to deliver.
//!
//! Nothing of the wire is handed across: the answer is the three values, so the data plane
//! names no shape of this service's model.
//!
//! LOCK ORDER: this takes THIS service's store and nothing else, and holds it across no
//! await, so a reader may take its own store first and this one after.
//!
//! Re-exported from [`crate::state`], so a handler names `crate::state::…` for it exactly
//! as it does for the browser record it is about.

/// Where one browser's session recordings are delivered, and under which role.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserRecordingDestination {
    /// `S3Location$bucket` of the browser's `recording` configuration: "the name of the
    /// Amazon S3 bucket".
    pub bucket: String,
    /// `S3Location$prefix`: "the prefix for objects in the Amazon S3 bucket. This prefix is
    /// added to the object keys to organize the data."
    pub prefix: String,
    /// `CreateBrowserRequest$executionRoleArn`, the role the browser accesses other
    /// services as — and so the role a recording is delivered under. `None` for a browser
    /// created without one, which names no principal for the delivery to be decided for.
    pub execution_role_arn: Option<String>,
}

/// The recording destination the browser `browser_identifier` is configured with, or `None`
/// when it has none: a browser this emulator does not hold, one whose recording is not
/// enabled, and one whose recording configuration names no Amazon S3 location.
///
/// Call it with no other store guard held across an await: it takes this service's store and
/// releases it before returning.
#[must_use]
pub fn browser_recording_destination<Eng: Send + Sync + 'static>(
    engine: &Eng,
    browser_identifier: &str,
) -> Option<BrowserRecordingDestination> {
    let state = super::service_state(engine)?;
    let store = state.lock();
    let browser = store.browsers.get(browser_identifier)?;
    let recording = browser.recording.as_ref()?;
    if !recording.enabled {
        // "Indicates whether recording is enabled for the browser. When set to true, browser
        // sessions are recorded" (`smithy_query shape=RecordingConfig`): a browser that did
        // not enable it records nothing, whatever destination it names.
        return None;
    }
    let location = recording.s3_location.as_ref()?;
    Some(BrowserRecordingDestination {
        bucket: location.bucket.clone(),
        prefix: location.prefix.clone(),
        execution_role_arn: browser.execution_role_arn.clone(),
    })
}
