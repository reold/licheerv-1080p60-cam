# Hardware runbook: prove 1080p60 on the LicheeRV Nano

This is the field guide. Follow it in order. Do not skip step 3: raw capture
before this node, or you will blame the wrong layer.

Target build, from the research log:

| Part | Note | Price seen 14 Dec 2026 |
|---|---|---|
| LicheeRV Nano W (SG2002) | 1080p MJPG encoder proven on NanoKVM | ₹1,950 |
| IMX327 or IMX462 CSI module | STARVIS, native 1080p60, CVITEK driver exists | ~₹1,950 |
| microSD 64 GB U3 | 1080p60 MJPEG is large | ₹600 |
| MPU6050 breakout | gyro for Gyroflow | ₹120 |
| USB-C supply, 5 V 2 A | under-power causes dropped buffers | — |

Total about ₹4,600. This is cheaper than the RK3566 route in the log, and it
gives MJPEG instead of H.264.

---

## 1. Wiring

Power off before you touch a ribbon. Ribbon connectors are not hot-plug.

### Camera ribbon

1. Find pin 1. It is marked on the board silkscreen and with a coloured or
   raised line on the ribbon.
2. Lift the black latch, slide the ribbon fully home, press the latch down.
3. The gold contacts face the board's contacts. Check this twice.
4. Keep the ribbon short, under 15 cm. A long or twisted ribbon at 60 fps
   gives lane errors. You will see that as `hw.errors` failing, not as a dead
   camera.

**Confirm, do not assume:** the LicheeRV Nano CSI connector pin count and the
lane count it uses. Check the silkscreen and the Sipeed wiki for your board
revision. The camera module must have the same pin count and lane count. A
4-lane module works on a 2-lane board only if the module supports 2-lane mode.

### MPU6050

| Module pin | Board pin |
|---|---|
| VCC | 3.3 V |
| GND | GND |
| SDA | I2C SDA |
| SCL | I2C SCL |
| AD0 | GND (sets address 0x68) |
| INT | not connected |

Most breakouts have pull-ups. If yours does not, add 4.7 kΩ to 3.3 V on SDA
and SCL.

Check it:

```
sudo apt install -y i2c-tools
i2cdetect -y 1            # expect 68
./target/release/camprobe --gyro /dev/i2c-1
```

---

## 2. Board image and build

Use the Sipeed Debian image for the LicheeRV Nano. Bring up network and SSH
first. Then:

```
sudo apt update
sudo apt install -y build-essential ffmpeg v4l-utils i2c-tools curl
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
. "$HOME/.cargo/env"

git clone <this repo> && cd licheerv-1080p60-cam   # or copy the folder over scp
CARGO_BUILD_JOBS=2 cargo build --release
```

No `libclang` is needed. That is the reason this project does not use the
`v4l` crate.

Give the board swap if the build runs out of memory:

```
sudo fallocate -l 1G /swap && sudo chmod 600 /swap
sudo mkswap /swap && sudo swapon /swap
```

---

## 3. Prove raw 60 fps **before** this node

This step separates "sensor and overlay are fine" from "the node is wrong".

```
v4l2-ctl -d /dev/video0 --list-formats-ext
```

Look for `1920x1080` with `MJPG` and `60.000`. If 60 fps is not listed, stop.
The device tree, the sensor mode, or the lane mapping is wrong. This node
cannot fix that.

```
# grab 600 frames with the kernel tool, not with this node
v4l2-ctl -d /dev/video0 \
  --set-fmt-video=width=1920,height=1080,pixelformat=MJPG \
  --set-parm=60 \
  --stream-mmap --stream-count=600 --stream-to=/tmp/raw.mjpeg

ls -l /tmp/raw.mjpeg
ffprobe -v error -f mjpeg -count_frames \
  -show_entries stream=nb_read_frames -of default=nw=1 /tmp/raw.mjpeg
```

600 frames should take about 10 s. If it takes 20 s, the sensor is running at
30 fps and `--set-parm=60` was ignored. That is a driver or overlay problem.

---

## 4. Prove 1080p60 with this node

```
./target/release/camprobe --device /dev/video0 --modes

./target/release/camd --device /dev/video0 --duration 60 \
  --out out/run60 --gyro-bus /dev/i2c-1
```

Read the table. Every `measured` row must say PASS. The `declared` rows are
arithmetic and are labelled as such.

```
./target/release/camverify judge out/run60/session.json
```

This re-judges the saved record. It runs the same rules, so the answer cannot
change by moving the file to another machine.

Check the output file by hand, with a real FOSS tool:

```
ffprobe -v error -select_streams v:0 -count_frames \
  -show_entries stream=codec_name,avg_frame_rate,nb_read_frames,duration \
  -of default=nw=1 out/run60/clip.avi
```

Expect `codec_name=mjpeg`, `avg_frame_rate=60/1`, and a frame count equal to
the capture.

---

## 5. Long run, and the numbers that matter

```
# one hour, the length a real ride needs
./target/release/camd --device /dev/video0 --duration 3600 --out out/long

du -h out/long/stream.mjpeg
dmesg | tail -50
```

At 40 Mbit/s, one hour is about 18 GB. A cheap card will stall. If
`hw.drops` fails only after 20 minutes, the card is the cause, not the camera.

Check the bit rate: `bytes * 8 / seconds / 1e6` should be 15 to 45 Mbit/s for
1080p60 MJPEG of normal scenes. A very low rate means a broken frame or a
static image.

---

## 6. Gyro for Gyroflow

```
./target/release/camd --duration 60 --gyro-bus /dev/i2c-1 --out out/sync
head -3 out/sync/gyro.csv
```

The CSV uses the same clock as the frame timestamps (`CLOCK_MONOTONIC`), so
Gyroflow can align them. Move the camera sharply during the test and check
that `gx`, `gy`, `gz` change. A flat line means the wrong I2C address or a
sleeping chip.

---

## 7. When a check fails

| Failing check | First thing to look at |
|---|---|
| `hw.device` | `camprobe`; is it `/dev/video0`, and is it a capture node? |
| `hw.format` | `v4l2-ctl --list-formats-ext`; the driver does not offer that mode |
| `hw.interval` | `--set-parm` ignored; sensor is in a fixed 30 fps mode |
| `hw.fps` | timestamps say the truth; check `dmesg`, power, ribbon, SD card |
| `hw.drops` | too few buffers, slow SD card, CPU load, under-voltage |
| `hw.errors` | MIPI signal: shorten the ribbon, reseat it, check the clock lane |
| `hw.frame_size` | frames too small: sensor sends black, or the ISP is not running |
| `mux.run` | `ffmpeg` missing, or the stream file does not start with a JPEG SOI |
| `mux.fps` | the muxer was told 60 but the input had fewer frames |
| `mux.frames` | truncated last frame; the SD filled, or the process was killed |
| `budget.mipi` | wrong lane rate in the profile, or the module is 4-lane |

The note from the research log holds: `No link between dphy and sensor` means
the lane mapping or the clock is wrong in the device tree. It does not mean
the sensor is dead.

---

## 8. What this runbook does not cover

- Writing a new sensor driver. The CVITEK stack ships OV5647, GC2083, IMX219,
  and the community added IMX327 and IMX462. Start from a sensor that already
  streams.
- ISP tuning for a new lens. That is a separate job, and it changes colour,
  not frame rate.
- H.264. SG2002 gives MJPEG at 1080p60. Budget the space.
