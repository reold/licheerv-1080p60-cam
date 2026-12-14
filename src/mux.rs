//! Muxing and re-probing with the original FOSS binaries.
//!
//! The node does not write a container itself. It runs `ffmpeg` on the captured
//! MJPEG stream, then `ffprobe` on the result. Those are the same upstream
//! binaries you would install on the board, so the check that passes here is
//! the check that runs there. If the binaries are missing, the session fails
//! instead of skipping the step.

use crate::report::MuxResult;
use anyhow::{anyhow, Context, Result};
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct MuxSpec {
    pub stream: PathBuf,
    pub output: PathBuf,
    pub fps: u32,
    pub ffmpeg: String,
    pub ffprobe: String,
}

pub fn mux(spec: &MuxSpec) -> Result<MuxResult> {
    let mut res = MuxResult {
        output_path: spec.output.display().to_string(),
        ..MuxResult::default()
    };

    let ffmpeg_args = vec![
        "-hide_banner".to_string(),
        "-y".to_string(),
        "-f".to_string(),
        "mjpeg".to_string(),
        "-framerate".to_string(),
        spec.fps.to_string(),
        "-i".to_string(),
        spec.stream.display().to_string(),
        "-f".to_string(),
        "avi".to_string(),
        "-c:v".to_string(),
        "copy".to_string(),
        "-r".to_string(),
        spec.fps.to_string(),
        spec.output.display().to_string(),
    ];
    res.ffmpeg_cmd = format!("{} {}", spec.ffmpeg, ffmpeg_args.join(" "));

    let out = Command::new(&spec.ffmpeg)
        .args(&ffmpeg_args)
        .output()
        .with_context(|| format!("run {} (install ffmpeg, or set --ffmpeg)", spec.ffmpeg))?;
    res.exit_code = out.status.code().unwrap_or(-1);
    res.stderr_tail = tail(&String::from_utf8_lossy(&out.stderr), 400);
    if !out.status.success() {
        return Err(anyhow!(
            "ffmpeg exited {:?}: {}",
            out.status.code(),
            res.stderr_tail
        ));
    }

    probe(spec, &mut res)?;
    Ok(res)
}

fn probe(spec: &MuxSpec, res: &mut MuxResult) -> Result<()> {
    let args = vec![
        "-v".to_string(),
        "error".to_string(),
        "-select_streams".to_string(),
        "v:0".to_string(),
        "-count_frames".to_string(),
        "-show_entries".to_string(),
        "stream=codec_name,avg_frame_rate,r_frame_rate,nb_read_frames,duration".to_string(),
        "-of".to_string(),
        "json".to_string(),
        spec.output.display().to_string(),
    ];
    res.ffprobe_cmd = format!("{} {}", spec.ffprobe, args.join(" "));

    let out = Command::new(&spec.ffprobe)
        .args(&args)
        .output()
        .with_context(|| format!("run {} (install ffmpeg, or set --ffprobe)", spec.ffprobe))?;
    if !out.status.success() {
        return Err(anyhow!(
            "ffprobe failed on {}: {}",
            spec.output.display(),
            tail(&String::from_utf8_lossy(&out.stderr), 300)
        ));
    }

    let v: serde_json::Value =
        serde_json::from_slice(&out.stdout).context("ffprobe returned invalid JSON")?;
    let st = v
        .get("streams")
        .and_then(|s| s.get(0))
        .ok_or_else(|| anyhow!("ffprobe found no video stream in {}", spec.output.display()))?;

    res.probe_codec = st
        .get("codec_name")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    res.probe_fps = st
        .get("avg_frame_rate")
        .and_then(|x| x.as_str())
        .and_then(parse_rate)
        .unwrap_or(0.0);
    res.probe_frames = st
        .get("nb_read_frames")
        .and_then(|x| x.as_str())
        .and_then(|x| x.parse().ok())
        .unwrap_or(0);
    res.probe_duration_s = st
        .get("duration")
        .and_then(|x| x.as_str())
        .and_then(|x| x.parse().ok())
        .unwrap_or(0.0);
    Ok(())
}

fn parse_rate(s: &str) -> Option<f64> {
    let (n, d) = s.split_once('/')?;
    let n: f64 = n.parse().ok()?;
    let d: f64 = d.parse().ok()?;
    if d == 0.0 {
        None
    } else {
        Some(n / d)
    }
}

fn tail(s: &str, n: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= n {
        s.to_string()
    } else {
        chars[chars.len() - n..].iter().collect()
    }
}

/// True when a program is on PATH. Used for an early, clear error message.
pub fn have(program: &str) -> bool {
    which(program).is_some()
}

pub fn which(program: &str) -> Option<PathBuf> {
    if program.contains('/') {
        let p = Path::new(program);
        return if p.is_file() { Some(p.to_path_buf()) } else { None };
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|d| d.join(program))
        .find(|p| p.is_file())
}
