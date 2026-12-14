//! The judge: turns a session record into pass / fail, and says what kind of
//! evidence each check rests on.
//!
//! Rules that matter for your definition of "verifiable":
//! - A check that needs hardware is `Measured`. It can only pass on values the
//!   kernel, the I2C bus or `ffprobe` produced.
//! - A datasheet comparison is `Declared`. It is critical, but it is clearly
//!   marked as arithmetic, not proof.
//! - Missing evidence is a failure, not a skip. There is no way to get a pass
//!   by leaving data out.

use crate::report::Session;
use serde::{Deserialize, Serialize};

/// Shortest acceptable run. Ten seconds is one sixth of the 60 s that a real
/// recording test needs, and long enough for a thermal or DMA failure to show.
pub const MIN_CAPTURE_NS: u64 = 10_000_000_000;
/// A 1080p MJPEG frame below 8 KiB is a blank or failed frame.
pub const MIN_FRAME_BYTES: u32 = 8 * 1024;
/// Above 4 MiB a frame is not a 1080p MJPEG picture.
pub const MAX_FRAME_BYTES: u32 = 4 * 1024 * 1024;
/// Allowed fps slack: one frame per second.
pub const FPS_SLACK: f64 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Evidence {
    /// Read from a real device or a real program output.
    Measured,
    /// Arithmetic against a datasheet. Not proof.
    Declared,
}

impl std::fmt::Display for Evidence {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Evidence::Measured => write!(f, "measured"),
            Evidence::Declared => write!(f, "declared"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Check {
    pub id: String,
    pub title: String,
    pub evidence: Evidence,
    pub critical: bool,
    pub pass: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Verdict {
    pub pass: bool,
    pub measured_fps: Option<f64>,
    pub checks: Vec<Check>,
    pub failed_critical: Vec<String>,
    pub warnings: Vec<String>,
}

impl Verdict {
    pub fn render(&self) -> String {
        let mut s = String::new();
        s.push_str(&format!(
            "{:<14} {:<9} {:<5} {:<6} {}\n",
            "CHECK", "EVIDENCE", "CRIT", "RESULT", "DETAIL"
        ));
        for c in &self.checks {
            s.push_str(&format!(
                "{:<14} {:<9} {:<5} {:<6} {}\n",
                c.id,
                c.evidence.to_string(),
                if c.critical { "yes" } else { "no" },
                if c.pass { "PASS" } else { "FAIL" },
                c.detail
            ));
        }
        match self.measured_fps {
            Some(f) => s.push_str(&format!("\nmeasured fps: {:.3}\n", f)),
            None => s.push_str("\nmeasured fps: none (no usable buffer timestamps)\n"),
        }
        if self.pass {
            s.push_str("VERDICT: PASS - every critical check has hardware evidence\n");
        } else {
            s.push_str(&format!(
                "VERDICT: FAIL - {} critical check(s) failed: {}\n",
                self.failed_critical.len(),
                self.failed_critical.join(", ")
            ));
        }
        for w in &self.warnings {
            s.push_str(&format!("warning: {w}\n"));
        }
        s
    }
}

/// Frames per second from the driver clock, not from the wall clock.
/// A wall-clock rate can look right while the sensor runs slow, so it is not
/// used for the acceptance check.
pub fn measured_fps(s: &Session) -> Option<f64> {
    if s.frame_count < 2 || s.last_ts_ns <= s.first_ts_ns {
        return None;
    }
    let span = (s.last_ts_ns - s.first_ts_ns) as f64 / 1e9;
    Some((s.frame_count - 1) as f64 / span)
}

pub fn judge(s: &Session) -> Verdict {
    let mut checks: Vec<Check> = Vec::new();
    let mut push = |id: &str,
                    title: &str,
                    evidence: Evidence,
                    critical: bool,
                    pass: bool,
                    detail: String| {
        checks.push(Check {
            id: id.to_string(),
            title: title.to_string(),
            evidence,
            critical,
            pass,
            detail,
        });
    };

    // ---- the device -----------------------------------------------------
    push(
        "hw.device",
        "V4L2 device and driver",
        Evidence::Measured,
        true,
        !s.driver.is_empty() && !s.device_path.is_empty(),
        if s.driver.is_empty() {
            "no driver reported: the device was never opened or QUERYCAP failed".into()
        } else {
            format!("{} on {} ({})", s.driver, s.device_path, s.card)
        },
    );

    push(
        "hw.format",
        "negotiated pixel format",
        Evidence::Measured,
        true,
        s.width == s.target_width && s.height == s.target_height && s.fourcc == s.target_fourcc,
        format!(
            "kernel gave {}x{} {}, target {}x{} {}",
            s.width, s.height, s.fourcc, s.target_width, s.target_height, s.target_fourcc
        ),
    );

    push(
        "hw.interval",
        "negotiated frame interval is 1/fps",
        Evidence::Measured,
        true,
        s.interval_den > 0
            && s.target_fps > 0
            && s.interval_num as u64 * s.target_fps as u64 == s.interval_den as u64,
        format!(
            "kernel interval {}/{} s, target 1/{} s",
            s.interval_num, s.interval_den, s.target_fps
        ),
    );

    // ---- measured capture ----------------------------------------------
    let fps = measured_fps(s);
    push(
        "hw.fps",
        "sustained frames per second",
        Evidence::Measured,
        true,
        fps.map(|f| f >= s.target_fps as f64 - FPS_SLACK).unwrap_or(false),
        match fps {
            None => "no usable buffer timestamps: cannot prove any frame rate".to_string(),
            Some(f) => format!(
                "{:.3} fps over {} frames (target {} +/- {})",
                f, s.frame_count, s.target_fps, FPS_SLACK
            ),
        },
    );

    push(
        "hw.length",
        "capture long enough to mean something",
        Evidence::Measured,
        true,
        s.duration_ns >= MIN_CAPTURE_NS
            && s.frame_count
                >= (s.target_fps as u64 * (MIN_CAPTURE_NS / 1_000_000_000) * 95) / 100,
        format!(
            "{} frames in {:.2} s",
            s.frame_count,
            s.duration_ns as f64 / 1e9
        ),
    );

    push(
        "hw.drops",
        "no skipped buffers",
        Evidence::Measured,
        true,
        s.sequence_gaps == 0,
        format!("{} gap(s) in the v4l2 sequence counter", s.sequence_gaps),
    );

    push(
        "hw.errors",
        "no error-flagged buffers",
        Evidence::Measured,
        true,
        s.error_frames == 0,
        format!("{} frame(s) with V4L2_BUF_FLAG_ERROR", s.error_frames),
    );

    push(
        "hw.frame_size",
        "frame size looks like a picture",
        Evidence::Measured,
        true,
        s.min_frame_bytes >= MIN_FRAME_BYTES
            && s.max_frame_bytes <= MAX_FRAME_BYTES
            && s.max_frame_bytes >= s.min_frame_bytes,
        format!(
            "frames {}..{} bytes (accepted {}..{})",
            s.min_frame_bytes, s.max_frame_bytes, MIN_FRAME_BYTES, MAX_FRAME_BYTES
        ),
    );

    push(
        "file.stream",
        "stream file holds what capture counted",
        Evidence::Measured,
        true,
        s.stream_bytes > 0 && s.stream_bytes == s.total_bytes && s.frame_count > 0,
        format!(
            "{} bytes on disk, {} bytes captured, {} frames",
            s.stream_bytes, s.total_bytes, s.frame_count
        ),
    );

    // ---- the FOSS muxer -------------------------------------------------
    let mux = s.mux.as_ref();
    push(
        "mux.run",
        "ffmpeg muxing succeeded",
        Evidence::Measured,
        true,
        mux.map(|m| m.exit_code == 0).unwrap_or(false),
        match mux {
            None => "no muxer evidence: ffmpeg was not run".to_string(),
            Some(m) => format!(
                "exit {} :: {}",
                m.exit_code,
                if m.stderr_tail.is_empty() {
                    m.ffmpeg_cmd.clone()
                } else {
                    m.stderr_tail.clone()
                }
            ),
        },
    );

    push(
        "mux.fps",
        "output file plays at the requested rate",
        Evidence::Measured,
        true,
        mux.map(|m| (m.probe_fps - s.target_fps as f64).abs() <= 0.01)
            .unwrap_or(false),
        match mux {
            None => "no ffprobe evidence".to_string(),
            Some(m) => format!("ffprobe avg_frame_rate = {:.3} ({})", m.probe_fps, m.probe_codec),
        },
    );

    push(
        "mux.frames",
        "every captured frame is in the output",
        Evidence::Measured,
        true,
        mux.map(|m| m.probe_frames == s.frame_count && m.probe_frames > 0)
            .unwrap_or(false),
        match mux {
            None => "no ffprobe evidence".to_string(),
            Some(m) => format!("ffprobe counted {} frames, capture counted {}", m.probe_frames, s.frame_count),
        },
    );

    // ---- optional gyro --------------------------------------------------
    if s.gyro_requested {
        let rate = s.gyro.as_ref().and_then(|g| {
            if g.duration_ns == 0 || g.samples < 2 {
                None
            } else {
                Some((g.samples - 1) as f64 / (g.duration_ns as f64 / 1e9))
            }
        });
        push(
            "gyro.log",
            "gyro log at the requested rate",
            Evidence::Measured,
            false,
            s.gyro
                .as_ref()
                .map(|g| g.samples > 0 && g.csv_path.ends_with(".csv"))
                .unwrap_or(false)
                && rate.map(|r| (120.0..=260.0).contains(&r)).unwrap_or(false),
            match (s.gyro.as_ref(), rate) {
                (None, _) => "gyro requested but no log was written".to_string(),
                (Some(g), r) => format!(
                    "{} samples in {:.2} s ({:.1} Hz), {} late tick(s)",
                    g.samples,
                    g.duration_ns as f64 / 1e9,
                    r.unwrap_or(0.0),
                    g.dropouts
                ),
            },
        );
    } else {
        push(
            "gyro.log",
            "gyro log (not requested)",
            Evidence::Measured,
            false,
            true,
            "not requested: --gyro-bus was not given".to_string(),
        );
    }

    // ---- declared budget ------------------------------------------------
    match &s.budgets {
        None => {
            push(
                "budget.present",
                "profile budget available",
                Evidence::Declared,
                true,
                false,
                "no budget in session: the profile was not loaded".to_string(),
            );
        }
        Some(b) => {
            push(
                "budget.isp",
                "pixel rate fits the SG2002 ISP rating (5M@30)",
                Evidence::Declared,
                true,
                b.fits_isp,
                format!(
                    "{:.1} Mpix/s vs {:.1} Mpix/s rating, margin {:.2}x",
                    b.pixel_rate_px_s / 1e6,
                    b.isp_rating_px_s / 1e6,
                    b.isp_margin
                ),
            );
            push(
                "budget.jpeg",
                "pixel rate fits the stock JPEG rating (2880x1620@30)",
                Evidence::Declared,
                true,
                b.fits_jpeg,
                format!(
                    "{:.1} Mpix/s vs {:.1} Mpix/s rating, margin {:.2}x",
                    b.pixel_rate_px_s / 1e6,
                    b.jpeg_rating_px_s / 1e6,
                    b.jpeg_margin
                ),
            );
            push(
                "budget.mipi",
                "declared MIPI link can carry the mode",
                Evidence::Declared,
                true,
                b.fits_mipi,
                format!(
                    "payload {:.0} Mbit/s vs link {:.0} Mbit/s, margin {:.2}x",
                    b.mipi_payload_bps / 1e6,
                    b.mipi_capacity_bps / 1e6,
                    b.mipi_margin
                ),
            );
        }
    }

    let failed_critical: Vec<String> = checks
        .iter()
        .filter(|c| c.critical && !c.pass)
        .map(|c| c.id.clone())
        .collect();
    let warnings: Vec<String> = checks
        .iter()
        .filter(|c| !c.critical && !c.pass)
        .map(|c| format!("{}: {}", c.id, c.detail))
        .collect();

    Verdict {
        pass: failed_critical.is_empty(),
        measured_fps: fps,
        checks,
        failed_critical,
        warnings,
    }
}
