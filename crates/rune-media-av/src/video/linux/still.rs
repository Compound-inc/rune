//! Synchronous, silent GStreamer still-frame decoder for Linux headless (`Clock::Virtual`)
//! `probe` and `decode`.

use super::super::{Kind, MediaSource, Meta};
use super::abi::{GstState, GstStateChange, gst_api};
use super::ffi::BusEvent;
use super::pipeline::{GstPipeline, POLL_NS};
use super::state::{
    GST_SECOND, normalize_duration_ns, resolve_source_for_open, sanitize_time, secs_to_gst_ns,
};
use crate::native_surface::ByteFrame;
use std::time::Duration;

/// Maximum time headless `probe` / `decode` waits for GStreamer preroll or seek completion.
const STILL_TIMEOUT: Duration = Duration::from_secs(15);
/// Maximum frames scanned forward in headless `decode_at` before stopping.
const MAX_STILL_SCAN: usize = 512;

/// Synchronous, silent GStreamer decoder for headless (`Clock::Virtual`) runs.
pub(super) struct StillDecoder {
    pipe: GstPipeline,
    current: Option<(f64, ByteFrame)>,
    next: Option<(f64, ByteFrame)>,
}

impl StillDecoder {
    pub(super) fn open(
        source: &MediaSource,
        headers: &[(String, String)],
        kind: Kind,
    ) -> Result<(Option<Self>, Meta), String> {
        let api = gst_api()?;
        let resolved = resolve_source_for_open(source, headers)?;
        let pipe = GstPipeline::build(api, &resolved, headers, kind, true)?;
        // The headless appsink holds one frame without dropping. Let it block the decoder
        // between pulls. Pausing a full sink here can deadlock with its streaming thread.
        let state = if kind == Kind::Video { GstState::Playing } else { GstState::Paused };
        if pipe.playbin().set_state(state) == GstStateChange::Failure {
            let mut msg = "failed to open media with GStreamer".to_owned();
            while let Some(ev) = pipe.bus().pop() {
                if let BusEvent::Error { message, .. } = ev {
                    msg = message;
                    break;
                }
            }
            return Err(msg);
        }

        let start = rune_core::time::now();
        let mut stream_has_audio = None;
        loop {
            if start.elapsed() > STILL_TIMEOUT {
                return Err("timed out waiting for GStreamer preroll".into());
            }
            if let Some(ev) = pipe.bus().timed_pop(POLL_NS) {
                match ev {
                    BusEvent::AsyncDone => break,
                    BusEvent::Error { message, .. } => return Err(message),
                    BusEvent::StreamCollection { has_audio } => stream_has_audio = Some(has_audio),
                    _ => {}
                }
            }
        }

        let duration = normalize_duration_ns(pipe.playbin().query_duration_ns());
        let sound = pipe.detect_has_audio(kind, stream_has_audio);
        if kind == Kind::Audio {
            return Ok((None, Meta { duration, size: None, frame: None, sound: true }));
        }

        let sink = pipe
            .appsink
            .as_ref()
            .ok_or_else(|| "missing GStreamer video appsink".to_owned())?;
        let sample = sink
            .appsink_try_pull_sample(GST_SECOND)
            .ok_or_else(|| "GStreamer did not produce a first video frame".to_owned())?;
        let (frame, caps, pts) = sample.unpack()?;
        let meta = Meta {
            duration,
            size: Some((caps.width, caps.height)),
            frame: caps.frame_duration,
            sound,
        };
        let still = Self {
            pipe,
            current: Some((sanitize_time(pts.unwrap_or(0.0)), frame)),
            next: None,
        };
        Ok((Some(still), meta))
    }

    pub(super) fn decode_at(&mut self, at: f64, frame_step: f64) -> Result<(ByteFrame, f64), String> {
        let at = sanitize_time(at);
        let shows = |t: f64| t <= at + 1e-6;
        let span = (MAX_STILL_SCAN - 2) as f64 * frame_step;
        let reads_on = self.current.as_ref().is_some_and(|(t, _)| shows(*t) && at - *t < span.min(1.0));
        if !reads_on {
            // Accurate seeks clip the first buffer's PTS to the seek point. Start at the
            // preceding keyframe unless it falls outside the bounded forward scan.
            self.next = None;
            self.current = Some(match self.seek_frame(at, false) {
                Ok((pts, frame)) if shows(pts) && at - pts < span => (pts, frame),
                _ => self.seek_frame((at - frame_step).max(0.0), true)?,
            });
        }
        if let Some((t, _)) = &self.next {
            if !shows(*t) {
                return self
                    .current
                    .as_ref()
                    .map(|(t, f)| (clone_byte_frame(f), *t))
                    .ok_or_else(|| "no video frame at that time".to_owned());
            }
            self.current = self.next.take();
        }
        if self.current.as_ref().is_some_and(|(t, _)| shows(*t)) && !self.scan_until(at)? {
            // Variable frame rates can exceed the estimated scan budget.
            self.current = Some(self.seek_frame(at, true)?);
        }
        self.current
            .as_ref()
            .map(|(t, f)| (clone_byte_frame(f), *t))
            .ok_or_else(|| "no video frame at that time".to_owned())
    }

    fn seek_frame(&self, at: f64, exact: bool) -> Result<(f64, ByteFrame), String> {
        if !self.pipe.playbin().seek(1.0, secs_to_gst_ns(at), exact) {
            return Err("GStreamer seek failed".into());
        }
        self.wait_async_done()?;
        let sample = self
            .pipe
            .appsink
            .as_ref()
            .and_then(|sink| sink.appsink_try_pull_sample(GST_SECOND))
            .ok_or_else(|| "no video frame at that time".to_owned())?;
        let (frame, _, pts) = sample.unpack()?;
        Ok((sanitize_time(pts.unwrap_or(at)), frame))
    }

    fn wait_async_done(&self) -> Result<(), String> {
        let start = rune_core::time::now();
        loop {
            if start.elapsed() > STILL_TIMEOUT {
                return Err("timed out waiting for GStreamer seek".into());
            }
            if let Some(ev) = self.pipe.bus().timed_pop(POLL_NS) {
                match ev {
                    BusEvent::AsyncDone => return Ok(()),
                    BusEvent::Error { message, .. } => return Err(message),
                    _ => {}
                }
            }
        }
    }

    fn scan_until(&mut self, max_time: f64) -> Result<bool, String> {
        let shows = |t: f64| t <= max_time + 1e-6;
        let sink = self
            .pipe
            .appsink
            .as_ref()
            .ok_or_else(|| "missing GStreamer video appsink".to_owned())?;
        for _ in 0..MAX_STILL_SCAN {
            while let Some(ev) = self.pipe.bus().pop() {
                match ev {
                    BusEvent::Error { message, .. } => return Err(message),
                    BusEvent::Eos => return Ok(true),
                    _ => {}
                }
            }
            let Some(sample) = sink.appsink_try_pull_sample(250_000_000) else {
                return Ok(true);
            };
            let (frame, _, pts) = sample.unpack()?;
            let t = sanitize_time(pts.unwrap_or(max_time));
            if !shows(t) && self.current.is_some() {
                self.next = Some((t, frame));
                return Ok(true);
            }
            self.current = Some((t, frame));
        }
        Ok(false)
    }
}

fn clone_byte_frame(f: &ByteFrame) -> ByteFrame {
    ByteFrame {
        width: f.width,
        height: f.height,
        format: f.format,
        color: f.color,
        planes: f.planes.clone(),
    }
}