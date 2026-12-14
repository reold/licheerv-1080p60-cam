//! Node driver shared by `camd` and `camverify`: one code path, so a run in a
//! check is the same run a user records with.

use crate::capture::{open, run, CaptureSpec};
use crate::judge::{judge, Verdict};
use crate::mux::{mux, MuxSpec};
use crate::profile::Profile;
use crate::report::{MuxResult, Session, SCHEMA};
use anyhow::{anyhow, Context, Result};
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct Config {
    pub device: PathBuf,
    pub profile: PathBuf,
    pub out_dir: PathBuf,
    pub duration_s: f64,
    pub buffers: u32,
    pub fourcc: [u8; 4],
    pub ffmpeg: String,
    pub ffprobe: String,
    pub no_mux: bool,
    pub gyro_bus: Option<String>,
    pub gyro_addr: u16,
    pub gyro_rate: u32,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            device: PathBuf::from("/dev/video0"),
            profile: PathBuf::from("profiles/licheerv-nano-imx327-1080p60.json"),
            out_dir: PathBuf::from("out/run"),
            duration_s: 15.0,
            buffers: 8,
            fourcc: *b"MJPG",
            ffmpeg: "ffmpeg".into(),
            ffprobe: "ffprobe".into(),
            no_mux: false,
            gyro_bus: None,
            gyro_addr: 0x68,
            gyro_rate: 200,
        }
    }
}

pub struct Outcome {
    pub session: Session,
    pub verdict: Verdict,
    pub session_path: PathBuf,
    pub verdict_path: PathBuf,
}

const USAGE: &str = "\
camd / camverify - 1080p60 camera node

  --device PATH      V4L2 capture node            (default /dev/video0)
  --profile PATH     sensor/module profile JSON    (default licheerv IMX327)
  --out DIR          output directory              (default out/run)
  --duration SEC     capture seconds               (default 15)
  --buffers N        V4L2 mmap buffers             (default 8)
  --fourcc CCCC      pixel format to negotiate     (default MJPG)
  --gyro-bus PATH    I2C bus for the MPU6050       (default off)
  --gyro-addr HEX    MPU6050 address               (default 0x68)
  --gyro-rate HZ     gyro sample rate              (default 200)
  --ffmpeg PATH      muxer binary                  (default ffmpeg)
  --ffprobe PATH     probe binary                  (default ffprobe)
  --no-mux           keep raw MJPEG only
  -h, --help         this text
";

pub enum Parsed {
    Config(Config),
    Help,
}

pub fn parse_args(args: &[String]) -> Result<Parsed> {
    let mut cfg = Config::default();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        let take = |i: &mut usize| -> Result<String> {
            *i += 1;
            args.get(*i)
                .cloned()
                .ok_or_else(|| anyhow!("{} needs a value", a))
        };
        match a {
            "-h" | "--help" => return Ok(Parsed::Help),
            "--device" => cfg.device = PathBuf::from(take(&mut i)?),
            "--profile" => cfg.profile = PathBuf::from(take(&mut i)?),
            "--out" => cfg.out_dir = PathBuf::from(take(&mut i)?),
            "--duration" => cfg.duration_s = take(&mut i)?.parse().context("--duration")?,
            "--buffers" => cfg.buffers = take(&mut i)?.parse().context("--buffers")?,
            "--fourcc" => {
                let s = take(&mut i)?;
                let b = s.as_bytes();
                anyhow::ensure!(b.len() == 4, "--fourcc needs 4 characters");
                cfg.fourcc = [b[0], b[1], b[2], b[3]];
            }
            "--gyro-bus" => cfg.gyro_bus = Some(take(&mut i)?),
            "--gyro-addr" => {
                let s = take(&mut i)?;
                cfg.gyro_addr = u16::from_str_radix(s.trim_start_matches("0x"), 16)
                    .context("--gyro-addr (hex)")?;
            }
            "--gyro-rate" => cfg.gyro_rate = take(&mut i)?.parse().context("--gyro-rate")?,
            "--ffmpeg" => cfg.ffmpeg = take(&mut i)?,
            "--ffprobe" => cfg.ffprobe = take(&mut i)?,
            "--no-mux" => cfg.no_mux = true,
            other => return Err(anyhow!("unknown argument {other}\n\n{USAGE}")),
        }
        i += 1;
    }
    Ok(Parsed::Config(cfg))
}

pub fn usage() -> &'static str {
    USAGE
}

/// Runs the node once and returns both the record and the judgement.
pub fn execute(cfg: &Config) -> Result<Outcome> {
    anyhow::ensure!(cfg.duration_s > 0.0, "--duration must be > 0");
    let duration_ns = (cfg.duration_s * 1e9) as u64;

    std::fs::create_dir_all(&cfg.out_dir)
        .with_context(|| format!("create {}", cfg.out_dir.display()))?;

    let profile = Profile::load(&cfg.profile)?;
    let budget = profile.budget();
    println!(
        "profile: {} ({}) mode {}x{}@{} {} bit",
        profile.name,
        profile.module.sensor,
        profile.mode.width,
        profile.mode.height,
        profile.mode.fps,
        profile.mode.bit_depth
    );
    println!(
        "budget: ISP margin {:.2}x, JPEG margin {:.2}x, MIPI margin {:.2}x (declared)",
        budget.isp_margin, budget.jpeg_margin, budget.mipi_margin
    );

    let stream_path = cfg.out_dir.join("stream.mjpeg");
    let frames_csv = cfg.out_dir.join("frames.csv");
    let spec = CaptureSpec {
        device: cfg.device.clone(),
        width: profile.mode.width,
        height: profile.mode.height,
        fourcc: cfg.fourcc,
        fps: profile.mode.fps,
        buffers: cfg.buffers,
        duration_ns,
        stream_path,
        frames_csv_path: frames_csv,
    };

    let mut session = Session {
        schema: SCHEMA,
        started_unix_ns: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0),
        profile_name: profile.name.clone(),
        target_width: profile.mode.width,
        target_height: profile.mode.height,
        target_fps: profile.mode.fps,
        target_fourcc: String::from_utf8_lossy(&cfg.fourcc).into_owned(),
        budgets: Some(budget),
        gyro_requested: cfg.gyro_bus.is_some(),
        ..Default::default()
    };

    // The camera must open before anything else can be claimed.
    // Keep the kernel text (ENOENT, ENODEV, EBUSY, ...) in the message.
    let camera = open(&spec).map_err(|e| anyhow!("BLOCKED: {e:#}"))?;
    println!(
        "opened {} ({}) bus {}",
        camera.card, camera.driver, camera.bus_info
    );
    println!(
        "negotiated {}x{} {} at {}/{} s",
        camera.format.width,
        camera.format.height,
        crate::v4l2::fourcc_string(camera.format.pixelformat),
        camera.interval.0,
        camera.interval.1
    );

    // Gyro runs beside capture, on its own thread, on the same clock.
    let gyro_handle = cfg.gyro_bus.clone().map(|bus| {
        let spec = crate::gyro::GyroSpec {
            bus,
            addr: cfg.gyro_addr,
            rate_hz: cfg.gyro_rate,
            duration_ns: duration_ns + 500_000_000,
            csv_path: cfg.out_dir.join("gyro.csv"),
        };
        std::thread::spawn(move || crate::gyro::log(&spec))
    });

    let outcome = run(&spec, &camera, &mut session)?;
    println!(
        "captured {} frames, {} bytes, {} gaps, {} errors",
        outcome.frames_written, session.total_bytes, session.sequence_gaps, session.error_frames
    );

    if let Some(h) = gyro_handle {
        match h.join() {
            Ok(Ok(g)) => {
                println!("gyro: {} samples in {}", g.samples, g.csv_path);
                session.gyro = Some(g);
            }
            Ok(Err(e)) => eprintln!("gyro failed: {e}"),
            Err(_) => eprintln!("gyro thread panicked"),
        }
    }

    if !cfg.no_mux {
        let spec = MuxSpec {
            stream: PathBuf::from(&session.stream_path),
            output: cfg.out_dir.join("clip.avi"),
            fps: profile.mode.fps,
            ffmpeg: cfg.ffmpeg.clone(),
            ffprobe: cfg.ffprobe.clone(),
        };
        match mux(&spec) {
            Ok(m) => {
                println!(
                    "muxed {} ({} frames, {:.3} fps by ffprobe)",
                    m.output_path, m.probe_frames, m.probe_fps
                );
                session.mux = Some(m);
            }
            Err(e) => {
                eprintln!("mux failed: {e}");
                session.mux = Some(MuxResult {
                    exit_code: -1,
                    stderr_tail: e.to_string(),
                    ..Default::default()
                });
            }
        }
    }

    let verdict = judge(&session);
    let session_path = cfg.out_dir.join("session.json");
    let verdict_path = cfg.out_dir.join("verdict.json");
    std::fs::write(&session_path, serde_json::to_vec_pretty(&session)?)?;
    std::fs::write(&verdict_path, serde_json::to_vec_pretty(&verdict)?)?;

    Ok(Outcome {
        session,
        verdict,
        session_path,
        verdict_path,
    })
}
