# agent.md

Read this before you touch the code. It records where the work came from,
where it is now, and what to do next.

## Where we came from

1. A research log (`1080p60-actioncam-research 3.md`, 14 Dec 2026) about a
   cheap 1080p60 action camera in India, with Gyroflow, open software only.
   Key facts taken from it:
   - 1080p60 means 124.4 Mpix/s.
   - SG2002 (LicheeRV Nano) ISP is rated 5M@30, JPEG max 2880x1620@30;
     NanoKVM-OS shows 1080p JPEG near 100 fps and about 250 Mpix/s with a mild
     overclock. So the encoder is not the wall; the **sensor driver** is.
   - The CVITEK stack ships OV5647, GC2083, IMX219; the community added IMX327
     and IMX462. There is no IMX415 driver. A 60 fps sensor with a driver is
     the open door.
   - Rockchip IMX766 data (4 lanes, link 350/436/1248 MHz) comes from the GPL
     kernel driver. No CVITEK IMX766 driver exists.
   - Per-module facts: EEPROM at 0x50, VCM/OIS at 0x72, sensor at 0x1a.
2. The user asked for a "highly verifiable" Rust system that mocks a OnePlus
   replacement camera and runs a realistic LicheeRV Nano ISP pipeline with the
   original FOSS binaries, at 1080p60.
3. The user then defined verifiable: **"if the software system works then it
   must work on hardware too."** That changed the design. Simulation was
   dropped. The node now has one code path: real V4L2, real I2C, real
   `ffmpeg`/`ffprobe`, and a judge that fails closed.

## Where we are

Built and tested on x86_64 Linux (Rust 1.100.1; `Cargo.toml` sets the
minimum to 1.75):

- `src/v4l2.rs`: V4L2 layer, `libc` only. Ioctl numbers are computed from
  struct sizes with the kernel `_IOC` rules, so they are correct on 32-bit ARM
  too. Tests pin the numbers to `videodev2.h` values. Those two tests are
  `#[cfg(target_pointer_width = "64")]`, because the 32-bit sizes differ.
- `src/capture.rs`: open, QUERYCAP, S_FMT, S_PARM, REQBUFS, QUERYBUF, mmap,
  QBUF, DQBUF, STREAMON/OFF; per-frame CSV; drop and error counting.
- `src/mux.rs`: runs `ffmpeg` then `ffprobe` and records the exact command
  lines as provenance.
- `src/gyro.rs`: MPU6050 over `i2cdev`, `CLOCK_MONOTONIC`, Gyroflow CSV.
- `src/judge.rs`: 16 rules, each marked `measured` or `declared`. Missing
  evidence fails. `tests/judge_rules.rs` breaks one value at a time and
  demands the matching failure (19 tests). `tests/profiles.rs` checks the
  shipped profiles (4 tests).
- Bins: `camd` (record and judge), `camverify` (run / judge a saved record /
  budgets), `camprobe` (kernel view, EEPROM, MPU6050).

Not done yet, and the agent must not pretend otherwise:

- **It has never run on an SG2002 board.** No camera node, no `/dev/video0`
  in the build environment.
- The `mux` path has never been run end to end, because `ffmpeg` was not
  installed in the build environment.
- The IMX327 lane rate (2 lanes, 1440 Mbit/s) in the profile is declared, not
  confirmed against a module datasheet.
- No byte count, frame rate or thermal number has been measured on real
  hardware.

Decision already made, do not undo without a reason:

- The `v4l` crate was removed. It pulls `v4l2-sys-mit`, which runs `bindgen`
  and needs `libclang` at build time. On a 2-core board that is slow and
  fragile. Do not add it back.
- No simulated data path. Do not add a `--fake` or `--replay` flag to make a
  test pass.

## Where we should go

In this order. Each step has a pass condition.

1. **Laptop smoke test** (Dell Latitude E7250, built-in 720p30 camera).
   Run `camprobe`, `camd --duration 10`, `camverify judge`.
   Pass condition: capture runs, `session.json` has timestamps and frames, and
   `hw.format`/`hw.interval`/`hw.fps` fail for the honest reason (720p30). Any
   other failure is a bug in the code.
2. **USB 1080p60 MJPG camera on the laptop.** Pass condition: `hw.fps` PASS
   with 60.0 measured, `mux.fps` 60.000, `mux.frames` equal. This proves the
   whole path except the ISP.
3. **Board bring-up.** Radxa/Sipeed image, SSH, `camprobe --modes`. Pass
   condition: the kernel lists 1920x1080 MJPG 60.
4. **Raw 60 fps** with `v4l2-ctl --stream-count=600`. Pass condition: 600
   frames in about 10 s. If not, fix the overlay or the sensor mode; do not
   change this code.
5. **Node at 1080p60.** `camd --duration 60`. Pass condition: verdict PASS
   with every `measured` row green.
6. **One hour run.** Pass condition: `hw.drops` still 0, `dmesg` clean, file
   about 18 GB at 40 Mbit/s.
7. **Gyro and Gyroflow.** Pass condition: gyro CSV rate 200 Hz, motion shows
   up, Gyroflow syncs.
8. Later, only if needed: ISP tuning for the lens, a case, a battery.

## How to check your own work

```
cargo build --release
cargo test
./target/release/camverify budgets --profile profiles/licheerv-nano-imx327-1080p60.json
./target/release/camd --device /dev/video0 --duration 10 --out /tmp/x   # exit 2 when blocked
```

`cargo test` proves the rules, not the camera. Never write "works" from a test
of your own fixture.

## Rules for the next agent

- Every accepted number must come from the kernel, the I2C bus, or `ffprobe`.
- A missing tool or device is exit 2 and the word BLOCKED. Never a pass.
- Keep the kernel error text in messages (`{e:#}`), so `ENODEV`, `EBUSY` and
  `ENOENT` stay visible.
- Do not claim a frame rate you did not measure from buffer timestamps.
- Keep the report honest: say what was checked, on what machine, and what was
  not checked.
