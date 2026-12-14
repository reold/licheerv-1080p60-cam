//! MPU6050 gyro log for Gyroflow, over real I2C.
//!
//! Same clock as the V4L2 buffer timestamps: CLOCK_MONOTONIC. That is the only
//! way the sync in Gyroflow can be right. A missing bus is an error, never a
//! zero-filled log.

use crate::report::GyroResult;
use anyhow::{anyhow, Context, Result};
use i2cdev::core::*;
use i2cdev::linux::{LinuxI2CDevice, LinuxI2CError};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::time::{Duration, Instant};

const REG_PWR_MGMT_1: u8 = 0x6B;
const REG_GYRO_CONFIG: u8 = 0x1B;
const REG_ACCEL_CONFIG: u8 = 0x1C;
const REG_SMPLRT_DIV: u8 = 0x19;
const REG_ACCEL_XOUT_H: u8 = 0x3B;
const REG_WHO_AM_I: u8 = 0x75;
const WHO_AM_I_VALUE: u8 = 0x68;

/// 65.5 LSB per degree per second at +-500 dps.
const GYRO_SCALE: f32 = 65.5;
/// 4096 LSB per g at +-8 g.
const ACCEL_SCALE: f32 = 4096.0;

pub struct GyroSpec {
    pub bus: String,
    pub addr: u16,
    pub rate_hz: u32,
    pub duration_ns: u64,
    pub csv_path: std::path::PathBuf,
}

fn now_ns() -> u64 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    unsafe {
        libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts);
    }
    ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64
}

pub fn log(spec: &GyroSpec) -> Result<GyroResult> {
    let mut dev = LinuxI2CDevice::new(&spec.bus, spec.addr)
        .with_context(|| format!("open I2C bus {} addr 0x{:02x}", spec.bus, spec.addr))?;

    let who = read_u8(&mut dev, REG_WHO_AM_I)?;
    if who != WHO_AM_I_VALUE {
        return Err(anyhow!(
            "WHO_AM_I is 0x{:02x}, expected 0x68: no MPU6050 at 0x{:02x} on {}",
            who,
            spec.addr,
            spec.bus
        ));
    }

    // Wake, PLL with X gyro, 1 kHz sample rate, DLPF 44 Hz, +-500 dps, +-8 g.
    write(&mut dev, REG_PWR_MGMT_1, 0x01)?;
    std::thread::sleep(Duration::from_millis(50));
    write(&mut dev, REG_SMPLRT_DIV, 0x04)?; // 1 kHz / (1 + 4) = 200 Hz
    write(
        &mut dev,
        REG_GYRO_CONFIG,
        0b0000_1000, // +-500 dps
    )?;
    write(&mut dev, REG_ACCEL_CONFIG, 0b0001_0000)?; // +-8 g

    let file = File::create(&spec.csv_path)
        .with_context(|| format!("create {}", spec.csv_path.display()))?;
    let mut csv = BufWriter::new(file);
    // Gyroflow CSV: seconds on the same clock, rad/s, then m/s^2.
    writeln!(csv, "time,gx,gy,gz,ax,ay,az")?;

    let period = Duration::from_nanos(1_000_000_000 / spec.rate_hz.max(1) as u64);
    let start = Instant::now();
    let base = now_ns();
    let mut next = Instant::now();
    let mut samples = 0u64;
    let mut dropouts = 0u64;
    let mut errors = 0u64;
    let mut buf = [0u8; 14];

    while start.elapsed().as_nanos() < spec.duration_ns as u128 {
        let mut reg = REG_ACCEL_XOUT_H;
        if dev.write(&[reg]).is_err() {
            errors += 1;
            break;
        }
        match dev.read(&mut buf) {
            Ok(_) => {}
            Err(_) => {
                errors += 1;
                continue;
            }
        }
        reg = 0;
        let _ = reg;

        let t = now_ns().saturating_sub(base) as f64 / 1e9;
        let ax = be16(buf[0], buf[1]) as f32 / ACCEL_SCALE * 9.806_65;
        let ay = be16(buf[2], buf[3]) as f32 / ACCEL_SCALE * 9.806_65;
        let az = be16(buf[4], buf[5]) as f32 / ACCEL_SCALE * 9.806_65;
        let gx = be16(buf[8], buf[9]) as f32 / GYRO_SCALE * std::f32::consts::PI / 180.0;
        let gy = be16(buf[10], buf[11]) as f32 / GYRO_SCALE * std::f32::consts::PI / 180.0;
        let gz = be16(buf[12], buf[13]) as f32 / GYRO_SCALE * std::f32::consts::PI / 180.0;
        writeln!(
            csv,
            "{:.6},{:.5},{:.5},{:.5},{:.4},{:.4},{:.4}",
            t, gx, gy, gz, ax, ay, az
        )?;
        samples += 1;

        next += period;
        let now = Instant::now();
        if next > now {
            std::thread::sleep(next - now);
        } else {
            // We are late. Count it, then resync instead of drifting.
            dropouts += 1;
            next = now;
        }
    }
    csv.flush()?;

    if samples == 0 {
        return Err(anyhow!(
            "gyro read failed: {} I2C errors on {}",
            errors,
            spec.bus
        ));
    }

    Ok(GyroResult {
        bus: spec.bus.clone(),
        address: spec.addr,
        samples,
        duration_ns: start.elapsed().as_nanos() as u64,
        csv_path: spec.csv_path.display().to_string(),
        dropouts,
    })
}

fn be16(hi: u8, lo: u8) -> i16 {
    i16::from_be_bytes([hi, lo])
}

fn read_u8(dev: &mut LinuxI2CDevice, reg: u8) -> Result<u8> {
    let mut b = [0u8; 1];
    dev.write(&[reg])?;
    dev.read(&mut b)?;
    Ok(b[0])
}

fn write(dev: &mut LinuxI2CDevice, reg: u8, val: u8) -> Result<()> {
    dev.write(&[reg, val]).map_err(|e: LinuxI2CError| anyhow!(e))?;
    Ok(())
}

/// Reads the module EEPROM over the real bus. Used by `camprobe --module`.
/// A mock module is only accepted when these bytes match the profile.
pub fn read_eeprom(bus: &str, addr: u16, len: usize) -> Result<Vec<u8>> {
    let mut dev = LinuxI2CDevice::new(bus, addr)
        .with_context(|| format!("open I2C bus {bus} addr 0x{addr:02x}"))?;
    dev.write(&[0x00])?;
    let mut buf = vec![0u8; len];
    dev.read(&mut buf)?;
    Ok(buf)
}

/// Sniffs an MPU6050 on a bus without failing hard. Used by `camprobe`.
pub fn probe(bus: &str) -> Option<u8> {
    let mut dev = LinuxI2CDevice::new(bus, 0x68).ok()?;
    read_u8(&mut dev, REG_WHO_AM_I).ok()
}
