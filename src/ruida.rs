//! Ruida DSP controllers (RDC644x, 6445, 6442...): build the binary job these controllers accept, save it as an
//! .rd file (for a USB stick or RDWorks), and talk to the laser over its USB cable or the network.
//!
//! Protocol notes. Ruida doesn't publish the protocol; it is documented by its users: the EduTech wiki
//! (https://edutechwiki.unige.ch/en/Ruida), MeerK40t (MIT) and Ruida Protocol Analyzer (MIT, commands checked on
//! an RDC6442S). The order of a job's parts follows files saved by RDWorks.
//! - numbers: long values are 5 bytes of 7 bits, most significant first; short values are 2 bytes of 7 bits
//!   (negative numbers in two's complement); lengths in µm, speeds in µm/s, power % × 163.83;
//! - only a command's first byte has its top bit set, so a job can be cut into its commands;
//! - scrambling ("swizzle"): each byte b → ((b & 0x7E) | b >> 7 | b << 7) ^ key, + 1, with key 0x88;
//! - USB: an FTDI serial adapter in the controller. Commands get no answer, only questions do;
//! - network: the controller listens on UDP 50200 and answers on 40200. A packet starts with the 16-bit sum of
//!   its scrambled bytes, and each is answered with 0xCC (taken) or 0xCF (send it again);
//! - the controller counts from the corner the head goes to when it homes, away from it on both axes.

use crate::gcode::{Axes, Device, Job};
use crate::geom::*;
use crate::model::{CutMode, CutSetting};

pub const SWIZZLE_KEY: u8 = 136; // 0x88
pub const PORT_TO_LASER: u16 = 50200;
pub const PORT_FROM_LASER: u16 = 40200;
/// Power % → Ruida's 14-bit power value (0..16383).
pub const POWER_SCALE: f64 = 163.83;
/// Largest piece of a job sent at once (a network packet holds at most 1470 bytes).
const PIECE: usize = 1000;
/// The most layers one job can have.
const MAX_PARTS: usize = 200;

/// The memory places read from the controller.
pub mod mem {
    pub const BED_X: u16 = 0x0026;
    pub const BED_Y: u16 = 0x0036;
    pub const STATUS: u16 = 0x0400;
    pub const FILES: u16 = 0x0405;
    pub const POS_X: u16 = 0x0421;
    pub const POS_Y: u16 = 0x0431;
    pub const CARD: u16 = 0x057E;
}
/// Bits of the status.
pub const RUNNING: i64 = 0x1;
pub const PAUSED: i64 = 0x2;
pub const MOVING: i64 = 0x0100_0000;

// Commands with nothing after them
const START: [u8; 2] = [0xD8, 0x00];
pub const STOP: [u8; 2] = [0xD8, 0x01];
pub const PAUSE: [u8; 2] = [0xD8, 0x02];
pub const RESUME: [u8; 2] = [0xD8, 0x03];
pub const HOME: [u8; 2] = [0xD8, 0x2A];
/// The job's positions count from the laser's own zero.
const FROM_ZERO: [u8; 2] = [0xD8, 0x10];
/// The job's positions count from where the head is when it starts.
const FROM_HERE: [u8; 2] = [0xD8, 0x12];
/// Keep the file in the controller's memory instead of running it.
const STORE: [u8; 2] = [0xE8, 0x02];

fn long(out: &mut Vec<u8>, v: i64) {
    for k in [28, 21, 14, 7, 0] {
        out.push(((v >> k) & 0x7f) as u8);
    }
}

fn short(out: &mut Vec<u8>, v: i64) {
    out.extend([((v >> 7) & 0x7f) as u8, (v & 0x7f) as u8]);
}

/// A 5-byte number read back.
pub fn read_long(b: &[u8]) -> i64 {
    let v = b.iter().take(5).fold(0i64, |v, x| (v << 7) | (*x as i64 & 0x7f));
    if v >> 34 != 0 {
        v - (1 << 35)
    } else {
        v
    }
}

fn swizzle_byte(b: u8) -> u8 {
    let s = (b & 0x7e) | (b >> 7) | (b << 7);
    (s ^ SWIZZLE_KEY).wrapping_add(1)
}

pub fn unswizzle_byte(b: u8) -> u8 {
    let s = b.wrapping_sub(1) ^ SWIZZLE_KEY;
    (s & 0x7e) | (s >> 7) | (s << 7)
}

pub fn swizzle(data: &[u8]) -> Vec<u8> {
    data.iter().map(|b| swizzle_byte(*b)).collect()
}

fn um(mm: f64) -> i64 {
    (mm * 1000.0).round() as i64
}

fn power(percent: f64) -> i64 {
    (percent * POWER_SCALE).round().clamp(0.0, 16383.0) as i64
}

/// One command: its first bytes, then what follows.
struct Cmds {
    list: Vec<Vec<u8>>,
}

impl Cmds {
    fn raw(&mut self, b: &[u8]) {
        self.list.push(b.to_vec());
    }
    fn longs(&mut self, head: &[u8], v: &[i64]) {
        let mut c = head.to_vec();
        for x in v {
            long(&mut c, *x);
        }
        self.list.push(c);
    }
    fn power(&mut self, head: &[u8], percent: f64) {
        let mut c = head.to_vec();
        short(&mut c, power(percent));
        self.list.push(c);
    }
    /// Rows and columns, then their spacing.
    fn copies(&mut self, head: &[u8], dx: i64, dy: i64) {
        let mut c = head.to_vec();
        short(&mut c, 1);
        short(&mut c, 1);
        long(&mut c, dx);
        long(&mut c, dy);
        self.list.push(c);
    }
    /// Go to (or cut to) a point, the short way when it's near.
    fn go(&mut self, cut: bool, at: (i64, i64), to: (i64, i64), known: bool) {
        let on = if cut { 0x20 } else { 0 };
        let (dx, dy) = (to.0 - at.0, to.1 - at.1);
        let near = |d: i64| (-8191..=8191).contains(&d);
        if !known || !near(dx) || !near(dy) {
            return self.longs(&[0x88 | on], &[to.0, to.1]);
        }
        let mut c = Vec::with_capacity(5);
        if dy == 0 {
            c.push(0x8A | on);
            short(&mut c, dx);
        } else if dx == 0 {
            c.push(0x8B | on);
            short(&mut c, dy);
        } else {
            c.push(0x89 | on);
            short(&mut c, dx);
            short(&mut c, dy);
        }
        self.list.push(c);
    }
}

/// A stretch of the job on one layer.
struct Part {
    layer: usize,
    /// Scan lines of a fill or picture, which need a run-up.
    scan: bool,
    moves: std::ops::Range<usize>,
    min: (i64, i64),
    max: (i64, i64),
}

/// How the controller counts: bed positions (front-left is 0, 0) turned into its own.
pub fn axes(dev: &Device) -> Axes {
    Axes::of(dev, false)
}

/// The job as Ruida commands (not yet scrambled), one per entry. `here`: the job is placed around (0, 0) and
/// starts from wherever the head is.
pub fn commands(job: &Job, dev: &Device, cuts: &[CutSetting], here: bool) -> Vec<Vec<u8>> {
    let ax = if here { axes(dev).from_here() } else { axes(dev) };
    let nat = |p: P2| {
        let q = ax.to_laser(p);
        (um(q.x), um(q.y))
    };
    let burns: Vec<usize> = (0..job.moves.len()).filter(|i| job.moves[*i].power > 0.0).collect();
    // cut the job into its layers, in burning order
    let mut parts: Vec<Part> = Vec::new();
    for i in &burns {
        let m = &job.moves[*i];
        let (a, b) = (nat(m.from), nat(m.to));
        let full = parts.len() >= MAX_PARTS;
        match parts.last_mut().filter(|p| (p.layer, p.scan) == (m.layer, m.scan) || full) {
            Some(p) => p.moves.end = i + 1,
            None => parts.push(Part { layer: m.layer, scan: m.scan, moves: *i..i + 1, min: a, max: a }),
        }
        let p = parts.last_mut().unwrap();
        for q in [a, b] {
            p.min = (p.min.0.min(q.0), p.min.1.min(q.1));
            p.max = (p.max.0.max(q.0), p.max.1.max(q.1));
        }
    }
    let (mut lo, mut hi) = parts.first().map(|p| (p.min, p.max)).unwrap_or_default();
    for p in &parts {
        lo = (lo.0.min(p.min.0), lo.1.min(p.min.1));
        hi = (hi.0.max(p.max.0), hi.1.max(p.max.1));
    }
    let fallback = CutSetting::new(0);
    let cut_of = |l: usize| cuts.iter().find(|c| c.index == l).unwrap_or(&fallback);
    // the power a burn starts and corners with: the layer's Min power, in proportion when a shape has its own
    // power. Fills run at one speed along each line, so they keep one power.
    let low = |c: &CutSetting, scan: bool, p: f64| {
        if scan || c.max_power <= 0.0 {
            p
        } else {
            (p * (c.min_power / c.max_power).clamp(0.0, 1.0)).min(p)
        }
    };

    let mut o = Cmds { list: Vec::new() };
    // ---- the job
    o.raw(if here { &FROM_HERE } else { &FROM_ZERO });
    if !here {
        o.raw(&[0xE6, 0x01]);
    }
    o.raw(&[0xF0]);
    o.raw(&[0xF1, 0x02, 0x00]);
    o.raw(&START);
    o.longs(&[0xE7, 0x06], &[0, 0]);
    o.raw(&[0xE7, 0x38, 0x00]);
    o.longs(&[0xE7, 0x03], &[lo.0, lo.1]);
    o.longs(&[0xE7, 0x07], &[hi.0, hi.1]);
    o.longs(&[0xE7, 0x50], &[lo.0, lo.1]);
    o.longs(&[0xE7, 0x51], &[hi.0, hi.1]);
    o.copies(&[0xE7, 0x04], 0, 0);
    o.raw(&[0xE7, 0x05, 0x00]);
    // ---- what each layer is
    for (n, p) in parts.iter().enumerate() {
        let n = n as u8;
        let c = cut_of(p.layer);
        let first = &job.moves[p.moves.start];
        let top = first.power as f64 * 100.0;
        o.longs(&[0xC9, 0x04, n], &[um(first.speed)]);
        for (k, v) in [(0x31, low(c, p.scan, top)), (0x32, top), (0x41, low(c, p.scan, top)), (0x42, top)] {
            o.power(&[0xC6, k, n], v);
        }
        let [r, g, b] = crate::model::layer_rgb(p.layer);
        o.longs(&[0xCA, 0x06, n], &[r as i64 | (g as i64) << 8 | (b as i64) << 16]);
        o.raw(&[0xCA, 0x41, n, 0x00]);
        o.longs(&[0xE7, 0x52, n], &[p.min.0, p.min.1]);
        o.longs(&[0xE7, 0x53, n], &[p.max.0, p.max.1]);
        o.longs(&[0xE7, 0x61, n], &[p.min.0, p.min.1]);
        o.longs(&[0xE7, 0x62, n], &[p.max.0, p.max.1]);
    }
    o.raw(&[0xCA, 0x22, parts.len().saturating_sub(1) as u8]);
    for (k, axis) in [(0x54, 0), (0x54, 1), (0x55, 0), (0x55, 1)] {
        o.longs(&[0xE7, k, axis], &[0]);
    }
    // ---- one block of shapes, not repeated
    let (w, h) = (hi.0 - lo.0, hi.1 - lo.1);
    o.longs(&[0xF1, 0x03], &[0, 0]);
    o.raw(&[0xF1, 0x00, 0x00]);
    o.raw(&[0xF1, 0x01, 0x00]);
    o.raw(&[0xF2, 0x00, 0x00]);
    o.raw(&[0xF2, 0x01, 0x00]);
    o.raw(&[0xF2, 0x02, 0x05, 0x2A, 0x39, 0x1C, 0x41, 0x04, 0x6A, 0x15, 0x08, 0x20]);
    o.longs(&[0xF2, 0x03], &[lo.0, lo.1]);
    o.longs(&[0xF2, 0x04], &[hi.0, hi.1]);
    o.longs(&[0xF2, 0x06], &[0, 0]);
    o.raw(&[0xF2, 0x07, 0x00]);
    o.copies(&[0xF2, 0x05], w, h);
    o.raw(&[0xEA, 0x00]);
    o.raw(&[0xE7, 0x60, 0x00]);
    o.longs(&[0xE7, 0x13], &[lo.0, lo.1]);
    o.longs(&[0xE7, 0x17], &[hi.0, hi.1]);
    o.longs(&[0xE7, 0x23], &[0, 0]);
    o.raw(&[0xE7, 0x24, 0x00]);
    o.copies(&[0xE7, 0x08], w, h);
    // ---- the burning
    let (mut at, mut known) = ((0, 0), false);
    let mut length = 0.0;
    for (n, p) in parts.iter().enumerate() {
        let c = cut_of(p.layer);
        let mine = &job.moves[p.moves.clone()];
        let first = &mine[0];
        // let the controller add its own run-up to straight scan lines
        let scan = if !p.scan {
            0x00
        } else {
            let row = |ok: fn(P2) -> bool| mine.iter().filter(|m| m.power > 0.0).all(|m| ok(m.to - m.from));
            match (row(|d| d.y.abs() < 5e-4), row(|d| d.x.abs() < 5e-4)) {
                (true, false) => {
                    if c.bidir { 0x01 } else { 0x02 }
                }
                (false, true) => {
                    if c.bidir { 0x03 } else { 0x04 }
                }
                _ => 0x00,
            }
        };
        o.raw(&[0xCA, 0x01, scan]);
        o.raw(&[0xCA, 0x02, n as u8]);
        o.raw(&[0xCA, 0x01, 0x30]);
        o.raw(&[0xCA, 0x01, 0x10]);
        o.raw(&[0xCA, 0x01, if c.air_assist { 0x13 } else { 0x12 }]);
        let (mut speed, mut top) = (first.speed, first.power as f64 * 100.0);
        o.longs(&[0xC9, 0x02], &[um(speed)]);
        if (c.frequency - CutSetting::DEFAULT_FREQUENCY).abs() > 0.5 {
            o.longs(&[0xC6, 0x60, 0x00, n as u8], &[(c.frequency * 1000.0).round() as i64]);
        }
        o.longs(&[0xC6, 0x12], &[0]);
        o.longs(&[0xC6, 0x13], &[0]);
        let powers = |o: &mut Cmds, top: f64| {
            for (k, v) in [(0x01, low(c, p.scan, top)), (0x02, top), (0x21, low(c, p.scan, top)), (0x22, top)] {
                o.power(&[0xC6, k], v);
            }
        };
        powers(&mut o, top);
        o.raw(&[0xCA, 0x03, 0x0F]);
        o.raw(&[0xCA, 0x10, 0x00]);
        for m in mine.iter().filter(|m| m.power > 0.0) {
            let (a, b) = (nat(m.from), nat(m.to));
            if !known || a != at {
                o.go(false, at, a, known);
                length += if known { ((a.0 - at.0) as f64).hypot((a.1 - at.1) as f64) } else { 0.0 };
                (at, known) = (a, true);
            }
            if (m.speed - speed).abs() > 1e-9 {
                speed = m.speed;
                o.longs(&[0xC9, 0x02], &[um(speed)]);
            }
            let p = m.power as f64 * 100.0;
            if (p - top).abs() > 1e-6 {
                top = p;
                if c.mode == CutMode::Image {
                    // gray pixels: the power right now
                    o.power(&[0xC7], top);
                } else {
                    powers(&mut o, top);
                }
            }
            if a != b {
                o.go(true, at, b, true);
                length += ((b.0 - at.0) as f64).hypot((b.1 - at.1) as f64);
                at = b;
            }
        }
    }
    // ---- the end
    o.raw(&[0xEB]);
    o.raw(&[0xE7, 0x00]);
    let mm = (length / 1000.0).round() as i64;
    o.longs(&[0xDA, 0x01, 0x06, 0x20], &[mm, mm]);
    // the sum of every byte of the file but this command's own, with the end mark
    let sum: i64 = o.list.iter().flatten().map(|b| *b as i64).sum::<i64>() + 0xD7;
    o.longs(&[0xE5, 0x05], &[sum]);
    o.raw(&[0xD7]);
    o.list
}

/// An .rd file: the scrambled commands.
pub fn rd_file(cmds: &[Vec<u8>]) -> Vec<u8> {
    cmds.iter().flat_map(|c| swizzle(c)).collect()
}

/// Commands put together into pieces that each end at the end of a command, so something urgent (Stop) can go
/// in between.
pub fn pieces(cmds: &[Vec<u8>]) -> Vec<Vec<u8>> {
    let mut out: Vec<Vec<u8>> = Vec::new();
    for c in cmds {
        match out.last_mut().filter(|p| p.len() + c.len() <= PIECE) {
            Some(p) => p.extend_from_slice(c),
            None => out.push(c.clone()),
        }
    }
    out
}

/// A name the controller can show: up to 8 capitals and digits. A number at the end stays ("Side panel 12" →
/// SIDEPA12), since that's often the only difference between two sheets.
pub fn file_name(name: &str) -> String {
    let s: String = name.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_uppercase();
    let stem = s.trim_end_matches(|c: char| c.is_ascii_digit());
    let number = &s[stem.len()..];
    let number = &number[number.len().saturating_sub(4)..];
    match (stem.is_empty(), number.is_empty()) {
        (true, true) => "JOB".into(),
        (true, false) => format!("JOB{number}"),
        _ => format!("{}{number}", &stem[..stem.len().min(8 - number.len())]),
    }
}

/// How the laser is connected.
#[derive(Clone, Debug, PartialEq)]
pub enum Via {
    /// The USB cable: its serial port.
    Usb(String),
    /// The network: its address, and the computer's network socket LaserCraft set up for its cable (or empty).
    Net(String, String),
}

/// A packet for the network: the sum of its bytes, then the bytes, scrambled.
fn packet(plain: &[u8]) -> Vec<u8> {
    let data = swizzle(plain);
    let sum = data.iter().fold(0u16, |s, b| s.wrapping_add(*b as u16));
    let mut p = sum.to_be_bytes().to_vec();
    p.extend(data);
    p
}

/// The packet that asks a controller which one it is. It changes nothing in the laser.
pub fn who_are_you() -> Vec<u8> {
    let [hi, lo] = mem::CARD.to_be_bytes();
    packet(&[0xDA, 0x00, hi, lo])
}

/// Does this answer to `who_are_you` come from a Ruida?
pub fn is_ruida(answer: &[u8]) -> bool {
    let clear: Vec<u8> = answer.iter().map(|b| unswizzle_byte(*b)).collect();
    matches!(clear.as_slice(), [0xCC | 0xCF | 0xCE]) || clear.starts_with(&[0xCC, 0xDA, 0x01]) || clear.starts_with(&[0xDA, 0x01]) || other_key(answer).is_some()
}

/// A few older controllers scramble with another key: which one, going by how they say "taken" (0xCC).
fn other_key(answer: &[u8]) -> Option<u8> {
    let [b] = answer else { return None };
    let key = b.wrapping_sub(1) ^ 0x4D;
    [0x11, 0x38, 0x83, 0x34].contains(&key).then_some(key)
}

/// What to do with a connected Ruida.
#[derive(Clone, Debug)]
pub enum Do {
    /// Send a job and let it run.
    Run(Vec<Vec<u8>>),
    /// Send a job into the controller's memory, under this name, without running it.
    Store(Vec<Vec<u8>>, String),
    /// Run a file from the controller's memory (1 = first).
    RunFile(usize),
    /// Read the names of the files in the controller's memory.
    ListFiles,
    Stop,
    Pause,
    Resume,
    Home,
    /// Move the head through these points, laser off: the laser's own numbers, mm, and mm/s.
    Go(Vec<P2>, f64),
    /// The same for one point, once the head has come to rest after a job.
    Park(P2, f64),
}

/// What happened to a job.
#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    /// It's connected.
    Ready,
    /// Part of it was sent (done, all).
    Sending(usize, usize),
    /// All of it is in the laser.
    Sent,
    Stored(String),
    /// The laser says it's running it.
    Started,
    /// It isn't running any more. How many seconds it ran, and whether LaserCraft was told to stop it.
    Ended { seconds: f64, stopped: bool },
    /// It was sent, but the laser never said it was running.
    NoStart,
    /// The files in the controller's memory.
    Files(Vec<String>),
    /// The work area the controller is set up for, mm.
    Bed(f64, f64),
    Problem(String),
    /// It couldn't be connected: why, and what to do about it.
    Trouble(crate::link::Trouble),
}

#[cfg(not(target_arch = "wasm32"))]
pub use live::serve;

#[cfg(not(target_arch = "wasm32"))]
mod live {
    use super::*;
    use crate::laser::{Cmd, Event};
    use crate::link::{self, Trouble};
    use std::collections::VecDeque;
    use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
    use std::time::{Duration, Instant};

    /// The wire to the controller: bytes out, bytes in.
    pub(super) trait Wire {
        /// Send all of `data`. Slow is fine (the controller reads as it has room), an error means it's gone.
        fn send(&mut self, data: &[u8]) -> Result<(), String>;
        /// What came in within `wait`, or nothing.
        fn receive(&mut self, wait: Duration) -> Result<Vec<u8>, String>;
        /// Packets with a sum, each answered (the network).
        fn packets(&self) -> bool;
    }

    pub(super) struct Usb(pub(super) Box<dyn serialport::SerialPort>);

    impl Wire for Usb {
        fn send(&mut self, data: &[u8]) -> Result<(), String> {
            let (mut i, mut since) = (0, Instant::now());
            while i < data.len() {
                match self.0.write(&data[i..]) {
                    Ok(n) => {
                        i += n;
                        if n > 0 {
                            since = Instant::now();
                        }
                    }
                    Err(e) if matches!(e.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted | std::io::ErrorKind::WouldBlock) => {}
                    Err(e) => return Err(format!("the USB connection was lost ({e})")),
                }
                if since.elapsed() > Duration::from_secs(30) {
                    return Err("the laser stopped taking data".into());
                }
            }
            Ok(())
        }
        fn receive(&mut self, wait: Duration) -> Result<Vec<u8>, String> {
            let _ = self.0.set_timeout(wait.max(Duration::from_millis(1)));
            let mut b = [0u8; 256];
            let r = match self.0.read(&mut b) {
                Ok(n) => Ok(b[..n].to_vec()),
                Err(e) if matches!(e.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted | std::io::ErrorKind::WouldBlock) => Ok(Vec::new()),
                Err(e) => Err(format!("the USB connection was lost ({e})")),
            };
            let _ = self.0.set_timeout(Duration::from_millis(500));
            r
        }
        fn packets(&self) -> bool {
            false
        }
    }

    struct Net(std::net::UdpSocket, String);

    impl Wire for Net {
        fn send(&mut self, data: &[u8]) -> Result<(), String> {
            self.0.send_to(data, (self.1.as_str(), PORT_TO_LASER)).map(|_| ()).map_err(|e| format!("couldn't reach {}: {e}", self.1))
        }
        fn receive(&mut self, wait: Duration) -> Result<Vec<u8>, String> {
            let _ = self.0.set_read_timeout(Some(wait.max(Duration::from_millis(1))));
            let mut b = [0u8; 1500];
            Ok(self.0.recv_from(&mut b).map(|(n, _)| b[..n].to_vec()).unwrap_or_default())
        }
        fn packets(&self) -> bool {
            true
        }
    }

    fn open(via: &Via) -> Result<(Box<dyn Wire>, String), Trouble> {
        match via {
            Via::Usb(name) => {
                let p = serialport::new(name, 115_200).flow_control(serialport::FlowControl::Hardware).timeout(Duration::from_millis(500)).open().map_err(|e| usb_trouble(name, &e.to_string()))?;
                let mut p = p;
                let _ = p.write_data_terminal_ready(true);
                Ok((Box::new(Usb(p)), name.clone()))
            }
            Via::Net(ip, socket) => {
                let s = std::net::UdpSocket::bind(("0.0.0.0", PORT_FROM_LASER)).map_err(|e| Trouble {
                    what: "Another program on this computer is already talking to the laser.".into(),
                    todo: vec!["Close LightBurn, RDWorks, or another LaserCraft window, then press Try Again. Only one program at a time can talk to the laser.".into()],
                    details: format!("network port {PORT_FROM_LASER}: {e}"),
                    ..Default::default()
                })?;
                if !socket.is_empty() {
                    link::through(&s, socket);
                }
                Ok((Box::new(Net(s, ip.clone())), ip.clone()))
            }
        }
    }

    /// Why the USB port didn't open, and what to do about it.
    pub(super) fn usb_trouble(name: &str, e: &str) -> Trouble {
        if link::refused(e) {
            let mut t = link::usb_refused(name, e);
            t.todo.push("Don't want to do this? A network cable needs no permission: choose Network instead of USB cable in the Laser panel.".into());
            return t;
        }
        let l = e.to_lowercase();
        let (what, todo) = if l.contains("busy") || l.contains("lock") || l.contains("denied") || l.contains("temporarily") {
            ("Another program is already using the laser's USB cable.".to_string(), "Close LightBurn, RDWorks, or another LaserCraft window, then press Try Again.")
        } else {
            (format!("The USB port {name} couldn't be opened."), "Check that the laser is on and its USB cable is plugged in at both ends. Unplug it, wait a few seconds, plug it in again, then press Try Again.")
        };
        Trouble { what, todo: vec![todo.into()], details: format!("USB {name}: {e}"), ..Default::default() }
    }

    /// The port opened, but there was no Ruida at the other end.
    fn no_answer(via: &Via, e: &str) -> Trouble {
        let details = |more: String| format!("{}: {e}{more}", match via {
            Via::Usb(n) => format!("USB {n}"),
            Via::Net(ip, _) => format!("network {ip}, port {PORT_TO_LASER}"),
        });
        if let Some(key) = e.strip_prefix(OTHER_KEY) {
            return Trouble {
                what: "The laser answered, but it speaks an older Ruida language that LaserCraft doesn't know yet.".into(),
                todo: vec!["Press “Copy This Message” and send it to the maker of LaserCraft, with the model written on the laser's controller. Then it can be added.".into()],
                details: details(format!(" ({key})")),
                ..Default::default()
            };
        }
        match via {
            Via::Usb(name) => {
                let ports = crate::laser::Laser::ports();
                Trouble {
                    what: format!("The USB cable works, but no Ruida laser answered on {name}."),
                    todo: vec![
                        "Is the laser on? Wait until its head has stopped moving, then press Try Again.".into(),
                        "Is LightBurn or RDWorks open? Close it: only one program at a time can talk to the laser.".into(),
                        "Many lasers have two USB sockets. One is for memory sticks. The cable goes in the other one, often marked PC or USB-B.".into(),
                        if ports.len() > 1 { format!("There are {} USB devices of this kind here. Choose another one in the Laser panel: {}.", ports.len(), ports.join(", ")) } else { "Unplug the USB cable, wait a few seconds, and plug it in again.".into() },
                    ],
                    details: details(format!("; ports: {}", ports.join(", "))),
                    ..Default::default()
                }
            }
            Via::Net(ip, _) => match ip.parse() {
                Ok(a) => {
                    let l = link::look(a);
                    link::why_no_answer(a, &l, details(format!("; {}", link::in_words(&l))))
                }
                Err(_) => bad_address(ip),
            },
        }
    }

    fn bad_address(ip: &str) -> Trouble {
        Trouble {
            what: format!("“{ip}” isn't a network address."),
            todo: vec!["An address is four numbers with dots between them, like 192.168.1.100. It is shown on the laser's own screen, often under Menu, then IP or Network.".into()],
            fixes: vec![crate::link::Fix::Find],
            details: format!("address “{ip}”"),
            ..Default::default()
        }
    }

    /// Starts the error of a controller with another key.
    const OTHER_KEY: &str = "other key ";

    /// Questions and commands on top of a wire.
    pub(super) struct Talk {
        wire: Box<dyn Wire>,
        got: Vec<u8>,
    }

    impl Talk {
        pub(super) fn new(wire: Box<dyn Wire>) -> Talk {
            Talk { wire, got: Vec::new() }
        }
        /// Send whole commands. Over the network, wait until the controller has taken them.
        pub(super) fn tell(&mut self, plain: &[u8]) -> Result<(), String> {
            if !self.wire.packets() {
                return self.wire.send(&swizzle(plain));
            }
            let packet = packet(plain);
            for _ in 0..6 {
                self.wire.send(&packet)?;
                let until = Instant::now() + Duration::from_millis(1500);
                while Instant::now() < until {
                    let r = self.wire.receive(until.saturating_duration_since(Instant::now()))?;
                    match r.as_slice() {
                        [] => {}
                        [b] if unswizzle_byte(*b) == 0xCC => return Ok(()),
                        [b] if unswizzle_byte(*b) == 0xCF => break,
                        // "still here", said by itself
                        [b] if unswizzle_byte(*b) == 0xCE => {}
                        // taken, with the answer in the same packet
                        [b, more @ ..] if unswizzle_byte(*b) == 0xCC => {
                            self.got.extend(more);
                            return Ok(());
                        }
                        // an answer that came late
                        more => self.got.extend(more),
                    }
                }
            }
            Err("the laser isn't answering".into())
        }
        /// Over the network: is there a Ruida at all? Calls it a few times (a call can get lost, and the first one
        /// also has to find the way), then throws away answers it still had for an earlier program.
        pub(super) fn knock(&mut self, wait: Duration) -> Result<bool, String> {
            if !self.wire.packets() {
                return Ok(true);
            }
            let (until, mut turn) = (Instant::now() + wait, 0);
            while Instant::now() < until {
                // the "are you there?" of the protocol, and a question any controller answers
                let call = if turn % 2 == 0 { packet(&[0xCE]) } else { who_are_you() };
                turn += 1;
                self.wire.send(&call)?;
                let r = self.wire.receive(Duration::from_millis(400))?;
                if let Some(key) = other_key(&r) {
                    return Err(format!("{OTHER_KEY}{key:#04x}"));
                }
                if is_ruida(&r) {
                    while !self.wire.receive(Duration::from_millis(150))?.is_empty() {}
                    return Ok(true);
                }
            }
            Ok(false)
        }
        /// Ask, and wait for an answer that starts with `head`. `None`: no answer in time (it's busy).
        fn ask(&mut self, plain: &[u8], head: &[u8], len: Option<usize>, wait: Duration) -> Result<Option<Vec<u8>>, String> {
            self.got.clear();
            self.tell(plain)?;
            let until = Instant::now() + wait;
            loop {
                let clear: Vec<u8> = self.got.iter().map(|b| unswizzle_byte(*b)).collect();
                if let Some(at) = clear.windows(head.len()).position(|w| w == head) {
                    let rest = &clear[at + head.len()..];
                    match len {
                        Some(n) if rest.len() >= n => return Ok(Some(rest[..n].to_vec())),
                        None => {
                            if let Some(end) = rest.iter().position(|b| *b == 0) {
                                return Ok(Some(rest[..end].to_vec()));
                            }
                        }
                        _ => {}
                    }
                }
                let left = until.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Ok(None);
                }
                let r = self.wire.receive(left.min(Duration::from_millis(60)))?;
                self.got.extend(r);
            }
        }
        /// Read a number from the controller's memory.
        pub(super) fn read(&mut self, place: u16, wait: Duration) -> Result<Option<i64>, String> {
            let [hi, lo] = place.to_be_bytes();
            Ok(self.ask(&[0xDA, 0x00, hi, lo], &[0xDA, 0x01, hi, lo], Some(5), wait)?.map(|b| read_long(&b)))
        }
        /// The name of a file in the controller's memory.
        pub(super) fn name_of(&mut self, n: usize, wait: Duration) -> Result<Option<String>, String> {
            let mut q = vec![0xE8, 0x01];
            short(&mut q, n as i64);
            Ok(self.ask(&q.clone(), &q, None, wait)?.map(|b| b.iter().map(|c| *c as char).filter(|c| !c.is_control()).collect()))
        }
    }

    /// Work waiting to be done, in order.
    enum Task {
        Send { pieces: Vec<Vec<u8>>, at: usize, store: Option<String> },
        Home,
        Go { points: VecDeque<P2>, speed: f64, to: Option<(P2, Instant, u32)> },
        /// Wait until the head is still (where it was at the last look, and how many looks it has been), then go.
        Park { to: P2, speed: f64, begun: Instant, seen: Instant, last: Option<P2>, looks: u32 },
        List,
        RunFile(usize),
    }

    /// A job the laser was given: when, whether it was seen running, whether Stop was pressed.
    struct Watch {
        sent: Instant,
        ran: Option<Instant>,
        stopped: bool,
    }

    pub(super) struct Session {
        talk: Talk,
        tasks: VecDeque<Task>,
        watch: Option<Watch>,
        status: i64,
        pos: Option<P2>,
        homing: Option<Instant>,
        asked: Instant,
        quiet: Option<Instant>,
        /// How often to look at the laser.
        pub(super) every: Duration,
        pub(super) wait: Duration,
    }

    impl Session {
        pub(super) fn new(talk: Talk) -> Session {
            Session { talk, tasks: VecDeque::new(), watch: None, status: 0, pos: None, homing: None, asked: Instant::now() - Duration::from_secs(9), quiet: None, every: Duration::from_millis(250), wait: Duration::from_millis(700) }
        }

        /// Say hello: is there a Ruida on the other end?
        pub(super) fn hello(&mut self, send: &mut dyn FnMut(Event)) -> Result<(), String> {
            if !self.talk.knock(self.wait * 6)? {
                return Err("no answer".into());
            }
            let until = Instant::now() + Duration::from_secs(4);
            let found = loop {
                match self.talk.read(mem::STATUS, self.wait) {
                    Ok(Some(_)) => break true,
                    Err(e) if e.contains("lost") => return Err(e),
                    _ if Instant::now() > until => break false,
                    _ => {}
                }
            };
            if !found {
                return Err("no answer to a question".into());
            }
            let card = self.talk.read(mem::CARD, self.wait)?;
            let bed = (self.talk.read(mem::BED_X, self.wait)?, self.talk.read(mem::BED_Y, self.wait)?);
            let name = match card.map(|c| c as u32) {
                Some(0x6510_6510) => "RDC6442S".to_string(),
                Some(0x6500_6500) => "RDC6442G".to_string(),
                Some(0x9010_9010) => "RDC8445S".to_string(),
                Some(c) => format!("card {c:08X}"),
                None => "unknown card".to_string(),
            };
            send(Event::Line(format!("Ruida controller: {name}")));
            if let (Some(x), Some(y)) = bed {
                if (50_000..=5_000_000).contains(&x) && (50_000..=5_000_000).contains(&y) {
                    send(Event::Ruida(Note::Bed(x as f64 / 1000.0, y as f64 / 1000.0)));
                }
            }
            Ok(())
        }

        /// Do what was asked. Stop and Pause jump the queue.
        pub(super) fn take(&mut self, d: Do) -> Result<(), String> {
            // whatever is asked for next comes before parking the head
            if !matches!(d, Do::Pause | Do::Resume | Do::ListFiles) {
                self.tasks.retain(|t| !matches!(t, Task::Park { .. }));
            }
            match d {
                Do::Stop => {
                    let halfway = self.sending();
                    self.tasks.clear();
                    if let Some(w) = &mut self.watch {
                        w.stopped = true;
                    }
                    self.homing = None;
                    self.talk.tell(&STOP)?;
                    if halfway {
                        // in the middle of a file: end it, and stop once more in case the part that arrived starts
                        self.talk.tell(&[0xD7])?;
                        self.talk.tell(&STOP)?;
                    }
                }
                Do::Pause => self.talk.tell(&PAUSE)?,
                Do::Resume => self.talk.tell(&RESUME)?,
                Do::Park(to, speed) => {
                    self.tasks.retain(|t| !matches!(t, Task::Park { .. }));
                    self.tasks.push_back(Task::Park { to, speed, begun: Instant::now(), seen: self.asked, last: None, looks: 0 });
                }
                Do::Run(pieces) => self.tasks.push_back(Task::Send { pieces, at: 0, store: None }),
                Do::Store(pieces, name) => self.tasks.push_back(Task::Send { pieces, at: 0, store: Some(name) }),
                Do::RunFile(n) => self.tasks.push_back(Task::RunFile(n)),
                Do::ListFiles => self.tasks.push_back(Task::List),
                Do::Home => self.tasks.push_back(Task::Home),
                Do::Go(points, speed) => {
                    // a new move takes the place of one still going
                    self.tasks.retain(|t| !matches!(t, Task::Go { .. }));
                    self.tasks.push_back(Task::Go { points: points.into(), speed, to: None });
                }
            }
            Ok(())
        }

        #[cfg(test)]
        pub(super) fn at(&self) -> Option<P2> {
            self.pos
        }

        fn state(&self) -> &'static str {
            if self.homing.is_some() {
                "Homing"
            } else if self.status & PAUSED != 0 {
                "Hold"
            } else if self.status & RUNNING != 0 {
                "Run"
            } else if self.status & MOVING != 0 {
                "Moving"
            } else {
                "Idle"
            }
        }

        /// Read the status and position. False when the controller didn't answer (it's homing, or busy).
        fn look(&mut self, send: &mut dyn FnMut(Event)) -> Result<bool, String> {
            self.asked = Instant::now();
            let got = match self.talk.read(mem::STATUS, self.wait) {
                Ok(v) => v,
                // over the network a controller that homes doesn't answer at all
                Err(e) if self.homing.is_some() && !e.contains("lost") => None,
                Err(e) => return Err(e),
            };
            let Some(status) = got else {
                let since = *self.quiet.get_or_insert(Instant::now());
                if since.elapsed() > if self.homing.is_some() { Duration::from_secs(90) } else { Duration::from_secs(12) } {
                    return Err("the laser stopped answering".into());
                }
                return Ok(false);
            };
            self.quiet = None;
            self.status = status;
            if let (Some(x), Some(y)) = (self.talk.read(mem::POS_X, self.wait)?, self.talk.read(mem::POS_Y, self.wait)?) {
                self.pos = Some(p2(x as f64 / 1000.0, y as f64 / 1000.0));
            }
            if self.homing.is_some_and(|t| t.elapsed() > Duration::from_millis(1500)) && status & MOVING == 0 {
                self.homing = None;
            }
            let p = self.pos.unwrap_or_default();
            send(Event::Status { state: self.state().into(), x: p.x, y: p.y, machine: true });
            // the job: started, ended?
            if let Some(w) = &mut self.watch {
                let busy = status & (RUNNING | PAUSED) != 0;
                match w.ran {
                    None if busy => {
                        w.ran = Some(Instant::now());
                        send(Event::Ruida(Note::Started));
                    }
                    None if w.sent.elapsed() > Duration::from_secs(20) => {
                        let note = if w.stopped { Note::Ended { seconds: 0.0, stopped: true } } else { Note::NoStart };
                        self.watch = None;
                        send(Event::Ruida(note));
                    }
                    None if w.stopped => {
                        self.watch = None;
                        send(Event::Ruida(Note::Ended { seconds: 0.0, stopped: true }));
                    }
                    Some(t) if !busy => {
                        let note = Note::Ended { seconds: t.elapsed().as_secs_f64(), stopped: w.stopped };
                        self.watch = None;
                        send(Event::Ruida(note));
                    }
                    _ => {}
                }
            }
            Ok(true)
        }

        /// One small step of the work. True: there's more to do right away.
        pub(super) fn step(&mut self, send: &mut dyn FnMut(Event)) -> Result<bool, String> {
            let free = self.homing.is_none() && self.status & (RUNNING | PAUSED) == 0;
            match self.tasks.front_mut() {
                Some(Task::Send { pieces, at, store }) => {
                    if *at == 0 && !free {
                        // (a job is running: this one waits its turn only if it is a stored one)
                        if store.is_none() {
                            self.tasks.pop_front();
                            send(Event::Ruida(Note::Problem("The laser is still busy, so the job wasn't sent.".into())));
                        }
                        return Ok(false);
                    }
                    if *at == 0 {
                        if let Some(name) = store {
                            let mut c = STORE.to_vec();
                            c.extend([0xE7, 0x01]);
                            c.extend(name.bytes());
                            c.push(0);
                            self.talk.tell(&c)?;
                        }
                    }
                    if let Some(p) = pieces.get(*at) {
                        self.talk.tell(p)?;
                        *at += 1;
                        send(Event::Ruida(Note::Sending(*at, pieces.len())));
                        return Ok(true);
                    }
                    let name = store.take();
                    self.tasks.pop_front();
                    match name {
                        Some(n) => send(Event::Ruida(Note::Stored(n))),
                        None => {
                            self.watch = Some(Watch { sent: Instant::now(), ran: None, stopped: false });
                            send(Event::Ruida(Note::Sent));
                        }
                    }
                    return Ok(true);
                }
                Some(Task::RunFile(n)) => {
                    let n = *n;
                    self.tasks.pop_front();
                    if !free {
                        send(Event::Ruida(Note::Problem("The laser is still busy, so the file wasn't started.".into())));
                        return Ok(false);
                    }
                    let mut c = vec![0xE8, 0x03];
                    short(&mut c, n as i64);
                    self.talk.tell(&c)?;
                    self.watch = Some(Watch { sent: Instant::now(), ran: None, stopped: false });
                    return Ok(true);
                }
                Some(Task::List) if free => {
                    self.tasks.pop_front();
                    let Some(n) = self.talk.read(mem::FILES, self.wait)? else {
                        send(Event::Ruida(Note::Problem("The laser didn't give its list of files.".into())));
                        return Ok(false);
                    };
                    let mut names = Vec::new();
                    for i in 1..=n.clamp(0, 256) as usize {
                        names.push(self.talk.name_of(i, self.wait)?.unwrap_or_else(|| "(no name)".into()));
                    }
                    send(Event::Ruida(Note::Files(names)));
                    return Ok(true);
                }
                Some(Task::Home) if free => {
                    self.tasks.pop_front();
                    self.talk.tell(&HOME)?;
                    self.homing = Some(Instant::now());
                    send(Event::Status { state: "Homing".into(), x: self.pos.unwrap_or_default().x, y: self.pos.unwrap_or_default().y, machine: true });
                    return Ok(false);
                }
                Some(Task::Go { points, speed, to }) if free => {
                    let speed = *speed;
                    if let Some((p, since, still)) = to {
                        // there yet? (the controller shows positions to about 0.05 mm)
                        let near = self.pos.is_some_and(|q| q.dist(*p) < 0.2);
                        *still = if self.status & MOVING == 0 { *still + 1 } else { 0 };
                        if near || (*still > 6 && since.elapsed() > Duration::from_millis(1500)) || since.elapsed() > Duration::from_secs(120) {
                            *to = None;
                        } else {
                            return Ok(false);
                        }
                    }
                    let Some(p) = points.pop_front() else {
                        self.tasks.pop_front();
                        return Ok(true);
                    };
                    *to = Some((p, Instant::now(), 0));
                    let mut c = vec![0xC9, 0x02];
                    long(&mut c, um(speed));
                    self.talk.tell(&c)?;
                    // from the laser's zero, laser off (option 0)
                    let mut c = vec![0xD9, 0x10, 0x00];
                    long(&mut c, um(p.x));
                    long(&mut c, um(p.y));
                    self.talk.tell(&c)?;
                    return Ok(false);
                }
                Some(Task::Park { to, speed, begun, seen, last, looks }) => {
                    // a new job was started at the laser, or it never came to rest
                    if self.status & (RUNNING | PAUSED) != 0 || begun.elapsed() > Duration::from_secs(60) {
                        self.tasks.pop_front();
                        return Ok(false);
                    }
                    // (looked at once for each reading of the position)
                    if self.asked <= *seen {
                        return Ok(false);
                    }
                    let still = self.status & MOVING == 0 && matches!((*last, self.pos), (Some(a), Some(b)) if a.dist(b) < 0.02);
                    (*looks, *last, *seen) = (if still { *looks + 1 } else { 0 }, self.pos, self.asked);
                    if *looks >= 4 {
                        let (to, speed) = (*to, *speed);
                        self.tasks.pop_front();
                        if self.pos.is_none_or(|p| p.dist(to) > 0.2) {
                            self.tasks.push_front(Task::Go { points: [to].into(), speed, to: None });
                        }
                    }
                    return Ok(false);
                }
                // busy with something else: wait, but don't run a move or a home long after it was asked for
                Some(Task::Home | Task::Go { .. }) if self.status & (RUNNING | PAUSED) != 0 => {
                    self.tasks.pop_front();
                    send(Event::Ruida(Note::Problem("The laser is running a job, so the head wasn't moved.".into())));
                }
                _ => {}
            }
            Ok(false)
        }

        /// Is a job on its way right now? (No questions in the middle of a file.)
        fn sending(&self) -> bool {
            matches!(self.tasks.front(), Some(Task::Send { at, pieces, .. }) if *at > 0 && *at < pieces.len())
        }

        pub(super) fn tick(&mut self, send: &mut dyn FnMut(Event)) -> Result<bool, String> {
            let every = if matches!(self.tasks.front(), Some(Task::Go { .. })) { self.every / 3 } else { self.every };
            if !self.sending() && self.asked.elapsed() >= every {
                self.look(send)?;
            }
            self.step(send)
        }
    }

    /// Talk to a Ruida until it's disconnected or lost. A command that isn't for a Ruida (another laser was
    /// chosen) is handed back.
    pub fn serve(via: Via, rx: &Receiver<Cmd>, send: &mut dyn FnMut(Event)) -> Option<Cmd> {
        let trouble = |t: Trouble, send: &mut dyn FnMut(Event)| {
            send(Event::Disconnected(t.what.clone()));
            send(Event::Ruida(Note::Trouble(t)));
        };
        send(Event::Status { state: "Connecting…".into(), x: 0.0, y: 0.0, machine: true });
        // (kept for the details: the cable's settings may have failed for a reason worth knowing)
        let mut cable = String::new();
        if let Via::Net(ip, socket) = &via {
            let Ok(a) = ip.parse::<std::net::Ipv4Addr>() else {
                trouble(bad_address(ip), send);
                return None;
            };
            // calling ourselves can't work, and would only take time
            if link::nets().iter().any(|n| n.ip == a) && socket.is_empty() {
                trouble(no_answer(&via, "its address is this computer's own"), send);
                return None;
            }
            if !socket.is_empty() {
                if let Err(e) = link::wake_cable(socket, a) {
                    cable = format!(" (cable {socket}: {e})");
                }
            }
        }
        let (wire, name) = match open(&via) {
            Ok(w) => w,
            Err(t) => {
                trouble(t, send);
                return None;
            }
        };
        let mut s = Session::new(Talk::new(wire));
        if let Err(e) = s.hello(send) {
            // let go of the port first: the window that opens now may want it
            drop(s);
            trouble(no_answer(&via, &format!("{e}{cable}")), send);
            return None;
        }
        send(Event::Connected(name));
        send(Event::Ruida(Note::Ready));
        match serve_on(&mut s, rx, send) {
            Ok(back) => back,
            Err(e) => {
                send(Event::Disconnected(e.clone()));
                send(Event::Ruida(Note::Problem(format!("The connection to the laser was lost: {e}. If a job was running, look at the laser first. Then press Connect again."))));
                None
            }
        }
    }

    pub(super) fn serve_on(s: &mut Session, rx: &Receiver<Cmd>, send: &mut dyn FnMut(Event)) -> Result<Option<Cmd>, String> {
        let mut more = false;
        loop {
            loop {
                let m = if more {
                    rx.try_recv()
                } else {
                    rx.recv_timeout(Duration::from_millis(25)).map_err(|e| match e {
                        RecvTimeoutError::Timeout => TryRecvError::Empty,
                        RecvTimeoutError::Disconnected => TryRecvError::Disconnected,
                    })
                };
                match m {
                    Ok(Cmd::Ruida(d)) => {
                        more = true;
                        s.take(d)?;
                    }
                    Ok(Cmd::Disconnect) => {
                        send(Event::Disconnected("Disconnected".into()));
                        return Ok(None);
                    }
                    Ok(c @ (Cmd::Connect { .. } | Cmd::ConnectRuida(_))) => {
                        send(Event::Disconnected("Disconnected".into()));
                        return Ok(Some(c));
                    }
                    Ok(_) => {}
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return Ok(None),
                }
            }
            more = s.tick(send)?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Document, Shape, ShapeKind};

    fn long_of(v: i64) -> Vec<u8> {
        let mut o = Vec::new();
        long(&mut o, v);
        o
    }

    /// A Ruida that homes at the back left, 900 × 600 mm.
    fn dev() -> Device {
        Device { controller: crate::gcode::Controller::Ruida, width: 900.0, height: 600.0, origin: [0, 2], home_set: true, ..Default::default() }
    }

    fn rect(x: f64, y: f64, w: f64, h: f64, layer: usize) -> Shape {
        Shape::new(ShapeKind::Rect { w, h, cr: 0.0 }, Xform::translate(x, y), layer)
    }

    fn doc(shapes: Vec<Shape>) -> Document {
        let mut d = Document { shapes, ..Default::default() };
        d.sync_cuts();
        d
    }

    fn cmds(d: &Document) -> Vec<Vec<u8>> {
        commands(&crate::gcode::build_job(d, &dev(), None), &dev(), &d.cuts, false)
    }

    /// Follow a job's moves: (burning, x, y) in µm.
    fn follow(cmds: &[Vec<u8>]) -> Vec<(bool, i64, i64)> {
        let near = |b: &[u8]| {
            let v = (b[0] as i64) << 7 | b[1] as i64;
            if v >> 13 != 0 { v - (1 << 14) } else { v }
        };
        let (mut x, mut y, mut out) = (0, 0, Vec::new());
        for c in cmds {
            match c[0] & !0x20 {
                0x88 => (x, y) = (read_long(&c[1..6]), read_long(&c[6..11])),
                0x89 => (x, y) = (x + near(&c[1..3]), y + near(&c[3..5])),
                0x8A => x += near(&c[1..3]),
                0x8B => y += near(&c[1..3]),
                _ => continue,
            }
            out.push((c[0] & 0x20 != 0, x, y));
        }
        out
    }

    #[test]
    fn numbers_go_both_ways() {
        for b in 0..=255u8 {
            assert_eq!(unswizzle_byte(swizzle_byte(b)), b);
        }
        assert_eq!(long_of(100_000), vec![0, 0, 6, 13, 32]);
        for v in [0, 1, 127, 128, 900_000, -1, -50_000, -8192] {
            assert_eq!(read_long(&long_of(v)), v);
            assert!(long_of(v).iter().all(|b| *b < 0x80));
        }
        // as RDWorks writes -50 mm
        assert_eq!(long_of(-50_000), vec![0x7f, 0x7f, 0x7c, 0x79, 0x30]);
    }

    #[test]
    fn a_job_has_the_parts_of_a_file_saved_by_rdworks() {
        // the first bytes of each command of a 50 mm square saved by RDWorks, in its order (without the powers of
        // lasers 3 and 4, which this laser type doesn't have, and the "through" powers)
        const RDWORKS: &str = "f0 f102 d800 e706 e703 e707 e750 e751 e704 e705 c904 c631 c632 c641 c642 ca06 ca41 e752 e753 e761 e762 ca22 e754 e754 e755 e755 f103 f100 f101 f200 f201 f202 f203 f204 f206 f207 f205 ea e760 e713 e717 e723 e724 e708 ca01 ca02 ca01 ca01 ca01 c902 c612 c613 c601 c602 c621 c622 ca03 ca10 88 a8 a8 a8 a8 eb e700 da01 d7";
        let one = |c: &Vec<u8>| if c[0] & 0xD0 == 0x80 || matches!(c[0], 0xF0 | 0xEA | 0xEB | 0xD7) { format!("{:02x}", c[0]) } else { format!("{:02x}{:02x}", c[0], c[1]) };
        let mut mine: Vec<String> = cmds(&doc(vec![rect(400.0, 300.0, 50.0, 50.0, 0)])).iter().map(one).collect();
        // ours counts from the laser's zero (RDWorks' example: from the head), and has what newer programs add
        assert_eq!(mine[0], "d810");
        mine.retain(|c| !["d810", "e601", "e738", "e505"].contains(&c.as_str()));
        assert_eq!(mine.join(" "), RDWORKS);
    }

    #[test]
    fn the_square_burns_where_it_is_drawn_counted_from_the_home_corner() {
        // 50 × 50 around (100, 500) on a 600 mm deep bed that homes at the back: y 75..125 from the back
        let c = cmds(&doc(vec![rect(100.0, 500.0, 50.0, 50.0, 0)]));
        let path = follow(&c);
        assert!(!path[0].0, "it goes there with the laser off first");
        let burns: Vec<_> = path.iter().filter(|p| p.0).collect();
        assert_eq!(burns.len(), 4);
        assert_eq!((path.iter().map(|p| p.1).min(), path.iter().map(|p| p.1).max()), (Some(75_000), Some(125_000)));
        assert_eq!((path.iter().map(|p| p.2).min(), path.iter().map(|p| p.2).max()), (Some(75_000), Some(125_000)));
        // the limits the controller checks and shows
        let find = |h: [u8; 2]| c.iter().find(|x| x.starts_with(&h)).unwrap();
        assert_eq!((read_long(&find([0xE7, 0x03])[2..]), read_long(&find([0xE7, 0x03])[7..])), (75_000, 75_000));
        assert_eq!((read_long(&find([0xE7, 0x07])[2..]), read_long(&find([0xE7, 0x07])[7..])), (125_000, 125_000));
        // homing at the back right mirrors x
        let d = doc(vec![rect(100.0, 500.0, 50.0, 50.0, 0)]);
        let right = Device { origin: [2, 2], ..dev() };
        let path = follow(&commands(&crate::gcode::build_job(&d, &right, None), &right, &d.cuts, false));
        assert_eq!((path.iter().map(|p| p.1).min(), path.iter().map(|p| p.1).max()), (Some(775_000), Some(825_000)));
    }

    #[test]
    fn layers_carry_their_own_speed_power_and_air() {
        let mut d = doc(vec![rect(100.0, 100.0, 50.0, 50.0, 0), rect(300.0, 100.0, 50.0, 50.0, 2)]);
        for (l, speed, min, max, air) in [(0, 20.0, 10.0, 60.0, true), (2, 300.0, 5.0, 15.0, false)] {
            let c = d.cut_mut(l);
            (c.speed, c.min_power, c.max_power, c.air_assist) = (speed, min, max, air);
        }
        let c = cmds(&d);
        let all = |h: &[u8]| c.iter().filter(|x| x.starts_with(h)).cloned().collect::<Vec<_>>();
        assert_eq!(all(&[0xC9, 0x04]).iter().map(|x| (x[2], read_long(&x[3..]))).collect::<Vec<_>>(), vec![(0, 20_000), (1, 300_000)]);
        let p = |x: &[u8]| ((x[0] as f64) * 128.0 + x[1] as f64) / POWER_SCALE;
        let near = |a: f64, b: f64| (a - b).abs() < 0.02;
        assert!(near(p(&all(&[0xC6, 0x31])[0][3..]), 10.0) && near(p(&all(&[0xC6, 0x32])[0][3..]), 60.0));
        assert!(near(p(&all(&[0xC6, 0x01])[1][2..]), 5.0) && near(p(&all(&[0xC6, 0x02])[1][2..]), 15.0));
        assert_eq!((all(&[0xCA, 0x01, 0x13]).len(), all(&[0xCA, 0x01, 0x12]).len()), (1, 1), "air on for one, off for the other");
        assert_eq!(all(&[0xCA, 0x22]), vec![vec![0xCA, 0x22, 1]], "the last layer is number 1");
        // everything between a layer's start and the next is on that layer
        assert_eq!(all(&[0xCA, 0x02]), vec![vec![0xCA, 0x02, 0], vec![0xCA, 0x02, 1]]);
    }

    #[test]
    fn fills_get_the_run_up_and_outlines_do_not() {
        let mut d = doc(vec![rect(100.0, 100.0, 20.0, 5.0, 1)]);
        let c = d.cut_mut(1);
        (c.mode, c.interval, c.angle) = (CutMode::FillLine, 0.5, 0.0);
        let m: Vec<u8> = cmds(&d).iter().filter(|x| x[0] == 0xCA && x[1] == 0x01 && x[2] < 0x10).map(|x| x[2]).collect();
        assert_eq!(m, vec![0x01, 0x00], "the scan lines both ways with run-up, then the outline");
        d.cut_mut(1).mode = CutMode::Fill;
        d.cut_mut(1).angle = 90.0;
        assert!(cmds(&d).contains(&vec![0xCA, 0x01, 0x03]), "up and down");
        d.cut_mut(1).angle = 45.0;
        assert!(cmds(&d).contains(&vec![0xCA, 0x01, 0x00]), "slanted lines can't have it");
    }

    #[test]
    fn a_job_is_cut_into_pieces_between_commands_and_adds_up() {
        let d = doc((0..40).map(|i| Shape::new(ShapeKind::Ellipse { rx: 8.0, ry: 8.0 }, Xform::translate(20.0 + 20.0 * i as f64, 300.0), 0)).collect());
        let c = cmds(&d);
        let p = pieces(&c);
        assert!(p.len() > 3);
        assert!(p.iter().all(|x| x.len() <= PIECE && x[0] & 0x80 != 0), "each starts with a command");
        assert_eq!(p.concat(), c.concat());
        // the sum leaves out its own command
        let at = c.iter().position(|x| x.starts_with(&[0xE5, 0x05])).unwrap();
        let sum: i64 = c.iter().enumerate().filter(|(i, _)| *i != at).flat_map(|(_, x)| x).map(|b| *b as i64).sum();
        assert_eq!(read_long(&c[at][2..]), sum);
        assert_eq!(rd_file(&c).len(), c.concat().len());
        // rounding doesn't add up along the short moves: every circle closes where it began
        let path = follow(&c);
        let mut start = (0, 0);
        for (i, q) in path.iter().enumerate() {
            if !q.0 {
                start = (q.1, q.2);
            } else if path.get(i + 1).is_none_or(|n| !n.0) {
                assert_eq!((q.1, q.2), start);
            }
        }
    }

    #[test]
    fn a_current_position_job_counts_from_the_head() {
        let d = doc(vec![rect(0.0, 0.0, 50.0, 50.0, 0)]);
        let place = crate::gcode::Placement { target: Some(P2::default()), anchor: [0, 2], bed: None, relative: true, ..crate::gcode::Placement::absolute(&dev()) };
        let c = commands(&crate::gcode::build_job_placed(&d, &dev(), None, &place), &dev(), &d.cuts, true);
        assert_eq!(c[0], vec![0xD8, 0x12]);
        let path = follow(&c);
        // its back-left corner is the head's place; it goes on to the right and to the front
        assert_eq!((path.iter().map(|p| p.1).min(), path.iter().map(|p| p.1).max()), (Some(0), Some(50_000)));
        assert_eq!((path.iter().map(|p| p.2).min(), path.iter().map(|p| p.2).max()), (Some(0), Some(50_000)));
    }

    #[test]
    fn every_burn_of_a_design_is_in_the_job_with_its_speed_and_power() {
        // outlines, a fill, text and a dithered picture
        let d = crate::app::demo_document(&dev());
        let j = crate::gcode::build_job(&d, &dev(), None);
        let (mut at, mut speed, mut top) = ((0i64, 0i64), 0.0, 0.0);
        let mut got = Vec::new();
        for c in cmds(&d) {
            let p = |b: &[u8]| (b[0] as f64 * 128.0 + b[1] as f64) / 16383.0;
            match c.as_slice() {
                [0xC9, 0x02, v @ ..] => speed = read_long(v) as f64 / 1000.0,
                [0xC6, 0x02, v @ ..] | [0xC7, v @ ..] => top = p(v),
                _ => {}
            }
            // one command after another, from where the last one ended
            let from = at;
            let mut whole = Vec::new();
            whole.push({
                let mut start = vec![0x88];
                long(&mut start, at.0);
                long(&mut start, at.1);
                start
            });
            whole.push(c);
            if let [_, (burn, x, y)] = follow(&whole)[..] {
                at = (x, y);
                if burn {
                    got.push((from, at, speed, top));
                }
            }
        }
        let want: Vec<_> = j.moves.iter().filter(|m| m.power > 0.0).collect();
        assert!(want.len() > 1000);
        assert_eq!(got.len(), want.len());
        for (g, w) in got.iter().zip(&want) {
            let near = |q: (i64, i64), p: P2| (q.0 as f64 / 1000.0 - p.x).abs() < 0.0011 && (600.0 - q.1 as f64 / 1000.0 - p.y).abs() < 0.0011;
            assert!(near(g.0, w.from) && near(g.1, w.to), "{g:?} for {w:?}");
            assert!((g.2 - w.speed).abs() < 0.001 && (g.3 - w.power as f64).abs() < 0.0002, "{g:?} for {w:?}");
        }
    }

    // ------------------------------------------------------------ a pretend laser

    use super::live::{Session, Talk, Wire};
    use crate::laser::Event;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    #[derive(Default)]
    struct Pretend {
        net: bool,
        out: std::collections::VecDeque<Vec<u8>>,
        half: Vec<u8>,
        /// Every command it got.
        got: Vec<Vec<u8>>,
        x: i64,
        y: i64,
        to: Option<(i64, i64)>,
        run: u32,
        paused: bool,
        homing: u32,
        storing: bool,
        job_open: bool,
        refuse: u32,
        files: Vec<String>,
        /// Where its own Return position setting sends the head after a job, a third of the way per look.
        parks: Option<(i64, i64)>,
        parking: u32,
    }

    impl Pretend {
        fn answer(&mut self, plain: &[u8]) {
            self.out.push_back(swizzle(plain));
        }
        fn command(&mut self, c: Vec<u8>) {
            match c.as_slice() {
                [0xDA, 0x00, hi, lo] => {
                    let v = match u16::from_be_bytes([*hi, *lo]) {
                        mem::STATUS => {
                            // time passes a little with each question
                            if let Some((x, y)) = self.to.take() {
                                (self.x, self.y) = (x, y);
                            }
                            let was = (self.run > 0) as i64 * RUNNING | self.paused as i64 * PAUSED | (self.homing > 0) as i64 * MOVING;
                            if self.parking > 0 {
                                let (x, y) = self.parks.unwrap();
                                (self.x, self.y) = (self.x + (x - self.x) / self.parking as i64, self.y + (y - self.y) / self.parking as i64);
                                self.parking -= 1;
                            }
                            if !self.paused {
                                if self.run == 1 && self.parks.is_some() {
                                    self.parking = 3;
                                }
                                self.run = self.run.saturating_sub(1);
                            }
                            self.homing = self.homing.saturating_sub(1);
                            was
                        }
                        mem::POS_X => self.x,
                        mem::POS_Y => self.y,
                        mem::CARD => 0x6510_6510,
                        mem::BED_X => 900_000,
                        mem::BED_Y => 600_000,
                        mem::FILES => self.files.len() as i64,
                        _ => 0,
                    };
                    let mut a = vec![0xDA, 0x01, *hi, *lo];
                    long(&mut a, v);
                    self.answer(&a);
                }
                [0xE8, 0x01, a, b] => {
                    let name = self.files[(*a as usize * 128 + *b as usize) - 1].clone();
                    let mut r = vec![0xE8, 0x01, *a, *b];
                    r.extend(name.bytes());
                    r.push(0);
                    self.answer(&r);
                }
                [0xE8, 0x02] => self.storing = true,
                [0xE8, 0x03, ..] => self.run = 3,
                [0xE7, 0x01, name @ ..] if self.storing => self.files.push(name.iter().filter(|b| **b != 0).map(|b| *b as char).collect()),
                [0xD8, 0x00] => self.job_open = true,
                [0xD7] => {
                    if self.job_open && !self.storing {
                        self.run = 3;
                    }
                    (self.job_open, self.storing) = (false, false);
                }
                [0xD8, 0x01] => (self.run, self.paused, self.homing) = (0, false, 0),
                [0xD8, 0x02] => self.paused = self.run > 0,
                [0xD8, 0x03] => self.paused = false,
                [0xD8, 0x2A] => {
                    (self.homing, self.x, self.y) = (2, 0, 0);
                }
                [0xD9, 0x10, 0x00, r @ ..] => self.to = Some((read_long(&r[..5]), read_long(&r[5..]))),
                _ => {}
            }
            self.got.push(c);
        }
        fn take(&mut self, data: &[u8]) {
            for b in data.iter().map(|b| unswizzle_byte(*b)) {
                if b & 0x80 != 0 && !self.half.is_empty() {
                    let c = std::mem::take(&mut self.half);
                    self.command(c);
                }
                self.half.push(b);
            }
            // whole commands only are sent, so the last one is complete too
            let c = std::mem::take(&mut self.half);
            self.command(c);
        }
        fn count(&self, c: &[u8]) -> usize {
            self.got.iter().filter(|g| g.starts_with(c)).count()
        }
    }

    struct Line(Arc<Mutex<Pretend>>);
    impl Wire for Line {
        fn send(&mut self, data: &[u8]) -> Result<(), String> {
            let mut p = self.0.lock().unwrap();
            if !p.net {
                p.take(data);
                return Ok(());
            }
            let sum = data[2..].iter().fold(0u16, |s, b| s.wrapping_add(*b as u16));
            assert_eq!(sum.to_be_bytes(), data[..2], "the packet's sum");
            if p.refuse > 0 {
                p.refuse -= 1;
                p.answer(&[0xCF]);
                return Ok(());
            }
            p.answer(&[0xCC]);
            p.take(&data[2..]);
            Ok(())
        }
        fn receive(&mut self, _wait: Duration) -> Result<Vec<u8>, String> {
            Ok(self.0.lock().unwrap().out.pop_front().unwrap_or_default())
        }
        fn packets(&self) -> bool {
            self.0.lock().unwrap().net
        }
    }

    fn laser(net: bool) -> (Arc<Mutex<Pretend>>, Session) {
        let p = Arc::new(Mutex::new(Pretend { net, x: 1000, y: 2000, ..Default::default() }));
        let mut s = Session::new(Talk::new(Box::new(Line(p.clone()))));
        (s.every, s.wait) = (Duration::ZERO, Duration::from_millis(30));
        (p, s)
    }

    fn run(s: &mut Session, steps: usize) -> (Vec<Note>, Vec<String>) {
        let (mut notes, mut states) = (Vec::new(), Vec::new());
        for _ in 0..steps {
            s.tick(&mut |e| match e {
                Event::Ruida(n) if !matches!(n, Note::Sending(..)) => notes.push(n),
                Event::Status { state, .. } if states.last() != Some(&state) => states.push(state),
                _ => {}
            })
            .unwrap();
        }
        (notes, states)
    }

    fn job() -> Vec<Vec<u8>> {
        pieces(&cmds(&doc((0..30).map(|i| Shape::new(ShapeKind::Ellipse { rx: 8.0, ry: 8.0 }, Xform::translate(20.0 + 20.0 * i as f64, 300.0), 0)).collect())))
    }

    #[test]
    fn a_job_goes_to_the_laser_runs_and_ends() {
        for net in [false, true] {
            let (p, mut s) = laser(net);
            let mut said = Vec::new();
            s.hello(&mut |e| said.push(format!("{e:?}"))).unwrap();
            assert!(said.iter().any(|l| l.contains("RDC6442S")) && said.iter().any(|l| l.contains("Bed(900.0, 600.0)")), "{said:?}");
            // over the network a packet that got damaged is sent again
            p.lock().unwrap().refuse = if net { 2 } else { 0 };
            let j = job();
            s.take(Do::Run(j.clone())).unwrap();
            let (notes, states) = run(&mut s, j.len() + 12);
            assert_eq!(notes[..2], [Note::Sent, Note::Started]);
            assert!(matches!(notes[2], Note::Ended { stopped: false, .. }), "{notes:?}");
            assert_eq!(states, ["Idle", "Run", "Idle"]);
            assert_eq!(p.lock().unwrap().count(&[0xD8, 0x00]), 1, "started once");
            assert_eq!(p.lock().unwrap().got.iter().filter(|c| c[0] != 0xCE && (c[0] != 0xDA || c[1] != 0)).cloned().collect::<Vec<_>>().concat(), j.concat(), "every byte arrived, in order");
        }
    }

    /// The USB code over a real serial port of the system, with the pretend laser on the other end.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_job_goes_through_a_serial_port() {
        use serialport::SerialPort;
        use std::io::{Read, Write};
        let Ok((mut there, mut here)) = serialport::TTYPort::pair() else { return };
        let p = Arc::new(Mutex::new(Pretend { x: 1000, y: 2000, ..Default::default() }));
        let over = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (q, end) = (p.clone(), over.clone());
        there.set_timeout(Duration::from_millis(5)).unwrap();
        here.set_timeout(Duration::from_millis(500)).unwrap();
        let machine = std::thread::spawn(move || {
            let mut b = [0u8; 97];
            while !end.load(std::sync::atomic::Ordering::Relaxed) {
                let n = there.read(&mut b).unwrap_or(0);
                let mut l = q.lock().unwrap();
                // (bytes come in as they like; a command is over when the next one begins, or in a pause)
                for x in &b[..n] {
                    let x = unswizzle_byte(*x);
                    if x & 0x80 != 0 && !l.half.is_empty() {
                        let c = std::mem::take(&mut l.half);
                        l.command(c);
                    }
                    l.half.push(x);
                }
                if n == 0 && !l.half.is_empty() {
                    let c = std::mem::take(&mut l.half);
                    l.command(c);
                }
                while let Some(a) = l.out.pop_front() {
                    there.write_all(&a).unwrap();
                }
            }
        });
        let mut s = Session::new(Talk::new(Box::new(super::live::Usb(Box::new(here)))));
        (s.every, s.wait) = (Duration::ZERO, Duration::from_millis(700));
        s.hello(&mut |_| {}).unwrap();
        let j = job();
        s.take(Do::Run(j.clone())).unwrap();
        let (notes, _) = run(&mut s, j.len() + 12);
        assert_eq!(notes[..2], [Note::Sent, Note::Started]);
        assert!(matches!(notes[2], Note::Ended { stopped: false, .. }), "{notes:?}");
        s.take(Do::Go(vec![p2(50.0, 60.0)], 100.0)).unwrap();
        run(&mut s, 5);
        assert_eq!(s.at(), Some(p2(50.0, 60.0)));
        over.store(true, std::sync::atomic::Ordering::Relaxed);
        machine.join().unwrap();
        let l = p.lock().unwrap();
        assert_eq!(l.got.iter().filter(|c| c[0] != 0xDA || c[1] != 0).take_while(|c| c[0] != 0xD7).cloned().collect::<Vec<_>>().concat(), j.concat()[..j.concat().len() - 1], "every byte arrived, in order");
    }

    #[test]
    fn stop_reaches_the_laser_at_once() {
        let (p, mut s) = laser(false);
        run(&mut s, 1);
        // while it runs
        s.take(Do::Run(job())).unwrap();
        while p.lock().unwrap().run == 0 {
            run(&mut s, 1);
        }
        p.lock().unwrap().run = 1000;
        run(&mut s, 2);
        s.take(Do::Pause).unwrap();
        assert_eq!(run(&mut s, 2).1, ["Hold"]);
        s.take(Do::Resume).unwrap();
        assert_eq!(run(&mut s, 2).1, ["Run"]);
        s.take(Do::Stop).unwrap();
        let (notes, states) = run(&mut s, 3);
        assert!(matches!(notes[..], [Note::Ended { stopped: true, .. }]), "{notes:?}");
        assert_eq!(states, ["Idle"]);
        // while it is still being sent: the rest never goes out, and nothing starts
        let before = p.lock().unwrap().got.len();
        s.take(Do::Run(job())).unwrap();
        run(&mut s, 3);
        s.take(Do::Stop).unwrap();
        run(&mut s, 5);
        let l = p.lock().unwrap();
        let tail: Vec<_> = l.got[before..].iter().filter(|c| c[0] != 0xDA).rev().take(3).cloned().collect();
        assert_eq!(tail, [STOP.to_vec(), vec![0xD7], STOP.to_vec()]);
        assert_eq!(l.run, 0);
    }

    #[test]
    fn the_head_moves_with_the_laser_off_and_not_during_a_job() {
        let (p, mut s) = laser(false);
        run(&mut s, 1);
        let pts = [p2(10.0, 10.0), p2(200.0, 10.0), p2(200.0, 80.0)];
        s.take(Do::Go(pts.to_vec(), 100.0)).unwrap();
        run(&mut s, 12);
        {
            let l = p.lock().unwrap();
            assert_eq!((l.x, l.y), (200_000, 80_000));
            let go: Vec<_> = l.got.iter().filter(|c| c[0] == 0xD9).collect();
            assert_eq!(go.len(), 3);
            assert!(go.iter().all(|c| c[1..3] == [0x10, 0x00]), "a plain move from the laser's zero: anything else could fire the laser");
        }
        s.take(Do::Home).unwrap();
        assert_eq!(run(&mut s, 1).1.last().map(String::as_str), Some("Homing"));
        std::thread::sleep(Duration::from_millis(1600));
        assert_eq!(run(&mut s, 4).1.last().map(String::as_str), Some("Idle"));
        assert_eq!(p.lock().unwrap().count(&HOME), 1);
        // a job is running: no move
        p.lock().unwrap().run = 1000;
        run(&mut s, 2);
        s.take(Do::Go(pts.to_vec(), 100.0)).unwrap();
        s.take(Do::Run(job())).unwrap();
        let (notes, _) = run(&mut s, 4);
        assert!(notes.iter().filter(|n| matches!(n, Note::Problem(_))).count() == 2, "{notes:?}");
        assert_eq!(p.lock().unwrap().count(&[0xD9]), 3);
    }

    /// The controller parks the head at an origin saved on its panel; then it goes back to where it was.
    #[test]
    fn the_head_goes_back_after_the_controller_parked_it() {
        let (p, mut s) = laser(false);
        p.lock().unwrap().parks = Some((333_000, 444_000));
        run(&mut s, 1);
        let start = s.at().unwrap();
        s.take(Do::Run(job())).unwrap();
        let mut ended = false;
        while !ended {
            ended = run(&mut s, 1).0.iter().any(|n| matches!(n, Note::Ended { stopped: false, .. }));
        }
        s.take(Do::Park(start, 100.0)).unwrap();
        while p.lock().unwrap().x != 333_000 {
            assert_eq!(p.lock().unwrap().count(&[0xD9]), 0, "not while the controller is moving it");
            run(&mut s, 1);
        }
        run(&mut s, 12);
        assert_eq!(s.at().unwrap(), start);
        assert_eq!(p.lock().unwrap().count(&[0xD9, 0x10, 0x00]), 1);
        // already there: nothing to do
        s.take(Do::Park(start, 100.0)).unwrap();
        run(&mut s, 12);
        assert_eq!(p.lock().unwrap().count(&[0xD9]), 1);
        // Stop, or anything else that's asked for, comes first
        s.take(Do::Park(p2(5.0, 5.0), 100.0)).unwrap();
        run(&mut s, 2);
        s.take(Do::Stop).unwrap();
        run(&mut s, 12);
        assert_eq!(p.lock().unwrap().count(&[0xD9]), 1);
    }

    #[test]
    fn files_can_be_stored_listed_and_run() {
        let (p, mut s) = laser(true);
        run(&mut s, 1);
        let j = job();
        s.take(Do::Store(j.clone(), file_name("Side panel 2"))).unwrap();
        let (notes, _) = run(&mut s, j.len() + 4);
        assert_eq!(notes, [Note::Stored("SIDEPAN2".into())]);
        assert_eq!(p.lock().unwrap().run, 0, "stored, not started");
        s.take(Do::ListFiles).unwrap();
        assert_eq!(run(&mut s, 2).0, [Note::Files(vec!["SIDEPAN2".into()])]);
        s.take(Do::RunFile(1)).unwrap();
        let (notes, _) = run(&mut s, 6);
        assert_eq!(notes[0], Note::Started);
        assert!(p.lock().unwrap().got.contains(&vec![0xE8, 0x03, 0, 1]));
    }

    #[test]
    fn trouble_with_the_cable_is_explained() {
        let t = super::live::usb_trouble("/dev/ttyUSB0", "Permission denied");
        if cfg!(target_os = "linux") {
            assert_eq!(t.fixes, vec![crate::link::Fix::Allow("/dev/ttyUSB0".into())]);
            assert!(t.by_hand.unwrap().contains("dialout"));
        }
        let t = super::live::usb_trouble("/dev/ttyUSB0", "Device or resource busy");
        assert!(t.todo[0].contains("Close LightBurn") && t.fixes.is_empty(), "{t:?}");
        assert_eq!(file_name("  ½ "), "JOB");
        assert_eq!((file_name("Artboard 12").as_str(), file_name("7").as_str(), file_name("Door").as_str()), ("ARTBOA12", "JOB7", "DOOR"));
    }
}
