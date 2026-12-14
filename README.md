# licheerv-1080p60-cam

A 1080p60 camera node for the **LicheeRV Nano (SG2002)**, written in Rust.
It drives a real camera module, writes a real MJPEG stream, muxes it with
`ffmpeg`, logs a gyro for Gyroflow, and then **judges its own work**.

The OnePlus replacement module is described in data (`profiles/*.json`), not in
code. To change the module you change a file, not the program.

## The one design rule

> If a check passes, a real device said so.

- No fake frames, no simulated sensor, no mock driver in the data path.
- A missing device, a missing `ffmpeg`, or a missing timestamp is a **failure**,
  never a skip.
- Arithmetic against a datasheet is marked `declared` and never sold as proof.

## What it checks

| Check | Evidence | Meaning |
|---|---|---|
| `hw.device` | measured | V4L2 driver and card read from the kernel |
| `hw.format` | measured | the kernel gave 1920x1080 MJPG |
| `hw.interval` | measured | the kernel interval is exactly 1/60 s |
| `hw.fps` | measured | frame rate from **buffer timestamps**, not wall clock |
| `hw.length` | measured | at least 10 s and 95 % of the expected frame count |
| `hw.drops` | measured | no gaps in the driver `sequence` counter |
| `hw.errors` | measured | no `V4L2_BUF_FLAG_ERROR` buffers |
| `hw.frame_size` | measured | 8 KiB to 4 MiB per frame |
| `file.stream` | measured | bytes on disk equal bytes captured |
| `mux.run` | measured | `ffmpeg` exit 0 |
| `mux.fps` | measured | `ffprobe` says 60.000 |
| `mux.frames` | measured | `ffprobe` frame count equals captured frame count |
| `gyro.log` | measured | 120 to 260 Hz, optional, warning only |
| `budget.present` | declared | the profile budget loaded, so the rows below exist |
| `budget.isp` | declared | 124.4 Mpix/s fits the 5M@30 ISP rating |
| `budget.jpeg` | declared | 124.4 Mpix/s fits the 2880x1620@30 JPEG rating |
| `budget.mipi` | declared | payload fits the declared link budget |

## Commands

Need Rust 1.75 or newer (`rust-version` in `Cargo.toml`). Built and tested
here with 1.100.1.

```
cargo build --release

# before you buy, and after you wire: what does the kernel say?
./target/release/camprobe --device /dev/video0 --modes

# arithmetic only, no hardware needed
./target/release/camverify budgets --profile profiles/licheerv-nano-imx327-1080p60.json

# record and judge in one step
./target/release/camd --device /dev/video0 --duration 60 \
  --out out/run60 --gyro-bus /dev/i2c-1

# re-judge a record made on the board, anywhere
./target/release/camverify judge out/run60/session.json
```

Exit codes: `0` = PASS, `1` = FAIL, `2` = BLOCKED (no hardware path, nothing
was proven).

## Output of one run

```
out/run60/stream.mjpeg   raw MJPEG frames, in order
out/run60/frames.csv     index, sequence, ts_ns, len, error, write_ns
out/run60/clip.avi       ffmpeg output, checked with ffprobe
out/run60/gyro.csv       time, gx, gy, gz, ax, ay, az for Gyroflow
out/run60/session.json   every measured value
out/run60/verdict.json   the judgement, per check
```

## Hardware runbook

See [docs/HARDWARE.md](docs/HARDWARE.md). It has the wiring, the overlay
steps, the board build, and the exact commands that prove 1080p60.

## Layout

```
src/v4l2.rs      V4L2 ioctl layer, pure Rust, no libclang
src/capture.rs   open, negotiate, mmap, stream, measure
src/gyro.rs      MPU6050 over I2C, same clock as the frames
src/mux.rs       ffmpeg and ffprobe, real binaries only
src/profile.rs   profiles and datasheet budgets
src/judge.rs     the rules, and the evidence class of each rule
src/node.rs      one code path for camd and camverify
src/bin/         camd, camverify, camprobe
profiles/        module descriptors, one JSON per camera
tests/           judge rules and profile arithmetic
```

## Why no `v4l` crate

`v4l` needs `v4l2-sys-mit`, which runs `bindgen` and needs `libclang` at build
time. On a 2-core board that is slow and fragile. `src/v4l2.rs` needs only
`libc`. Its ioctl numbers are computed from struct sizes with the kernel macro
rules, so they stay correct on 32-bit ARM. The tests pin them to the values in
`videodev2.h` on a 64-bit ABI; on 32-bit ARM the sizes differ, so those two
tests are skipped there.

## Limits, stated plainly

- The code compiles and its rules are tested on x86_64 Linux. **It has not yet
  run on an SG2002 board.** See `agent.md` for the current state.
- The IMX327 lane rate in the shipped profile is a declared input. Confirm it
  against the module you buy before you trust `budget.mipi`.
- There is no CVITEK driver for the OnePlus IMX766 module. The mock profile
  makes the EEPROM check real; it does not make video appear.
