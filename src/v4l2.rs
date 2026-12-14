//! Minimal V4L2 user-space layer, pure Rust, no bindgen and no libclang.
//!
//! Why not the `v4l` crate: it pulls in `v4l2-sys-mit`, which runs `bindgen`
//! and needs `libclang` at build time. On a 2-core SG2002 board that is a slow,
//! fragile build step for a camera node. This module needs only `libc`.
//!
//! Why the ioctl numbers are computed, not written down: `_IOWR` encodes the
//! size of the argument struct. On a 32-bit ARM board `v4l2_buffer` is smaller
//! than on this development machine, so a hard-coded number is a classic
//! "works on my desk, fails on the board" bug. Here the number is built from
//! `size_of::<T>()` with the same rules as the kernel macro, so it is right on
//! any Linux ABI. The tests pin the results to the values in `videodev2.h`.

use std::io;
use std::mem::size_of;
use std::os::unix::io::RawFd;

pub const VIDIOC_QUERYCAP: u64 = 0x8068_5600;

pub const V4L2_BUF_TYPE_VIDEO_CAPTURE: u32 = 1;
pub const V4L2_MEMORY_MMAP: u32 = 1;
pub const V4L2_FIELD_NONE: u32 = 1;
/// V4L2_BUF_FLAG_ERROR: the buffer content is damaged.
pub const V4L2_BUF_FLAG_ERROR: u32 = 0x0000_0040;
/// V4L2_CAP_VIDEO_CAPTURE.
pub const V4L2_CAP_VIDEO_CAPTURE: u32 = 0x0000_0001;

const IOC_NRBITS: u32 = 8;
const IOC_TYPEBITS: u32 = 8;
const IOC_SIZEBITS: u32 = 14;
const IOC_NRSHIFT: u32 = 0;
const IOC_TYPESHIFT: u32 = IOC_NRSHIFT + IOC_NRBITS;
const IOC_SIZESHIFT: u32 = IOC_TYPESHIFT + IOC_TYPEBITS;
const IOC_DIRSHIFT: u32 = IOC_SIZESHIFT + IOC_SIZEBITS;
const IOC_WRITE: u32 = 1;
const IOC_READ: u32 = 2;
const V: u32 = b'V' as u32;

const fn ioc(dir: u32, ty: u32, nr: u32, size: usize) -> u64 {
    ((dir as u64) << IOC_DIRSHIFT)
        | (((size as u64) & ((1 << IOC_SIZEBITS) - 1)) << IOC_SIZESHIFT)
        | ((ty as u64) << IOC_TYPESHIFT)
        | ((nr as u64) << IOC_NRSHIFT)
}

const fn iowr<T>(nr: u32) -> u64 {
    ioc(IOC_READ | IOC_WRITE, V, nr, size_of::<T>())
}
const fn iow<T>(nr: u32) -> u64 {
    ioc(IOC_WRITE, V, nr, size_of::<T>())
}

fn ioctl_req<T>(fd: RawFd, req: u64, arg: &mut T) -> io::Result<()> {
    let r = unsafe { libc::ioctl(fd, req as libc::c_ulong, arg as *mut T) };
    if r < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Structs. Layouts are copied from linux/videodev2.h with repr(C), so they
// match the kernel on every ABI. Sizes are asserted in the tests.
// ---------------------------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy)]
pub struct V4l2Capability {
    pub driver: [u8; 16],
    pub card: [u8; 32],
    pub bus_info: [u8; 32],
    pub version: u32,
    pub capabilities: u32,
    pub device_caps: u32,
    pub reserved: [u32; 3],
}

impl Default for V4l2Capability {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

impl V4l2Capability {
    pub fn driver_str(&self) -> String {
        cstr(&self.driver)
    }
    pub fn card_str(&self) -> String {
        cstr(&self.card)
    }
    pub fn bus_str(&self) -> String {
        cstr(&self.bus_info)
    }
    pub fn can_capture(&self) -> bool {
        (self.capabilities & V4L2_CAP_VIDEO_CAPTURE) != 0
            || (self.device_caps & V4L2_CAP_VIDEO_CAPTURE) != 0
    }
}

fn cstr(b: &[u8]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..end]).trim().to_string()
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct V4l2PixFormat {
    pub width: u32,
    pub height: u32,
    pub pixelformat: u32,
    pub field: u32,
    pub bytesperline: u32,
    pub sizeimage: u32,
    pub colorspace: u32,
    pub priv_: u32,
    pub flags: u32,
    pub ycbcr_enc: u16,
    pub quantization: u16,
    pub xfer_func: u16,
}

#[repr(C)]
pub union V4l2FormatBody {
    pub pix: V4l2PixFormat,
    pub raw: [u8; 204],
}

#[repr(C)]
pub struct V4l2Format {
    pub type_: u32,
    pub body: V4l2FormatBody,
}

impl V4l2Format {
    pub fn pix(type_: u32) -> Self {
        V4l2Format {
            type_,
            body: V4l2FormatBody {
                raw: [0u8; 204],
            },
        }
    }
    pub fn pixfmt(&self) -> V4l2PixFormat {
        unsafe { self.body.pix }
    }
    pub fn set_pix(&mut self, p: V4l2PixFormat) {
        self.body = V4l2FormatBody { pix: p };
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct V4l2RequestBuffers {
    pub count: u32,
    pub type_: u32,
    pub memory: u32,
    pub capabilities: u32,
    pub reserved: [u32; 1],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct V4l2Timecode {
    pub type_: u32,
    pub flags: u32,
    pub frames: u8,
    pub seconds: u8,
    pub minutes: u8,
    pub hours: u8,
    pub userbits: [u8; 4],
}

impl Default for V4l2Timecode {
    fn default() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[repr(C)]
pub union V4l2BufM {
    pub offset: u32,
    pub userptr: libc::c_ulong,
    pub planes: *mut libc::c_void,
    pub fd: i32,
}

#[repr(C)]
pub struct V4l2Buffer {
    pub index: u32,
    pub type_: u32,
    pub bytesused: u32,
    pub flags: u32,
    pub field: u32,
    pub timestamp: libc::timeval,
    pub timecode: V4l2Timecode,
    pub sequence: u32,
    pub memory: u32,
    pub m: V4l2BufM,
    pub length: u32,
    pub reserved2: u32,
    pub request_fd: i32,
    pub reserved: u32,
}

impl V4l2Buffer {
    pub fn new(type_: u32, index: u32) -> Self {
        let mut b: V4l2Buffer = unsafe { std::mem::zeroed() };
        b.type_ = type_;
        b.memory = V4L2_MEMORY_MMAP;
        b.index = index;
        b
    }
    pub fn offset(&self) -> u32 {
        unsafe { self.m.offset }
    }
    pub fn has_error(&self) -> bool {
        self.flags & V4L2_BUF_FLAG_ERROR != 0
    }
    /// Timestamp in nanoseconds. The clock depends on the driver, so the node
    /// records which clock it got.
    pub fn ts_ns(&self) -> u64 {
        if self.timestamp.tv_sec < 0 {
            return 0;
        }
        self.timestamp.tv_sec as u64 * 1_000_000_000 + self.timestamp.tv_usec as u64 * 1000
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct V4l2Fract {
    pub numerator: u32,
    pub denominator: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct V4l2CaptureParm {
    pub capability: u32,
    pub capturemode: u32,
    pub timeperframe: V4l2Fract,
    pub extendedmode: u32,
    pub readbuffers: u32,
    pub reserved: [u32; 4],
}

#[repr(C)]
pub union V4l2ParmBody {
    pub capture: V4l2CaptureParm,
    pub raw: [u8; 200],
}

#[repr(C)]
pub struct V4l2StreamParm {
    pub type_: u32,
    pub body: V4l2ParmBody,
}

impl V4l2StreamParm {
    pub fn new(type_: u32, interval: V4l2Fract) -> Self {
        let mut p = V4l2StreamParm {
            type_,
            body: V4l2ParmBody { raw: [0u8; 200] },
        };
        let c = V4l2CaptureParm {
            timeperframe: interval,
            ..V4l2CaptureParm::default()
        };
        p.body = V4l2ParmBody { capture: c };
        p
    }
    pub fn interval(&self) -> V4l2Fract {
        unsafe { self.body.capture.timeperframe }
    }
}

// ---------------------------------------------------------------------------
// Calls
// ---------------------------------------------------------------------------

pub fn open(path: &std::path::Path) -> io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_CLOEXEC)
        .open(path)
}

pub fn querycap(fd: RawFd) -> io::Result<V4l2Capability> {
    let mut c = V4l2Capability::default();
    ioctl_req(fd, VIDIOC_QUERYCAP, &mut c)?;
    Ok(c)
}

pub fn s_fmt(fd: RawFd, want: V4l2PixFormat) -> io::Result<V4l2PixFormat> {
    let mut f = V4l2Format::pix(V4L2_BUF_TYPE_VIDEO_CAPTURE);
    f.set_pix(want);
    ioctl_req(fd, iowr::<V4l2Format>(5), &mut f)?;
    Ok(f.pixfmt())
}

pub fn g_fmt(fd: RawFd) -> io::Result<V4l2PixFormat> {
    let mut f = V4l2Format::pix(V4L2_BUF_TYPE_VIDEO_CAPTURE);
    ioctl_req(fd, iowr::<V4l2Format>(4), &mut f)?;
    Ok(f.pixfmt())
}

pub fn s_parm(fd: RawFd, interval: V4l2Fract) -> io::Result<V4l2Fract> {
    let mut p = V4l2StreamParm::new(V4L2_BUF_TYPE_VIDEO_CAPTURE, interval);
    ioctl_req(fd, iowr::<V4l2StreamParm>(22), &mut p)?;
    Ok(p.interval())
}

pub fn g_parm(fd: RawFd) -> io::Result<V4l2Fract> {
    let mut p = V4l2StreamParm::new(V4L2_BUF_TYPE_VIDEO_CAPTURE, V4l2Fract::default());
    ioctl_req(fd, iowr::<V4l2StreamParm>(21), &mut p)?;
    Ok(p.interval())
}

pub fn reqbufs(fd: RawFd, count: u32) -> io::Result<u32> {
    let mut r = V4l2RequestBuffers {
        count,
        type_: V4L2_BUF_TYPE_VIDEO_CAPTURE,
        memory: V4L2_MEMORY_MMAP,
        ..Default::default()
    };
    ioctl_req(fd, iowr::<V4l2RequestBuffers>(8), &mut r)?;
    Ok(r.count)
}

pub fn querybuf(fd: RawFd, index: u32) -> io::Result<V4l2Buffer> {
    let mut b = V4l2Buffer::new(V4L2_BUF_TYPE_VIDEO_CAPTURE, index);
    ioctl_req(fd, iowr::<V4l2Buffer>(9), &mut b)?;
    Ok(b)
}

pub fn qbuf(fd: RawFd, index: u32) -> io::Result<()> {
    let mut b = V4l2Buffer::new(V4L2_BUF_TYPE_VIDEO_CAPTURE, index);
    ioctl_req(fd, iowr::<V4l2Buffer>(15), &mut b)
}

pub fn dqbuf(fd: RawFd) -> io::Result<V4l2Buffer> {
    let mut b = V4l2Buffer::new(V4L2_BUF_TYPE_VIDEO_CAPTURE, 0);
    ioctl_req(fd, iowr::<V4l2Buffer>(17), &mut b)?;
    Ok(b)
}

pub fn stream(fd: RawFd, on: bool) -> io::Result<()> {
    let mut typ = V4L2_BUF_TYPE_VIDEO_CAPTURE;
    let nr = if on { 18 } else { 19 };
    ioctl_req(fd, iow::<u32>(nr), &mut typ)
}

pub struct Mapped {
    pub ptr: *mut u8,
    pub len: usize,
}

impl Mapped {
    pub fn map(fd: RawFd, offset: u32, len: usize) -> io::Result<Mapped> {
        let p = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                fd,
                offset as libc::off_t,
            )
        };
        if p == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        Ok(Mapped {
            ptr: p as *mut u8,
            len,
        })
    }

    /// # Safety
    /// `n` must be <= `len`. The driver owns the data until the buffer is
    /// queued again, so the caller must not queue while using this slice.
    pub unsafe fn as_slice(&self, n: usize) -> &[u8] {
        let n = n.min(self.len);
        std::slice::from_raw_parts(self.ptr, n)
    }
}

impl Drop for Mapped {
    fn drop(&mut self) {
        unsafe {
            libc::munmap(self.ptr as *mut libc::c_void, self.len);
        }
    }
}

pub fn fourcc(s: &[u8; 4]) -> u32 {
    v4l2_fourcc(s[0], s[1], s[2], s[3])
}

pub fn v4l2_fourcc(a: u8, b: u8, c: u8, d: u8) -> u32 {
    (a as u32) | ((b as u32) << 8) | ((c as u32) << 16) | ((d as u32) << 24)
}

pub fn fourcc_string(code: u32) -> String {
    let b = [
        (code & 0xff) as u8,
        ((code >> 8) & 0xff) as u8,
        ((code >> 16) & 0xff) as u8,
        ((code >> 24) & 0xff) as u8,
    ];
    String::from_utf8_lossy(&b)
        .chars()
        .filter(|c| c.is_ascii_graphic())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // These are the numbers the kernel header produces on a 64-bit Linux ABI.
    // If one of them changes, a struct layout changed and the node would fail
    // on the board with ENOTTY. The test is the early warning.
    //
    // On 32-bit ARM the sizes are smaller (4-byte pointers, 8-byte timeval),
    // so the pinned values do not apply. The code computes its ioctl numbers
    // from the real sizes, so it stays correct there; only these asserts are
    // 64-bit only. Run the rest of the suite on the board.
    #[cfg(target_pointer_width = "64")]
    #[test]
    fn struct_sizes_match_the_kernel_abi() {
        assert_eq!(size_of::<V4l2Capability>(), 104);
        assert_eq!(size_of::<V4l2Format>(), 208);
        assert_eq!(size_of::<V4l2RequestBuffers>(), 20);
        assert_eq!(size_of::<V4l2StreamParm>(), 204);
        assert_eq!(size_of::<V4l2Buffer>(), 88);
    }

    #[cfg(target_pointer_width = "64")]
    #[test]
    fn ioctl_numbers_match_videodev2_h() {
        assert_eq!(VIDIOC_QUERYCAP, 0x8068_5600);
        assert_eq!(iowr::<V4l2Format>(4), 0xc0d0_5604); // VIDIOC_G_FMT
        assert_eq!(iowr::<V4l2Format>(5), 0xc0d0_5605); // VIDIOC_S_FMT
        assert_eq!(iowr::<V4l2RequestBuffers>(8), 0xc014_5608); // VIDIOC_REQBUFS
        assert_eq!(iowr::<V4l2Buffer>(9), 0xc058_5609); // VIDIOC_QUERYBUF
        assert_eq!(iowr::<V4l2Buffer>(15), 0xc058_560f); // VIDIOC_QBUF
        assert_eq!(iowr::<V4l2Buffer>(17), 0xc058_5611); // VIDIOC_DQBUF
        assert_eq!(iow::<u32>(18), 0x4004_5612); // VIDIOC_STREAMON
        assert_eq!(iow::<u32>(19), 0x4004_5613); // VIDIOC_STREAMOFF
        assert_eq!(iowr::<V4l2StreamParm>(21), 0xc0cc_5615); // VIDIOC_G_PARM
        assert_eq!(iowr::<V4l2StreamParm>(22), 0xc0cc_5616); // VIDIOC_S_PARM
    }

    #[test]
    fn fourcc_round_trip() {
        let c = fourcc(b"MJPG");
        assert_eq!(fourcc_string(c), "MJPG");
        // 'M' in the low byte, 'G' in the high byte, exactly like videodev2.h.
        assert_eq!(c, 0x4750_4a4d);
    }

    #[test]
    fn error_flag_is_read_from_the_buffer() {
        let mut b = V4l2Buffer::new(V4L2_BUF_TYPE_VIDEO_CAPTURE, 3);
        assert!(!b.has_error());
        b.flags = V4L2_BUF_FLAG_ERROR;
        assert!(b.has_error());
        assert_eq!(b.index, 3);
    }

    #[test]
    fn missing_device_is_an_error_not_a_panic() {
        assert!(open(std::path::Path::new("/dev/definitely-not-a-camera")).is_err());
    }
}
