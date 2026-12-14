//! camprobe: read the real device and the real I2C bus, and print what is
//! there. Run it before you buy and again after you wire the ribbon.
//!
//!   camprobe --device /dev/video0
//!   camprobe --modes --device /dev/video0     (runs v4l2-ctl, a FOSS binary)
//!   camprobe --module --bus /dev/i2c-1 --addr 0x50 --len 128
//!   camprobe --gyro /dev/i2c-1

use oneplus_isp_node::{capture, gyro, mux};
use std::path::Path;
use std::process::Command;

fn arg(args: &[String], key: &str) -> Option<String> {
    args.iter()
        .position(|a| a == key)
        .and_then(|i| args.get(i + 1).cloned())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!(
            "camprobe: probe real hardware, no guesses\n\
             \n  --device PATH   kernel view: driver, card, current format and interval\n\
             \n  --modes         also print every mode, using the v4l2-ctl binary\n\
             \n  --json          machine readable\n\
             \n  --module        read a module EEPROM over I2C (default bus /dev/i2c-1, addr 0x50)\n\
             \n  --bus PATH      I2C bus for --module or --gyro\n\
             \n  --addr HEX      EEPROM address\n\
             \n  --len N         EEPROM bytes to read\n\
             \n  --gyro [BUS]    read WHO_AM_I of an MPU6050 at 0x68"
        );
        return;
    }

    if args.iter().any(|a| a == "--module") {
        let bus = arg(&args, "--bus").unwrap_or_else(|| "/dev/i2c-1".into());
        let addr = match arg(&args, "--addr") {
            Some(s) => match u16::from_str_radix(s.trim_start_matches("0x"), 16) {
                Ok(v) => v,
                Err(_) => {
                    eprintln!("error: --addr must be hex, e.g. 0x50");
                    std::process::exit(1);
                }
            },
            None => 0x50,
        };
        let len = arg(&args, "--len")
            .and_then(|s| s.parse().ok())
            .unwrap_or(128usize);
        match gyro::read_eeprom(&bus, addr, len) {
            Ok(bytes) => {
                println!("EEPROM {bus} addr 0x{addr:02x}, {} bytes", bytes.len());
                for (i, chunk) in bytes.chunks(16).enumerate() {
                    let hex: Vec<String> = chunk.iter().map(|b| format!("{b:02x}")).collect();
                    println!("{:04x}  {}", i * 16, hex.join(" "));
                }
                println!(
                    "prefix: {}",
                    bytes
                        .iter()
                        .take(16)
                        .map(|b| format!("{b:02x}"))
                        .collect::<String>()
                );
            }
            Err(e) => {
                eprintln!("error: {e:#}");
                eprintln!("BLOCKED: no module answered on that bus");
                std::process::exit(2);
            }
        }
        return;
    }

    if let Some(i) = args.iter().position(|a| a == "--gyro") {
        let bus = args
            .get(i + 1)
            .filter(|s| !s.starts_with("--"))
            .cloned()
            .or_else(|| arg(&args, "--bus"))
            .unwrap_or_else(|| "/dev/i2c-1".into());
        match gyro::probe(&bus) {
            Some(who) => println!("MPU6050 at 0x68 on {bus}: WHO_AM_I=0x{who:02x}"),
            None => {
                eprintln!("no MPU6050 answered at 0x68 on {bus}");
                std::process::exit(2);
            }
        }
        return;
    }

    let device = arg(&args, "--device").unwrap_or_else(|| "/dev/video0".into());
    match capture::probe(Path::new(&device)) {
        Ok(v) => {
            if args.iter().any(|a| a == "--json") {
                println!("{}", serde_json::to_string_pretty(&v).unwrap());
            } else {
                println!("device : {}", v["device"].as_str().unwrap_or(""));
                println!("driver : {}", v["driver"].as_str().unwrap_or(""));
                println!("card   : {}", v["card"].as_str().unwrap_or(""));
                println!("bus    : {}", v["bus_info"].as_str().unwrap_or(""));
                println!("capture: {}", v["can_capture"]);
                let f = &v["current_format"];
                println!(
                    "format : {}x{} {}",
                    f["width"],
                    f["height"],
                    f["fourcc"].as_str().unwrap_or("")
                );
                let i = &v["current_interval"];
                println!("interval: {}/{} s", i["numerator"], i["denominator"]);
            }

            if args.iter().any(|a| a == "--modes") {
                println!("\nfull mode list from v4l2-ctl:");
                match mux::which("v4l2-ctl") {
                    Some(_) => {
                        let out = Command::new("v4l2-ctl")
                            .args(["-d", &device, "--list-formats-ext"])
                            .output();
                        match out {
                            Ok(o) if o.status.success() => {
                                print!("{}", String::from_utf8_lossy(&o.stdout))
                            }
                            Ok(o) => eprintln!(
                                "v4l2-ctl failed: {}",
                                String::from_utf8_lossy(&o.stderr)
                            ),
                            Err(e) => eprintln!("v4l2-ctl: {e}"),
                        }
                    }
                    None => eprintln!("BLOCKED: v4l2-ctl not installed (package v4l-utils)"),
                }
            }
        }
        Err(e) => {
            eprintln!("error: {e:#}");
            eprintln!("BLOCKED: no V4L2 device at {device}");
            std::process::exit(2);
        }
    }
}
