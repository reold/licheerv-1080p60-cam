//! Session record: everything the node measured, in one JSON file.
//!
//! The verifier only reads this file. So the file must hold measured values
//! from the device, with units in the field name.

use serde::{Deserialize, Serialize};

pub const SCHEMA: u32 = 1;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Session {
    pub schema: u32,
    /// Wall clock at start, for the log only. Not used for any check.
    pub started_unix_ns: u64,
    pub profile_name: String,

    // ---- what the node was asked for -----------------------------------
    /// Target width from the profile. The judge compares against it.
    pub target_width: u32,
    pub target_height: u32,
    pub target_fps: u32,
    pub target_fourcc: String,

    // ---- V4L2 identity, read from the kernel ----------------------------
    pub device_path: String,
    pub driver: String,
    pub card: String,
    pub bus_info: String,

    // ---- negotiated stream ---------------------------------------------
    pub width: u32,
    pub height: u32,
    pub fourcc: String,
    pub interval_num: u32,
    pub interval_den: u32,
    pub requested_fps: u32,

    // ---- measured capture ----------------------------------------------
    pub duration_ns: u64,
    pub frame_count: u64,
    /// Frames the driver skipped, from gaps in the v4l2 `sequence` counter.
    pub sequence_gaps: u64,
    /// Frames the driver marked with V4L2_BUF_FLAG_ERROR.
    pub error_frames: u64,
    pub min_frame_bytes: u32,
    pub max_frame_bytes: u32,
    pub total_bytes: u64,
    /// First and last buffer timestamp, V4L2 clock (nanoseconds).
    pub first_ts_ns: u64,
    pub last_ts_ns: u64,
    pub timestamp_type: String,

    // ---- stream file on disk -------------------------------------------
    pub stream_path: String,
    pub stream_bytes: u64,
    pub frames_csv_path: String,

    // ---- real FOSS muxer evidence --------------------------------------
    pub mux: Option<MuxResult>,
    pub gyro_requested: bool,
    pub gyro: Option<GyroResult>,
    pub budgets: Option<crate::profile::BudgetReport>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MuxResult {
    /// The exact command line that ran. Provenance for the check.
    pub ffmpeg_cmd: String,
    pub ffprobe_cmd: String,
    pub output_path: String,
    pub exit_code: i32,
    /// Values parsed from `ffprobe`, measured on the real output file.
    pub probe_fps: f64,
    pub probe_frames: u64,
    pub probe_duration_s: f64,
    pub probe_codec: String,
    pub stderr_tail: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GyroResult {
    pub bus: String,
    pub address: u16,
    pub samples: u64,
    pub duration_ns: u64,
    pub csv_path: String,
    pub dropouts: u64,
}
