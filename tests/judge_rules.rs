//! The judge must have teeth. These tests build a session record that would
//! pass, then break one measured value at a time and demand the matching
//! failure. A test here proves the *rule* works; it does not prove a camera
//! works. Only a run on the board does that.

use oneplus_isp_node::judge::{judge, measured_fps};
use oneplus_isp_node::profile::BudgetReport;
use oneplus_isp_node::report::{GyroResult, MuxResult, Session};

fn budget() -> BudgetReport {
    BudgetReport {
        pixel_rate_px_s: 124_416_000.0,
        isp_rating_px_s: 150_000_000.0,
        jpeg_rating_px_s: 139_968_000.0,
        jpeg_oc_rating_px_s: 250_000_000.0,
        isp_margin: 150_000_000.0 / 124_416_000.0,
        jpeg_margin: 139_968_000.0 / 124_416_000.0,
        jpeg_oc_margin: 250_000_000.0 / 124_416_000.0,
        mipi_payload_bps: 1_430_784_000.0,
        mipi_capacity_bps: 2_592_000_000.0,
        mipi_margin: 2_592_000_000.0 / 1_430_784_000.0,
        fits_isp: true,
        fits_jpeg: true,
        fits_mipi: true,
        sources: vec!["test".into()],
    }
}

const FRAMES: u64 = 900;
const FIRST_TS: u64 = 5_000_000_000;

fn good() -> Session {
    let total = FRAMES * 200_000;
    Session {
        schema: 1,
        started_unix_ns: 1_700_000_000_000_000_000,
        profile_name: "test".into(),
        target_width: 1920,
        target_height: 1080,
        target_fps: 60,
        target_fourcc: "MJPG".into(),
        device_path: "/dev/video0".into(),
        driver: "cvi-vc".into(),
        card: "cvi_vc_drv".into(),
        bus_info: "platform:cvi-vc".into(),
        width: 1920,
        height: 1080,
        fourcc: "MJPG".into(),
        interval_num: 1,
        interval_den: 60,
        requested_fps: 60,
        duration_ns: 15_200_000_000,
        frame_count: FRAMES,
        sequence_gaps: 0,
        error_frames: 0,
        min_frame_bytes: 120_000,
        max_frame_bytes: 400_000,
        total_bytes: total,
        first_ts_ns: FIRST_TS,
        last_ts_ns: FIRST_TS + (FRAMES - 1) * 1_000_000_000 / 60,
        timestamp_type: "Monotonic".into(),
        stream_path: "/tmp/stream.mjpeg".into(),
        stream_bytes: total,
        frames_csv_path: "/tmp/frames.csv".into(),
        mux: Some(MuxResult {
            ffmpeg_cmd: "ffmpeg -f mjpeg ...".into(),
            exit_code: 0,
            probe_fps: 60.0,
            probe_frames: FRAMES,
            probe_duration_s: 15.0,
            probe_codec: "mjpeg".into(),
            ..Default::default()
        }),
        gyro_requested: false,
        gyro: None,
        budgets: Some(budget()),
    }
}

fn failed(v: &oneplus_isp_node::Verdict) -> Vec<&str> {
    v.checks
        .iter()
        .filter(|c| c.critical && !c.pass)
        .map(|c| c.id.as_str())
        .collect()
}

#[test]
fn a_complete_good_record_passes() {
    let v = judge(&good());
    assert!(v.pass, "unexpected failures: {:?}", v.failed_critical);
    assert!((v.measured_fps.unwrap() - 60.0).abs() < 0.5);
}

#[test]
fn fps_is_computed_from_driver_timestamps() {
    let s = good();
    let f = measured_fps(&s).unwrap();
    assert!((f - 60.0).abs() < 0.01, "got {f}");
}

#[test]
fn a_slow_stream_fails_the_fps_check() {
    let mut s = good();
    // Sensor actually ran at 45 fps while the driver claimed 60/1.
    s.last_ts_ns = FIRST_TS + (FRAMES - 1) * 1_000_000_000 / 45;
    let v = judge(&s);
    assert!(!v.pass);
    assert_eq!(failed(&v), vec!["hw.fps"]);
}

#[test]
fn a_59_94_interval_fails_the_interval_check() {
    let mut s = good();
    s.interval_num = 1001;
    s.interval_den = 60000;
    let v = judge(&s);
    assert!(!v.pass);
    assert!(failed(&v).contains(&"hw.interval"));
}

#[test]
fn a_dropped_buffer_fails_the_drop_check() {
    let mut s = good();
    s.sequence_gaps = 3;
    let v = judge(&s);
    assert!(!v.pass);
    assert_eq!(failed(&v), vec!["hw.drops"]);
}

#[test]
fn a_corrupt_frame_fails_the_error_check() {
    let mut s = good();
    s.error_frames = 1;
    let v = judge(&s);
    assert!(!v.pass);
    assert_eq!(failed(&v), vec!["hw.errors"]);
}

#[test]
fn empty_frames_fail_the_size_check() {
    let mut s = good();
    s.min_frame_bytes = 0;
    let v = judge(&s);
    assert!(!v.pass);
    assert!(failed(&v).contains(&"hw.frame_size"));
}

#[test]
fn a_wrong_negotiated_format_fails() {
    let mut s = good();
    s.width = 1280;
    s.height = 720;
    let v = judge(&s);
    assert!(!v.pass);
    assert!(failed(&v).contains(&"hw.format"));
}

#[test]
fn a_three_second_run_is_not_evidence() {
    let mut s = good();
    s.duration_ns = 3_000_000_000;
    s.frame_count = 180;
    s.mux = Some(MuxResult {
        probe_frames: 180,
        ..s.mux.clone().unwrap()
    });
    let v = judge(&s);
    assert!(!v.pass);
    assert!(failed(&v).contains(&"hw.length"));
}

#[test]
fn no_usable_timestamps_is_a_failure_not_a_pass() {
    let mut s = good();
    s.first_ts_ns = 0;
    s.last_ts_ns = 0;
    let v = judge(&s);
    assert!(!v.pass);
    assert!(failed(&v).contains(&"hw.fps"));
    assert!(v.measured_fps.is_none());
}

#[test]
fn leaving_out_the_muxer_is_a_failure() {
    let mut s = good();
    s.mux = None;
    let v = judge(&s);
    assert!(!v.pass);
    let f = failed(&v);
    assert!(f.contains(&"mux.run"));
    assert!(f.contains(&"mux.fps"));
    assert!(f.contains(&"mux.frames"));
}

#[test]
fn a_short_output_file_fails_the_frame_count_check() {
    let mut s = good();
    if let Some(m) = s.mux.as_mut() {
        m.probe_frames = FRAMES - 1;
    }
    let v = judge(&s);
    assert!(!v.pass);
    assert_eq!(failed(&v), vec!["mux.frames"]);
}

#[test]
fn an_output_file_at_30_fps_fails_the_rate_check() {
    let mut s = good();
    if let Some(m) = s.mux.as_mut() {
        m.probe_fps = 30.0;
    }
    let v = judge(&s);
    assert!(!v.pass);
    assert_eq!(failed(&v), vec!["mux.fps"]);
}

#[test]
fn a_broken_ffmpeg_is_a_failure() {
    let mut s = good();
    if let Some(m) = s.mux.as_mut() {
        m.exit_code = -1;
    }
    let v = judge(&s);
    assert!(!v.pass);
    assert!(failed(&v).contains(&"mux.run"));
}

#[test]
fn a_stream_file_that_lost_bytes_fails() {
    let mut s = good();
    s.stream_bytes -= 1;
    let v = judge(&s);
    assert!(!v.pass);
    assert_eq!(failed(&v), vec!["file.stream"]);
}

#[test]
fn a_budget_that_does_not_fit_is_a_failure() {
    let mut s = good();
    let mut b = budget();
    b.fits_jpeg = false;
    b.pixel_rate_px_s = 1920.0 * 1080.0 * 120.0;
    s.budgets = Some(b);
    let v = judge(&s);
    assert!(!v.pass);
    assert!(failed(&v).contains(&"budget.jpeg"));
}

#[test]
fn a_missing_budget_is_a_failure() {
    let mut s = good();
    s.budgets = None;
    let v = judge(&s);
    assert!(!v.pass);
    assert!(failed(&v).contains(&"budget.present"));
}

#[test]
fn gyro_is_a_warning_not_a_pass_blocker() {
    let mut s = good();
    s.gyro_requested = true;
    s.gyro = None;
    let v = judge(&s);
    assert!(v.pass, "gyro is optional: {:?}", v.failed_critical);
    assert_eq!(v.warnings.len(), 1);
}

#[test]
fn a_good_gyro_log_passes_the_gyro_check() {
    let mut s = good();
    s.gyro_requested = true;
    s.gyro = Some(GyroResult {
        bus: "/dev/i2c-1".into(),
        address: 0x68,
        samples: 3000,
        duration_ns: 15_000_000_000,
        csv_path: "/tmp/gyro.csv".into(),
        dropouts: 0,
    });
    let v = judge(&s);
    assert!(v.pass);
    assert!(v.warnings.is_empty());
}
