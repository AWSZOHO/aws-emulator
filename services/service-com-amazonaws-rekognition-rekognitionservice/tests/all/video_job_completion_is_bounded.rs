// SPDX-License-Identifier: CC0-1.0

//! That a stored-video analysis job reaches its terminal status within a BOUNDED span of the
//! start, whatever the measurement started with it does — and what a poller of
//! `GetFaceDetection` is then served, end to end over the wire (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: RekognitionService.StartFaceDetection` / `.GetFaceDetection`), dispatched
//! through the same [`MultiServiceRouter`] the production emulator mounts, with this service and
//! the emulator's own Amazon S3 on ONE engine.
//!
//! THE RULE UNDER TEST: an asynchronous stored-video analysis leaves `IN_PROGRESS` within a
//! bounded time — "you start face detection by calling StartFaceDetection which returns a job
//! identifier (JobId) … To get the results of the face detection operation, first check that the
//! status value published to the Amazon SNS topic is SUCCEEDED" — so a client that follows the
//! documented poll loop always reaches a terminal status. The emulator's job therefore waits for
//! the measurement its own start began only for a bounded span
//! ([`MAX_ANALYSIS_WAIT`]): past it the clock finishes the job whatever that measurement is
//! doing, with the answer a measurement that did not complete has — nothing measured — and the
//! slot of the concurrency ceiling the job held is released with it.
//!
//! The first test drives that bound at instants the job record is HANDED, so it is decided by
//! arithmetic and never by how fast the host runs; its rows differ along how far past the wait
//! the job is read and along how many jobs are stuck at once (one, and as many as may run).
//! The second drives a whole poll loop over clips of the SHAPE a client really stores — a
//! three-second clip whose pictures run thirty times a second, and a shorter one whose pictures
//! run slower than one a second — so what the job reports is a measurement of a clip whose
//! sampled frames are reached across many coded pictures.
//!
//! WHEN a landed analysis finishes its job, and the pagination of a finished one, are
//! `video_job_analysis_completion`'s subject; what a face analysis measures of a clip's pictures
//! is `video_measured_face_detection`'s. The clip encoder, the staged bucket, the start and the
//! polled read all come from those suites rather than being set up again here. Nothing below
//! asserts on elapsed time: the terminal status is waited for as a CONDITION under a deadline
//! generous enough that a loaded host still reaches it.

use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_rekognition_rekognitionservice::state::video_jobs::{
    JobStatus, Measured, VideoJob, VideoJobs, COMPLETION_SPAN, MAX_ANALYSIS_WAIT,
    MAX_CONCURRENT_JOBS,
};
use service_com_amazonaws_rekognition_rekognitionservice::state::video_media::{
    measured_bytes, Measurement,
};
use service_com_amazonaws_rekognition_rekognitionservice::state::video_source::VideoLocation;
use smithy_server_runtime::MultiServiceRouter;

// The router harness with the object store mounted, the dispatch helpers, the drawn portrait,
// the one clip encoder and the fixed instant the clock arithmetic is driven from come from the
// suites that already own them.
use crate::face_collections::{call, Reply};
use crate::face_detection::{harness_with_object_store, s3, DrawnFace, Portrait};
use crate::video_job_analysis_completion::an_instant;
use crate::video_measured_face_detection::{encoded_clip, fixture_clip, get_faces};

/// The analysis whose jobs this suite starts and reports.
const ANALYSIS: &str = "StartFaceDetection";

/// The bucket the clips of this suite live in.
const BUCKET: &str = "rekognition-bounded-completion-videos";

/// How long a job is given to reach its terminal status, and how often it is looked at while it
/// has not. The deadline is generous — far beyond the spans this service owes a job — because
/// what is waited for is the CONDITION and not an elapsed time.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// One clip this suite stores: what the row is, where it is staged, and the pictures it carries.
#[derive(Debug, Clone, Copy)]
struct Clip {
    case: &'static str,
    key: &'static str,
    width: u32,
    height: u32,
    /// How many coded pictures it carries, and how many of them one second shows.
    frames: u32,
    rate: u32,
}

impl Clip {
    /// The span the clip covers, in milliseconds: its pictures over the rate they run at.
    fn duration_millis(&self) -> i64 {
        i64::from(self.frames) * 1000 / i64::from(self.rate)
    }

    /// The picture every frame of this clip shows: the drawn portrait the still-image suites
    /// submit, on this clip's own canvas, so a face reported for a frame is the face the test
    /// drew.
    fn portrait(&self) -> Portrait {
        let eyes_y = 0.41 * self.height as f32;
        let span = 0.26 * self.height as f32;
        Portrait::one_face()
            .with_size(self.width, self.height)
            .with_faces(vec![DrawnFace::new(
                self.width as f32 / 2.0,
                eyes_y,
                span,
            )])
    }

    /// The clip as an MP4 file, encoded by the suites' one clip encoder.
    fn encoded(&self) -> Vec<u8> {
        encoded_clip(&self.portrait(), self.frames, self.rate)
    }
}

/// The clips a job of this suite runs on. They differ along the shape of the media a client
/// stores: how long it runs, how many coded pictures that length is carried in, and so how many
/// pictures the analysis decodes on its way to each frame it samples (one picture a second of the
/// media, the sampling interval `crate::state::video_media` measures a stored video at).
fn clips() -> [Clip; 2] {
    [
        Clip {
            case: "a three-second clip whose pictures run thirty times a second",
            key: "bounded/thirty-a-second.mp4",
            width: 320,
            height: 180,
            frames: 90,
            rate: 30,
        },
        Clip {
            case: "a clip whose pictures run slower than one a second",
            key: "bounded/slower-than-a-second.mp4",
            width: 320,
            height: 240,
            frames: 4,
            rate: 2,
        },
    ]
}

/// One job record of this analysis, started at `started_at` on `key`, with the analysis it was
/// started for still running.
fn running_job(job_id: &str, key: &str, started_at: SystemTime) -> VideoJob {
    let mut job = VideoJob::new(
        job_id.to_string(),
        ANALYSIS,
        VideoLocation {
            bucket: BUCKET.to_string(),
            name: key.to_string(),
            version: None,
        },
        started_at,
    );
    job.measured = Measured::Running;
    job
}

/// The emulator with every clip of [`clips`] staged in [`BUCKET`].
async fn seeded() -> MultiServiceRouter {
    let router = harness_with_object_store();
    assert_eq!(
        s3(&router, &format!("/{BUCKET}"), &[]).await,
        200,
        "the video bucket must be created first"
    );
    for clip in clips() {
        assert_eq!(
            s3(&router, &format!("/{BUCKET}/{}", clip.key), &clip.encoded()).await,
            200,
            "case {:?}: the fixture clip must be stored",
            clip.case
        );
    }
    router
}

/// Start a face analysis on the clip at `key`, and answer the `JobId` it minted.
async fn start_on(router: &MultiServiceRouter, case: &str, key: &str) -> String {
    let reply = call(
        router,
        ANALYSIS,
        json!({ "Video": { "S3Object": { "Bucket": BUCKET, "Name": key } } }),
    )
    .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: the start must be carried out, got {} with {:?}",
        reply.status, reply.body
    );
    reply.string("JobId").unwrap_or_else(|| {
        panic!("case {case:?}: a start answers with a JobId, got {:?}", reply.body)
    })
}

/// Poll the job until it reports a TERMINAL status, whichever one that is, or until
/// [`SETTLE_DEADLINE`] has passed without it doing so.
async fn polled_to_a_terminal_status(
    router: &MultiServiceRouter,
    case: &str,
    job_id: &str,
) -> Reply {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let reply = get_faces(router, job_id, json!({})).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: reading a job this service started must answer, got {} with {:?}",
            reply.status, reply.body
        );
        let status = reply.string("JobStatus");
        match status.as_deref() {
            // "The current status of the face detection job" is one of the modelled
            // `VideoJobStatus` values; a poller stops at either terminal one.
            Some("SUCCEEDED") | Some("FAILED") => return reply,
            Some("IN_PROGRESS") => {}
            other => panic!(
                "case {case:?}: expected a modelled VideoJobStatus, got {other:?} in {:?}",
                reply.body
            ),
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: a job must reach a terminal status, last answer {:?}",
            reply.body
        );
        // The poll waits for the CONDITION; the interval is only how often it looks again.
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: a job waits for the analysis started with it only for a bounded span — past it the clock
/// finishes the job as one that measured nothing, a measurement that lands later can no longer
/// change what it reports, and the slot of the concurrency ceiling it held is released.
#[tokio::test]
async fn an_analysis_that_never_lands_still_finishes_its_job_within_a_bounded_span() {
    let started_at = an_instant();
    // A real measurement of a fixture clip: what a late landing would carry if it were allowed to
    // replace the answer a finished job already served.
    let measured = measured_bytes(&fixture_clip(), &Measurement::Faces)
        .expect("the fixture clip is media this process measures");
    assert!(
        !measured.frames.is_empty(),
        "the late landing must carry frames for the stability row to mean anything"
    );

    // How far past the span a job waits for its analysis the job is read, and how many jobs are
    // stuck on an analysis that never lands at that instant.
    let overdue_by = [
        ("the instant the wait runs out", Duration::ZERO),
        ("a second later", Duration::from_secs(1)),
        ("an hour later", Duration::from_secs(3_600)),
    ];
    let counts = [("one job", 1usize), ("as many jobs as may run", MAX_CONCURRENT_JOBS)];

    for (how_many, count) in counts {
        for (when, past) in overdue_by {
            let case = format!("{how_many} whose analysis never lands, read {when}");
            let mut jobs = VideoJobs::default();
            let ids: Vec<String> = (0..count).map(|index| format!("job-{index}")).collect();
            for job_id in &ids {
                jobs.record(running_job(job_id, clips()[0].key, started_at));
            }

            // While it is still owed the wait, the job is running — and so is the slot it holds.
            let due = started_at + COMPLETION_SPAN;
            for job_id in &ids {
                let status = jobs
                    .get(job_id)
                    .map(|job| job.status_at(due))
                    .expect("the recorded job is the one its identifier names");
                assert_eq!(
                    status,
                    JobStatus::InProgress,
                    "case {case:?}: a job inside the span its analysis is waited for is still \
                     running, got {status:?}"
                );
            }
            assert_eq!(
                jobs.running_at(due),
                count,
                "case {case:?}: every job whose analysis is still running is running, got {}",
                jobs.running_at(due)
            );
            assert_eq!(
                jobs.at_concurrency_limit(due),
                count >= MAX_CONCURRENT_JOBS,
                "case {case:?}: {count} running job(s) against a ceiling of \
                 {MAX_CONCURRENT_JOBS}, got {}",
                jobs.at_concurrency_limit(due)
            );

            // Past the wait, the clock finishes the job whatever its analysis is doing.
            let now = started_at + MAX_ANALYSIS_WAIT + past;
            jobs.settle_due(now);
            for job_id in &ids {
                let job = jobs
                    .get(job_id)
                    .expect("the job is still the one its identifier names");
                assert_eq!(
                    job.status_at(now),
                    JobStatus::Succeeded,
                    "case {case:?}: the job must be finished, got {:?}",
                    job.status_at(now)
                );
                assert_eq!(
                    job.status_at(now).modeled(),
                    "SUCCEEDED",
                    "case {case:?}: expected the modelled value \"SUCCEEDED\", got {:?}",
                    job.status_at(now).modeled()
                );
                assert!(
                    job.media().is_none(),
                    "case {case:?}: a job whose analysis never landed measured nothing, got {:?}",
                    job.media().map(|media| media.frames.len())
                );
            }
            assert_eq!(
                jobs.running_at(now),
                0,
                "case {case:?}: no job whose analysis is out of time is still running, got {}",
                jobs.running_at(now)
            );
            assert!(
                !jobs.at_concurrency_limit(now),
                "case {case:?}: the slots those jobs held must be released"
            );

            // Reporting a finished job is a READ: a measurement that lands after the job fell due
            // cannot change what the caller who read it first was served.
            for job_id in &ids {
                jobs.landed(job_id, Some(measured.clone()));
                assert!(
                    jobs.get(job_id).is_some_and(|job| job.media().is_none()),
                    "case {case:?}: a late landing must leave the answer alone, got {:?}",
                    jobs.get(job_id)
                        .and_then(|job| job.media().map(|media| media.frames.len()))
                );
            }
        }
    }
}

/// RULE: the ceiling on concurrently running jobs bounds the analyses EXECUTING as well as the
/// jobs reported running, so finishing a job whose analysis never landed does not let an
/// unbounded number of measurements be in flight: the slot stays taken until the analysis itself
/// ends.
#[tokio::test]
async fn an_executing_analysis_holds_its_slot_of_the_ceiling_until_it_ends() {
    let started_at = an_instant();
    let now = started_at + MAX_ANALYSIS_WAIT;
    let mut jobs = VideoJobs::default();
    assert_eq!(
        jobs.measuring(),
        0,
        "case \"an empty store\": nothing is executing, got {}",
        jobs.measuring()
    );

    // As many analyses as may run at once, each started with a job whose measurement never
    // lands, read at the instant that wait runs out: every job is finished, none is running,
    // and the measurements are still executing.
    for index in 0..MAX_CONCURRENT_JOBS {
        jobs.record(running_job(&format!("job-{index}"), clips()[0].key, started_at));
        jobs.began_measuring();
    }
    jobs.settle_due(now);
    assert_eq!(
        jobs.running_at(now),
        0,
        "case \"every analysis still executing\": the clock finished every job, got {} running",
        jobs.running_at(now)
    );
    assert_eq!(
        jobs.measuring(),
        MAX_CONCURRENT_JOBS,
        "case \"every analysis still executing\": {MAX_CONCURRENT_JOBS} analyses are in flight, \
         got {}",
        jobs.measuring()
    );
    assert!(
        jobs.at_concurrency_limit(now),
        "case \"every analysis still executing\": a start would be one measurement too many"
    );

    // One analysis ends: its slot, and only its slot, is released.
    jobs.finished_measuring();
    assert_eq!(
        jobs.measuring(),
        MAX_CONCURRENT_JOBS - 1,
        "case \"one analysis ended\": one slot is released, got {}",
        jobs.measuring()
    );
    assert!(
        !jobs.at_concurrency_limit(now),
        "case \"one analysis ended\": the released slot admits one start"
    );

    // An analysis that ends twice releases one slot, and a store that never began one has none
    // to release: the count cannot run below nothing.
    for _ in 0..=MAX_CONCURRENT_JOBS {
        jobs.finished_measuring();
    }
    assert_eq!(
        jobs.measuring(),
        0,
        "case \"every analysis ended\": nothing is left executing, got {}",
        jobs.measuring()
    );
}

/// RULE: a client that follows the documented poll loop over a stored clip reaches a terminal
/// status and is then served the faces the analysis measured in the clip's own pictures, sorted
/// by the time they were detected, beside the media's measured properties — for a clip of the
/// shape a client really stores, however many coded pictures its length is carried in.
#[tokio::test]
async fn a_poll_loop_over_a_stored_clip_reaches_a_terminal_status_and_is_served_its_faces() {
    let router = seeded().await;
    // Every job is started first and polled afterwards, so the span the clock owes each of them
    // runs alongside the others rather than one after another.
    let mut started: Vec<(Clip, String)> = Vec::new();
    for clip in clips() {
        let job_id = start_on(&router, clip.case, clip.key).await;
        started.push((clip, job_id));
    }

    for (clip, job_id) in &started {
        let case = clip.case;
        let reply = polled_to_a_terminal_status(&router, case, job_id).await;
        assert_eq!(
            reply.string("JobStatus").as_deref(),
            Some("SUCCEEDED"),
            "case {case:?}: an analysis this process carried out succeeded, got {:?}",
            reply.body
        );

        let faces = reply.list("Faces");
        assert!(
            !faces.is_empty(),
            "case {case:?}: every picture of the clip carries the drawn face, got {:?}",
            reply.body
        );
        let mut last = -1i64;
        for detection in &faces {
            let at = detection
                .get("Timestamp")
                .and_then(Value::as_i64)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: a detection carries its moment, got {detection:?}")
                });
            assert!(
                (0..clip.duration_millis()).contains(&at),
                "case {case:?}: a detection's moment is inside the clip's own span of {} ms, got \
                 {at}",
                clip.duration_millis()
            );
            assert!(
                at >= last,
                "case {case:?}: the faces run by the time they were detected, got {at} after \
                 {last}"
            );
            last = at;
            assert!(
                detection
                    .get("Face")
                    .and_then(|face| face.get("BoundingBox"))
                    .is_some(),
                "case {case:?}: a measured face carries the box it was measured at, got \
                 {detection:?}"
            );
        }

        // "Information about a video that Amazon Rekognition Video analyzed": the geometry the
        // clip's own track declares and the span its pictures cover.
        let metadata = reply.field("VideoMetadata").cloned().unwrap_or(Value::Null);
        for (member, expected) in [
            ("FrameWidth", i64::from(clip.width)),
            ("FrameHeight", i64::from(clip.height)),
            ("DurationMillis", clip.duration_millis()),
        ] {
            let actual = metadata.get(member).and_then(Value::as_i64);
            assert_eq!(
                actual,
                Some(expected),
                "case {case:?}: the {member} the clip's own track declares is {expected}, got \
                 {actual:?}"
            );
        }

        // Reporting a job is a READ: the same request again answers exactly the same.
        let again = get_faces(&router, job_id, json!({})).await;
        assert_eq!(
            again.body, reply.body,
            "case {case:?}: reading a job must not change what a later caller sees"
        );
    }
}
